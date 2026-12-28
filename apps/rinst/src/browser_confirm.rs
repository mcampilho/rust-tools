//! Quiet uninstall of a browser's web apps: the browser (Chrome, Edge, Brave,
//! Vivaldi, Opera: any made from Chromium) always asks "Uninstall app?" in a
//! window of its own, and has no option to skip it. The user already agreed
//! in rinst, so rinst presses the browser's confirm button through UI
//! Automation (the accessibility interface of Windows). The window is the
//! browser's: a new top-level window of the browser's program, with a few
//! buttons, one of them named as an uninstall in one of the languages below.
//! Not found while rinst waits: the question stays for the user.

use std::collections::HashSet;
use std::time::{Duration, Instant};

/// The confirm button's name, lowercase, in the browsers' languages (a part
/// of it is enough: "Uninstall", "Desinstalar", "Remover"...).
const CONFIRM: &[&str] = &[
    "uninstall",
    "remove",
    "desinstalar",
    "remover",
    "eliminar",
    "quitar",
    "désinstaller",
    "supprimer",
    "deinstallieren",
    "entfernen",
    "disinstalla",
    "rimuovi",
    "verwijderen",
    "odinstaluj",
    "usuń",
    "アンインストール",
    "削除",
    "卸载",
    "移除",
    "删除",
];

/// Whether `name`, a button's, confirms an uninstall.
pub fn confirms(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    !n.is_empty() && n.chars().count() <= 40 && CONFIRM.iter().any(|w| n.contains(w))
}

/// The executable's file name, lowercase, of a command line.
pub fn exe_name(command: &str) -> String {
    let (file, _) = crate::uninstall::split(command);
    file.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase()
}

/// The visible top-level windows of the processes named `exe`.
pub fn windows_of(exe: &str) -> HashSet<isize> {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible};
    let pids: HashSet<u32> = rt_sys::procs::processes().into_iter().filter(|p| p.name.eq_ignore_ascii_case(exe)).map(|p| p.id).collect();
    let mut found: Vec<(isize, u32)> = Vec::new();
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> i32 {
        // SAFETY: `data` is the `Vec` below, alive for the whole enumeration.
        let found = unsafe { &mut *(data as *mut Vec<(isize, u32)>) };
        // SAFETY: a window handle given by EnumWindows.
        if unsafe { IsWindowVisible(hwnd) } != 0 {
            let mut pid = 0u32;
            // SAFETY: as above; `pid` is ours.
            unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
            found.push((hwnd as isize, pid));
        }
        1
    }
    // SAFETY: the callback only touches `found`, which outlives the call.
    unsafe { EnumWindows(Some(each), &mut found as *mut _ as LPARAM) };
    found.into_iter().filter(|(_, pid)| pids.contains(pid)).map(|(h, _)| h).collect()
}

/// Looks, while `waiting` says so, for a new window of `exe` (not in
/// `before`) with the browser's question, and presses its confirm button;
/// pressed and still there a while later (the browser was busy), it presses
/// again. Runs on a thread of its own, with COM of its own (UI Automation
/// wants a multithreaded apartment). True: pressed.
pub fn confirm(exe: &str, before: &HashSet<isize>, waiting: impl Fn() -> bool + Sync) -> bool {
    std::thread::scope(|s| s.spawn(|| look(exe, before, &waiting)).join().unwrap_or(false))
}

fn look(exe: &str, before: &HashSet<isize>, waiting: &(dyn Fn() -> bool + Sync)) -> bool {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};
    // SAFETY: COM on this new thread, undone below.
    let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    log(&format!("{exe}: looking ({} windows before; COM {init:?})", before.len()));
    let mut pressed = false;
    {
        // SAFETY: creates the UI Automation client, an in-process COM object.
        let uia = unsafe { CoCreateInstance::<_, IUIAutomation>(&CUIAutomation, None, CLSCTX_INPROC_SERVER) };
        match uia {
            Err(e) => log(&format!("{exe}: no UI Automation: {e}")),
            Ok(uia) => {
                let start = Instant::now();
                let mut seen: HashSet<(isize, usize)> = HashSet::new();
                let mut last_press: Option<Instant> = None;
                while waiting() && start.elapsed() < crate::uninstall::BROWSER_WAIT {
                    if last_press.is_none_or(|t| t.elapsed() >= Duration::from_secs(3)) {
                        for hwnd in windows_of(exe).difference(before) {
                            if press(&uia, *hwnd, &mut seen) {
                                pressed = true;
                                last_press = Some(Instant::now());
                                break;
                            }
                        }
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            }
        }
    }
    log(&format!("{exe}: done, pressed {pressed}"));
    if init.is_ok() {
        // SAFETY: pairs the call above; the client is gone.
        unsafe { CoUninitialize() };
    }
    pressed
}

/// A line for the diagnostics file, when `RINST_LOG` names one.
fn log(line: &str) {
    use std::io::Write;
    let Some(path) = std::env::var_os("RINST_LOG") else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0);
        let _ = writeln!(f, "{t:.1} {line}");
    }
}

