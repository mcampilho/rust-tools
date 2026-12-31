//! Commands, their menu labels (translation keys) and keyboard shortcuts.

use crate::app::Side;
use crate::i18n::{tr, Lang};
use crate::settings::{ChartType, ViewMode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    /// Asks for a folder (local or on the network) and scans it.
    ChooseFolder,
    /// Back to the list of drives.
    Drives,
    Rescan,
    /// Stops the scan in progress.
    Stop,
    /// Starts rsize again with administrator rights, to read NTFS directly.
    #[cfg(windows)]
    RestartAdmin,
    /// "Analyze with rsize" on the Explorer menu of folders and drives (on or off).
    #[cfg(windows)]
    ExplorerMenu,
    /// Writes the folder shown to a CSV file.
    ExportCsv,
    /// Starts rsize resident with the session (`--tray`).
    Autostart,
    Exit,
    CopyPath,
    /// Marks the selection, or takes its mark away.
    Mark,
    UnmarkAll,
    /// Moves the selection to the Recycle Bin (trash), after asking: with it
    /// marked, all that is marked.
    Delete,
    /// The same, deleting for good.
    DeletePermanently,
    /// Moves all that is marked to the Recycle Bin (trash), after asking.
    DeleteMarked,
    /// Opens the selected file or folder with its default program.
    OpenItem,
    Reveal,
    /// The treemap shows the selected folder.
    ZoomIn,
    ZoomOut,
    ZoomTop,
    /// Which chart is shown (the map layout; the folders layout shows the treemap).
    Chart(ChartType),
    /// How the result is laid out.
    View(ViewMode),
    /// What the panel beside the list shows.
    Side(Side),
    SizeLogical,
    SizeAllocated,
    /// Shows or hides the bar of quick buttons.
    Toolbar,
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
            ChooseFolder => "Choose &Folder...",
            Drives => "Show &Drives",
            Rescan => "&Rescan",
            Stop => "&Stop",
            #[cfg(windows)]
            RestartAdmin => "Restart as &Administrator",
            #[cfg(windows)]
            ExplorerMenu => "&Explorer Context Menu",
            ExportCsv => "&Export to CSV...",
            Autostart => {
                if cfg!(windows) {
                    "Start wit&h Windows"
                } else {
                    "Start &When I Log In"
                }
            }
            Exit => "E&xit",
            CopyPath => "&Copy Path",
            Delete => "&Delete...",
            DeletePermanently => "Delete &Permanently...",
            Mark => "Ma&rk",
            UnmarkAll => "&Unmark All",
            DeleteMarked => "Delete Mar&ked...",
            OpenItem => "&Open",
            Reveal => {
                if cfg!(windows) {
                    "Show in &Explorer"
                } else {
                    "Show in File &Manager"
                }
            }
            ZoomIn => "Zoom &In",
            ZoomOut => "Zoom O&ut",
            ZoomTop => "Zoom to &Top",
            Chart(ChartType::Treemap) => "Tree&map",
            Chart(ChartType::Pie) => "&Pie Chart",
            Chart(ChartType::Rings) => "&Rings",
            View(ViewMode::Folders) => "Folder &View",
            View(ViewMode::Map) => "M&ap View",
            Side(side) => side_key(side),
            SizeLogical => "File &Size",
            SizeAllocated => "Size on &Disk",
            Toolbar => "Tool&bar",
            Theme(0) => "Use &System Setting",
            Theme(1) => "&Light",
            Theme(_) => "&Dark",
            UiLanguage(0) => "Use &System Setting",
            UiLanguage(i) => return Err(Lang::ALL.get(i as usize - 1).map_or("", |l| l.native_name()).to_string()),
            Shortcuts => "&Keyboard Shortcuts",
            CheckUpdates => "Check for &Updates...",
            About => "&About rsize",
        })
    }

    pub fn label(self) -> String {
        match self.label_key() {
            Ok(k) => tr(k),
            Err(s) => s,
        }
    }
}

