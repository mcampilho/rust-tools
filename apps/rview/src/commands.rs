//! Commands, their menu labels (translation keys) and keyboard shortcuts.

use crate::i18n::{tr, Lang};
use crate::settings::PageMode;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    Open,
    Reload,
    OpenFolder,
    /// Prints the document (Windows).
    #[cfg(windows)]
    Print,
    /// Closes the window (hides it in resident mode).
    Close,
    /// Starts rview resident with the session (`--tray`).
    Autostart,
    Exit,
    /// Copies the selection with its formatting.
    Copy,
    /// Copies the selection as text only.
    CopyPlain,
    SelectAll,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    /// A PDF to the width of the window, an image whole.
    FitWidth,
    WordWrap,
    FullScreen,
    /// The page before or after (PDF) or the image before or after in its folder.
    Previous,
    Next,
    /// Shows or hides the bar of quick buttons.
    Toolbar,
    /// How the pages are coloured: automatic, always dark or always light.
    Pages(PageMode),
    /// Fetch the images that are on the Internet (off by default: nothing leaves the PC).
    RemoteImages,
    /// Show the current date where a Markdown document has `$(date)`.
    ExpandDate,
    /// 0 system, 1 light, 2 dark.
    Theme(u8),
    /// 0 follows Windows, 1.. index into `Lang::ALL` + 1.
    UiLanguage(u8),
    Shortcuts,
    /// Asks GitHub for a newer version (only when chosen).
    CheckUpdates,
    About,
    /// "Open with rview" in Explorer (toggle; off removes all integration).
    #[cfg(windows)]
    ExplorerMenu,
    /// Makes rview the default viewer where Windows allows it.
    #[cfg(windows)]
    DefaultViewer,
}

use Command::*;

