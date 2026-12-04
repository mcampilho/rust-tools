//! rview's preview handler: the pages of a PDF in the preview pane of Explorer (Alt+P) and of Outlook,
//! drawn by Windows' own PDF engine (`Windows.Data.Pdf`), as rview draws them.
//!
//! A COM in-process server, loaded by `prevhost.exe` (64 bits). rview registers it for the current user
//! only (`rview --register`), with the CLSID below. Nothing here may panic across the COM boundary: every
//! entry point runs in [`guard`], and the pages are drawn on a thread of their own, so a slow or damaged
//! file never blocks the host.

// link.exe tells on stdout that it made the import library of the DLL (which nothing uses): not a problem.
#![allow(linker_messages)]

#[cfg(windows)]
mod handler;
#[cfg(windows)]
pub mod pane;
#[cfg(windows)]
pub mod pdf;

#[cfg(windows)]
pub use handler::Handler;

/// The class of the preview handler, as rview registers it.
pub const CLSID: &str = "{18D7BF79-9E94-415D-8D50-79DE29D7A167}";

/// The most a previewed file may weigh: larger ones are not read.
pub const MAX_BYTES: u64 = 512 << 20;

#[cfg(windows)]
mod exports {
    use crate::handler::Factory;
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};
    use windows::Win32::Foundation::{CLASS_E_CLASSNOTAVAILABLE, E_FAIL, E_POINTER, HINSTANCE, S_FALSE, S_OK};
    use windows::Win32::System::Com::IClassFactory;
    use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
    use windows_core::{Interface, BOOL, GUID, HRESULT};

    /// Objects and locks alive: the DLL may be unloaded only at 0.
    pub(crate) static LIVE: AtomicUsize = AtomicUsize::new(0);
    /// This DLL, for the window class.
    pub static MODULE: AtomicIsize = AtomicIsize::new(0);

    pub(crate) fn clsid() -> GUID {
        GUID::from_u128(0x18D7BF79_9E94_415D_8D50_79DE29D7A167)
    }

    /// Diagnostics: a line to `rview_preview.log` beside the DLL, only when that file exists.
    pub fn log(what: &str) {
        use std::io::Write;
        use std::sync::OnceLock;
        static PATH: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
        let path = PATH.get_or_init(|| {
            let mut buf = [0u16; 1024];
            let module = windows::Win32::Foundation::HMODULE(MODULE.load(Ordering::Relaxed) as *mut _);
            // SAFETY: our own module's path into a buffer of ours.
            let n = unsafe { windows::Win32::System::LibraryLoader::GetModuleFileNameW(Some(module), &mut buf) } as usize;
            let p = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..n])).with_file_name("rview_preview.log");
            p.is_file().then_some(p)
        });
        if let Some(p) = path {
            if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(p) {
                let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
                // SAFETY: a plain query.
                let tid = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
                let _ = writeln!(f, "{}.{:03} t{tid} {what}", t.as_secs() % 100_000, t.subsec_millis());
            }
        }
    }

    /// Runs an entry point, turning a panic into an error for the caller.
    pub(crate) fn guard<T>(f: impl FnOnce() -> windows_core::Result<T>) -> windows_core::Result<T> {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
            Ok(r) => r,
            Err(_) => Err(E_FAIL.into()),
        }
    }

    #[no_mangle]
    extern "system" fn DllMain(module: HINSTANCE, reason: u32, _: *mut c_void) -> BOOL {
        if reason == DLL_PROCESS_ATTACH {
            MODULE.store(module.0 as isize, Ordering::Relaxed);
        }
        BOOL(1)
    }

    /// # Safety
    /// COM calls it with valid pointers.
    #[no_mangle]
    unsafe extern "system" fn DllGetClassObject(class: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
        if class.is_null() || iid.is_null() || out.is_null() {
            return E_POINTER;
        }
        *out = std::ptr::null_mut();
        if *class != clsid() {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        match std::panic::catch_unwind(|| {
            let factory: IClassFactory = Factory.into();
            factory.query(iid, out)
        }) {
            Ok(hr) => hr,
            Err(_) => E_FAIL,
        }
    }

    #[no_mangle]
    extern "system" fn DllCanUnloadNow() -> HRESULT {
        if LIVE.load(Ordering::SeqCst) == 0 {
            S_OK
        } else {
            S_FALSE
        }
    }
}
