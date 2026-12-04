//! The window of the preview: the pages one under the other, the width of the pane, with a vertical
//! scroll bar. A thread of its own opens the PDF and draws the pages asked for; the window keeps those near
//! the view and shows the others as blank pages until they come.

use crate::pdf::{Page, Pdf};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_DOWN, VK_END, VK_HOME, VK_NEXT, VK_PRIOR, VK_SPACE, VK_UP};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Gaps between the pages and around them, in pixels.
const GAP: i32 = 8;
/// Pages kept drawn beyond those in view, above and below.
const KEEP: usize = 3;
/// The worker has news (`WM_APP + 1`).
const WM_NEWS: u32 = WM_APP + 1;
/// Take the place the host gave (`WM_APP + 2`): left and top in wParam, right and bottom in lParam.
const WM_PLACE: u32 = WM_APP + 2;
/// Destroy the window (`WM_APP + 3`), on its own thread.
const WM_GONE: u32 = WM_APP + 3;
/// New colours (`WM_APP + 4`): background in wParam, text in lParam, `u32::MAX` for unchanged.
const WM_COLORS: u32 = WM_APP + 4;
/// Take the keyboard (`WM_APP + 5`).
const WM_TAKE_FOCUS: u32 = WM_APP + 5;
/// Move under another window of the host (`WM_APP + 6`, the window in wParam) and to the place in lParam's
/// `WM_PLACE` that follows.
const WM_REPARENT: u32 = WM_APP + 6;

/// What the worker hands to the window.
#[derive(Default)]
struct Inbox {
    /// The page sizes once the PDF is open, or why it could not be.
    opened: Option<Result<Vec<(f32, f32)>, String>>,
    done: Vec<(usize, Page)>,
}

/// The window's own state (behind `GWLP_USERDATA`).
struct State {
    inbox: Arc<Mutex<Inbox>>,
    jobs: Option<Sender<(usize, u32)>>,
    sizes: Vec<(f32, f32)>,
    error: Option<String>,
    pages: HashMap<usize, Page>,
    /// Asked for and not back yet: page and width.
    asked: HashSet<(usize, u32)>,
    scroll: i32,
    back: COLORREF,
    text: COLORREF,
}

/// Opens the preview of `bytes` as a child of `parent`, filling `rect`, on a thread of its own with its own
/// message loop: Explorer's `prevhost` calls the handler from a thread of a pool that has no message loop, so a
/// window made there never gets a message, and Explorer, whose window is its parent, waits for it (2026-12-04).
/// The window lives until [`close`]; the thread ends with it.
pub fn open(parent: HWND, rect: &RECT, bytes: Vec<u8>, back: COLORREF, text: COLORREF) -> windows::core::Result<HWND> {
    use crate::exports::LIVE;
    use std::sync::atomic::Ordering;
    let (made, wait) = channel::<Result<isize, i32>>();
    let (parent, rect) = (parent.0 as isize, *rect);
    LIVE.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match create(HWND(parent as *mut _), &rect, bytes, back, text) {
            Ok(h) => {
                let _ = made.send(Ok(h.0 as isize));
                pump();
            }
            Err(e) => {
                let _ = made.send(Err(e.code().0));
            }
        }));
        LIVE.fetch_sub(1, Ordering::SeqCst);
    });
    match wait.recv() {
        Ok(Ok(h)) => Ok(HWND(h as *mut _)),
        Ok(Err(code)) => Err(windows::core::HRESULT(code).into()),
        Err(_) => Err(windows::Win32::Foundation::E_FAIL.into()),
    }
}

/// The window's thread: its messages, until the window is gone.
fn pump() {
    let mut msg = MSG::default();
    // SAFETY: this thread's own message queue.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Closes the window (from any thread): its own thread destroys it and ends.
pub fn close(hwnd: HWND) {
    // SAFETY: posting to a window that may be gone already only fails.
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_GONE, WPARAM(0), LPARAM(0));
    }
}

