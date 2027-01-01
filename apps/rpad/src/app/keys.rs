//! Keyboard shortcuts: the ones built in, changed by the user's `shortcuts.txt` (`Ctrl+K = DeleteLine`). The table belongs
//! to the window's thread, where the menus, the palette and the keyboard look things up.

use super::commands::{self, Chord, Command};
use crate::i18n::tf;
use std::cell::RefCell;
use std::rc::Rc;

pub const SHORTCUTS_FILE: &str = "shortcuts.txt";

pub struct Binding {
    /// As menus show it, e.g. `Ctrl+K`.
    pub keys: &'static str,
    pub chord: Chord,
    pub command: Command,
}

thread_local! {
    static TABLE: RefCell<Rc<Vec<Binding>>> = RefCell::new(Rc::new(defaults()));
    /// The names of the saved macros, in the order of their file (`Command::MacroSaved`).
    static MACROS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn defaults() -> Vec<Binding> {
    commands::BINDINGS.iter().map(|&(keys, command)| Binding { keys, chord: Chord::parse(keys), command }).collect()
}

/// The shortcuts in use. The first one of a command is the one menus show.
pub fn bindings() -> Rc<Vec<Binding>> {
    TABLE.with(|t| t.borrow().clone())
}

pub fn macro_names() -> Vec<String> {
    MACROS.with(|m| m.borrow().clone())
}

pub fn macro_name(i: u8) -> String {
    MACROS.with(|m| m.borrow().get(i as usize).cloned().unwrap_or_default())
}

/// Takes the names of the saved macros and the user's shortcuts. Returns what is wrong with them, a line each.
pub fn install(macros: Vec<String>, text: Option<&str>) -> Vec<String> {
    MACROS.with(|m| *m.borrow_mut() = macros);
    let (table, problems) = parse(text.unwrap_or(""));
    TABLE.with(|t| *t.borrow_mut() = Rc::new(table));
    problems
}

/// Text that lives as long as the program, as the menus want it. The same text is kept once.
fn keep(s: String) -> &'static str {
    thread_local! {
        static KEPT: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    }
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if let Some(old) = k.iter().find(|x| **x == s) {
            return *old;
        }
        let new: &'static str = Box::leak(s.into_boxed_str());
        k.push(new);
        new
    })
}

/// The keys that have a name: as written, and as [`Chord`] keeps them.
const NAMED: &[(&str, &str)] = &[
    ("Space", "space"),
    ("Enter", "enter"),
    ("Tab", "tab"),
    ("Backspace", "backspace"),
    ("Delete", "delete"),
    ("Del", "delete"),
    ("Insert", "insert"),
    ("Ins", "insert"),
    ("Left", "left"),
    ("Right", "right"),
    ("Up", "up"),
    ("Down", "down"),
    ("Home", "home"),
    ("End", "end"),
    ("PageUp", "pageup"),
    ("PgUp", "pageup"),
    ("PageDown", "pagedown"),
    ("PgDn", "pagedown"),
    ("Escape", "escape"),
];

/// Reads `Ctrl+Shift+K`. None when it is no key, or one that has to keep its own use (a letter alone, the arrows...).
pub fn read_chord(s: &str) -> Option<Chord> {
    let c = read_chord_any(s)?;
    let function = c.key.len() > 1 && c.key.strip_prefix('f').is_some_and(|n| n.parse::<u8>().is_ok());
    let free = function || c.key == "insert" || (c.shift && c.key == "delete");
    // F10 opens the menus.
    (c.key != "escape" && c.key != "f10" && (c.ctrl || c.alt || free)).then_some(c)
}

/// Reads any key, with or without Ctrl, Alt and Shift.
pub fn read_chord_any(s: &str) -> Option<Chord> {
    let mut c = Chord { ctrl: false, shift: false, alt: false, key: String::new() };
    let s = s.trim();
    // The last `+` may be the key itself.
    let (mods, key) = match s.strip_suffix('+') {
        Some(m) if m.is_empty() || m.ends_with('+') => (m, "+"),
        Some(_) => return None,
        None => s.rsplit_once('+').map_or(("", s), |(m, k)| (m, k)),
    };
    for m in mods.split('+').map(str::trim).filter(|m| !m.is_empty()) {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => c.ctrl = true,
            "shift" => c.shift = true,
            "alt" => c.alt = true,
            _ => return None,
        }
    }
    let key = key.trim();
    let function = key.strip_prefix(['F', 'f']).and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n));
    c.key = if let Some(n) = function {
        format!("f{n}")
    } else if let Some((_, k)) = NAMED.iter().find(|(n, _)| n.eq_ignore_ascii_case(key)) {
        k.to_string()
    } else if key.chars().count() == 1 {
        key.to_lowercase()
    } else {
        return None;
    };
    Some(c)
}

/// The chord as menus show it.
pub fn chord_text(c: &Chord) -> String {
    let key = NAMED.iter().find(|(_, k)| *k == c.key).map_or_else(|| c.key.to_uppercase(), |(n, _)| n.to_string());
    format!("{}{}{}{key}", if c.ctrl { "Ctrl+" } else { "" }, if c.alt { "Alt+" } else { "" }, if c.shift { "Shift+" } else { "" })
}