/// The name of what the panel beside the list shows (a translation key).
pub fn side_key(side: Side) -> &'static str {
    match side {
        Side::Types => "File &Types",
        Side::Worth => "&Worth a Look",
        Side::Marked => "&Marked Items",
    }
}

/// Keyboard shortcuts (shown in menus as written here).
pub const BINDINGS: &[(&str, Command)] = &[
    ("Ctrl+O", ChooseFolder),
    ("Ctrl+D", Drives),
    ("F5", Rescan),
    ("Esc", Stop),
    ("Ctrl+C", CopyPath),
    ("Ctrl+Enter", OpenItem),
    ("Ctrl+E", Reveal),
    ("Enter", ZoomIn),
    ("Backspace", ZoomOut),
    ("Ctrl+Backspace", ZoomTop),
    ("F3", View(ViewMode::Folders)),
    ("F4", View(ViewMode::Map)),
    ("F6", Chart(ChartType::Treemap)),
    ("F7", Chart(ChartType::Pie)),
    ("F8", Chart(ChartType::Rings)),
    ("Ctrl+S", ExportCsv),
    ("Insert", Mark),
    ("Delete", Delete),
    ("Shift+Delete", DeletePermanently),
    ("Ctrl+1", SizeLogical),
    ("Ctrl+2", SizeAllocated),
    ("Ctrl+3", Side(Side::Types)),
    ("Ctrl+4", Side(Side::Worth)),
    ("Ctrl+5", Side(Side::Marked)),
    ("F1", Shortcuts),
];

pub fn shortcut(cmd: Command) -> Option<&'static str> {
    BINDINGS.iter().find(|(_, c)| *c == cmd).map(|(k, _)| *k)
}

/// Finds the command for a key chord such as `Ctrl+O` (`key` in lower case).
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

pub fn menu_tree() -> Vec<(&'static str, Vec<M>)> {
    use rt_core::menu::M::*;
    let mut langs = vec![Item(UiLanguage(0)), Sep];
    langs.extend((1..=Lang::ALL.len()).map(|i| Item(UiLanguage(i as u8))));
    let mut file = vec![Item(ChooseFolder), Item(Drives), Sep, Item(Rescan), Item(Stop), Sep, Item(ExportCsv), Sep];
    #[cfg(windows)]
    file.extend([Item(RestartAdmin), Sub("Windows &Integration", vec![Item(ExplorerMenu), Sep, Item(Autostart)]), Sep]);
    #[cfg(not(windows))]
    file.extend([Item(Autostart), Sep]);
    file.push(Item(Exit));
    vec![
        ("&File", file),
        (
            "&Edit",
            vec![
                Item(CopyPath),
                Sep,
                Item(OpenItem),
                Item(Reveal),
                Sep,
                Item(Mark),
                Item(UnmarkAll),
                Item(DeleteMarked),
                Sep,
                Item(Delete),
                Item(DeletePermanently),
            ],
        ),
        (
            "&View",
            vec![
                Item(ZoomIn),
                Item(ZoomOut),
                Item(ZoomTop),
                Sep,
                Item(View(ViewMode::Folders)),
                Item(View(ViewMode::Map)),
                Sep,
                Item(Chart(ChartType::Treemap)),
                Item(Chart(ChartType::Pie)),
                Item(Chart(ChartType::Rings)),
                Sep,
                Sub("Side Pa&nel", Side::ALL.map(|s| Item(Side(s))).into()),
                Sep,
                Item(SizeLogical),
                Item(SizeAllocated),
                Sep,
                Item(Toolbar),
                Sub("T&heme", vec![Item(Theme(0)), Item(Theme(1)), Item(Theme(2))]),
                Sub("Display &Language", langs),
            ],
        ),
        ("&Help", vec![Item(Shortcuts), Item(CheckUpdates), Sep, Item(About)]),
    ]
}

