//! User preferences in `settings.ini`. Missing or invalid values fall back
//! to defaults.

use crate::i18n::Lang;
use crate::storage::Store;

/// The pause between the steps of a sequence by default, in ms.
pub const DEFAULT_DELAY: u32 = 20;
/// The longest pause between steps, in ms.
pub const MAX_DELAY: u32 = 1000;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// 0 follows the system, 1 light, 2 dark.
    pub theme: u8,
    /// Interface language; None follows the system.
    pub language: Option<Lang>,
    /// Window size (logical pixels) and maximized state.
    pub window: Option<(f64, f64, bool)>,
    /// The pause between the steps of every sequence, in ms.
    pub delay: u32,
    /// No macro starts (File › Pause Macros).
    pub paused: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: 0, language: None, window: None, delay: DEFAULT_DELAY, paused: false }
    }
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
            delay: s.get("delay").and_then(|v| v.trim().parse().ok()).filter(|&d| d <= MAX_DELAY).unwrap_or(DEFAULT_DELAY),
            paused: s.get("paused") == Some("1"),
        }
    }

    pub fn to_store(&self) -> Store {
        let mut s = Store::default();
        s.set("theme", ["system", "light", "dark"][self.theme.min(2) as usize]);
        s.set("language", self.language.map_or("", |l| l.tag()));
        if let Some((w, h, max)) = self.window {
            s.set("window", format!("{w:.0},{h:.0},{}", if max { "max" } else { "normal" }));
        }
        s.set("delay", self.delay.to_string());
        s.set("paused", if self.paused { "1" } else { "0" });
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_bad_values() {
        let s = Settings { theme: 2, language: Some(Lang::PtPT), window: Some((900.0, 700.0, true)), delay: 50, paused: true };
        assert_eq!(Settings::load(&Store::parse(&s.to_store().serialize("rkeys"))), s);
        let bad = Settings::load(&Store::parse("theme=??\nwindow=abc\nlanguage=xx-YY\ndelay=99999\npaused=yes\n"));
        assert_eq!(bad, Settings::default());
    }
}