fn create(parent: HWND, rect: &RECT, bytes: Vec<u8>, back: COLORREF, text: COLORREF) -> windows::core::Result<HWND> {
    let module = HINSTANCE(crate::exports::MODULE.load(std::sync::atomic::Ordering::Relaxed) as *mut _);
    register_class(module);
    let (jobs, queue) = channel();
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let state = Box::new(State {
        inbox: inbox.clone(),
        jobs: Some(jobs),
        sizes: Vec::new(),
        error: None,
        pages: HashMap::new(),
        asked: HashSet::new(),
        scroll: 0,
        back,
        text,
    });
    // SAFETY: a child window of the host's, with the state box handed to it; freed in WM_NCDESTROY.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_NOPARENTNOTIFY,
            CLASS,
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_VSCROLL | WS_CLIPSIBLINGS,
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            Some(parent),
            None,
            Some(module),
            Some(Box::into_raw(state) as *const _),
        )?
    };
    let target = hwnd.0 as isize;
    std::thread::spawn(move || worker(bytes, queue, inbox, target));
    Ok(hwnd)
}

const CLASS: PCWSTR = w!("rview.preview");

fn register_class(module: HINSTANCE) {
    let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: module,
        // SAFETY: a system cursor.
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        lpszClassName: CLASS,
        ..Default::default()
    };
    // SAFETY: a valid class description; registering twice only fails, which is fine.
    unsafe { RegisterClassExW(&wc) };
}

/// Opens the PDF and draws the pages asked for, until the window goes (the channel closes).
fn worker(bytes: Vec<u8>, queue: Receiver<(usize, u32)>, inbox: Arc<Mutex<Inbox>>, target: isize) {
    let tell = || {
        // SAFETY: posting to a window that may be gone already only fails.
        unsafe {
            let _ = PostMessageW(Some(HWND(target as *mut _)), WM_NEWS, WPARAM(0), LPARAM(0));
        }
    };
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        // SAFETY: COM for this thread, multithreaded apartment.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        crate::exports::log("worker: loading");
        let pdf = match Pdf::load(&bytes) {
            Ok(p) => p,
            Err(e) => {
                inbox.lock().unwrap().opened = Some(Err(e.message().to_string()));
                tell();
                return;
            }
        };
        drop(bytes);
        crate::exports::log(&format!("worker: {} pages", pdf.sizes.len()));
        inbox.lock().unwrap().opened = Some(Ok(pdf.sizes.clone()));
        tell();
        while let Ok(first) = queue.recv() {
            // Only the latest width of each page: the pane may have been resized meanwhile.
            let mut wanted = vec![first];
            while let Ok(j) = queue.try_recv() {
                wanted.retain(|(p, _)| *p != j.0);
                wanted.push(j);
            }
            for (page, width) in wanted {
                crate::exports::log(&format!("worker: page {page} at {width}"));
                if let Ok(p) = pdf.render(page as u32, width) {
                    inbox.lock().unwrap().done.push((page, p));
                    tell();
                }
            }
        }
    }));
    if run.is_err() {
        if let Ok(mut i) = inbox.lock() {
            i.opened.get_or_insert(Err("The file could not be read.".into()));
        }
        tell();
    }
}

/// Where each page goes at width `cw`: (top, height), and the height of the whole.
fn layout(sizes: &[(f32, f32)], cw: i32) -> (Vec<(i32, i32)>, i32) {
    let pw = (cw - 2 * GAP).max(16);
    let mut y = GAP;
    let mut out = Vec::with_capacity(sizes.len());
    for &(w, h) in sizes {
        let ph = ((pw as f32) * h / w).round().max(1.0) as i32;
        out.push((y, ph));
        y += ph + GAP;
    }
    (out, y)
}

fn client(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: our own window.
    unsafe {
        let _ = GetClientRect(hwnd, &mut r);
    }
    r
}

impl State {
    fn total(&self, cw: i32) -> i32 {
        layout(&self.sizes, cw).1
    }

