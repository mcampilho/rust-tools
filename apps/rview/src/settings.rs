//! User preferences in `settings.ini`. Missing or invalid values fall back
//! to defaults.

use crate::i18n::Lang;
use crate::storage::Store;

/// How the pages of a document are coloured, whatever the theme of the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PageMode {
    /// Dark in the dark theme, unless the document has pictures (they keep their colours on a light page).
    #[default]
    Auto,
    /// Always a dark page.
    Dark,
    /// Always a light page.
    Light,
}

impl PageMode {
    pub const ALL: [PageMode; 3] = [PageMode::Auto, PageMode::Dark, PageMode::Light];

    pub fn tag(self) -> &'static str {
        match self {
            PageMode::Auto => "auto",
            PageMode::Dark => "dark",
            PageMode::Light => "light",
        }
    }

    pub fn from_tag(s: &str) -> Option<PageMode> {
        PageMode::ALL.into_iter().find(|m| m.tag() == s)
    }

    /// Whether the pages are dark, given the theme of the window and whether the document has pictures
    /// (`None`: not known yet, taken as having none).
    pub fn dark(self, theme_dark: bool, graphics: Option<bool>) -> bool {
        match self {
            PageMode::Dark => true,
            PageMode::Light => false,
            PageMode::Auto => theme_dark && !graphics.unwrap_or(false),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// 0 follows Windows, 1 light, 2 dark.
    pub theme: u8,
    /// Interface language; None follows Windows.
    pub language: Option<Lang>,
    /// Word wrap for text files.
    pub wrap: bool,
    /// The bar of quick buttons under the menus (View › Toolbar).
    pub toolbar: bool,
    /// Dark or light pages (View › Page Colours).
    pub page_mode: PageMode,
    /// Download the images of Markdown and HTML documents that are on the Internet (off: nothing is fetched).
    pub remote_images: bool,
    /// Write the current date in place of `$(date)` in Markdown (off: shown as written).
    pub expand_date: bool,
    /// Last folder used in the Open dialog.
    pub last_dir: String,
    /// Window size (logical pixels) and maximized state.
    pub window: Option<(f64, f64, bool)>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            theme: 0,
            language: None,
            wrap: true,
            toolbar: true,
            page_mode: PageMode::Auto,
            remote_images: false,
            expand_date: false,
            last_dir: String::new(),
            window: None,
        }
    }
}

impl Settings {
    pub fn load(s: &Store) -> Settings {
        let d = Settings::default();
        Settings {
            theme: match s.get("theme") {
                Some("light") => 1,
                Some("dark") => 2,
                _ => 0,
            },
            language: s.get("language").and_then(Lang::from_tag),
            wrap: s.get("wrap").map_or(d.wrap, |v| v != "0"),
            toolbar: s.get("toolbar").map_or(d.toolbar, |v| v != "0"),
            // Before `page_mode` there was `dark_pages=0`: light pages in the dark theme.
            page_mode: s.get("page_mode").and_then(PageMode::from_tag).unwrap_or(if s.get("dark_pages") == Some("0") {
                PageMode::Light
            } else {
                d.page_mode
            }),
            // These two are off unless the file says "1".
            remote_images: s.get("remote_images") == Some("1"),
            expand_date: s.get("expand_date") == Some("1"),
            last_dir: s.get("last_dir").unwrap_or("").to_string(),
            window: s.get("window").and_then(|v| {
                let mut it = v.split(',');
                let w: f64 = it.next()?.trim().parse().ok()?;
                let h: f64 = it.next()?.trim().parse().ok()?;
                let max = it.next() == Some("max");
                (w >= 200.0 && h >= 150.0 && w < 20000.0 && h < 20000.0).then_some((w, h, max))
            }),
        }
    }

    pub fn to_store(&self) -> Store {
        let mut s = Store::default();
        s.set("theme", ["system", "light", "dark"][self.theme.min(2) as usize]);
        s.set("language", self.language.map_or("", |l| l.tag()));
        s.set("wrap", if self.wrap { "1" } else { "0" });
        s.set("toolbar", if self.toolbar { "1" } else { "0" });
        s.set("page_mode", self.page_mode.tag());
        s.set("remote_images", if self.remote_images { "1" } else { "0" });
        s.set("expand_date", if self.expand_date { "1" } else { "0" });
        s.set("last_dir", self.last_dir.clone());
        if let Some((w, h, max)) = self.window {
            s.set("window", format!("{w:.0},{h:.0},{}", if max { "max" } else { "normal" }));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_bad_values() {
        let s = Settings {
            theme: 2,
            language: Some(Lang::JaJP),
            wrap: false,
            toolbar: false,
            page_mode: PageMode::Light,
            remote_images: true,
            expand_date: true,
            last_dir: "C:\\docs".into(),
            window: Some((900.0, 700.0, true)),
        };
        assert_eq!(Settings::load(&Store::parse(&s.to_store().serialize("rview"))), s);
        let bad = Settings::load(&Store::parse("theme=??\nwindow=abc\nlanguage=xx-YY\n"));
        assert_eq!(bad, Settings::default());
    }

    #[test]
    fn page_mode_follows_the_old_option() {
        let load = |t: &str| Settings::load(&Store::parse(t)).page_mode;
        assert_eq!(load(""), PageMode::Auto);
        assert_eq!(load("dark_pages=1\n"), PageMode::Auto);
        assert_eq!(load("dark_pages=0\n"), PageMode::Light);
        assert_eq!(load("page_mode=dark\ndark_pages=0\n"), PageMode::Dark);
        assert_eq!(load("page_mode=??\n"), PageMode::Auto);
    }

    #[test]
    fn page_mode_decides_the_page_colour() {
        use PageMode::*;
        assert!(Auto.dark(true, Some(false)) && Auto.dark(true, None));
        assert!(!Auto.dark(true, Some(true)) && !Auto.dark(false, Some(false)));
        assert!(Dark.dark(false, Some(true)) && Dark.dark(true, Some(true)));
        assert!(!Light.dark(true, Some(false)) && !Light.dark(false, None));
    }
}
