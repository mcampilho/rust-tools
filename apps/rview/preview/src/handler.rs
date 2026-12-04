//! The COM objects: the class factory and the preview handler the host drives (`IInitializeWithStream` or
//! `IInitializeWithFile`, `IObjectWithSite`, `IPreviewHandler`, `IOleWindow`, `IPreviewHandlerVisuals`).

use crate::exports::{guard, LIVE};
use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::atomic::Ordering;
use windows::core::{implement, IUnknown, Interface, Ref, Result, BOOL, GUID, PCWSTR};
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, COLORREF, E_FAIL, E_INVALIDARG, E_NOINTERFACE, E_POINTER, HWND, RECT, S_FALSE};
use windows::Win32::Graphics::Gdi::LOGFONTW;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl, IStream, STREAM_SEEK_SET};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl, IOleWindow, IOleWindow_Impl};
use windows::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows::Win32::UI::Shell::PropertiesSystem::{
    IInitializeWithFile, IInitializeWithFile_Impl, IInitializeWithStream, IInitializeWithStream_Impl,
};
use windows::Win32::UI::Shell::{
    IPreviewHandler, IPreviewHandlerFrame, IPreviewHandlerVisuals, IPreviewHandlerVisuals_Impl, IPreviewHandler_Impl,
};
use windows::Win32::UI::WindowsAndMessaging::MSG;

