//! What changed on an NTFS volume since a moment, from its change journal,
//! read without administrator rights (Windows 10 1709 and later).
//!
//! The journal keeps a record for every file created, changed, renamed or
//! deleted, with the number (file reference) of the file and of the folder
//! it is in. `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` gives them to anybody,
//! without the names, which are not needed: the folders to read again are
//! known by their number (see `snapshot`).
//!
//! It is a ring: Windows drops the oldest records, and a journal deleted and
//! made again has another id. In both cases there is no telling what
//! changed, and the caller reads everything.

use std::collections::HashSet;

/// Where the journal of a volume is now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub journal: u64,
    pub next: i64,
}

/// Adds the numbers in a filled buffer (after its first 8 bytes, where the
/// next read starts) to `out`: each record's folder, and the file itself,
/// which may be a folder whose contents can now be read or no longer.
/// False when a record makes no sense.
pub(crate) fn parse(buf: &[u8], out: &mut HashSet<u64>) -> bool {
    let u16_at = |o: usize| u16::from_le_bytes([buf[o], buf[o + 1]]);
    let u32_at = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap_or_default());
    let u64_at = |o: usize| u64::from_le_bytes(buf[o..o + 8].try_into().unwrap_or_default());
    let mut at = 8usize;
    while at < buf.len() {
        // A version 2 record has 60 bytes before the name.
        if at + 60 > buf.len() {
            return false;
        }
        let len = u32_at(at) as usize;
        if len < 60 || !len.is_multiple_of(8) || len > buf.len() - at || u16_at(at + 4) != 2 {
            return false;
        }
        out.insert(u64_at(at + 8));
        out.insert(u64_at(at + 16));
        at += len;
    }
    true
}

#[cfg(windows)]
pub(crate) use sys::Volume;

#[cfg(windows)]
mod sys {
    use super::{parse, Position};
    use std::collections::HashSet;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileInformationByHandle, GetVolumeInformationByHandleW, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const FSCTL_QUERY_USN_JOURNAL: u32 = 0x0009_00F4;
    const FSCTL_READ_UNPRIVILEGED_USN_JOURNAL: u32 = 0x0009_03AB;

    /// The volume a folder is on, through a handle to that folder.
    pub(crate) struct Volume {
        h: HANDLE,
        /// The volume's serial number.
        pub serial: u32,
        /// The folder's file reference.
        pub root: u64,
    }

    impl Drop for Volume {
        fn drop(&mut self) {
            // SAFETY: a handle this module opened and nothing else closes.
            unsafe {
                CloseHandle(self.h);
            }
        }
    }