impl Command {
    /// English label with `&` access key (the translation key), or the final
    /// text for labels that are not translated.
    pub fn label_key(self) -> Result<&'static str, String> {
        Ok(match self {
            Open => "&Open...",
            Reload => "&Reload",
            OpenFolder => {
                if cfg!(windows) {
                    "Show in &Explorer"
                } else {
                    "Show in File &Manager"
                }
            }
            #[cfg(windows)]
            Print => "&Print...",
            Close => "&Close",
            Autostart => {
                if cfg!(windows) {
                    "Start wit&h Windows"
                } else {
                    "Start &When I Log In"
                }
            }
            Exit => "E&xit",
            Copy => "&Copy",
            CopyPlain => "Copy as &Plain Text",
            SelectAll => "Select &All",
            ZoomIn => "Zoom &In",
            ZoomOut => "Zoom &Out",
            ZoomReset => "&Actual Size",
            FitWidth => "Fit to &Window",
            WordWrap => "Word W&rap",
            FullScreen => "&Full Screen",
            Previous => "Pre&vious Page or Image",
            Next => "&Next Page or Image",
            Toolbar => "&Toolbar",
            Pages(PageMode::Auto) => "&Automatic (light if it has pictures)",
            Pages(PageMode::Dark) => "Always &Dark",
            Pages(PageMode::Light) => "Always &Light",
            RemoteImages => "Show Online I&mages",
            ExpandDate => "Replace $(date) with the &Date",
            Theme(0) => "Use &System Setting",
            Theme(1) => "&Light",
            Theme(_) => "&Dark",
            UiLanguage(0) => "Use &System Setting",
            UiLanguage(i) => return Err(Lang::ALL.get(i as usize - 1).map_or("", |l| l.native_name()).to_string()),
            Shortcuts => "&Keyboard Shortcuts",
            CheckUpdates => "Check for &Updates...",
            About => "&About rview",
            #[cfg(windows)]
            ExplorerMenu => "&Explorer Context Menu",
            #[cfg(windows)]
            DefaultViewer => "Set as &Default Viewer...",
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
    ("Ctrl+O", Open),
    ("F5", Reload),
    #[cfg(windows)]
    ("Ctrl+P", Print),
    ("Ctrl+W", Close),
    ("Ctrl+C", Copy),
    ("Ctrl+Shift+C", CopyPlain),
    ("Ctrl+A", SelectAll),
    ("Ctrl+=", ZoomIn),
    ("Ctrl++", ZoomIn),
    ("Ctrl+-", ZoomOut),
    ("Ctrl+0", ZoomReset),
    ("Ctrl+9", FitWidth),
    ("Alt+Z", WordWrap),
    ("F11", FullScreen),
    ("F1", Shortcuts),
];

pub fn shortcut(cmd: Command) -> Option<&'static str> {
    BINDINGS.iter().find(|(_, c)| *c == cmd).map(|(k, _)| *k)
}

/// Finds the command for a key chord such as `Ctrl+O`.
pub fn lookup(ctrl: bool, shift: bool, alt: bool, key: &str) -> Option<Command> {
    BINDINGS
        .iter()
        .find(|(k, _)| {
            let mut parts: Vec<&str> = k.split('+').collect();
            let last = if k.ends_with("++") {
                parts.retain(|p| !p.is_empty());
                "+"
            } else {
                parts.pop().unwrap_or("")
            };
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

/// The toolbar's buttons, glyphs alone (the names are in their tips): the document, copying, zoom, moving
/// through pages or images, then how it is shown.
pub fn toolbar(enabled: &dyn Fn(Command) -> bool, checked: &dyn Fn(Command) -> bool) -> Vec<rt_ui::toolbar::Item<Command>> {
    use rt_ui::toolbar::{Item, Tool};
    let tool = |c: Command, icon: char| {
        let name = rt_core::i18n::strip_mnemonic(&c.label()).trim_end_matches("...").to_string();
        let tip = match shortcut(c) {
            Some(k) => format!("{name} ({k})"),
            None => name.clone(),
        };
        Tool::new(c, icon, name, enabled(c)).tip(tip)
    };
    let toggle = |c: Command, icon: char| Item::Tool(tool(c, icon).on(checked(c)));
    let mut v = vec![Item::Tool(tool(Open, '\u{E838}')), Item::Tool(tool(Reload, '\u{E72C}'))];
    #[cfg(windows)]
    v.push(Item::Tool(tool(Print, '\u{E749}')));
    v.extend([
        Item::Tool(tool(OpenFolder, '\u{E8DA}')),
        Item::Sep,
        Item::Tool(tool(Copy, '\u{E8C8}')),
        Item::Sep,
        Item::Tool(tool(ZoomOut, '\u{E71F}')),
        Item::Tool(tool(ZoomIn, '\u{E8A3}')),
        Item::Tool(tool(ZoomReset, '\u{E71E}')),
        toggle(FitWidth, '\u{E9A6}'),
        Item::Sep,
        Item::Tool(tool(Previous, '\u{E76B}')),
        Item::Tool(tool(Next, '\u{E76C}')),
        Item::Sep,
        toggle(WordWrap, '\u{E751}'),
        toggle(FullScreen, '\u{E740}'),
    ]);
    v
}

pub fn menu_tree() -> Vec<(&'static str, Vec<M>)> {
    use rt_core::menu::M::*;
    let mut langs = vec![Item(UiLanguage(0)), Sep];
    langs.extend((1..=Lang::ALL.len()).map(|i| Item(UiLanguage(i as u8))));
    let mut file = vec![Item(Open), Item(Reload), Item(OpenFolder), Sep];
    #[cfg(windows)]
    file.extend([Item(Print), Sep]);
    #[cfg(windows)]
    file.extend([Sub("Windows &Integration", vec![Item(ExplorerMenu), Item(DefaultViewer), Sep, Item(Autostart)]), Sep]);
    #[cfg(not(windows))]
    file.extend([Item(Autostart), Sep]);
    file.extend([Item(Close), Item(Exit)]);
    vec![
        ("&File", file),
        ("&Edit", vec![Item(Copy), Item(CopyPlain), Sep, Item(SelectAll)]),
        (
            "&View",
            vec![
                Item(ZoomIn),
                Item(ZoomOut),
                Item(ZoomReset),
                Item(FitWidth),
                Sep,
                Item(Previous),
                Item(Next),
                Sep,
                Item(WordWrap),
                Item(FullScreen),
                Item(Toolbar),
                Sep,
                Sub("T&heme", vec![Item(Theme(0)), Item(Theme(1)), Item(Theme(2))]),
                Sub("Page &Colors", PageMode::ALL.into_iter().map(|m| Item(Pages(m))).collect()),
                Item(RemoteImages),
                Item(ExpandDate),
                Sub("Display &Language", langs),
            ],
        ),
        ("&Help", vec![Item(Shortcuts), Item(CheckUpdates), Sep, Item(About)]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords() {
        assert_eq!(lookup(true, false, false, "o"), Some(Open));
        assert_eq!(lookup(true, false, false, "="), Some(ZoomIn));
        assert_eq!(lookup(true, false, false, "+"), Some(ZoomIn));
        assert_eq!(lookup(true, false, false, "-"), Some(ZoomOut));
        assert_eq!(lookup(false, false, false, "f5"), Some(Reload));
        assert_eq!(lookup(false, false, true, "z"), Some(WordWrap));
        assert_eq!(lookup(false, false, false, "o"), None);
        assert_eq!(lookup(true, false, false, "c"), Some(Copy));
        assert_eq!(lookup(true, true, false, "c"), Some(CopyPlain));
        assert_eq!(lookup(true, false, false, "a"), Some(SelectAll));
        assert_eq!(lookup(false, false, false, "c"), None);
    }

    /// The toolbar in both themes, with a tip, in `target/screens`: `-- --ignored toolbar_picture`.
    #[test]
    #[ignore]
    fn toolbar_picture() {
        use rt_gfx::gfx::{Color, Gfx, Rect};
        use rt_ui::toolbar::{height, Look, Style, Toolbar};
        let Ok(mut g) = Gfx::new() else { return };
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screens");
        std::fs::create_dir_all(&dir).unwrap();
        for (dark, c) in [(false, Color::rgb(0xF0F0F0)), (true, Color::rgb(0x252526))] {
            let th = crate::ui::theme::Theme::new(dark);
            let st = Style {
                dark,
                bg: c,
                text: th.text,
                dim: th.dim,
                border: th.border,
                hover: if dark { Color::rgba(0xFFFFFF, 0x24) } else { Color::rgba(0x000000, 0x16) },
                accent: Color::rgb(if dark { 0x4CC2FF } else { 0x0067C0 }),
            };
            g.resize(640, 80);
            g.fill_rect(Rect::new(0.0, 0.0, 640.0, 80.0), th.bg);
            let items = toolbar(&|c| c != CopyPlain && c != Copy, &|c| c == FitWidth);
            let bar = Toolbar::place(&mut g, items, Rect::new(0.0, 0.0, 640.0, height(Look::Small, 1.0)), Look::Small, 1.0);
            bar.draw(&mut g, &st, 1.0, Some(Next));
            bar.draw_tip(&mut g, Rect::new(0.0, 0.0, 640.0, 80.0), &st, 1.0, Some(Next));
            g.pix.save_png(dir.join(format!("rview-toolbar-{}.png", if dark { "dark" } else { "light" }))).unwrap();
        }
    }
}
