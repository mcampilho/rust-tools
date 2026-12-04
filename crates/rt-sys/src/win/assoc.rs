//! Explorer integration for the current user only (HKCU: no administrator
//! rights, nothing machine-wide). Nothing here runs unless the user asks
//! (command line or the app's Windows Integration menu), and the
//! `unregister` functions remove everything they wrote.
//!
//! For file types ([`Spec`]):
//! - [`register`]: an "Open with ..." entry on the right-click menu of the
//!   types, and the app in their "Open with" list.
//! - [`associate`]: also registers the app in Windows' Default apps and
//!   makes it the default for the types where no default was chosen by the
//!   user. Windows protects the user's own choices (`UserChoice`); they are
//!   never touched: those types are left for the user to pick in Settings.
//!
//! For folders and drives: [`register_folders`] adds an entry to their
//! right-click menu (and to that of a folder's empty space).

use super::{from_wide, wide};
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::Registry::*;

/// An app's file types.
pub struct Spec {
    /// The app: its program is `<name>.exe`, and the keys are named after it.
    pub name: &'static str,
    /// For Default apps.
    pub description: &'static str,
    /// Extensions and the ProgID (document kind) each opens as.
    pub exts: &'static [(&'static str, &'static str)],
    /// ProgIDs and their description.
    pub progids: &'static [(&'static str, &'static str)],
}

/// Registry locations, relative to HKEY_CURRENT_USER. Tests point them at a
/// scratch key.
pub struct Keys {
    pub classes: String,
    pub app: String,
    pub registered: String,
    pub file_exts: String,
    /// The list of preview handlers Explorer and Outlook may load.
    pub preview_handlers: String,
}

impl Keys {
    /// The real locations for app `name`.
    pub fn user(name: &str) -> Keys {
        Keys {
            classes: "Software\\Classes".into(),
            app: format!("Software\\{name}"),
            registered: "Software\\RegisteredApplications".into(),
            file_exts: "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts".into(),
            preview_handlers: "Software\\Microsoft\\Windows\\CurrentVersion\\PreviewHandlers".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Off,
    /// Registered for this program.
    Here,
    /// Registered for a copy of the program in another folder (or moved).
    Elsewhere,
}

/// What [`associate`] and [`set_defaults`] could do per extension.
#[derive(Debug, Default)]
pub struct Defaults {
    /// The app became the default.
    pub set: Vec<&'static str>,
    /// The app already was the default.
    pub already: Vec<&'static str>,
    /// The user's own choice (`UserChoice`) is in the way: another app where
    /// the app was wanted, or the app where it was not. Only they can change
    /// it ("Open with", or Settings).
    pub user_choice: Vec<&'static str>,
    /// No longer the app's: the previous default came back.
    pub released: Vec<&'static str>,
}

/// Who opens a file type now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Current {
    /// The app. `protected`: the user chose it (`UserChoice`).
    Ours { protected: bool },
    /// Another program, by the name Windows gives it.
    Other { name: String, protected: bool },
    /// No program.
    Nothing,
}

pub type Error = u32;

fn command(exe: &str) -> String {
    format!("\"{exe}\" \"%1\"")
}

/// For folders: `%V` is the folder (also of an empty space within one).
fn folder_command(exe: &str) -> String {
    format!("\"{exe}\" \"%V\"")
}

fn icon(exe: &str) -> String {
    format!("\"{exe}\",0")
}

fn set_str(key: &str, name: Option<&str>, value: &str) -> Result<(), Error> {
    let k = wide(key);
    let n = name.map(wide);
    let v = wide(value);
    // SAFETY: NUL-terminated strings; the data length includes the NUL.
    // RegSetKeyValueW creates the key when it does not exist.
    let rc = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            k.as_ptr(),
            n.as_ref().map_or(null(), |n| n.as_ptr()),
            REG_SZ,
            v.as_ptr().cast(),
            (v.len() * 2) as u32,
        )
    };
    if rc != 0 {
        return Err(rc);
    }
    Ok(())
}

fn get_str(key: &str, name: Option<&str>) -> Option<String> {
    let k = wide(key);
    let n = name.map(wide);
    let np = n.as_ref().map_or(null(), |n| n.as_ptr());
    let mut size = 0u32;
    // SAFETY: the first call asks for the size, the second fills a buffer
    // of exactly that size.
    unsafe {
        if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), np, RRF_RT_REG_SZ, null_mut(), null_mut(), &mut size) != 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
        let mut size = (buf.len() * 2) as u32;
        if RegGetValueW(HKEY_CURRENT_USER, k.as_ptr(), np, RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut size) != 0 {
            return None;
        }
        Some(from_wide(&buf))
    }
}

const NOT_FOUND: u32 = 2;

fn ok_if_missing(rc: u32) -> Result<(), Error> {
    if rc == 0 || rc == NOT_FOUND {
        Ok(())
    } else {
        Err(rc)
    }
}

fn delete_tree(key: &str) -> Result<(), Error> {
    let k = wide(key);
    // SAFETY: NUL-terminated subkey of HKCU.
    ok_if_missing(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr()) })
}

