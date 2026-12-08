//! Where a file browser starts: the user's own folders (Desktop, Documents,
//! Downloads…) and the drives (Windows) or mounted disks (Linux), and the
//! local time of a file's date.

use std::path::{Path, PathBuf};

/// What a place is: the app shows a translated name and an icon for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
    /// A drive (Windows) or a mounted disk (Linux); its name is in [`Place::name`].
    Drive,
    /// A drive that comes out: USB, a card, a disc.
    Removable,
    /// A network drive.
    Network,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: Kind,
    /// The drive's label with its letter ("Data (D:)"); empty for the user's folders.
    pub name: String,
    pub path: PathBuf,
}

/// The user's folders that exist, then the drives.
pub fn places() -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    for (kind, path) in user_folders() {
        if path.is_dir() && !out.iter().any(|p| p.path == path) {
            out.push(Place { kind, name: String::new(), path });
        }
    }
    out.extend(drives());
    out
}

#[cfg(windows)]
fn user_folders() -> Vec<(Kind, PathBuf)> {
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos,
    };
    let known = |id: &windows_sys::core::GUID| -> Option<PathBuf> {
        let mut p: windows_sys::core::PWSTR = std::ptr::null_mut();
        // SAFETY: the system allocates the string, freed below with CoTaskMemFree.
        let hr = unsafe { windows_sys::Win32::UI::Shell::SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) };
        if p.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated string from the call above, freed once.
        let s = unsafe {
            let mut n = 0;
            while *p.add(n) != 0 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            windows_sys::Win32::System::Com::CoTaskMemFree(p.cast());
            s
        };
        (hr >= 0 && !s.is_empty()).then(|| PathBuf::from(s))
    };
    [
        (Kind::Desktop, FOLDERID_Desktop),
        (Kind::Downloads, FOLDERID_Downloads),
        (Kind::Documents, FOLDERID_Documents),
        (Kind::Pictures, FOLDERID_Pictures),
        (Kind::Music, FOLDERID_Music),
        (Kind::Videos, FOLDERID_Videos),
        (Kind::Home, FOLDERID_Profile),
    ]
    .iter()
    .filter_map(|(k, id)| known(id).map(|p| (*k, p)))
    .collect()
}

#[cfg(not(windows))]
fn user_folders() -> Vec<(Kind, PathBuf)> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    let dirs = std::fs::read_to_string(home.join(".config/user-dirs.dirs")).unwrap_or_default();
    let xdg = |key: &str, default: &str| {
        let value =
            dirs.lines().find_map(|l| l.trim().strip_prefix(key)?.strip_prefix('=').map(|v| v.trim().trim_matches('"').to_string()));
        match value {
            Some(v) => PathBuf::from(v.replace("$HOME", &home.to_string_lossy())),
            None => home.join(default),
        }
    };
    let mut out = vec![(Kind::Home, home.clone())];
    for (k, key, default) in [
        (Kind::Desktop, "XDG_DESKTOP_DIR", "Desktop"),
        (Kind::Downloads, "XDG_DOWNLOAD_DIR", "Downloads"),
        (Kind::Documents, "XDG_DOCUMENTS_DIR", "Documents"),
        (Kind::Pictures, "XDG_PICTURES_DIR", "Pictures"),
        (Kind::Music, "XDG_MUSIC_DIR", "Music"),
        (Kind::Videos, "XDG_VIDEOS_DIR", "Videos"),
    ] {
        let p = xdg(key, default);
        // XDG sets a folder it does not use to the home folder itself.
        if p != home {
            out.push((k, p));
        }
    }
    out
}