/// The context menu of a file or folder.
pub fn item_menu() -> Vec<M> {
    use rt_core::menu::M::*;
    vec![
        Item(OpenItem),
        Item(Reveal),
        Item(CopyPath),
        Sep,
        Item(ZoomIn),
        Item(ZoomOut),
        Sep,
        Item(Mark),
        Sep,
        Item(Delete),
        Item(DeletePermanently),
    ]
}

/// The toolbar's buttons: what is read first, then the chart's folder, then
/// what is done with the item selected. `enabled`: whether each can be used
/// now; `marked`: the item selected is marked.
pub fn toolbar(enabled: &dyn Fn(Command) -> bool, marked: bool) -> Vec<rt_ui::toolbar::Item<Command>> {
    use rt_ui::toolbar::{Item, Tool};
    let name = |s: String| rt_core::i18n::strip_mnemonic(&s).trim_end_matches("...").to_string();
    let plain = |c: Command, icon: char, label: String| Tool::new(c, icon, name(label), enabled(c));
    let tool = |c: Command, icon: char, label: String| Item::Tool(plain(c, icon, label));
    let tinted = |c: Command, icon: char, label: String, tint: u32| Item::Tool(plain(c, icon, label).tint(tint));
    vec![
        tinted(Drives, '\u{EDA2}', tr("Drives"), 0x2F7FD8),
        tinted(ChooseFolder, '\u{E838}', ChooseFolder.label(), 0xC98A16),
        tinted(Rescan, '\u{E72C}', Rescan.label(), 0x14A3A3),
        tinted(Stop, '\u{E71A}', Stop.label(), 0xD83B3B),
        Item::Sep,
        tool(ZoomOut, '\u{E74A}', tr("Up")),
        Item::Sep,
        Item::Tool(plain(Mark, '\u{E73A}', Mark.label()).tint(0x2E9E44).on(marked && enabled(Mark))),
        tinted(Delete, '\u{E74D}', tr("Delete"), 0xD83B3B),
        Item::Sep,
        tool(Reveal, '\u{E8DA}', tr("Show")),
        tool(CopyPath, '\u{E8C8}', CopyPath.label()),
        tool(ExportCsv, '\u{E792}', tr("Export")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords() {
        assert_eq!(lookup(true, false, false, "o"), Some(ChooseFolder));
        assert_eq!(lookup(false, false, false, "f5"), Some(Rescan));
        assert_eq!(lookup(false, false, false, "enter"), Some(ZoomIn));
        assert_eq!(lookup(true, false, false, "enter"), Some(OpenItem));
        assert_eq!(lookup(false, false, false, "backspace"), Some(ZoomOut));
        assert_eq!(lookup(true, false, false, "backspace"), Some(ZoomTop));
        assert_eq!(lookup(false, false, false, "esc"), Some(Stop));
        assert_eq!(lookup(true, false, false, "2"), Some(SizeAllocated));
        assert_eq!(lookup(false, false, false, "f8"), Some(Chart(ChartType::Rings)));
        assert_eq!(lookup(false, false, false, "f4"), Some(View(ViewMode::Map)));
        assert_eq!(lookup(false, false, false, "insert"), Some(Mark));
        assert_eq!(lookup(true, false, false, "4"), Some(Side(Side::Worth)));
        assert_eq!(lookup(false, false, false, "delete"), Some(Delete));
        assert_eq!(lookup(false, true, false, "delete"), Some(DeletePermanently));
        assert_eq!(lookup(true, false, false, "s"), Some(ExportCsv));
        assert_eq!(lookup(false, false, false, "o"), None);
        assert_eq!(lookup(true, true, false, "c"), None);
    }

    #[test]
    fn every_command_in_the_menus_is_unique() {
        let mut seen = Vec::new();
        for (_, items) in menu_tree() {
            M::each_command(&items, &mut |c| seen.push(c));
        }
        let unique: std::collections::HashSet<_> = seen.iter().collect();
        assert_eq!(unique.len(), seen.len());
    }
}