/// Deletes one value (`""` is the key's default value).
fn delete_value(key: &str, name: &str) -> Result<(), Error> {
    let (k, n) = (wide(key), wide(name));
    // SAFETY: NUL-terminated strings.
    ok_if_missing(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr()) })
}

/// Deletes `key` only when it has no values and no subkeys left.
fn delete_if_empty(key: &str) -> Result<(), Error> {
    let k = wide(key);
    let mut h: HKEY = null_mut();
    // SAFETY: the key is opened, inspected and closed; only an empty key is
    // deleted.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, k.as_ptr(), 0, KEY_READ, &mut h) != 0 {
            return Ok(());
        }
        let (mut subkeys, mut values) = (0u32, 0u32);
        let rc = RegQueryInfoKeyW(
            h,
            null_mut(),
            null_mut(),
            null(),
            &mut subkeys,
            null_mut(),
            null_mut(),
            &mut values,
            null_mut(),
            null_mut(),
            null_mut(),
            null_mut(),
        );
        RegCloseKey(h);
        if rc != 0 || subkeys > 0 || values > 0 {
            return Ok(());
        }
        ok_if_missing(RegDeleteKeyW(HKEY_CURRENT_USER, k.as_ptr()))
    }
}

/// Tells Explorer that associations changed (refreshes menus and icons).
fn notify() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    // SAFETY: documented call with no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as _, SHCNF_IDLIST, null(), null()) };
}

fn status_of(key: &str, want: &str) -> Status {
    match get_str(key, None) {
        None => Status::Off,
        Some(c) if c.eq_ignore_ascii_case(want) => Status::Here,
        Some(_) => Status::Elsewhere,
    }
}

/// Whether the context menu entry of the file types exists, and for which program.
pub fn status(spec: &Spec, keys: &Keys, exe: &str) -> Status {
    let Some((ext, _)) = spec.exts.first() else { return Status::Off };
    status_of(&format!("{}\\SystemFileAssociations\\{ext}\\shell\\{}\\command", keys.classes, spec.name), &command(exe))
}

/// Adds the app (`verb` is the translated label, "Open with ...") to the
/// context menu of its types and to their "Open with" list.
pub fn register(spec: &Spec, keys: &Keys, exe: &str, verb: &str) -> Result<(), Error> {
    let (cmd, icon) = (command(exe), icon(exe));
    for (progid, name) in spec.progids {
        let k = format!("{}\\{progid}", keys.classes);
        set_str(&k, None, name)?;
        set_str(&format!("{k}\\DefaultIcon"), None, &icon)?;
        set_str(&format!("{k}\\shell\\open\\command"), None, &cmd)?;
    }
    let app = format!("{}\\Applications\\{}.exe", keys.classes, spec.name);
    set_str(&app, Some("FriendlyAppName"), spec.name)?;
    set_str(&format!("{app}\\DefaultIcon"), None, &icon)?;
    set_str(&format!("{app}\\shell\\open\\command"), None, &cmd)?;
    for (ext, progid) in spec.exts {
        set_str(&format!("{app}\\SupportedTypes"), Some(ext), "")?;
        set_str(&format!("{}\\{ext}\\OpenWithProgids", keys.classes), Some(progid), "")?;
        let v = format!("{}\\SystemFileAssociations\\{ext}\\shell\\{}", keys.classes, spec.name);
        set_str(&v, None, verb)?;
        set_str(&v, Some("MUIVerb"), verb)?;
        set_str(&v, Some("Icon"), &icon)?;
        set_str(&format!("{v}\\command"), None, &cmd)?;
    }
    notify();
    Ok(())
}

/// [`register`], plus Default apps registration and the default app for
/// every type without a user choice. The previous default of such a type
/// (if any) is kept and restored by [`unregister`].
pub fn associate(spec: &Spec, keys: &Keys, exe: &str, verb: &str) -> Result<Defaults, Error> {
    let all: Vec<&str> = spec.exts.iter().map(|(e, _)| *e).collect();
    set_defaults(spec, keys, exe, verb, &all)
}

/// Types Windows runs when they are opened (scripts, programs, installers, shortcuts): an editor or
/// a viewer is never made their default, whatever was asked, or a double click would open the app
/// instead of running the file (rpad did that to `.bat` and `.cmd`, 2026-11-24). The context menu
/// entry ("Edit with …") and the "Open with" list are fine: they are the user's to choose from.
pub const RUNNABLE: &[&str] = &[".bat", ".cmd", ".com", ".exe", ".msi", ".scr", ".lnk", ".pif"];

/// Whether `ext` is one of [`RUNNABLE`] (any case).
pub fn is_runnable(ext: &str) -> bool {
    RUNNABLE.iter().any(|r| r.eq_ignore_ascii_case(ext))
}

/// Whether a ProgID names the app for `ext` (its own, or its Applications entry).
fn is_ours(spec: &Spec, ext: &str, progid: &str) -> bool {
    let own = spec.exts.iter().find(|(e, _)| e.eq_ignore_ascii_case(ext)).map_or("", |(_, p)| *p);
    (!own.is_empty() && progid.eq_ignore_ascii_case(own)) || progid.eq_ignore_ascii_case(&format!("Applications\\{}.exe", spec.name))
}

