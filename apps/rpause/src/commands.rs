//! Commands, their menu labels (translation keys) and keyboard shortcuts.

use crate::category::Category;
use crate::i18n::{tr, Lang};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// Looks again at the programs running.
    Refresh,
    /// Closes the programs ticked (after asking): their windows first, then
    /// they are ended.
    Kill,
    /// Suspends the programs ticked.
    Suspend,
    /// Starts again (or lets run again) the programs paused: those ticked,
    /// or all.
    Restart,
    /// Ends the programs ticked now, without asking them (after asking the user).
    EndNow,
    /// Stops the services ticked (after asking), with those that need them.
    StopServices,
    /// Starts again the services stopped: those ticked, or all.
    RestartServices,
    /// Forgets the programs closed that are ticked, without starting them.
    Forget,
    /// Starts rpause resident with the session (`--tray`).
    Autostart,
    /// Opens rpause again as administrator (Windows asks), and closes this one.
    RestartAdmin,
    Exit,
    TickAll,
    UntickAll,
    /// Ticks (or unticks) the programs of a kind: index into `Category::ALL`.
    TickCategory(u8),
    /// The folder of the program selected.
    OpenFolder,
    /// Everything about the program selected, as text.
    CopyDetails,
    /// Programs without a window, of no known kind, are listed too.
    ShowBackground,
    /// The desktop's shell (Explorer) is listed too.
    ShowShell,
    /// The services of Windows are listed.
    ShowServices,
    /// 0 system, 1 light, 2 dark.
    Theme(u8),
    /// 0 follows the system, 1.. index into `Lang::ALL` + 1.
    UiLanguage(u8),
    Shortcuts,
    /// Asks GitHub for a newer version (only when chosen).
    CheckUpdates,
    About,
}

use Command::*;

impl Command {
    /// English label with `&` access key (the translation key), or the final
    /// text for labels that are not translated.
    pub fn label_key(self) -> Result<&'static str, String> {
        Ok(match self {
            Refresh => "&Refresh",
            Kill => "&Kill Processes...",
            Suspend => "&Suspend Processes",
            Restart => "R&estart Processes",
            EndNow => "E&nd Now...",
            StopServices => "S&top Services...",
            RestartServices => "Restart Ser&vices",
            Forget => "&Forget the Closed Ones...",
            Autostart => {
                if cfg!(windows) {
                    "Start wit&h Windows"
                } else {
                    "Start &When I Log In"
                }
            }
            RestartAdmin => "Restart as &Administrator",
            Exit => "E&xit",
            TickAll => "Tick &All",
            UntickAll => "&Untick All",
            TickCategory(i) => Category::ALL.get(i as usize).map_or("", |c| c.label_key()),
            OpenFolder => {
                if cfg!(windows) {
                    "Open Folder in &Explorer"
                } else {
                    "Open Folder in File &Manager"
                }
            }
            CopyDetails => "Copy the &Details",
            ShowBackground => "Show &Background Programs",
            ShowShell => {
                if cfg!(windows) {
                    "Show &Windows Explorer"
                } else {
                    "Show the &Desktop Shell"
                }
            }
            ShowServices => "Show &Services",
            Theme(0) => "Use &System Setting",
            Theme(1) => "&Light",
            Theme(_) => "&Dark",
            UiLanguage(0) => "Use &System Setting",
            UiLanguage(i) => return Err(Lang::ALL.get(i as usize - 1).map_or("", |l| l.native_name()).to_string()),
            Shortcuts => "&Keyboard Shortcuts",
            CheckUpdates => "Check for &Updates...",
            About => "&About rpause",
        })
    }

    pub fn label(self) -> String {
        match self.label_key() {
            Ok(k) => tr(k),
            Err(s) => s,
        }
    }
}

/// Keyboard shortcuts (shown in menus as written here).
pub const BINDINGS: &[(&str, Command)] = &[
    ("F5", Refresh),
    ("Ctrl+K", Kill),
    ("Ctrl+P", Suspend),
    ("Ctrl+R", Restart),
    ("Ctrl+Shift+K", EndNow),
    ("Ctrl+Shift+S", StopServices),
    ("Ctrl+Shift+R", RestartServices),
    ("Ctrl+A", TickAll),
    ("Ctrl+Shift+A", UntickAll),
    ("Ctrl+E", OpenFolder),
    ("Ctrl+Shift+C", CopyDetails),
    ("F1", Shortcuts),
];

pub fn shortcut(cmd: Command) -> Option<&'static str> {
    BINDINGS.iter().find(|(_, c)| *c == cmd).map(|(k, _)| *k)
}