/// Presses the confirm button of the window `hwnd`, if it is a question: a
/// few buttons, one of them confirming. `seen`: windows (and their button
/// counts) already written to the log.
fn press(uia: &windows::Win32::UI::Accessibility::IUIAutomation, hwnd: isize, seen: &mut HashSet<(isize, usize)>) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Accessibility::{
        IUIAutomationInvokePattern, TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_ControlTypePropertyId, UIA_InvokePatternId,
    };
    // SAFETY: COM calls on a live client; a window gone since only fails them.
    unsafe {
        let Ok(root) = uia.ElementFromHandle(HWND(hwnd as *mut _)) else { return false };
        let Ok(cond) = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0)) else {
            return false;
        };
        let Ok(all) = root.FindAll(TreeScope_Descendants, &cond) else { return false };
        let n = all.Length().unwrap_or(0).max(0) as usize;
        let names: Vec<String> =
            (0..n as i32).map(|i| all.GetElement(i).and_then(|b| b.CurrentName()).map(|b| b.to_string()).unwrap_or_default()).collect();
        if seen.insert((hwnd, n)) {
            let title = root.CurrentName().map(|b| b.to_string()).unwrap_or_default();
            log(&format!("{hwnd:#x} \"{title}\": {n} buttons {:?}", &names[..n.min(8)]));
        }
        // A browser window has many buttons; its question two or three.
        if n == 0 || n > 4 {
            return false;
        }
        for (i, name) in names.iter().enumerate() {
            if !confirms(name) {
                continue;
            }
            let Ok(button) = all.GetElement(i as i32) else { continue };
            match button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId) {
                Ok(invoke) => {
                    let r = invoke.Invoke();
                    log(&format!("{hwnd:#x}: pressed \"{name}\": {r:?}"));
                    return r.is_ok();
                }
                Err(e) => log(&format!("{hwnd:#x}: \"{name}\" cannot be pressed: {e}")),
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads (never presses) the buttons of the open windows of a browser:
    /// `$env:RINST_BROWSER` (chrome.exe by default).
    #[test]
    #[ignore]
    fn browser_buttons_here() {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
        use windows::Win32::System::Variant::VARIANT;
        use windows::Win32::UI::Accessibility::*;
        let exe = std::env::var("RINST_BROWSER").unwrap_or("chrome.exe".into());
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            for hwnd in windows_of(&exe) {
                let root = uia.ElementFromHandle(HWND(hwnd as *mut _)).unwrap();
                let cond = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ButtonControlTypeId.0)).unwrap();
                let all = root.FindAll(TreeScope_Descendants, &cond).unwrap();
                let names: Vec<String> =
                    (0..all.Length().unwrap()).map(|i| all.GetElement(i).unwrap().CurrentName().unwrap_or_default().to_string()).collect();
                println!(
                    "{hwnd:#x} {}: {} buttons {:?}",
                    root.CurrentName().unwrap_or_default(),
                    names.len(),
                    &names[..names.len().min(12)]
                );
            }
        }
    }

    #[test]
    fn the_confirm_button_is_told_from_the_others() {
        for yes in ["Uninstall", "Desinstalar", "Remover", "Désinstaller", "Deinstallieren", "アンインストール", "卸载"] {
            assert!(confirms(yes), "{yes}");
        }
        for no in ["Cancel", "Cancelar", "Annuler", "", "Minimize", "Close"] {
            assert!(!confirms(no), "{no}");
        }
        assert_eq!(exe_name(r#""C:\U\Google\Chrome\Application\chrome.exe" --uninstall-app-id=x"#), "chrome.exe");
    }
}