/// Like [`associate`], for the extensions in `want` only: the app becomes
/// their default where Windows allows it, and stops being the default of
/// the others (their previous default comes back). The user's own choices
/// are never touched. The [`RUNNABLE`] types are never wanted, even when
/// asked for: where the app had been made their default, the previous one
/// (Windows' own) comes back.
pub fn set_defaults(spec: &Spec, keys: &Keys, exe: &str, verb: &str, want: &[&str]) -> Result<Defaults, Error> {
    register(spec, keys, exe, verb)?;
    let cap = format!("{}\\Capabilities", keys.app);
    set_str(&cap, Some("ApplicationName"), spec.name)?;
    set_str(&cap, Some("ApplicationDescription"), spec.description)?;
    set_str(&cap, Some("ApplicationIcon"), &icon(exe))?;
    for (ext, progid) in spec.exts {
        set_str(&format!("{cap}\\FileAssociations"), Some(ext), progid)?;
    }
    set_str(&keys.registered, Some(spec.name), &cap)?;
    let backup = format!("{}\\Backup", keys.app);
    let mut d = Defaults::default();
    for (ext, progid) in spec.exts {
        let wanted = want.iter().any(|w| w.eq_ignore_ascii_case(ext)) && !is_runnable(ext);
        let ours = |s: &str| is_ours(spec, ext, s);
        let key = format!("{}\\{ext}", keys.classes);
        match get_str(&format!("{}\\{ext}\\UserChoice", keys.file_exts), Some("ProgId")) {
            Some(c) if ours(&c) == wanted => {
                if wanted {
                    d.already.push(ext);
                }
            }
            Some(_) => d.user_choice.push(ext),
            None => match get_str(&key, None) {
                Some(c) if ours(&c) => {
                    if wanted {
                        d.already.push(ext);
                    } else {
                        match get_str(&backup, Some(ext)) {
                            Some(prev) => set_str(&key, None, &prev)?,
                            None => delete_value(&key, "")?,
                        }
                        delete_value(&backup, ext)?;
                        d.released.push(ext);
                    }
                }
                prev if wanted => {
                    if let Some(p) = prev.filter(|p| !p.is_empty()) {
                        set_str(&backup, Some(ext), &p)?;
                    }
                    set_str(&key, None, progid)?;
                    d.set.push(ext);
                }
                _ => {}
            },
        }
    }
    notify();
    Ok(d)
}

/// Who opens `ext` now, as far as the user's settings (`keys`) say; the
/// name of another program comes from Windows.
pub fn current(spec: &Spec, keys: &Keys, ext: &str) -> Current {
    let choice = get_str(&format!("{}\\{ext}\\UserChoice", keys.file_exts), Some("ProgId")).filter(|c| !c.is_empty());
    let protected = choice.is_some();
    let progid = choice.clone().or_else(|| get_str(&format!("{}\\{ext}", keys.classes), None).filter(|c| !c.is_empty()));
    if progid.as_deref().is_some_and(|p| is_ours(spec, ext, p)) {
        return Current::Ours { protected };
    }
    match friendly_name(ext).or(choice) {
        Some(name) => Current::Other { name, protected },
        None => Current::Nothing,
    }
}

