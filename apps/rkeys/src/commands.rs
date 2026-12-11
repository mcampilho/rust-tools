//! Commands, their menu labels (translation keys) and keyboard shortcuts.

use crate::i18n::{tr, Lang};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// Chooses a program among those running, to give it macros.
    AddProgram,
    /// Forgets the program selected and its macros (after asking).
    RemoveProgram,
    /// A new macro for the program selected.
    NewMacro,
    /// Deletes the macro selected.
    DeleteMacro,
    /// No macro starts until this is chosen again.
    PauseMacros,
    /// A longer or shorter pause between the steps of the sequences.
    SlowerSteps,
    FasterSteps,
    /// Starts rkeys resident with the session (`--tray`).
    Autostart,
    /// Opens rkeys again as administrator (Windows asks), and closes this one.
    RestartAdmin,
    Exit,
    /// 0 system, 1 light, 2 dark.
    Theme(u8),
    /// 0 follows the system, 1.. index into `Lang::ALL` + 1.
    UiLanguage(u8),
    /// Opens the folder of the lists (`<name>` in sequences) in Explorer.
    OpenLists,
    /// How sequences are written.
    Syntax,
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
            AddProgram => "&Add Program...",
            RemoveProgram => "&Remove Program...",
            NewMacro => "&New Macro",
            DeleteMacro => "&Delete Macro",
            PauseMacros => "&Pause Macros",
            SlowerSteps => "&Slower Steps",
            FasterSteps => "&Faster Steps",
            Autostart => "Start wit&h Windows",
            RestartAdmin => "Restart as Ad&ministrator",
            Exit => "E&xit",
            Theme(0) => "Use &System Setting",
            Theme(1) => "&Light",
            Theme(_) => "&Dark",
            UiLanguage(0) => "Use &System Setting",
            UiLanguage(i) => return Err(Lang::ALL.get(i as usize - 1).map_or("", |l| l.native_name()).to_string()),
            OpenLists => "Open &Lists Folder",
            Syntax => "How to &Write Sequences",
            Shortcuts => "&Keyboard Shortcuts",
            CheckUpdates => "Check for &Updates...",
            About => "&About rkeys",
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
pub const BINDINGS: &[(&str, Command)] =
    &[("Ctrl+O", AddProgram), ("Ctrl+N", NewMacro), ("Ctrl+P", PauseMacros), ("Ctrl+Shift+Del", DeleteMacro), ("F1", Syntax)];

pub fn shortcut(cmd: Command) -> Option<&'static str> {
    BINDINGS.iter().find(|(_, c)| *c == cmd).map(|(k, _)| *k)
}

/// Finds the command for a key chord such as `Ctrl+N` (`key` in lower case).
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

/// rkeys runs as administrator: no "Restart as Administrator".
pub fn set_admin(on: bool) {
    ADMIN.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn menu_tree() -> Vec<(&'static str, Vec<M>)> {
    menu_tree_for(ADMIN.load(std::sync::atomic::Ordering::Relaxed))
}

/// The menus, without administrator rights or with them.
pub fn menu_tree_for(admin: bool) -> Vec<(&'static str, Vec<M>)> {
    use rt_core::menu::M::*;
    let mut langs = vec![Item(UiLanguage(0)), Sep];
    langs.extend((1..=Lang::ALL.len()).map(|i| Item(UiLanguage(i as u8))));
    let elevate = if admin { Vec::new() } else { vec![Item(RestartAdmin), Sep] };
    vec![
        (
            "&File",
            vec![
                Item(AddProgram),
                Item(RemoveProgram),
                Sep,
                Item(NewMacro),
                Item(DeleteMacro),
                Sep,
                Item(PauseMacros),
                Sep,
                Item(OpenLists),
                Sep,
                Item(Autostart),
                Sep,
            ]
            .into_iter()
            .chain(elevate)
            .chain([Item(Exit)])
            .collect(),
        ),
        (
            "&View",
            vec![
                Item(SlowerSteps),
                Item(FasterSteps),
                Sep,
                Sub("T&heme", vec![Item(Theme(0)), Item(Theme(1)), Item(Theme(2))]),
                Sub("Display &Language", langs),
            ],
        ),
        ("&Help", vec![Item(Syntax), Item(Shortcuts), Item(CheckUpdates), Sep, Item(About)]),
    ]
}

/// The buttons above the lists, in order.
pub const ACTIONS: [Command; 3] = [AddProgram, NewMacro, PauseMacros];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords() {
        assert_eq!(lookup(true, false, false, "n"), Some(NewMacro));
        assert_eq!(lookup(true, true, false, "del"), Some(DeleteMacro));
        assert_eq!(lookup(false, false, false, "n"), None);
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
            assert_eq!(seen.contains(&RestartAdmin), !admin);
        }
    }
}
