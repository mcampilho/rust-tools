//! A new email with attachments, through the mail program the user has set up (Simple MAPI).

use super::wide;
use std::path::PathBuf;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Mapi::{MapiFileDescW, MapiMessageW};

const MAPI_LOGON_UI: u32 = 0x1;
const MAPI_DIALOG: u32 = 0x8;
const MAPI_USER_ABORT: u32 = 1;

/// Opens a new message with `files` attached and lets the user finish it. Blocks until the mail
/// program has taken it, so call it from a thread. Err: a MAPI error code (0: no MAPI at all).
pub fn compose(subject: &str, files: &[PathBuf]) -> Result<(), u32> {
    let dll = wide("mapi32.dll");
    // SAFETY: a documented system library; its function is called as declared in mapi.h.
    unsafe {
        let lib = LoadLibraryW(dll.as_ptr());
        if lib.is_null() {
            return Err(0);
        }
        let Some(send) = GetProcAddress(lib, c"MAPISendMailW".as_ptr().cast()) else { return Err(0) };
        let send = std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            unsafe extern "system" fn(usize, usize, *const MapiMessageW, u32, u32) -> u32,
        >(send);
        let paths: Vec<Vec<u16>> = files.iter().map(|p| wide(&p.to_string_lossy())).collect();
        let names: Vec<Vec<u16>> =
            files.iter().map(|p| wide(&p.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned()))).collect();
        let mut descs: Vec<MapiFileDescW> = paths
            .iter()
            .zip(&names)
            .map(|(p, n)| MapiFileDescW {
                ulReserved: 0,
                flFlags: 0,
                nPosition: u32::MAX,
                lpszPathName: p.as_ptr() as *mut u16,
                lpszFileName: n.as_ptr() as *mut u16,
                lpFileType: std::ptr::null_mut(),
            })
            .collect();
        let subject = wide(subject);
        let mut msg: MapiMessageW = std::mem::zeroed();
        msg.lpszSubject = subject.as_ptr() as *mut u16;
        msg.nFileCount = descs.len() as u32;
        msg.lpFiles = descs.as_mut_ptr();
        match send(0, 0, &msg, MAPI_LOGON_UI | MAPI_DIALOG, 0) {
            0 | MAPI_USER_ABORT => Ok(()),
            e => Err(e),
        }
    }
}