    fn set_scroll(&mut self, hwnd: HWND, to: i32) {
        let r = client(hwnd);
        let max = (self.total(r.right) - r.bottom).max(0);
        self.scroll = to.clamp(0, max);
        let si = SCROLLINFO {
            cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
            // Always there (disabled when everything fits): showing and hiding it would change the width of the
            // pages, and the frame of a window that is the child of the host's.
            fMask: SIF_ALL | SIF_DISABLENOSCROLL,
            nMin: 0,
            nMax: self.total(r.right).max(0),
            nPage: r.bottom.max(0) as u32,
            nPos: self.scroll,
            nTrackPos: 0,
        };
        // SAFETY: our own window.
        unsafe {
            windows::Win32::UI::Controls::SetScrollInfo(hwnd, SB_VERT, &si, true);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }

    /// Takes what the worker finished.
    fn collect(&mut self, hwnd: HWND) {
        let (opened, done) = {
            let mut i = self.inbox.lock().unwrap();
            (i.opened.take(), std::mem::take(&mut i.done))
        };
        match opened {
            Some(Ok(sizes)) => {
                self.sizes = sizes;
                self.set_scroll(hwnd, 0);
            }
            Some(Err(e)) => self.error = Some(e),
            None => {}
        }
        for (page, p) in done {
            self.asked.retain(|&(q, w)| !(q == page && w == p.w));
            self.pages.insert(page, p);
        }
        // SAFETY: our own window.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }

    fn paint(&mut self, hwnd: HWND, dc: HDC) {
        let r = client(hwnd);
        let (cw, ch) = (r.right, r.bottom);
        // SAFETY: drawing into a memory bitmap the size of the window, then copying it at once.
        unsafe {
            let mem = CreateCompatibleDC(Some(dc));
            let bmp = CreateCompatibleBitmap(dc, cw.max(1), ch.max(1));
            let old = SelectObject(mem, bmp.into());
            let back = CreateSolidBrush(self.back);
            FillRect(mem, &r, back);
            let _ = DeleteObject(back.into());
            if let Some(e) = &self.error {
                self.message(mem, &r, e);
            } else if self.sizes.is_empty() {
                self.message(mem, &r, "…");
            } else {
                self.draw_pages(mem, cw, ch);
            }
            let _ = BitBlt(dc, 0, 0, cw, ch, Some(mem), 0, 0, SRCCOPY);
            SelectObject(mem, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(mem);
        }
    }

    fn message(&self, dc: HDC, r: &RECT, text: &str) {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut rc = RECT { left: r.left + 16, top: r.top + 16, right: r.right - 16, bottom: r.bottom - 16 };
        // SAFETY: drawing text into our memory DC.
        unsafe {
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, self.text);
            let font = GetStockObject(DEFAULT_GUI_FONT);
            let old = SelectObject(dc, font);
            DrawTextW(dc, &mut wide, &mut rc, DT_CENTER | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(dc, old);
        }
    }

    fn draw_pages(&mut self, dc: HDC, cw: i32, ch: i32) {
        let (places, _) = layout(&self.sizes, cw);
        let pw = (cw - 2 * GAP).max(16);
        let (top, bottom) = (self.scroll, self.scroll + ch);
        let mut first = None;
        let mut last = 0;
        for (i, &(y, h)) in places.iter().enumerate() {
            if y + h < top || y > bottom {
                continue;
            }
            first.get_or_insert(i);
            last = i;
            let dst = RECT { left: GAP, top: y - self.scroll, right: GAP + pw, bottom: y - self.scroll + h };
            // SAFETY: drawing into our memory DC; the page's pixels outlive the call.
            unsafe {
                match self.pages.get(&i) {
                    Some(p) => {
                        let bi = BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: p.w as i32,
                                biHeight: -(p.h as i32),
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        };
                        SetStretchBltMode(dc, HALFTONE);
                        StretchDIBits(
                            dc,
                            dst.left,
                            dst.top,
                            pw,
                            h,
                            0,
                            0,
                            p.w as i32,
                            p.h as i32,
                            Some(p.bgra.as_ptr() as *const _),
                            &bi,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                    None => {
                        let white = CreateSolidBrush(COLORREF(0x00FF_FFFF));
                        FillRect(dc, &dst, white);
                        let _ = DeleteObject(white.into());
                    }
                }
            }
            let want = pw as u32;
            if self.pages.get(&i).is_none_or(|p| p.w != want) && !self.asked.contains(&(i, want)) {
                if let Some(jobs) = &self.jobs {
                    let _ = jobs.send((i, want));
                    self.asked.insert((i, want));
                }
            }
        }
        // Only the pages near the view stay in memory.
        if let Some(first) = first {
            let (lo, hi) = (first.saturating_sub(KEEP), last + KEEP);
            self.pages.retain(|&i, _| i >= lo && i <= hi);
        }
    }

    fn scroll_by(&mut self, hwnd: HWND, dy: i32) {
        self.set_scroll(hwnd, self.scroll + dy);
    }
}

fn state<'a>(hwnd: HWND) -> Option<&'a mut State> {
    // SAFETY: the pointer was set from a Box in WM_NCCREATE and is cleared in WM_NCDESTROY.
    unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut State).as_mut() }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handle(hwnd, msg, wp, lp))) {
        Ok(Some(r)) => r,
        // SAFETY: the default handling of a message for our window.
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
    match msg {
        WM_NCCREATE => {
            // SAFETY: lParam of WM_NCCREATE is the CREATESTRUCTW with our state box.
            unsafe {
                let cs = &*(lp.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            }
            None
        }
        WM_NCDESTROY => {
            // SAFETY: the box set in WM_NCCREATE, taken back once.
            unsafe {
                let p = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut State;
                if !p.is_null() {
                    drop(Box::from_raw(p));
                }
                PostQuitMessage(0);
            }
            None
        }
        WM_PLACE => {
            let r = unpack(wp, lp);
            // SAFETY: our own window, moved where the host said.
            unsafe {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            Some(LRESULT(0))
        }
        WM_REPARENT => {
            // SAFETY: our own window, moved under the host's.
            unsafe {
                let _ = SetParent(hwnd, Some(HWND(wp.0 as *mut _)));
            }
            Some(LRESULT(0))
        }
        WM_GONE => {
            // SAFETY: our own window, on its own thread.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            Some(LRESULT(0))
        }
        WM_TAKE_FOCUS => {
            // SAFETY: our own window takes the keyboard.
            unsafe {
                let _ = SetFocus(Some(hwnd));
            }
            Some(LRESULT(0))
        }
        WM_COLORS => {
            let s = state(hwnd)?;
            if wp.0 as u32 != u32::MAX {
                s.back = COLORREF(wp.0 as u32);
            }
            if lp.0 as u32 != u32::MAX {
                s.text = COLORREF(lp.0 as u32);
            }
            // SAFETY: our own window.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            Some(LRESULT(0))
        }
        WM_NEWS => {
            state(hwnd)?.collect(hwnd);
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        WM_PAINT => {
            let s = state(hwnd)?;
            let mut ps = PAINTSTRUCT::default();
            // SAFETY: the paint cycle of our own window.
            unsafe {
                let dc = BeginPaint(hwnd, &mut ps);
                s.paint(hwnd, dc);
                let _ = EndPaint(hwnd, &ps);
            }
            Some(LRESULT(0))
        }
        WM_SIZE => {
            let s = state(hwnd)?;
            let (old_total, old) = (s.total(client(hwnd).right).max(1), s.scroll);
            // Keep the same place in the document when the width changes.
            let r = client(hwnd);
            let k = s.total(r.right) as f64 / old_total as f64;
            s.set_scroll(hwnd, (old as f64 * k).round() as i32);
            Some(LRESULT(0))
        }
        WM_VSCROLL => {
            let s = state(hwnd)?;
            let page = client(hwnd).bottom;
            let to = match SCROLLBAR_COMMAND((wp.0 & 0xFFFF) as i32) {
                SB_LINEUP => s.scroll - 40,
                SB_LINEDOWN => s.scroll + 40,
                SB_PAGEUP => s.scroll - page,
                SB_PAGEDOWN => s.scroll + page,
                SB_TOP => 0,
                SB_BOTTOM => i32::MAX / 2,
                SB_THUMBTRACK | SB_THUMBPOSITION => {
                    let mut si = SCROLLINFO { cbSize: std::mem::size_of::<SCROLLINFO>() as u32, fMask: SIF_TRACKPOS, ..Default::default() };
                    // SAFETY: our own window's scroll bar.
                    unsafe {
                        let _ = GetScrollInfo(hwnd, SB_VERT, &mut si);
                    }
                    si.nTrackPos
                }
                _ => s.scroll,
            };
            s.set_scroll(hwnd, to);
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
            state(hwnd)?.scroll_by(hwnd, -delta * 100 / 120);
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            // SAFETY: our own window takes the keyboard.
            unsafe {
                let _ = SetFocus(Some(hwnd));
            }
            Some(LRESULT(0))
        }
        WM_KEYDOWN => {
            let s = state(hwnd)?;
            let page = client(hwnd).bottom;
            let key = windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(wp.0 as u16);
            let to = match key {
                VK_UP => s.scroll - 40,
                VK_DOWN => s.scroll + 40,
                VK_PRIOR => s.scroll - page,
                VK_NEXT | VK_SPACE => s.scroll + page,
                VK_HOME => 0,
                VK_END => i32::MAX / 2,
                _ => return None,
            };
            s.set_scroll(hwnd, to);
            Some(LRESULT(0))
        }
        WM_DESTROY => {
            // The worker stops when its queue closes.
            if let Some(s) = state(hwnd) {
                s.jobs = None;
            }
            None
        }
        _ => None,
    }
}

fn pack(r: &RECT) -> (WPARAM, LPARAM) {
    let two = |a: i32, b: i32| ((a as u32 as u64) | ((b as u32 as u64) << 32)) as usize;
    (WPARAM(two(r.left, r.top)), LPARAM(two(r.right, r.bottom) as isize))
}

fn unpack(wp: WPARAM, lp: LPARAM) -> RECT {
    let (a, b) = (wp.0 as u64, lp.0 as u64);
    RECT { left: a as u32 as i32, top: (a >> 32) as u32 as i32, right: b as u32 as i32, bottom: (b >> 32) as u32 as i32 }
}

fn post(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) {
    // SAFETY: posting to our window, which may be gone already: then it only fails.
    unsafe {
        let _ = PostMessageW(Some(hwnd), msg, wp, lp);
    }
}

/// Moves the window where the host asks (from any thread).
pub fn place(hwnd: HWND, rect: RECT) {
    let (wp, lp) = pack(&rect);
    post(hwnd, WM_PLACE, wp, lp);
}

/// Moves the window under another window of the host, at `rect` (from any thread).
pub fn reparent(hwnd: HWND, parent: HWND, rect: RECT) {
    post(hwnd, WM_REPARENT, WPARAM(parent.0 as usize), LPARAM(0));
    place(hwnd, rect);
}

/// Gives the window the keyboard (from any thread).
pub fn focus(hwnd: HWND) {
    post(hwnd, WM_TAKE_FOCUS, WPARAM(0), LPARAM(0));
}

/// Changes the colours the host asked for (from any thread).
pub fn set_colors(hwnd: HWND, back: Option<COLORREF>, text: Option<COLORREF>) {
    let wp = WPARAM(back.map_or(u32::MAX, |c| c.0) as usize);
    let lp = LPARAM(text.map_or(u32::MAX, |c| c.0) as isize);
    post(hwnd, WM_COLORS, wp, lp);
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_stack_with_gaps_at_the_width_of_the_pane() {
        let (places, total) = layout(&[(100.0, 200.0), (200.0, 100.0)], 116);
        assert_eq!(places, vec![(GAP, 200), (GAP + 200 + GAP, 50)]);
        assert_eq!(total, GAP + 200 + GAP + 50 + GAP);
    }

    #[test]
    fn a_place_goes_through_a_message_whole() {
        let r = RECT { left: -3, top: 7, right: 1920, bottom: -1 };
        let (wp, lp) = pack(&r);
        assert_eq!(unpack(wp, lp), r);
    }
}
