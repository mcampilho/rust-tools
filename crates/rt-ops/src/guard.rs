//! What a tool that shows a whole drive must not delete, whoever runs it: the
//! folders of the system, those of the users, and on Linux a folder with
//! another file system mounted in it. As administrator nothing else would
//! stop it.
//!
//! The rest is left to the user, also what is inside `Program Files`,
//! `ProgramData` and a user's folder, and the parts of `Windows` that are only
//! leftovers (temporary files, downloaded updates, logs, memory dumps).

use std::path::{Path, PathBuf};

/// Why something is not deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It is part of the system, or holds a part of it.
    System,
    /// It is a user's folder, or holds one.
    User,
    /// Another file system is mounted on it, or inside.
    Mount,
}

/// Whether `path` is protected. Looks at the path given and at where it really
/// is (through links and short names in the folders above it); a link itself
/// is judged by its own place, since only the link would go.
pub fn protected(path: &Path) -> Option<Why> {
    let places = Places::of_this_system();
    places.check(path).or_else(|| {
        // Asks the disk: `protected_as_written` does not.
        let real = path.parent()?.canonicalize().ok()?.join(path.file_name()?);
        places.check(&crate::shown(&real))
    })
}

/// [`protected`] by the path alone, without asking the disk: to leave things
/// out of a list, not before deleting.
pub fn protected_as_written(path: &Path) -> Option<Why> {
    Places::of_this_system().check(path)
}

/// The protected places of a system.
#[derive(Default)]
struct Places {
    /// Protected with all they hold.
    trees: Vec<PathBuf>,
    /// Inside `trees`: what they hold may go, not the folder itself.
    inside: Vec<PathBuf>,
    /// Inside `trees`: may go.
    whole: Vec<PathBuf>,
    /// Protected themselves, not what they hold.
    folders: Vec<PathBuf>,
    /// The same, for the user's.
    homes: Vec<PathBuf>,
    /// Each folder directly in these is a user's.
    profiles: Vec<PathBuf>,
    /// Names protected at the top of any drive (lower case).
    at_top: &'static [&'static str],
    mounts: Vec<PathBuf>,
}

/// The form in which paths are compared: Windows ignores case.
fn key(p: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(p.to_string_lossy().replace('/', "\\").to_lowercase())
    } else {
        p.to_path_buf()
    }
}

impl Places {
    fn check(&self, path: &Path) -> Option<Why> {
        let path = key(path);
        let is_or_holds = |list: &[PathBuf]| list.iter().any(|p| key(p).starts_with(&path));
        let within = |list: &[PathBuf]| list.iter().any(|p| path.starts_with(key(p)));
        let leftover = within(&self.whole) || (within(&self.inside) && !is_or_holds(&self.inside));
        if (within(&self.trees) && !leftover) || is_or_holds(&self.trees) || is_or_holds(&self.folders) {
            return Some(Why::System);
        }
        let parent = path.parent();
        if is_or_holds(&self.homes) || is_or_holds(&self.profiles) || parent.is_some_and(|d| self.profiles.iter().any(|p| key(p) == d)) {
            return Some(Why::User);
        }
        let at_top = parent.is_some_and(|d| d.parent().is_none());
        if at_top && path.file_name().is_some_and(|n| self.at_top.contains(&&*n.to_string_lossy())) {
            return Some(Why::System);
        }
        is_or_holds(&self.mounts).then_some(Why::Mount)
    }

    #[cfg(windows)]
    fn of_this_system() -> Places {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute() && p.parent().is_some());
        let windows = var("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
        let drive = windows.parent().unwrap_or(Path::new(r"C:\")).to_path_buf();
        let data = var("ProgramData").unwrap_or_else(|| drive.join("ProgramData"));
        let mut folders = vec![drive.join("Program Files"), drive.join("Program Files (x86)"), data.join("Microsoft"), data];
        for programs in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].into_iter().filter_map(var) {
            folders.extend(["Common Files", "WindowsApps"].map(|n| programs.join(n)));
            folders.push(programs);
        }
        let public = var("PUBLIC").and_then(|p| p.parent().map(Path::to_path_buf));
        // At the top of a drive, everything there would be a user's.
        let profiles = [Some(drive.join("Users")), public].into_iter().flatten().filter(|p| p.parent().is_some()).collect();
        Places {
            inside: ["Temp", r"SoftwareDistribution\Download", "Logs"].map(|n| windows.join(n)).into(),
            whole: ["Minidump", "LiveKernelReports", "MEMORY.DMP"].map(|n| windows.join(n)).into(),
            trees: vec![windows],
            folders,
            homes: ["USERPROFILE", "APPDATA", "LOCALAPPDATA"].into_iter().filter_map(var).collect(),
            profiles,
            at_top: &[
                "system volume information",
                "recovery",
                "boot",
                "efi",
                "bootmgr",
                "bootnxt",
                "pagefile.sys",
                "swapfile.sys",
                "hiberfil.sys",
            ],
            // A folder with a drive mounted on it is a link here: only the link goes.
            mounts: Vec::new(),
        }
    }

    #[cfg(not(windows))]
    fn of_this_system() -> Places {
        let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| p.is_absolute() && p.parent().is_some());
        let real = home.as_ref().and_then(|h| h.canonicalize().ok());
        Places {
            trees: paths(&[
                "/usr",
                "/etc",
                "/boot",
                "/bin",
                "/sbin",
                "/lib",
                "/lib32",
                "/lib64",
                "/libx32",
                "/dev",
                "/proc",
                "/sys",
                "/run",
                "/snap",
                "/var/lib",
                "/nix/store",
                "/gnu/store",
            ]),
            inside: paths(&["/usr/local", "/run/media", "/var/lib/systemd/coredump"]),
            whole: Vec::new(),
            folders: paths(&["/var/cache", "/var/log", "/var/tmp", "/opt", "/srv", "/tmp", "/mnt", "/media"]),
            homes: home.into_iter().chain(real).chain([PathBuf::from("/root")]).collect(),
            profiles: paths(&["/home"]),
            at_top: &[],
            mounts: mounts(&std::fs::read_to_string("/proc/self/mounts").unwrap_or_default()),
        }
    }
}

