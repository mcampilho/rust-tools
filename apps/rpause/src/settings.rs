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
    /// The programs ticked last (executables' names, lower case): ticked
    /// again when they run.
    pub ticks: Vec<String>,
    /// Programs without a window, of no known kind, are listed.
    pub show_background: bool,
    /// The desktop's shell (Explorer) is listed.
    pub show_shell: bool,
    /// The services of Windows are not listed (they are by default).
    pub hide_services: bool,
    /// The widths the user gave the columns of the list.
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
            ticks: s.get("ticks").unwrap_or("").split('|').map(|t| t.trim().to_lowercase()).filter(|t| !t.is_empty()).collect(),
            show_background: s.get("background") == Some("1"),
            show_shell: s.get("shell") == Some("1"),
            hide_services: s.get("services") == Some("0"),
            columns: Widths::parse(s.get("columns").unwrap_or("")),
        }
    }

    pub fn to_store(&self) -> Store {
        let mut s = Store::default();
        s.set("theme", ["system", "light", "dark"][self.theme.min(2) as usize]);
        s.set("language", self.language.map_or("", |l| l.tag()));
        if let Some((w, h, max)) = self.window {
            s.set("window", format!("{w:.0},{h:.0},{}", if max { "max" } else { "normal" }));
        }
        s.set("ticks", self.ticks.join("|"));
        s.set("background", if self.show_background { "1" } else { "0" });
        s.set("shell", if self.show_shell { "1" } else { "0" });
        s.set("services", if self.hide_services { "0" } else { "1" });
        s.set("columns", self.columns.to_text());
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
            ticks: vec!["chrome.exe".into(), "code - insiders.exe".into()],
            show_background: true,
            show_shell: false,
            hide_services: true,
            columns: Widths::parse("state:300"),
        };
        assert_eq!(Settings::load(&Store::parse(&s.to_store().serialize("rpause"))), s);
        let bad = Settings::load(&Store::parse("theme=??\nwindow=abc\nlanguage=xx-YY\nticks=||\nbackground=yes\n"));
        assert_eq!(bad, Settings::default());
    }
}