    impl Volume {
        /// None when the folder is not on an NTFS volume, or cannot be opened.
        pub fn open(folder: &Path) -> Option<Volume> {
            let wide = crate::win::long_path(folder);
            // SAFETY: `wide` is NUL-terminated and outlives the call; the handle is closed by `Drop`.
            let h = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    FILE_READ_ATTRIBUTES,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS,
                    std::ptr::null_mut(),
                )
            };
            if h == INVALID_HANDLE_VALUE {
                return None;
            }
            let mut v = Volume { h, serial: 0, root: 0 };
            let mut fs = [0u16; 32];
            // SAFETY: a buffer of the length given; what is not wanted is null.
            let ok = unsafe {
                GetVolumeInformationByHandleW(
                    h,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    fs.as_mut_ptr(),
                    fs.len() as u32,
                )
            };
            if ok == 0 || !fs.starts_with(&[b'N' as u16, b'T' as u16, b'F' as u16, b'S' as u16, 0]) {
                return None;
            }
            // SAFETY: a zeroed struct of plain numbers, filled by the call.
            let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: `info` is writable and of the size the call expects.
            if unsafe { GetFileInformationByHandle(h, &mut info) } == 0 {
                return None;
            }
            v.serial = info.dwVolumeSerialNumber;
            v.root = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
            Some(v)
        }

        fn control(&self, code: u32, input: &[u64], out: &mut [u64]) -> Option<usize> {
            let mut got = 0u32;
            // SAFETY: both buffers are of the lengths given, in bytes; no overlapped I/O.
            let ok = unsafe {
                DeviceIoControl(
                    self.h,
                    code,
                    input.as_ptr().cast(),
                    std::mem::size_of_val(input) as u32,
                    out.as_mut_ptr().cast(),
                    std::mem::size_of_val(out) as u32,
                    &mut got,
                    std::ptr::null_mut(),
                )
            };
            (ok != 0).then_some(got as usize)
        }

        /// Where the journal is, and its oldest record; None when the volume has none.
        fn query(&self) -> Option<(Position, i64)> {
            // USN_JOURNAL_DATA_V0: id, first, next, lowest valid, max, maximum size, allocation delta.
            let mut d = [0u64; 7];
            (self.control(FSCTL_QUERY_USN_JOURNAL, &[], &mut d)? >= 56)
                .then(|| (Position { journal: d[0], next: d[2] as i64 }, (d[1] as i64).max(d[3] as i64)))
        }

        pub fn position(&self) -> Option<Position> {
            Some(self.query()?.0)
        }

        /// The numbers of the folders (and files) with a change since `from`,
        /// and where the journal was before looking. None: it cannot be told.
        pub fn changed_since(&self, from: Position, cancel: &AtomicBool) -> Option<(HashSet<u64>, Position)> {
            let (now, oldest) = self.query()?;
            if now.journal != from.journal || from.next < oldest || from.next > now.next {
                return None;
            }
            let mut set = HashSet::new();
            let mut at = from.next;
            let mut buf = vec![0u64; 256 * 1024 / 8];
            while at < now.next {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                // READ_USN_JOURNAL_DATA_V0: start, reasons (all) and only-on-close (no), timeout, bytes to wait for, id.
                let ask = [at as u64, 0xFFFF_FFFF, 0, 0, now.journal];
                let got = self.control(FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, &ask, &mut buf)?;
                // SAFETY: the first `got` bytes of the buffer, which the system filled.
                let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), got.min(buf.len() * 8)) };
                if bytes.len() < 8 || !parse(bytes, &mut set) {
                    return None;
                }
                let next = buf[0] as i64;
                if next <= at {
                    break;
                }
                at = next;
            }
            Some((set, now))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(file: u64, parent: u64, name: usize) -> Vec<u8> {
        let len = (60 + name * 2).next_multiple_of(8);
        let mut r = vec![0u8; len];
        r[0..4].copy_from_slice(&(len as u32).to_le_bytes());
        r[4..6].copy_from_slice(&2u16.to_le_bytes());
        r[8..16].copy_from_slice(&file.to_le_bytes());
        r[16..24].copy_from_slice(&parent.to_le_bytes());
        r
    }

    #[test]
    fn records_give_the_folder_and_the_file() {
        let mut b = vec![0u8; 8];
        b.extend(record(7, 5, 0));
        b.extend(record(9, 5, 11));
        let mut s = HashSet::new();
        assert!(parse(&b, &mut s));
        assert_eq!(s, HashSet::from([5, 7, 9]));
        assert!(parse(&[0; 8], &mut s), "nothing more to read");
    }

    #[test]
    fn records_that_make_no_sense_are_refused() {
        let mut s = HashSet::new();
        let good = |f: &dyn Fn(&mut Vec<u8>)| {
            let mut b = vec![0u8; 8];
            b.extend(record(7, 5, 3));
            f(&mut b);
            b
        };
        assert!(!parse(&good(&|b| b.truncate(40)), &mut s));
        assert!(!parse(&good(&|b| b[8] = 0), &mut s), "a length of zero");
        assert!(!parse(&good(&|b| b[8] = 200), &mut s), "longer than the buffer");
        assert!(!parse(&good(&|b| b[12] = 3), &mut s), "another version");
    }

    #[cfg(windows)]
    #[test]
    fn a_change_marks_its_folder() {
        use std::sync::atomic::AtomicBool;
        let tt = crate::testing::TempTree::new("journal");
        tt.file("a/x.txt", 10);
        tt.file("b/y.txt", 10);
        let no = AtomicBool::new(false);
        let Some(v) = Volume::open(&tt.0) else { return };
        let Some(from) = v.position() else {
            println!("no journal here");
            return;
        };
        assert!(v.changed_since(Position { journal: from.journal ^ 1, ..from }, &no).is_none(), "another journal");
        assert!(v.changed_since(Position { next: from.next + (1 << 40), ..from }, &no).is_none(), "a position of the future");
        tt.file("a/x.txt", 20);
        let (set, now) = v.changed_since(from, &no).expect("the journal answers without rights");
        let id = |rel: &str| Volume::open(&tt.0.join(rel)).unwrap().root;
        assert!(set.contains(&id("a")), "{set:?}");
        assert!(!set.contains(&id("b")));
        assert!(now.next > from.next);
    }
}
