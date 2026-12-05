//! User preferences in `settings.ini`. Missing or invalid values fall back
//! to defaults.

use crate::i18n::Lang;
use crate::storage::Store;
use rt_ui::columns::Widths;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Settings {
    /// 0 follows the system, 1 light, 2 dark.
    pub theme: u8,
    /// Interface language; None follows the system.
    pub language: Option<Lang>,
    /// Window size (logical pixels) and maximized state.
    pub window: Option<(f64, f64, bool)>,
    /// The sidebar shows only the icons.
    pub sidebar_collapsed: bool,
    /// The page shown (its `id`, see `pages`).
    pub page: String,
    /// The boxes ticked or not unlike their default in the cleaner: (target id, ticked).
    pub ticks: Vec<(String, bool)>,
    /// Where Custom Clean looks for duplicates and large files (empty: the user's folder).
    pub custom_folder: String,
    /// The widths the user gave the columns of the cleaner's list.
    pub clean_columns: Widths,
    /// The widths the user gave the columns of the other pages, by page (`procs.name`…).
    pub columns: Widths,
}

impl Settings {
    pub fn load(s: &Store) -> Settings {
        Settings {
            theme: match s.get("theme") {
                Some("light") => 1,
                Some("dark") => 2,
                _ => 0,
            },
            language: s.get("language").and_then(Lang::from_tag),
            window: s.get("window").and_then(|v| {
                let mut it = v.split(',');
                let w: f64 = it.next()?.trim().parse().ok()?;
                let h: f64 = it.next()?.trim().parse().ok()?;
                let max = it.next() == Some("max");
                (w >= 200.0 && h >= 150.0 && w < 20000.0 && h < 20000.0).then_some((w, h, max))
            }),
            sidebar_collapsed: s.get("sidebar") == Some("collapsed"),
            page: s.get("page").unwrap_or("").to_string(),
            custom_folder: s.get("custom_folder").unwrap_or("").to_string(),
            clean_columns: Widths::parse(s.get("clean_columns").unwrap_or("")),
            columns: Widths::parse(s.get("columns").unwrap_or("")),
            // `ticks=chrome.cache:0,win.thumbs:1`
            ticks: s
                .get("ticks")
                .unwrap_or("")
                .split(',')
                .filter_map(|t| {
                    let (id, on) = t.trim().rsplit_once(':')?;
                    let on = match on {
                        "1" => true,
                        "0" => false,
                        _ => return None,
                    };
                    (!id.is_empty()).then(|| (id.to_string(), on))
                })
                .collect(),
        }
    }

    pub fn to_store(&self) -> Store {
        let mut s = Store::default();
        s.set("theme", ["system", "light", "dark"][self.theme.min(2) as usize]);
        s.set("language", self.language.map_or("", |l| l.tag()));
        if let Some((w, h, max)) = self.window {
            s.set("window", format!("{w:.0},{h:.0},{}", if max { "max" } else { "normal" }));
        }
        s.set("sidebar", if self.sidebar_collapsed { "collapsed" } else { "open" });
        s.set("page", self.page.as_str());
        s.set("custom_folder", self.custom_folder.as_str());
        s.set("clean_columns", self.clean_columns.to_text());
        s.set("columns", self.columns.to_text());
        s.set("ticks", self.ticks.iter().map(|(id, on)| format!("{id}:{}", u8::from(*on))).collect::<Vec<_>>().join(","));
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
            language: Some(Lang::PtPT),
            window: Some((900.0, 700.0, true)),
            sidebar_collapsed: true,
            page: "clean".into(),
            ticks: vec![("chrome.cache".into(), false), ("win.thumbs".into(), true)],
            custom_folder: "D:\\Fotos".into(),
            clean_columns: Widths::parse("size:120"),
            columns: Widths::parse("procs.name:300,startup.place:150"),
        };
        assert_eq!(Settings::load(&Store::parse(&s.to_store().serialize("rcare"))), s);
        let bad = Settings::load(&Store::parse("theme=??\nwindow=abc\nlanguage=xx-YY\nticks=a:2,:1,b\nsidebar=wide\n"));
        assert_eq!(bad, Settings::default());
    }
}