/// Makes the handlers of one class, which shows one kind of document.
#[implement(IClassFactory)]
pub struct Factory {
    pub kind: crate::Kind,
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        crate::exports::log("CreateInstance");
        guard(|| {
            if out.is_null() || iid.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: checked above.
            unsafe { *out = std::ptr::null_mut() };
            if outer.is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let handler: IPreviewHandler = Handler::new(self.kind).into();
            // SAFETY: COM's own query with the caller's pointers.
            unsafe { handler.query(iid, out) }.ok()
        })
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        crate::exports::log("LockServer");
        if lock.as_bool() {
            LIVE.fetch_add(1, Ordering::SeqCst);
        } else {
            LIVE.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

/// What the host gave so far.
struct State {
    kind: crate::Kind,
    bytes: Option<Vec<u8>>,
    site: Option<IUnknown>,
    parent: HWND,
    rect: RECT,
    pane: Option<HWND>,
    back: Option<COLORREF>,
    text: Option<COLORREF>,
}

#[implement(IPreviewHandler, IPreviewHandlerVisuals, IInitializeWithStream, IInitializeWithFile, IObjectWithSite, IOleWindow)]
pub struct Handler {
    state: RefCell<State>,
}

impl Handler {
    /// A handler for documents of `kind`.
    pub fn new(kind: crate::Kind) -> Handler {
        LIVE.fetch_add(1, Ordering::SeqCst);
        let state =
            State { kind, bytes: None, site: None, parent: HWND::default(), rect: RECT::default(), pane: None, back: None, text: None };
        Handler { state: RefCell::new(state) }
    }

    fn close(&self) {
        crate::exports::log("close");
        let pane = self.state.borrow_mut().pane.take();
        if let Some(h) = pane {
            crate::pane::close(h);
        }
    }
}

impl Drop for Handler {
    fn drop(&mut self) {
        self.close();
        LIVE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Reads a stream to its end (at most `MAX_BYTES`).
fn read_stream(s: &IStream) -> Result<Vec<u8>> {
    // SAFETY: a stream the host gave; read into our own buffer.
    unsafe {
        let _ = s.Seek(0, STREAM_SEEK_SET, None);
        let mut out = Vec::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let mut got = 0u32;
            let hr = s.Read(buf.as_mut_ptr() as *mut c_void, buf.len() as u32, Some(&mut got));
            if hr.is_err() {
                return Err(hr.into());
            }
            if got == 0 {
                break;
            }
            out.extend_from_slice(&buf[..got as usize]);
            if out.len() as u64 > crate::MAX_BYTES {
                return Err(E_FAIL.into());
            }
        }
        Ok(out)
    }
}

impl IInitializeWithStream_Impl for Handler_Impl {
    fn Initialize(&self, stream: Ref<IStream>, _mode: u32) -> Result<()> {
        crate::exports::log("Initialize stream");
        guard(|| {
            let s = stream.ok()?;
            let bytes = read_stream(s)?;
            crate::exports::log(&format!("read {} bytes", bytes.len()));
            self.state.borrow_mut().bytes = Some(bytes);
            Ok(())
        })
    }
}

impl IInitializeWithFile_Impl for Handler_Impl {
    fn Initialize(&self, path: &PCWSTR, _mode: u32) -> Result<()> {
        crate::exports::log("Initialize");
        guard(|| {
            // SAFETY: a NUL-terminated path from the host.
            let p = unsafe { path.to_string() }.map_err(|_| windows::core::Error::from(E_INVALIDARG))?;
            let len = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            if len > crate::MAX_BYTES {
                return Err(E_FAIL.into());
            }
            let bytes = std::fs::read(&p).map_err(|_| windows::core::Error::from(E_FAIL))?;
            self.state.borrow_mut().bytes = Some(bytes);
            Ok(())
        })
    }
}

impl IObjectWithSite_Impl for Handler_Impl {
    fn SetSite(&self, site: Ref<IUnknown>) -> Result<()> {
        crate::exports::log("SetSite");
        self.state.borrow_mut().site = site.cloned();
        Ok(())
    }

    fn GetSite(&self, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        crate::exports::log("GetSite");
        if out.is_null() || iid.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: checked above.
        unsafe { *out = std::ptr::null_mut() };
        match &self.state.borrow().site {
            // SAFETY: COM's own query with the caller's pointers.
            Some(s) => unsafe { s.query(iid, out) }.ok(),
            None => Err(E_NOINTERFACE.into()),
        }
    }
}

impl IPreviewHandler_Impl for Handler_Impl {
    fn SetWindow(&self, hwnd: HWND, rect: *const RECT) -> Result<()> {
        crate::exports::log("SetWindow");
        guard(|| {
            if rect.is_null() {
                return Err(E_INVALIDARG.into());
            }
            let mut s = self.state.borrow_mut();
            s.parent = hwnd;
            // SAFETY: checked above.
            s.rect = unsafe { *rect };
            if let Some(p) = s.pane {
                crate::pane::reparent(p, hwnd, s.rect);
            }
            Ok(())
        })
    }

    fn SetRect(&self, rect: *const RECT) -> Result<()> {
        crate::exports::log("SetRect");
        guard(|| {
            if rect.is_null() {
                return Err(E_INVALIDARG.into());
            }
            let mut s = self.state.borrow_mut();
            // SAFETY: checked above.
            s.rect = unsafe { *rect };
            if let Some(p) = s.pane {
                let r = s.rect;
                crate::pane::place(p, r);
            }
            Ok(())
        })
    }

    fn DoPreview(&self) -> Result<()> {
        crate::exports::log("DoPreview");
        guard(|| {
            self.close();
            let mut s = self.state.borrow_mut();
            let bytes = s.bytes.take().ok_or_else(|| windows::core::Error::from(E_FAIL))?;
            let back = s.back.unwrap_or(COLORREF(0x00F0_F0F0));
            let text = s.text.unwrap_or(COLORREF(0x0020_2020));
            crate::exports::log("creating the window");
            let pane = crate::pane::open(s.parent, &s.rect, s.kind, bytes, back, text)?;
            crate::exports::log("window made");
            s.pane = Some(pane);
            Ok(())
        })
    }

    fn Unload(&self) -> Result<()> {
        crate::exports::log("Unload");
        guard(|| {
            self.close();
            let mut s = self.state.borrow_mut();
            s.bytes = None;
            Ok(())
        })
    }

    fn SetFocus(&self) -> Result<()> {
        crate::exports::log("SetFocus");
        if let Some(p) = self.state.borrow().pane {
            crate::pane::focus(p);
        }
        Ok(())
    }

    fn QueryFocus(&self) -> Result<HWND> {
        crate::exports::log("QueryFocus");
        // SAFETY: a plain query.
        let h = unsafe { GetFocus() };
        if h.is_invalid() {
            Err(S_FALSE.into())
        } else {
            Ok(h)
        }
    }

    fn TranslateAccelerator(&self, msg: *const MSG) -> Result<()> {
        crate::exports::log("TranslateAccelerator");
        // The host's frame takes its own keys (Tab out of the pane, its shortcuts); the rest are ours.
        let frame = self.state.borrow().site.as_ref().and_then(|s| s.cast::<IPreviewHandlerFrame>().ok());
        match frame {
            // SAFETY: the host's message, passed on as it came.
            Some(f) => unsafe { f.TranslateAccelerator(msg) },
            None => Err(S_FALSE.into()),
        }
    }
}

impl IOleWindow_Impl for Handler_Impl {
    fn GetWindow(&self) -> Result<HWND> {
        crate::exports::log("GetWindow");
        self.state.borrow().pane.ok_or_else(|| E_FAIL.into())
    }

    fn ContextSensitiveHelp(&self, _enter: BOOL) -> Result<()> {
        crate::exports::log("ContextSensitiveHelp");
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }
}

impl IPreviewHandlerVisuals_Impl for Handler_Impl {
    fn SetBackgroundColor(&self, color: COLORREF) -> Result<()> {
        crate::exports::log("SetBackgroundColor");
        let mut s = self.state.borrow_mut();
        s.back = Some(color);
        if let Some(p) = s.pane {
            crate::pane::set_colors(p, Some(color), None);
        }
        Ok(())
    }

    fn SetFont(&self, _font: *const LOGFONTW) -> Result<()> {
        crate::exports::log("SetFont");
        Ok(())
    }

    fn SetTextColor(&self, color: COLORREF) -> Result<()> {
        crate::exports::log("SetTextColor");
        let mut s = self.state.borrow_mut();
        s.text = Some(color);
        if let Some(p) = s.pane {
            crate::pane::set_colors(p, None, Some(color));
        }
        Ok(())
    }
}
