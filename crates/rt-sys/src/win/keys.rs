//! The keyboard of the whole session: a low-level hook that sees every key
//! before the program in front does (and may keep it from that program),
//! keys and text sent as if typed (`SendInput`), and the window in front.
//! Used by rkeys.
//!
//! The hook runs on a thread of its own, with its own message loop: Windows
//! calls it for every key and every mouse button, and stops calling a hook
//! that takes too long, so the handler must answer at once.

use std::cell::RefCell;
use std::path::PathBuf;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, MapVirtualKeyExW, MapVirtualKeyW, SendInput, VkKeyScanExW, INPUT, INPUT_0,
    INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MAPVK_VK_TO_CHAR, MAPVK_VK_TO_VSC,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetAncestor, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, IsIconic, IsZoomed, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, GA_ROOTOWNER, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
    WM_XBUTTONDOWN,
};

/// What [`send`] puts in `dwExtraInfo`: the hook tells the keys this
/// program sent from the others.
const MARK: usize = 0x524B_4559; // "RKEY"

/// A key going down or up, as the hook saw it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    /// The virtual key (`VK_F10`, `VK_LSHIFT`…).
    pub vk: u16,
    /// The scan code; 0x21D is the Ctrl that Windows adds before Alt Gr.
    pub scan: u32,
    pub down: bool,
    pub extended: bool,
    /// Sent by a program, not typed.
    pub injected: bool,
    /// Sent by this program ([`send`]).
    pub ours: bool,
}

/// What the hook reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Key(KeyEvent),
    /// A mouse button went down, or the wheel turned.
    Mouse,
}

type Handler = Box<dyn FnMut(Event) -> bool + Send>;

thread_local! {
    /// The handler of the hook thread.
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

/// The hook: it stops when dropped.
pub struct Hook {
    thread: u32,
    join: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Hook {
    fn drop(&mut self) {
        // SAFETY: a message to the hook thread, which ends its loop.
        unsafe { PostThreadMessageW(self.thread, WM_QUIT, 0, 0) };
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_KEYBOARD_LL, lParam points to a KBDLLHOOKSTRUCT.
        let k = unsafe { &*(lp as *const KBDLLHOOKSTRUCT) };
        let down = wp == WM_KEYDOWN as usize || wp == WM_SYSKEYDOWN as usize;
        let e = KeyEvent {
            vk: k.vkCode as u16,
            scan: k.scanCode,
            down,
            extended: k.flags & LLKHF_EXTENDED != 0,
            injected: k.flags & LLKHF_INJECTED != 0,
            ours: k.dwExtraInfo == MARK,
        };
        let keep = HANDLER.with(|h| h.borrow_mut().as_mut().is_some_and(|f| f(Event::Key(e))));
        if keep {
            return 1;
        }
    }
    // SAFETY: passing the event on, as every hook must.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

unsafe extern "system" fn mouse_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let m = wp as u32;
    if code >= 0 && matches!(m, WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
        HANDLER.with(|h| {
            if let Some(f) = h.borrow_mut().as_mut() {
                f(Event::Mouse);
            }
        });
    }
    // SAFETY: the mouse is never kept.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wp, lp) }
}

/// Starts the hook. `handler` is called on the hook's thread for every key
/// and mouse button, and returns true to keep the key from the program in
/// front (the mouse is always passed on). None when Windows refused it.
pub fn hook(handler: impl FnMut(Event) -> bool + Send + 'static) -> Option<Hook> {
    let (tx, rx) = std::sync::mpsc::channel();
    let handler: Handler = Box::new(handler);
    let join = std::thread::Builder::new()
        .name("keyboard hook".into())
        .spawn(move || {
            HANDLER.with(|h| *h.borrow_mut() = Some(handler));
            // SAFETY: hooks of this thread, removed before it ends; the loop
            // runs until WM_QUIT.
            unsafe {
                let module = GetModuleHandleW(std::ptr::null());
                let kb: HHOOK = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0);
                let mouse: HHOOK = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
                let ok = !kb.is_null();
                let _ = tx.send(ok.then(|| GetCurrentThreadId()));
                if ok {
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
                    UnhookWindowsHookEx(kb);
                }
                if !mouse.is_null() {
                    UnhookWindowsHookEx(mouse);
                }
            }
            HANDLER.with(|h| *h.borrow_mut() = None);
        })
        .ok()?;
    match rx.recv() {
        Ok(Some(thread)) => Some(Hook { thread, join: Some(join) }),
        _ => {
            let _ = join.join();
            None
        }
    }
}

/// One thing to send: a key going down or up, or one UTF-16 unit of text
/// (sent down and up, whatever the keyboard layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Key { vk: u16, down: bool },
    Unit(u16),
}

/// The keys Windows marks "extended": those of the middle block, the right
/// Ctrl and Alt, the Windows keys.
pub fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x03 | 0x21..=0x28 | 0x2C..=0x2E | 0x5B..=0x5D | 0x6F | 0x90 | 0xA3 | 0xA5)
}