/// Finds the command for a key chord such as `Ctrl+K` (`key` in lower case).
pub fn lookup(ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<Command> {
    BINDINGS
        .iter()
        .find(|(k, _)| {
            let mut parts: Vec<&str> = k.split('+').collect();
            let last = parts.pop().unwrap_or("");
            let has = |m: &str| parts.contains(&m);
            has("Ctrl") == ctrl && has("Shift") == shift && has("Alt") == alt && last.eq_ignore_ascii_case(key)
        })
        .map(|(_, c)| *c)
}

pub type M = rt_core::menu::M<Command>;

impl rt_core::menu::MenuCommand for Command {
    fn label(self) -> String {
        Command::label(self)
    }
    fn shortcut(self) -> Option<&'static str> {
        shortcut(self)
    }
}

static ADMIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// rpause runs as administrator: the menus have the services, not "Restart
/// as Administrator".
pub fn set_admin(on: bool) {
    ADMIN.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn menu_tree() -> Vec<(&'static str, Vec<M>)> {
    menu_tree_for(ADMIN.load(std::sync::atomic::Ordering::Relaxed))
}

/// The menus without administrator rights, or with them (`admin`, Windows).
pub fn menu_tree_for(admin: bool) -> Vec<(&'static str, Vec<M>)> {
    use rt_core::menu::M::*;
    let (windows, admin) = (cfg!(windows), cfg!(windows) && admin);
    let mut langs = vec![Item(UiLanguage(0)), Sep];
    langs.extend((1..=Lang::ALL.len()).map(|i| Item(UiLanguage(i as u8))));
    let kinds: Vec<M> = (0..Category::ALL.len()).map(|i| Item(TickCategory(i as u8))).collect();
    // Services and administrator rights are Windows's.
    let elevate = if windows && !admin { vec![Item(RestartAdmin), Sep] } else { Vec::new() };
    let service_items = if admin { vec![Sep, Item(StopServices), Item(RestartServices)] } else { Vec::new() };
    let services = if admin { vec![Item(ShowServices)] } else { Vec::new() };
    // The kinds' menu: the services only as administrator.
    let kinds: Vec<M> =
        kinds.into_iter().enumerate().filter(|&(i, _)| admin || Category::ALL[i] != Category::Services).map(|(_, m)| m).collect();
    vec![
        (
            "&File",
            vec![Item(Refresh), Sep, Item(Kill), Item(Suspend), Item(Restart)]
                .into_iter()
                .chain(service_items)
                .chain([Sep, Item(EndNow), Item(Forget), Sep, Item(Autostart), Sep])
                .chain(elevate)
                .chain([Item(Exit)])
                .collect(),
        ),
        ("&Edit", vec![Item(TickAll), Item(UntickAll), Sub("&Tick by Kind", kinds), Sep, Item(OpenFolder), Item(CopyDetails)]),
        (
            "&View",
            vec![Item(ShowBackground), Item(ShowShell)]
                .into_iter()
                .chain(services)
                .chain([Sep, Sub("T&heme", vec![Item(Theme(0)), Item(Theme(1)), Item(Theme(2))]), Sub("Display &Language", langs)])
                .collect(),
        ),
        ("&Help", vec![Item(Shortcuts), Item(CheckUpdates), Sep, Item(About)]),
    ]
}

/// The buttons above the list, in order: the programs', then the services'
/// (Windows only).
pub const ACTIONS: [Command; 6] = [Refresh, Kill, Suspend, Restart, StopServices, RestartServices];

/// A button of the services, apart from the programs' ones.
pub fn service_action(c: Command) -> bool {
    matches!(c, StopServices | RestartServices)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords() {
        assert_eq!(lookup(false, false, false, "f5"), Some(Refresh));
        assert_eq!(lookup(true, false, false, "k"), Some(Kill));
        assert_eq!(lookup(true, true, false, "k"), Some(EndNow));
        assert_eq!(lookup(false, false, false, "k"), None);
        assert_eq!(lookup(true, false, false, "r"), Some(Restart));
    }

    #[test]
    fn every_command_in_the_menus_is_unique() {
        for admin in [false, true] {
            let mut seen = Vec::new();
            for (_, items) in menu_tree_for(admin) {
                M::each_command(&items, &mut |c| seen.push(c));
            }
            let unique: std::collections::HashSet<_> = seen.iter().collect();
            assert_eq!(unique.len(), seen.len());
            // The services' commands only as administrator.
            assert_eq!(seen.contains(&StopServices), admin && cfg!(windows));
            assert_eq!(seen.contains(&TickCategory(9)), admin && cfg!(windows));
        }
    }
}