#[cfg(windows)]
fn drives() -> Vec<Place> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    const REMOTE: u32 = 4;
    const CDROM: u32 = 5;
    // SAFETY: no arguments.
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let w = super::win::wide(&root);
        // SAFETY: a NUL-terminated string that lives during the call.
        let t = unsafe { GetDriveTypeW(w.as_ptr()) };
        let kind = match t {
            FIXED => Kind::Drive,
            REMOVABLE | CDROM => Kind::Removable,
            REMOTE => Kind::Network,
            _ => continue,
        };
        // The label only where asking cannot wait on a network or an empty drive.
        let mut label = vec![0u16; 64];
        if t == FIXED || t == REMOVABLE {
            // SAFETY: the buffer is as long as stated; the other outputs are not wanted.
            unsafe {
                GetVolumeInformationW(
                    w.as_ptr(),
                    label.as_mut_ptr(),
                    label.len() as u32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                )
            };
        }
        let label = super::win::from_wide(&label);
        let name = if label.is_empty() { format!("{letter}:") } else { format!("{label} ({letter}:)") };
        out.push(Place { kind, name, path: PathBuf::from(root) });
    }
    out
}

#[cfg(not(windows))]
fn drives() -> Vec<Place> {
    let mut out = vec![Place { kind: Kind::Drive, name: "/".into(), path: PathBuf::from("/") }];
    let mounts = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    for line in mounts.lines() {
        let mut it = line.split_whitespace();
        let (Some(dev), Some(at)) = (it.next(), it.next()) else { continue };
        let at = at.replace("\\040", " ");
        let removable = at.starts_with("/media/") || at.starts_with("/run/media/");
        if !dev.starts_with("/dev/") || !(removable || at.starts_with("/mnt/")) {
            continue;
        }
        let name = Path::new(&at).file_name().map_or_else(|| at.clone(), |n| n.to_string_lossy().into_owned());
        out.push(Place { kind: if removable { Kind::Removable } else { Kind::Drive }, name, path: PathBuf::from(at) });
    }
    out
}

/// The local date and time of `t` (a file's date).
pub fn local_time_of(t: std::time::SystemTime) -> Option<super::LocalTime> {
    let since = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
        use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
        // 100 ns steps since 1601.
        let ticks = since.as_secs() * 10_000_000 + u64::from(since.subsec_nanos() / 100) + 116_444_736_000_000_000;
        let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
        // SAFETY: plain structs written by the calls.
        let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
        // SAFETY: valid pointers to the structs above; a null zone is the current one.
        let ok =
            unsafe { FileTimeToSystemTime(&ft, &mut utc) != 0 && SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) != 0 };
        ok.then_some(super::LocalTime {
            year: local.wYear as i32,
            month: local.wMonth as u32,
            day: local.wDay as u32,
            hour: local.wHour as u32,
            minute: local.wMinute as u32,
            second: local.wSecond as u32,
        })
    }
    #[cfg(target_os = "linux")]
    {
        let secs = since.as_secs() as libc::time_t;
        // SAFETY: localtime_r only writes `tm`.
        let tm = unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            libc::localtime_r(&secs, &mut tm);
            tm
        };
        Some(super::LocalTime {
            year: tm.tm_year + 1900,
            month: tm.tm_mon as u32 + 1,
            day: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            minute: tm.tm_min as u32,
            second: tm.tm_sec as u32,
        })
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = since;
        None
    }
}

/// Whether a file browser leaves `path` out: hidden or system (Windows), or a
/// name starting with a dot (Linux).
pub fn is_hidden(path: &Path, meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let _ = path;
        const HIDDEN: u32 = 0x2;
        const SYSTEM: u32 = 0x4;
        meta.file_attributes() & (HIDDEN | SYSTEM) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_places() {
        let p = places();
        assert!(p.iter().any(|p| matches!(p.kind, Kind::Drive)), "{p:?}");
        assert!(p.iter().all(|p| p.kind != Kind::Drive || !p.name.is_empty()));
    }

    #[test]
    fn local_time_of_a_date() {
        let t = local_time_of(std::time::SystemTime::now()).expect("a time");
        let now = crate::local_time();
        assert_eq!((t.year, t.month, t.day), (now.year, now.month, now.day));
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
        let t = local_time_of(old).expect("2001");
        assert!(t.year == 2001 && t.month == 9);
    }
}