/// The mount points in a table of mounts, which writes a space as `\040`.
#[cfg(not(windows))]
fn mounts(table: &str) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let plain = |s: &str| {
        let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
        while i < b.len() {
            let code = b.get(i + 1..i + 4).filter(|d| b[i] == b'\\' && d.iter().all(|c| (b'0'..=b'7').contains(c)));
            match code {
                Some(d) => {
                    out.push(d.iter().fold(0u8, |n, c| n.wrapping_mul(8).wrapping_add(c - b'0')));
                    i += 4;
                }
                None => {
                    out.push(b[i]);
                    i += 1;
                }
            }
        }
        PathBuf::from(std::ffi::OsString::from_vec(out))
    };
    table.lines().filter_map(|l| l.split_whitespace().nth(1)).map(plain).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn why(p: &str) -> Option<Why> {
        protected(Path::new(p))
    }

    #[cfg(windows)]
    #[test]
    fn the_folders_of_windows_and_of_the_users_stay() {
        let var = |n: &str| std::env::var(n).unwrap();
        let (win, home) = (var("SystemRoot"), var("USERPROFILE"));
        let drive = var("SystemDrive");
        for p in [
            win.clone(),
            win.to_uppercase(),
            format!(r"{win}\System32"),
            format!(r"{win}\WinSxS\x\y.dll"),
            format!(r"{win}\Temp"),
            format!(r"{win}\SoftwareDistribution"),
            var("ProgramFiles"),
            format!(r"{}\Common Files", var("ProgramFiles")),
            var("ProgramData"),
            format!(r"{}\Microsoft", var("ProgramData")),
            format!(r"{drive}\pagefile.sys"),
            r"D:\System Volume Information".into(),
            r"D:\Boot".into(),
        ] {
            assert_eq!(why(&p), Some(Why::System), "{p}");
        }
        for p in [
            home.clone(),
            home.to_lowercase(),
            var("PUBLIC"),
            Path::new(&var("PUBLIC")).parent().unwrap().display().to_string(),
            Path::new(&var("PUBLIC")).with_file_name("Somebody Else").display().to_string(),
            var("LOCALAPPDATA"),
            format!(r"{home}\AppData"),
        ] {
            assert_eq!(why(&p), Some(Why::User), "{p}");
        }
        for p in [
            format!(r"{win}\Temp\x"),
            format!(r"{win}\SoftwareDistribution\Download\abc"),
            format!(r"{win}\MEMORY.DMP"),
            format!(r"{win}\Minidump"),
            format!("{win}.old"),
            format!(r"{}\Old Program", var("ProgramFiles")),
            format!(r"{}\Old Program", var("ProgramData")),
            format!(r"{home}\Documents\old"),
            format!(r"{}\Temp", var("LOCALAPPDATA")),
            r"D:\Projects".into(),
            r"D:\Projects\Boot".into(),
            r"D:\Projects\Windows".into(),
            r"\\server\share\Windows".into(),
        ] {
            assert_eq!(why(&p), None, "{p}");
        }
    }

    /// Reached through a junction, the place is the same; the junction itself may go.
    #[cfg(windows)]
    #[test]
    fn a_junction_does_not_hide_the_place() {
        let dir = std::env::temp_dir().join(format!("rt-ops-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("jn");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(std::env::var("SystemRoot").unwrap())
            .output()
            .is_ok_and(|o| o.status.success());
        let found = (protected(&link.join("System32")), protected(&link));
        // Only the link: what it leads to is not touched.
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&dir);
        if made {
            assert_eq!(found, (Some(Why::System), None));
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn the_folders_of_linux_and_of_the_users_stay() {
        for p in ["/usr", "/usr/bin", "/usr/local", "/etc/fstab", "/var", "/var/lib/dpkg", "/opt", "/tmp", "/bin", "/lib"] {
            assert_eq!(why(p), Some(Why::System), "{p}");
        }
        let home = std::env::var("HOME").unwrap();
        for p in [home.as_str(), "/home/somebody", "/home"] {
            assert_eq!(why(p), Some(Why::User), "{p}");
        }
        for p in [format!("{home}/old"), "/usr/local/old".into(), "/opt/old".into(), "/var/cache/old".into(), "/tmp/x".into()] {
            assert_eq!(why(&p), None, "{p}");
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn a_folder_with_a_mount_in_it_stays() {
        let mounts = mounts("/dev/sda1 / ext4 rw 0 0\nnas:/x /data/my\\040disk/nas nfs rw 0 0\n");
        assert_eq!(mounts[1], Path::new("/data/my disk/nas"));
        let places = Places { mounts, ..Places::default() };
        for p in ["/data", "/data/my disk", "/data/my disk/nas"] {
            assert_eq!(places.check(Path::new(p)), Some(Why::Mount), "{p}");
        }
        for p in ["/data/my disk/nas/old", "/data/my"] {
            assert_eq!(places.check(Path::new(p)), None, "{p}");
        }
    }
}
