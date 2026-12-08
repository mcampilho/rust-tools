//! The Recycle Bin without the shell, for a file or folder on a fixed disk:
//! the item is renamed into `<disk>\$Recycle.Bin\<SID>` as `$R…`, next to a
//! `$I…` file that says where it was, how large it is and when it was
//! deleted, as Explorer does. A rename does not walk the folder, so a large
//! folder goes in the time its size takes to add up (and that can stop).
//! What this cannot do as Windows would (another kind of disk, no bin
//! folder yet, too large for the bin, a bin that deletes for good, a file in
//! use) is left to the shell: [`Moved::Shell`].

use super::wide;
use std::io::Write;
use std::path::{Path, PathBuf};

/// What happened to one item.
#[derive(Debug, PartialEq, Eq)]
pub enum Moved {
    /// In the Recycle Bin.
    Done,
    /// Not touched: for the shell's operation.
    Shell,
    /// Not touched: the stop came first.
    Stopped,
}

/// Moves `path` to the Recycle Bin by renaming it there. `stopped` is asked
/// while its size is added up.
pub fn move_to_bin(path: &Path, stopped: &dyn Fn() -> bool) -> Moved {
    let Ok(full) = std::path::absolute(path) else { return Moved::Shell };
    let full = plain(&full);
    let Some(root) = volume_root(&full) else { return Moved::Shell };
    // Never a disk itself, nor what is already in a bin.
    if full.parent().is_none() || full.starts_with(root.join("$Recycle.Bin")) || drive_type(&root) != DRIVE_FIXED {
        return Moved::Shell;
    }
    let Some(sid) = super::user_sid() else { return Moved::Shell };
    let bin = root.join("$Recycle.Bin").join(&sid);
    // A bin made by Windows has the right permissions; never make one here.
    if !bin.is_dir() {
        return Moved::Shell;
    }
    let Ok(meta) = full.symlink_metadata() else { return Moved::Shell };
    let size = if meta.is_dir() && !meta.file_type().is_symlink() {
        match size_of(&full, stopped) {
            Some(n) => n,
            None => return Moved::Stopped,
        }
    } else {
        meta.len()
    };
    match room(&root, size) {
        Some(true) => {}
        _ => return Moved::Shell,
    }
    let ext = full.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    // A name that is free for both files.
    for _ in 0..16 {
        let tag = tag();
        let (r, i) = (bin.join(format!("$R{tag}{ext}")), bin.join(format!("$I{tag}{ext}")));
        if r.symlink_metadata().is_ok() {
            continue;
        }
        let Ok(mut f) = std::fs::OpenOptions::new().write(true).create_new(true).open(&i) else { continue };
        let info = info_file(&full.to_string_lossy(), size, now());
        if f.write_all(&info).and_then(|_| f.sync_all()).is_err() {
            drop(f);
            let _ = std::fs::remove_file(&i);
            return Moved::Shell;
        }
        drop(f);
        if std::fs::rename(&full, &r).is_err() {
            let _ = std::fs::remove_file(&i);
            return Moved::Shell;
        }
        notify(&full, &r, meta.is_dir());
        return Moved::Done;
    }
    Moved::Shell
}

/// The `$I` file of the Recycle Bin (version 2, Windows 10 and later):
/// version, size in bytes, deletion time (FILETIME), then the original path
/// as UTF-16 with its length in characters (NUL included) before it.
pub fn info_file(original: &str, size: u64, filetime: u64) -> Vec<u8> {
    let path: Vec<u16> = original.encode_utf16().chain(std::iter::once(0)).collect();
    let mut out = Vec::with_capacity(28 + path.len() * 2);
    out.extend_from_slice(&2i64.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&filetime.to_le_bytes());
    out.extend_from_slice(&(path.len() as u32).to_le_bytes());
    for c in path {
        out.extend_from_slice(&c.to_le_bytes());
    }
    out
}

/// Without the `\\?\` prefix: the bin keeps the path as people write it.
fn plain(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

/// Six letters or digits, as Windows uses.
fn tag() -> String {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u64(COUNT.fetch_add(1, Ordering::Relaxed));
    h.write_u64(now());
    let mut n = h.finish();
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    (0..6)
        .map(|_| {
            let c = ABC[(n % ABC.len() as u64) as usize] as char;
            n /= ABC.len() as u64;
            c
        })
        .collect()
}

/// Bytes in a folder (not following links); None when stopped.
fn size_of(dir: &Path, stopped: &dyn Fn() -> bool) -> Option<u64> {
    let mut total = 0u64;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if stopped() {
                return None;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() && !m.file_type().is_symlink() {
                todo.push(e.path());
            } else {
                total += m.len();
            }
        }
    }
    Some(total)
}

const DRIVE_FIXED: u32 = 3;

fn drive_type(root: &Path) -> u32 {
    let w = wide(&root.to_string_lossy());
    // SAFETY: a NUL-terminated string that lives during the call.
    unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(w.as_ptr()) }
}