/// The name of the program that opens `ext`, as Windows shows it.
fn friendly_name(ext: &str) -> Option<String> {
    use windows_sys::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_NOTRUNCATE, ASSOCSTR_FRIENDLYAPPNAME};
    let e = wide(ext);
    let mut buf = vec![0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` characters; the extension is NUL-terminated.
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN | ASSOCF_NOTRUNCATE,
            ASSOCSTR_FRIENDLYAPPNAME,
            e.as_ptr(),
            null(),
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    (hr == 0).then(|| from_wide(&buf)).filter(|n| !n.is_empty())
}

/// Windows' own "Open with" window for `ext`, where the user picks the
/// program and "Always use this app" (the only way to change their own
/// choice). Waits until it closes; false when nothing was chosen.
pub fn open_with(hwnd: super::HWND, ext: &str) -> bool {
    use windows_sys::Win32::UI::Shell::{SHOpenWithDialog, OAIF_ALLOW_REGISTRATION, OAIF_REGISTER_EXT, OPENASINFO};
    let e = wide(ext);
    let info = OPENASINFO { pcszFile: e.as_ptr(), pcszClass: null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT };
    // SAFETY: `info` and the string it points to live through the call.
    let hr = unsafe { SHOpenWithDialog(hwnd, &info) };
    hr == 0
}

/// Removes everything [`register`] and [`associate`] wrote, restoring the
/// previous defaults. Keys of other programs are left alone, and so are the
/// app's folder entries and settings.
pub fn unregister(spec: &Spec, keys: &Keys) -> Result<(), Error> {
    for (progid, _) in spec.progids {
        delete_tree(&format!("{}\\{progid}", keys.classes))?;
    }
    delete_tree(&format!("{}\\Applications\\{}.exe", keys.classes, spec.name))?;
    let backup = format!("{}\\Backup", keys.app);
    for (ext, progid) in spec.exts {
        let sfa = format!("{}\\SystemFileAssociations\\{ext}", keys.classes);
        delete_tree(&format!("{sfa}\\shell\\{}", spec.name))?;
        delete_if_empty(&format!("{sfa}\\shell"))?;
        delete_if_empty(&sfa)?;
        let key = format!("{}\\{ext}", keys.classes);
        delete_value(&format!("{key}\\OpenWithProgids"), progid)?;
        delete_if_empty(&format!("{key}\\OpenWithProgids"))?;
        if get_str(&key, None).is_some_and(|c| c.eq_ignore_ascii_case(progid)) {
            match get_str(&backup, Some(ext)) {
                Some(prev) => set_str(&key, None, &prev)?,
                None => delete_value(&key, "")?,
            }
        }
        delete_if_empty(&key)?;
    }
    delete_value(&keys.registered, spec.name)?;
    delete_tree(&format!("{}\\Capabilities", keys.app))?;
    delete_tree(&backup)?;
    delete_if_empty(&keys.app)?;
    notify();
    Ok(())
}

/// Where the folder entries go: folders, drives, and a folder's empty space.
const FOLDER_KINDS: [&str; 3] = ["Directory", "Drive", "Directory\\Background"];

/// Whether the context menu entry of folders exists, and for which program.
pub fn folder_status(name: &str, keys: &Keys, exe: &str) -> Status {
    status_of(&format!("{}\\Directory\\shell\\{name}\\command", keys.classes), &folder_command(exe))
}

/// Adds an entry (`verb`, translated) for app `name` to the context menu of
/// folders and drives, and of a folder's empty space.
pub fn register_folders(name: &str, keys: &Keys, exe: &str, verb: &str) -> Result<(), Error> {
    for kind in FOLDER_KINDS {
        let v = format!("{}\\{kind}\\shell\\{name}", keys.classes);
        set_str(&v, None, verb)?;
        set_str(&v, Some("MUIVerb"), verb)?;
        set_str(&v, Some("Icon"), &icon(exe))?;
        set_str(&format!("{v}\\command"), None, &folder_command(exe))?;
    }
    notify();
    Ok(())
}

/// Removes what [`register_folders`] wrote.
pub fn unregister_folders(name: &str, keys: &Keys) -> Result<(), Error> {
    for kind in FOLDER_KINDS {
        delete_tree(&format!("{}\\{kind}\\shell\\{name}", keys.classes))?;
    }
    notify();
    Ok(())
}

/// One entry of a cascading context menu (see [`register_menu`]).
pub struct MenuItem {
    /// Sorts the entries (Explorer orders them by key name) and names the key.
    pub id: String,
    pub label: String,
    /// What the entry runs: `"exe" <args> "%1"`. `None`: it opens the submenu `sub`.
    pub args: Option<String>,
    /// The key (under Classes) with the entries of the submenu.
    pub sub: Option<String>,
    /// A line above the entry.
    pub separator: bool,
}

/// A cascading menu `label` for app `name` on the context menu of each of `targets` (keys under
/// Classes: `*`, `Directory`, `SystemFileAssociations\.zip`...). `menus` holds the entries of the
/// menu `name` and of each submenu: (key under Classes, entries). The first is the top menu.
pub fn register_menu(
    keys: &Keys,
    name: &str,
    exe: &str,
    label: &str,
    targets: &[String],
    menus: &[(String, Vec<MenuItem>)],
) -> Result<(), Error> {
    let Some((top, _)) = menus.first() else { return Ok(()) };
    for (menu, items) in menus {
        let base = format!("{}\\{menu}\\shell", keys.classes);
        delete_tree(&base)?;
        for it in items {
            let v = format!("{base}\\{}", it.id);
            set_str(&v, None, &it.label)?;
            set_str(&v, Some("MUIVerb"), &it.label)?;
            if it.separator {
                set_dword(&v, "CommandFlags", 0x20)?;
            }
            match (&it.args, &it.sub) {
                (Some(args), _) => set_str(&format!("{v}\\command"), None, &format!("\"{exe}\" {args} \"%1\""))?,
                (None, Some(sub)) => set_str(&v, Some("ExtendedSubCommandsKey"), sub)?,
                (None, None) => {}
            }
        }
    }
    for t in targets {
        let v = format!("{}\\{t}\\shell\\{name}", keys.classes);
        set_str(&v, None, label)?;
        set_str(&v, Some("MUIVerb"), label)?;
        set_str(&v, Some("Icon"), &icon(exe))?;
        set_str(&v, Some("ExtendedSubCommandsKey"), top)?;
    }
    notify();
    Ok(())
}

/// Whether the cascading menu is there, for which program (the command of the first entry).
pub fn menu_status(keys: &Keys, name: &str, target: &str, exe: &str) -> Status {
    match get_str(&format!("{}\\{target}\\shell\\{name}", keys.classes), Some("Icon")) {
        None => Status::Off,
        Some(i) if i.eq_ignore_ascii_case(&icon(exe)) => Status::Here,
        Some(_) => Status::Elsewhere,
    }
}

/// Removes what [`register_menu`] wrote.
pub fn unregister_menu(keys: &Keys, name: &str, targets: &[String], menu_keys: &[String]) -> Result<(), Error> {
    for t in targets {
        delete_tree(&format!("{}\\{t}\\shell\\{name}", keys.classes))?;
    }
    for m in menu_keys {
        delete_tree(&format!("{}\\{m}", keys.classes))?;
    }
    notify();
    Ok(())
}

fn set_dword(key: &str, name: &str, value: u32) -> Result<(), Error> {
    let (k, n) = (wide(key), wide(name));
    // SAFETY: NUL-terminated strings; a DWORD is 4 bytes.
    let rc = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, k.as_ptr(), n.as_ptr(), REG_DWORD, (&value as *const u32).cast(), 4) };
    if rc != 0 {
        return Err(rc);
    }
    Ok(())
}
/// `ShellEx` key under which a file type names its preview handler.
const PREVIEW_SHELLEX: &str = "{8895b1c6-b41f-4c1c-a562-0d564250836f}";
/// The 64-bit surrogate that hosts preview handlers (`prevhost.exe`).
const PREVHOST_APPID: &str = "{6d2b5079-2f0b-48dd-ab7f-97cec514d30b}";

/// Registers a preview handler (COM class `clsid`, in `dll`) for the current user, as the preview of each
/// of `targets` (keys under Classes: `.pdf`, a ProgID, `SystemFileAssociations\.pdf`). What a target named
/// before is kept, and [`unregister_preview`] puts it back.
pub fn register_preview(keys: &Keys, clsid: &str, name: &str, dll: &str, targets: &[&str]) -> Result<(), Error> {
    let class = format!("{}\\CLSID\\{clsid}", keys.classes);
    set_str(&class, None, name)?;
    set_str(&class, Some("DisplayName"), name)?;
    set_str(&class, Some("AppID"), PREVHOST_APPID)?;
    set_str(&format!("{class}\\InprocServer32"), None, dll)?;
    set_str(&format!("{class}\\InprocServer32"), Some("ThreadingModel"), "Apartment")?;
    let backup = format!("{}\\PreviewBackup", keys.app);
    for t in targets {
        let k = format!("{}\\{t}\\ShellEx\\{PREVIEW_SHELLEX}", keys.classes);
        if let Some(prev) = get_str(&k, None).filter(|p| !p.eq_ignore_ascii_case(clsid)) {
            set_str(&backup, Some(t), &prev)?;
        }
        set_str(&k, None, clsid)?;
    }
    set_str(&keys.preview_handlers, Some(clsid), name)?;
    notify();
    Ok(())
}

/// Whether the preview handler is registered, and for this `dll`.
pub fn preview_status(keys: &Keys, clsid: &str, dll: &str) -> Status {
    status_of(&format!("{}\\CLSID\\{clsid}\\InprocServer32", keys.classes), dll)
}

/// Removes what [`register_preview`] wrote, putting back the handlers the targets had before.
pub fn unregister_preview(keys: &Keys, clsid: &str, targets: &[&str]) -> Result<(), Error> {
    let backup = format!("{}\\PreviewBackup", keys.app);
    for t in targets {
        let shellex = format!("{}\\{t}\\ShellEx", keys.classes);
        let k = format!("{shellex}\\{PREVIEW_SHELLEX}");
        if get_str(&k, None).is_some_and(|c| c.eq_ignore_ascii_case(clsid)) {
            match get_str(&backup, Some(t)) {
                Some(prev) => set_str(&k, None, &prev)?,
                None => delete_tree(&k)?,
            }
        }
        // Only this class's targets: another class of the same app may still hold its own backups.
        delete_value(&backup, t)?;
        delete_if_empty(&shellex)?;
        delete_if_empty(&format!("{}\\{t}", keys.classes))?;
    }
    delete_if_empty(&backup)?;
    delete_if_empty(&keys.app)?;
    delete_tree(&format!("{}\\CLSID\\{clsid}", keys.classes))?;
    delete_value(&keys.preview_handlers, clsid)?;
    notify();
    Ok(())
}
/// A path from Explorer's folder entry: a drive comes as `"C:\"`, whose
/// last backslash escapes the closing quote, so the program sees `C:"`.
pub fn folder_arg(arg: &str) -> String {
    match arg.strip_suffix('"') {
        Some(rest) => format!("{rest}\\"),
        None => arg.to_string(),
    }
}

/// The path of the running program, as the registry entries name it.
pub fn current_exe() -> Result<String, String> {
    std::env::current_exe().map(|p| p.display().to_string()).map_err(|e| e.to_string())
}

/// Opens Windows Settings › Default apps.
pub fn open_default_apps() {
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (op, target) = (wide("open"), wide("ms-settings:defaultapps"));
    // SAFETY: valid NUL-terminated strings; a fixed, known target.
    unsafe { windows_sys::Win32::UI::Shell::ShellExecuteW(null_mut(), op.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

/// The extensions as a readable list (".pdf, .md, ...").
pub fn list(exts: &[&str]) -> String {
    exts.join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: Spec = Spec {
        name: "rview",
        description: "A small, fast, portable document viewer.",
        exts: &[(".pdf", "rview.pdf"), (".md", "rview.md"), (".txt", "rview.txt"), (".csv", "rview.csv")],
        progids: &[
            ("rview.pdf", "PDF Document"),
            ("rview.md", "Markdown Document"),
            ("rview.txt", "Text Document"),
            ("rview.csv", "CSV Document"),
        ],
    };

    /// Everything under a scratch key of HKCU that is removed afterwards.
    fn scratch(tag: &str) -> (String, Keys) {
        let root = format!("Software\\rt-sys-test-{tag}-{}", std::process::id());
        let keys = Keys {
            classes: format!("{root}\\Classes"),
            app: format!("{root}\\App"),
            registered: format!("{root}\\RegisteredApplications"),
            file_exts: format!("{root}\\FileExts"),
            preview_handlers: format!("{root}\\PreviewHandlers"),
        };
        (root, keys)
    }

    #[test]
    fn preview_handler_round_trip_keeps_the_one_before() {
        let (root, keys) = scratch("preview");
        let _ = delete_tree(&root);
        let (clsid, dll) = ("{18D7BF79-9E94-415D-8D50-79DE29D7A167}", "C:\\Tools\\rview_preview.dll");
        let other = "{00000000-1111-2222-3333-444444444444}";
        let pdf = format!("{}\\.pdf\\ShellEx\\{PREVIEW_SHELLEX}", keys.classes);
        set_str(&pdf, None, other).unwrap();
        assert_eq!(preview_status(&keys, clsid, dll), Status::Off);
        register_preview(&keys, clsid, "rview preview", dll, &[".pdf", "rview.pdf"]).unwrap();
        assert_eq!(preview_status(&keys, clsid, dll), Status::Here);
        assert_eq!(preview_status(&keys, clsid, "D:\\rview_preview.dll"), Status::Elsewhere);
        assert_eq!(get_str(&pdf, None).as_deref(), Some(clsid));
        let inproc = format!("{}\\CLSID\\{clsid}\\InprocServer32", keys.classes);
        assert_eq!(get_str(&inproc, Some("ThreadingModel")).as_deref(), Some("Apartment"));
        assert_eq!(get_str(&keys.preview_handlers, Some(clsid)).as_deref(), Some("rview preview"));
        // Twice does not lose the one before.
        register_preview(&keys, clsid, "rview preview", dll, &[".pdf", "rview.pdf"]).unwrap();
        unregister_preview(&keys, clsid, &[".pdf", "rview.pdf"]).unwrap();
        assert_eq!(get_str(&pdf, None).as_deref(), Some(other));
        assert_eq!(get_str(&format!("{}\\rview.pdf\\ShellEx\\{PREVIEW_SHELLEX}", keys.classes), None), None);
        assert_eq!(preview_status(&keys, clsid, dll), Status::Off);
        assert_eq!(get_str(&keys.preview_handlers, Some(clsid)), None);
        let _ = delete_tree(&root);
    }

    #[test]
    fn preview_classes_of_one_app_keep_each_others_backups() {
        let (root, keys) = scratch("previews");
        let _ = delete_tree(&root);
        let (a, b, dll) = ("{18D7BF79-9E94-415D-8D50-79DE29D7A167}", "{18D7BF79-9E94-415D-8D50-79DE29D7A168}", "C:\\x.dll");
        let (pdf_before, md_before) = ("{00000000-1111-2222-3333-444444444444}", "{00000000-1111-2222-3333-555555555555}");
        let key = |t: &str| format!("{}\\{t}\\ShellEx\\{PREVIEW_SHELLEX}", keys.classes);
        set_str(&key(".pdf"), None, pdf_before).unwrap();
        set_str(&key(".md"), None, md_before).unwrap();
        register_preview(&keys, a, "a", dll, &[".pdf"]).unwrap();
        register_preview(&keys, b, "b", dll, &[".md"]).unwrap();
        unregister_preview(&keys, a, &[".pdf"]).unwrap();
        assert_eq!(get_str(&key(".pdf"), None).as_deref(), Some(pdf_before));
        assert_eq!(get_str(&key(".md"), None).as_deref(), Some(b), "the other class stays");
        unregister_preview(&keys, b, &[".md"]).unwrap();
        assert_eq!(get_str(&key(".md"), None).as_deref(), Some(md_before), "and its backup was kept for it");
        let _ = delete_tree(&root);
    }
    #[test]
    fn cascading_menu_round_trip() {
        let (root, keys) = scratch("menu");
        let exe = "C:\\Tools\\rpack.exe";
        let _ = delete_tree(&root);
        let item = |id: &str, args: Option<&str>, sub: Option<&str>| MenuItem {
            id: id.into(),
            label: format!("label {id}"),
            args: args.map(Into::into),
            sub: sub.map(Into::into),
            separator: sub.is_some(),
        };
        let menus = vec![
            ("m.top".to_string(), vec![item("01", Some("--do open"), None), item("02", None, Some("m.sub"))]),
            ("m.sub".to_string(), vec![item("01", Some("--do hash-0"), None)]),
        ];
        let targets = vec!["*".to_string(), "Directory".to_string()];
        assert_eq!(menu_status(&keys, "rpack", "*", exe), Status::Off);
        register_menu(&keys, "rpack", exe, "rpack", &targets, &menus).unwrap();
        assert_eq!(menu_status(&keys, "rpack", "*", exe), Status::Here);
        assert_eq!(menu_status(&keys, "rpack", "*", "C:\\Other\\rpack.exe"), Status::Elsewhere);
        let top = format!("{}\\*\\shell\\rpack", keys.classes);
        assert_eq!(get_str(&top, Some("ExtendedSubCommandsKey")).as_deref(), Some("m.top"));
        let open = format!("{}\\m.top\\shell\\01\\command", keys.classes);
        assert_eq!(get_str(&open, None).as_deref(), Some("\"C:\\Tools\\rpack.exe\" --do open \"%1\""));
        let sub = format!("{}\\m.top\\shell\\02", keys.classes);
        assert_eq!(get_str(&sub, Some("ExtendedSubCommandsKey")).as_deref(), Some("m.sub"));
        // Registering again replaces the entries, it does not pile them up.
        register_menu(&keys, "rpack", exe, "rpack", &targets, &menus).unwrap();
        unregister_menu(&keys, "rpack", &targets, &["m.top".to_string(), "m.sub".to_string()]).unwrap();
        assert_eq!(menu_status(&keys, "rpack", "*", exe), Status::Off);
        assert_eq!(get_str(&open, None), None);
        let _ = delete_tree(&root);
    }
    #[test]
    fn register_associate_unregister_round_trip() {
        let (root, keys) = scratch("files");
        let exe = "C:\\Tools\\rview.exe";
        let _ = delete_tree(&root);
        // Another program's state that must survive: a user choice for
        // .pdf, a previous default for .txt and an unrelated verb.
        set_str(&format!("{}\\.pdf\\UserChoice", keys.file_exts), Some("ProgId"), "OtherPdf").unwrap();
        set_str(&format!("{}\\.txt", keys.classes), None, "txtfile").unwrap();
        set_str(&format!("{}\\SystemFileAssociations\\.md\\shell\\edit\\command", keys.classes), None, "other").unwrap();

        assert_eq!(status(&SPEC, &keys, exe), Status::Off);
        register(&SPEC, &keys, exe, "Open with rview").unwrap();
        assert_eq!(status(&SPEC, &keys, exe), Status::Here);
        assert_eq!(status(&SPEC, &keys, "D:\\rview.exe"), Status::Elsewhere);
        let verb = format!("{}\\SystemFileAssociations\\.csv\\shell\\rview", keys.classes);
        assert_eq!(get_str(&verb, Some("MUIVerb")).as_deref(), Some("Open with rview"));
        assert_eq!(get_str(&format!("{verb}\\command"), None).as_deref(), Some("\"C:\\Tools\\rview.exe\" \"%1\""));
        // Registering alone does not change defaults.
        assert_eq!(get_str(&format!("{}\\.txt", keys.classes), None).as_deref(), Some("txtfile"));

        let d = associate(&SPEC, &keys, exe, "Open with rview").unwrap();
        assert_eq!(d.user_choice, vec![".pdf"]);
        assert!(d.set.contains(&".txt") && d.set.contains(&".md") && !d.set.contains(&".pdf"));
        assert_eq!(get_str(&format!("{}\\.txt", keys.classes), None).as_deref(), Some("rview.txt"));
        assert_eq!(get_str(&keys.registered, Some("rview")), Some(format!("{}\\Capabilities", keys.app)));
        // A second run finds everything in place.
        let again = associate(&SPEC, &keys, exe, "Open with rview").unwrap();
        assert!(again.set.is_empty() && again.already.len() == SPEC.exts.len() - 1);
        assert_eq!(current(&SPEC, &keys, ".md"), Current::Ours { protected: false });
        assert!(matches!(current(&SPEC, &keys, ".pdf"), Current::Other { protected: true, .. }));

        // Only .md and .csv wanted: .txt gets its previous default back, .md
        // has none to come back to, and the user's .pdf stays theirs.
        let some = set_defaults(&SPEC, &keys, exe, "Open with rview", &[".csv"]).unwrap();
        assert_eq!(some.already, vec![".csv"]);
        assert!(some.released.contains(&".txt") && some.released.contains(&".md"));
        assert_eq!(get_str(&format!("{}\\.txt", keys.classes), None).as_deref(), Some("txtfile"));
        assert_eq!(get_str(&format!("{}\\.md", keys.classes), None), None);
        assert!(!matches!(current(&SPEC, &keys, ".txt"), Current::Ours { .. }));
        // Wanted again: the backup is made anew.
        let back = set_defaults(&SPEC, &keys, exe, "Open with rview", &[".txt", ".csv"]).unwrap();
        assert_eq!(back.set, vec![".txt"]);
        // The user's choice of the app itself is theirs too: it stays (and
        // their other app for .pdf is in nobody's way when .pdf is not wanted).
        set_str(&format!("{}\\.md\\UserChoice", keys.file_exts), Some("ProgId"), "Applications\\rview.exe").unwrap();
        assert_eq!(current(&SPEC, &keys, ".md"), Current::Ours { protected: true });
        let kept = set_defaults(&SPEC, &keys, exe, "Open with rview", &[".txt", ".csv"]).unwrap();
        assert_eq!(kept.user_choice, vec![".md"]);
        delete_tree(&format!("{}\\.md", keys.file_exts)).unwrap();

        unregister(&SPEC, &keys).unwrap();
        assert_eq!(status(&SPEC, &keys, exe), Status::Off);
        assert_eq!(get_str(&format!("{}\\.txt", keys.classes), None).as_deref(), Some("txtfile"));
        assert_eq!(get_str(&format!("{}\\.md", keys.classes), None), None);
        assert_eq!(get_str(&format!("{}\\.pdf\\UserChoice", keys.file_exts), Some("ProgId")).as_deref(), Some("OtherPdf"));
        assert_eq!(
            get_str(&format!("{}\\SystemFileAssociations\\.md\\shell\\edit\\command", keys.classes), None).as_deref(),
            Some("other")
        );
        assert_eq!(get_str(&format!("{}\\rview.pdf", keys.classes), None), None);
        assert_eq!(get_str(&keys.registered, Some("rview")), None);
        assert_eq!(get_str(&format!("{}\\Capabilities", keys.app), Some("ApplicationName")), None);
        delete_tree(&root).unwrap();
    }

    /// A type that is run (`.bat`) is never made the app's default, and where it had been
    /// (an earlier rpad did it), Windows' own default comes back; the context menu entry stays.
    #[test]
    fn runnable_types_are_never_made_the_default() {
        const EDITOR: Spec = Spec {
            name: "rpad",
            description: "An editor.",
            exts: &[(".txt", "rpad.txt"), (".bat", "rpad.code"), (".cmd", "rpad.code")],
            progids: &[("rpad.txt", "Text Document"), ("rpad.code", "Source Code")],
        };
        assert!(is_runnable(".bat") && is_runnable(".CMD") && is_runnable(".exe") && !is_runnable(".txt") && !is_runnable(".ps1"));
        let (root, keys) = scratch("runnable");
        let exe = "C:\\Tools\\rpad.exe";
        let _ = delete_tree(&root);
        // The damage of the earlier version: .bat made rpad's; .cmd the same, with a default of the user's HKCU before.
        set_str(&format!("{}\\.bat", keys.classes), None, "rpad.code").unwrap();
        set_str(&format!("{}\\.cmd", keys.classes), None, "rpad.code").unwrap();
        set_str(&format!("{}\\Backup", keys.app), Some(".cmd"), "cmdfile").unwrap();
        // Everything wanted, the runnable ones too: they are not given, and are given back.
        let d = set_defaults(&EDITOR, &keys, exe, "Edit with rpad", &[".txt", ".bat", ".cmd"]).unwrap();
        assert_eq!(d.set, vec![".txt"]);
        assert!(d.released.contains(&".bat") && d.released.contains(&".cmd"));
        assert_eq!(get_str(&format!("{}\\.bat", keys.classes), None), None, "Windows' own batfile applies again");
        assert_eq!(get_str(&format!("{}\\.cmd", keys.classes), None).as_deref(), Some("cmdfile"));
        // Asking again, and `associate` (all types): nothing changes for them.
        let again = associate(&EDITOR, &keys, exe, "Edit with rpad").unwrap();
        assert!(again.set.is_empty() && !again.already.contains(&".bat"));
        assert_eq!(get_str(&format!("{}\\.bat", keys.classes), None), None);
        // The right-click entry is there for them.
        let verb = format!("{}\\SystemFileAssociations\\.bat\\shell\\rpad\\command", keys.classes);
        assert_eq!(get_str(&verb, None).as_deref(), Some("\"C:\\Tools\\rpad.exe\" \"%1\""));
        unregister(&EDITOR, &keys).unwrap();
        delete_tree(&root).unwrap();
    }

    #[test]
    fn folder_entries_come_and_go() {
        let (root, keys) = scratch("folders");
        let exe = "C:\\Tools\\rsize.exe";
        let _ = delete_tree(&root);
        set_str(&format!("{}\\Directory\\shell\\other\\command", keys.classes), None, "other").unwrap();
        assert_eq!(folder_status("rsize", &keys, exe), Status::Off);
        register_folders("rsize", &keys, exe, "Analyze with rsize").unwrap();
        assert_eq!(folder_status("rsize", &keys, exe), Status::Here);
        assert_eq!(folder_status("rsize", &keys, "D:\\rsize.exe"), Status::Elsewhere);
        for kind in FOLDER_KINDS {
            let v = format!("{}\\{kind}\\shell\\rsize", keys.classes);
            assert_eq!(get_str(&v, Some("MUIVerb")).as_deref(), Some("Analyze with rsize"));
            assert_eq!(get_str(&format!("{v}\\command"), None).as_deref(), Some("\"C:\\Tools\\rsize.exe\" \"%V\""));
        }
        unregister_folders("rsize", &keys).unwrap();
        assert_eq!(folder_status("rsize", &keys, exe), Status::Off);
        assert_eq!(get_str(&format!("{}\\Directory\\shell\\other\\command", keys.classes), None).as_deref(), Some("other"));
        delete_tree(&root).unwrap();
    }

    #[test]
    fn drives_from_explorer_keep_their_backslash() {
        assert_eq!(folder_arg("C:\""), "C:\\");
        assert_eq!(folder_arg("C:\\Users\\a b"), "C:\\Users\\a b");
    }
}