/// Sends the keys and text as if they were typed, in one go (nothing typed
/// meanwhile comes between them). False when Windows did not take them all
/// (the window in front runs as administrator and this program does not).
pub fn send(inputs: &[Input]) -> bool {
    let mut list = Vec::with_capacity(inputs.len() * 2);
    let key = |vk: u16, scan: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: MARK } },
    };
    for i in inputs {
        match *i {
            Input::Key { vk, down } => {
                // SAFETY: a plain lookup.
                let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16;
                let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
                if is_extended(vk) {
                    flags |= KEYEVENTF_EXTENDEDKEY;
                }
                list.push(key(vk, scan, flags));
            }
            Input::Unit(u) => {
                list.push(key(0, u, KEYEVENTF_UNICODE));
                list.push(key(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            }
        }
    }
    if list.is_empty() {
        return true;
    }
    // SAFETY: the array and its element size, as SendInput takes them.
    let sent = unsafe { SendInput(list.len() as u32, list.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    sent as usize == list.len()
}

/// The window in front: its top window (a dialog's owner) and its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Front {
    /// The top window, as a number (to tell one window from another).
    pub window: usize,
    pub pid: u32,
    /// The thread of the window: its keyboard layout is the one typed with.
    pub thread: u32,
    pub minimized: bool,
    pub maximized: bool,
}

/// The window in front, if there is one.
pub fn front() -> Option<Front> {
    // SAFETY: window queries; a window that went away gives 0s.
    unsafe {
        let fg: HWND = GetForegroundWindow();
        if fg.is_null() {
            return None;
        }
        let top = GetAncestor(fg, GA_ROOTOWNER);
        let top = if top.is_null() { fg } else { top };
        let mut pid = 0u32;
        let thread = GetWindowThreadProcessId(fg, &mut pid);
        (pid != 0).then(|| Front { window: top as usize, pid, thread, minimized: IsIconic(top) != 0, maximized: IsZoomed(top) != 0 })
    }
}

/// The program of a process, when it can be read.
pub fn path_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is closed; the buffer is passed with its size.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

/// The key that types `c` in the keyboard layout of `thread` (0: this
/// thread's), and the modifiers it needs (1 Shift, 2 Ctrl, 4 Alt). None when
/// the layout has no key for it, or only a dead key (`~` on a Portuguese
/// keyboard waits for the next letter).
pub fn key_for_char(c: char, thread: u32) -> Option<(u16, u8)> {
    let mut units = [0u16; 2];
    if c.encode_utf16(&mut units).len() != 1 {
        return None;
    }
    // SAFETY: plain lookups.
    let layout = unsafe { GetKeyboardLayout(thread) };
    // SAFETY: as above.
    let r = unsafe { VkKeyScanExW(units[0], layout) };
    if r == -1 {
        return None;
    }
    let (vk, need) = ((r as u16) & 0xFF, ((r as u16) >> 8) as u8);
    // SAFETY: as above. The top bit marks a dead key.
    let dead = unsafe { MapVirtualKeyExW(vk as u32, MAPVK_VK_TO_CHAR, layout) } & 0x8000_0000 != 0;
    (need <= 7 && !dead).then_some((vk, need))
}

/// Whether Caps Lock is on.
pub fn caps_lock() -> bool {
    // SAFETY: a plain query.
    unsafe { GetKeyState(0x14) & 1 != 0 }
}

/// Whether a key is down now (as the system sees it).
pub fn is_down(vk: u16) -> bool {
    // SAFETY: a plain query.
    unsafe { (GetAsyncKeyState(vk as i32) as u16) & 0x8000 != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extended_keys() {
        for vk in [0x2D, 0x2E, 0x24, 0x23, 0x21, 0x22, 0x25, 0x28, 0x5B, 0x5C, 0x90, 0xA3, 0xA5] {
            assert!(is_extended(vk), "{vk:#x}");
        }
        for vk in [0x0D, 0x09, 0x1B, 0x70, 0xA0, 0xA2, 0xA4, 0x41, 0x14] {
            assert!(!is_extended(vk), "{vk:#x}");
        }
    }

    #[test]
    fn letters_have_keys() {
        let (vk, mods) = key_for_char('a', 0).expect("a");
        assert_eq!((vk, mods), (0x41, 0));
        assert_eq!(key_for_char('A', 0).map(|(vk, m)| (vk, m & 1)), Some((0x41, 1)));
        assert_eq!(key_for_char('😀', 0), None);
        assert!(send(&[]));
    }

    /// The hook starts and stops (nothing is typed).
    #[test]
    fn the_hook_starts_and_stops() {
        let h = hook(|_| false);
        assert!(h.is_some());
        drop(h);
        assert!(path_of(std::process::id()).is_some_and(|p| p.exists()));
    }
}