/// The folder where the disk of `path` is mounted (`C:\`), ending with `\`.
fn volume_root(path: &Path) -> Option<PathBuf> {
    let w = wide(&path.to_string_lossy());
    let mut buf = vec![0u16; 1024];
    // SAFETY: the buffer is as long as stated.
    let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetVolumePathNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
    let s = super::from_wide(&buf);
    (ok != 0 && !s.is_empty() && !s.starts_with(r"\\")).then(|| PathBuf::from(s))
}

/// Whether the bin of the disk at `root` takes `size` bytes: None when it
/// deletes for good. Its limit is the user's setting, or 5 % of the disk
/// when there is none yet.
fn room(root: &Path, size: u64) -> Option<bool> {
    let key = volume_guid(root).map(|g| format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{g}"));
    if key.as_ref().and_then(|k| super::reg_dword(k, "NukeOnDelete")) == Some(1) {
        return None;
    }
    let limit = match key.as_ref().and_then(|k| super::reg_dword(k, "MaxCapacity")) {
        Some(mb) => u64::from(mb) * 1024 * 1024,
        None => disk_size(root)? / 20,
    };
    Some(size <= limit)
}

/// `{…}` of the disk at `root`, as the bin's settings name it.
fn volume_guid(root: &Path) -> Option<String> {
    let w = wide(&root.to_string_lossy());
    let mut buf = vec![0u16; 64];
    // SAFETY: the buffer is as long as stated.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetVolumeNameForVolumeMountPointW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32)
    };
    let s = super::from_wide(&buf);
    if ok == 0 {
        return None;
    }
    let (a, b) = (s.find('{')?, s.find('}')?);
    (a < b).then(|| s[a..=b].to_string())
}

fn disk_size(root: &Path) -> Option<u64> {
    let w = wide(&root.to_string_lossy());
    let mut total = 0u64;
    // SAFETY: a NUL-terminated string and an output for the total only.
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), std::ptr::null_mut(), &mut total, std::ptr::null_mut())
    };
    (ok != 0).then_some(total)
}

/// Now, as a FILETIME.
fn now() -> u64 {
    let mut ft = windows_sys::Win32::Foundation::FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    // SAFETY: writes into `ft`.
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut ft) };
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

/// Tells Explorer (open windows, the bin) what moved.
fn notify(from: &Path, to: &Path, dir: bool) {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_CREATE, SHCNE_DELETE, SHCNE_MKDIR, SHCNE_RMDIR, SHCNF_PATHW};
    let (a, b) = (wide(&from.to_string_lossy()), wide(&to.to_string_lossy()));
    let (gone, made) = if dir { (SHCNE_RMDIR, SHCNE_MKDIR) } else { (SHCNE_DELETE, SHCNE_CREATE) };
    // SAFETY: NUL-terminated paths that live during the calls.
    unsafe {
        SHChangeNotify(gone as i32, SHCNF_PATHW, a.as_ptr().cast(), std::ptr::null());
        SHChangeNotify(made as i32, SHCNF_PATHW, b.as_ptr().cast(), std::ptr::null());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn info_file_is_version_2() {
        let b = info_file(r"C:\a\b.txt", 1234, 0x01DA_0000_0000_0001);
        assert_eq!(&b[0..8], &2i64.to_le_bytes());
        assert_eq!(&b[8..16], &1234u64.to_le_bytes());
        assert_eq!(&b[16..24], &0x01DA_0000_0000_0001u64.to_le_bytes());
        // 10 characters and the NUL.
        assert_eq!(&b[24..28], &11u32.to_le_bytes());
        assert_eq!(b.len(), 28 + 22);
        assert_eq!(&b[28..30], &(b'C' as u16).to_le_bytes());
        assert_eq!(&b[48..50], &[0, 0]);
    }

    #[test]
    fn names_and_paths() {
        let t = tag();
        assert_eq!(t.len(), 6);
        assert!(t.bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()));
        assert_ne!(tag(), tag());
        assert_eq!(plain(Path::new(r"\\?\C:\x")), Path::new(r"C:\x"));
        assert_eq!(plain(Path::new(r"\\?\UNC\srv\s\x")), Path::new(r"\\srv\s\x"));
        assert_eq!(plain(Path::new(r"C:\x")), Path::new(r"C:\x"));
    }

    #[test]
    fn stop_while_adding_up() {
        let dir = std::env::temp_dir().join(format!("rt-bin-stop-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join("in/a"), b"12345").unwrap();
        assert_eq!(size_of(&dir, &|| false), Some(5));
        assert_eq!(move_to_bin(&dir, &|| true), Moved::Stopped);
        assert!(dir.join("in/a").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Puts a folder in the real Recycle Bin of the temporary folder's disk.
    #[test]
    #[ignore]
    fn real_bin() {
        let dir = std::env::temp_dir().join(format!("rt-bin-real-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("in")).unwrap();
        std::fs::write(dir.join("in/a.txt"), b"rt-sys bin test").unwrap();
        let r = move_to_bin(&dir, &|| false);
        println!("{r:?}");
        assert!(r == Moved::Shell || !dir.exists());
    }
}