/// The built-in shortcuts with the user's lines over them, and the lines that could not be used.
pub fn parse(text: &str) -> (Vec<Binding>, Vec<String>) {
    let all = Command::all();
    let mut table = defaults();
    let mut mine: Vec<Binding> = Vec::new();
    let mut seen: Vec<Chord> = Vec::new();
    let mut problems = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut bad = |msg: &str, what: &str| problems.push(tf(msg, &[&(i + 1).to_string(), what]));
        let Some((keys, name)) = line.rsplit_once('=').map(|(k, n)| (k.trim(), n.trim())) else {
            bad("Line {}: \"{}\" is not \"keys = command\"", line);
            continue;
        };
        let Some(chord) = read_chord(keys) else {
            bad("Line {}: \"{}\" cannot be a shortcut", keys);
            continue;
        };
        let command = all.iter().find(|c| c.id().eq_ignore_ascii_case(name));
        if !name.is_empty() && command.is_none() {
            bad("Line {}: there is no command \"{}\"", name);
            continue;
        }
        if seen.contains(&chord) {
            bad("Line {}: {} was already set above; this line counts", keys);
        }
        table.retain(|b| b.chord != chord);
        mine.retain(|b| b.chord != chord);
        if let Some(&command) = command {
            mine.push(Binding { keys: keep(chord_text(&chord)), chord: chord.clone(), command });
        }
        seen.push(chord);
    }
    // The user's come first: they are the ones shown.
    mine.append(&mut table);
    (mine, problems)
}

/// What a new file says: how it works, and every command with the keys it has.
pub fn template() -> String {
    let mut s = String::from(
        "# Keyboard shortcuts of rpad, one per line:  keys = command\n\
         # They work as soon as this file is saved. What is not here stays as it was.\n\
         #\n\
         #   Ctrl+K = DeleteLine       these keys now do this\n\
         #   Ctrl+D =                  these keys do nothing\n\
         #   Ctrl+Alt+1 = Macro.Name   plays the saved macro called Name\n\
         #\n\
         # Keys: Ctrl, Alt and Shift with a letter, digit or sign, F1 to F12 (not F10), Space, Enter, Tab, Backspace,\n\
         # Delete, Insert, Left, Right, Up, Down, Home, End, PageUp or PageDown.\n\
         # Alt with the letter underlined in a menu opens that menu instead.\n\n\n\
         # The commands, and the keys they have when this file says nothing:\n#\n",
    );
    for c in Command::all().into_iter().filter(|c| !matches!(c, Command::MacroSaved(_))) {
        let keys: Vec<&str> = commands::BINDINGS.iter().filter(|b| b.1 == c).map(|b| b.0).collect();
        s.push_str(format!("#   {:<32}{}", c.id(), keys.join(", ")).trim_end());
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(text: &str, keys: &str) -> Option<Command> {
        let c = read_chord(keys).expect(keys);
        parse(text).0.iter().find(|b| b.chord == c).map(|b| b.command)
    }

    #[test]
    fn the_file_changes_the_defaults() {
        let t = "# a comment\nctrl+k = deleteline\nCtrl+D =\nCtrl+= = Save\nF7=MacroPlay\n Shift + Alt + PgUp = LineEnding.LF\n";
        assert!(parse(t).1.is_empty(), "{:?}", parse(t).1);
        assert_eq!(with(t, "Ctrl+K"), Some(Command::DeleteLine));
        assert_eq!(with(t, "Ctrl+D"), None);
        assert_eq!(with(t, "Ctrl+="), Some(Command::Save));
        assert_eq!(with(t, "F7"), Some(Command::MacroPlay));
        assert_eq!(with(t, "Alt+Shift+PageUp"), Some(Command::SetEol(1)));
        assert_eq!(with(t, "Ctrl+Shift+K"), Some(Command::DeleteLine), "the built-in one stays");
        let (table, _) = parse(t);
        assert_eq!(table.iter().find(|b| b.command == Command::DeleteLine).map(|b| b.keys), Some("Ctrl+K"), "the user's is shown");
    }

    #[test]
    fn lines_that_cannot_be_used_are_told() {
        let (table, p) =
            parse("nonsense\nCtrl+Foo = Save\nA = Save\nCtrl+K = Nothing\nCtrl+K = Save\nCtrl+K = Open\nEscape = Save\nUp = Save");
        assert_eq!(p.len(), 7, "{p:#?}");
        for (i, n) in [1, 2, 3, 4, 6, 7, 8].into_iter().enumerate() {
            assert!(p[i].contains(&n.to_string()), "{}", p[i]);
        }
        assert_eq!(table[0].command, Command::Open, "the last line wins");
    }

    #[test]
    fn chords_read_as_they_are_shown() {
        for b in defaults() {
            let c = read_chord(b.keys).unwrap_or_else(|| panic!("{}", b.keys));
            assert_eq!(c, b.chord, "{}", b.keys);
            assert_eq!(read_chord(&chord_text(&c)), Some(c));
        }
        assert_eq!(chord_text(&read_chord("shift+ctrl+pgdn").unwrap()), "Ctrl+Shift+PageDown");
        assert!(read_chord("Ctrl+").is_none() && read_chord("").is_none() && read_chord("Shift+a").is_none());
    }

    #[test]
    fn every_command_has_its_own_name_and_the_template_has_no_mistakes() {
        install(vec!["My macro".into()], None);
        let all = Command::all();
        let mut ids: Vec<String> = all.iter().map(|c| c.id().to_lowercase()).collect();
        ids.sort();
        let n = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), n, "two commands with the same name");
        assert!(ids.iter().all(|i| !i.contains('=') && !i.contains('(')), "{ids:?}");
        assert!(ids.contains(&"macro.my macro".to_string()));
        for (k, c) in commands::BINDINGS {
            assert!(all.contains(c), "{k}");
        }
        let (table, problems) = parse(&template());
        assert!(problems.is_empty() && table.len() == commands::BINDINGS.len());
        install(Vec::new(), None);
    }
}
