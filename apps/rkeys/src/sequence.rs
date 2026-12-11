//! The sequences of macros, written as text:
//!
//! ```text
//! CTRL+H amanha TAB amanhã ENTER
//! ```
//!
//! - Key names in capitals are keys: `TAB`, `ENTER`, `F5`, `ESC`, `HOME`,
//!   `SPACE`, `UP`… (see [`NAMES`]).
//! - Combinations join keys with `+`: `CTRL+H`, `CTRL+SHIFT+S`, `ALT+F4`,
//!   `WIN+D` (the modifiers and the key after them in any case).
//! - Anything else is text, typed as it is: words in a row keep the spaces
//!   between them (`bom dia TAB` types "bom dia").
//! - Text in double quotes is exact: `"TAB"` types the word, `" olá "` keeps
//!   its spaces; `\"` and `\\` inside quotes are a quote and a backslash.
//! - `WAIT 300` waits 300 ms.
//! - `<phrases 1>` types the next line of the list `phrases 1` (a file in
//!   the lists folder, see [`crate::lists`]); `<?phrases 1>` a line at random.
//!
//! [`plan`] turns the steps into what is sent: keys down and up, text as
//! characters (whatever the keyboard layout) and pauses.

/// The modifiers of a combination.
pub const CTRL: u8 = 1;
pub const SHIFT: u8 = 2;
pub const ALT: u8 = 4;
pub const WIN: u8 = 8;

/// The longest pause `WAIT` takes, in ms.
pub const MAX_WAIT: u32 = 60_000;

/// A key of a step: a virtual key, or a character found on the keyboard
/// when it is sent (`CTRL+H`, `CTRL+-`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Vk(u16),
    Char(char),
}

/// One step of a sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Text typed as it is.
    Text(String),
    /// A key pressed with the modifiers (`CTRL`…) held.
    Press { mods: u8, key: Key },
    /// A pause, in ms.
    Wait(u32),
    /// A line of a list, typed as text: the next one, or one at random.
    List { name: String, random: bool },
}

/// Characters a list's name cannot have: it is a file's name.
const NOT_IN_NAMES: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// Why a sequence cannot be read, and where (a character offset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub at: usize,
    pub kind: ErrorKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A combination with a key that has no name (`CTRL+XYZ`).
    UnknownKey(String),
    /// A quote that is not closed.
    Unclosed,
    /// `WAIT` without a number of ms, or with too many.
    WaitNumber,
    /// `<` without its `>`.
    UnclosedList,
    /// A list's name that is empty or cannot be a file's name.
    ListName(String),
}

impl Error {
    /// What is wrong, in the language of the interface.
    pub fn message(&self) -> String {
        use crate::i18n::{tf, tr};
        match &self.kind {
            ErrorKind::UnknownKey(k) => tf("Unknown key: {}", &[k]),
            ErrorKind::Unclosed => tr("A quote is not closed."),
            ErrorKind::WaitNumber => tf("WAIT needs a number of milliseconds, up to {}.", &[&MAX_WAIT.to_string()]),
            ErrorKind::UnclosedList => tr("A list's name has no closing >."),
            ErrorKind::ListName(n) => tf("Not a list's name: <{}>", &[n]),
        }
    }
}

/// The keys that have names, and their virtual keys (the first name of each
/// is the one shown).
pub const NAMES: &[(&str, u16)] = &[
    ("ENTER", 0x0D),
    ("RETURN", 0x0D),
    ("TAB", 0x09),
    ("ESC", 0x1B),
    ("ESCAPE", 0x1B),
    ("SPACE", 0x20),
    ("BACKSPACE", 0x08),
    ("BKSP", 0x08),
    ("DELETE", 0x2E),
    ("DEL", 0x2E),
    ("INSERT", 0x2D),
    ("INS", 0x2D),
    ("HOME", 0x24),
    ("END", 0x23),
    ("PGUP", 0x21),
    ("PAGEUP", 0x21),
    ("PGDN", 0x22),
    ("PAGEDOWN", 0x22),
    ("UP", 0x26),
    ("DOWN", 0x28),
    ("LEFT", 0x25),
    ("RIGHT", 0x27),
    ("CAPSLOCK", 0x14),
    ("NUMLOCK", 0x90),
    ("SCROLLLOCK", 0x91),
    ("SCRLK", 0x91),
    ("PRTSCN", 0x2C),
    ("PRINTSCREEN", 0x2C),
    ("PAUSE", 0x13),
    ("MENU", 0x5D),
    ("APPS", 0x5D),
];

/// The modifiers, and the key each one is alone.
const MODIFIERS: &[(&str, u8, u16)] =
    &[("CTRL", CTRL, 0xA2), ("CONTROL", CTRL, 0xA2), ("SHIFT", SHIFT, 0xA0), ("ALT", ALT, 0xA4), ("WIN", WIN, 0x5B)];

/// A key by its name: F1–F24 and [`NAMES`]; `any_case` for the key of a
/// combination.
fn named(word: &str, any_case: bool) -> Option<u16> {
    let upper = word.to_ascii_uppercase();
    if !any_case && upper != word {
        return None;
    }
    if let Some(n) = upper.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    NAMES.iter().find(|(n, _)| *n == upper).map(|&(_, vk)| vk)
}

fn modifier(word: &str, any_case: bool) -> Option<(u8, u16)> {
    let upper = word.to_ascii_uppercase();
    if !any_case && upper != word {
        return None;
    }
    MODIFIERS.iter().find(|(n, ..)| *n == upper).map(|&(_, m, vk)| (m, vk))
}

/// A word read as a key or a combination: None when it is text.
fn press(word: &str) -> Result<Option<Step>, ErrorKind> {
    if let Some(vk) = named(word, false) {
        return Ok(Some(Step::Press { mods: 0, key: Key::Vk(vk) }));
    }
    if let Some((_, vk)) = modifier(word, false) {
        return Ok(Some(Step::Press { mods: 0, key: Key::Vk(vk) }));
    }
    let mut mods = 0;
    let mut rest = word;
    while let Some(i) = rest.find('+') {
        let (head, tail) = (&rest[..i], &rest[i + 1..]);
        match modifier(head, true) {
            Some((m, _)) if !tail.is_empty() => {
                mods |= m;
                rest = tail;
            }
            _ => break,
        }
    }
    if mods == 0 {
        return Ok(None);
    }
    if let Some(vk) = named(rest, true) {
        return Ok(Some(Step::Press { mods, key: Key::Vk(vk) }));
    }
    if let Some((_, vk)) = modifier(rest, true) {
        return Ok(Some(Step::Press { mods, key: Key::Vk(vk) }));
    }
    let mut chars = rest.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Ok(Some(Step::Press { mods, key: Key::Char(c) })),
        _ => Err(ErrorKind::UnknownKey(rest.to_string())),
    }
}

/// Reads a sequence.
pub fn parse(text: &str) -> Result<Vec<Step>, Error> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut steps: Vec<Step> = Vec::new();
    let mut i = 0;
    // The last step is text of words (not quoted), which the next word joins.
    let mut words = false;
    while i < chars.len() {
        let gap_from = i;
        while i < chars.len() && chars[i].1.is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let gap = &text[chars[gap_from].0..chars[i].0];
        let start = i;
        if chars[i].1 == '"' {
            let mut s = String::new();
            i += 1;
            let mut closed = false;
            while i < chars.len() {
                match chars[i].1 {
                    '"' => {
                        closed = true;
                        i += 1;
                        break;
                    }
                    '\\' if matches!(chars.get(i + 1), Some((_, '"' | '\\'))) => {
                        s.push(chars[i + 1].1);
                        i += 2;
                    }
                    c => {
                        s.push(c);
                        i += 1;
                    }
                }
            }
            if !closed {
                return Err(Error { at: start, kind: ErrorKind::Unclosed });
            }
            push_text(&mut steps, s);
            words = false;
            continue;
        }
        if chars[i].1 == '<' {
            let Some(close) = (i + 1..chars.len()).find(|&j| chars[j].1 == '>') else {
                return Err(Error { at: start, kind: ErrorKind::UnclosedList });
            };
            let inside = &text[chars[i + 1].0..chars[close].0];
            let (random, name) = match inside.strip_prefix('?') {
                Some(n) => (true, n.trim()),
                None => (false, inside.trim()),
            };
            if name.is_empty() || name.contains(NOT_IN_NAMES) || name.chars().any(char::is_control) || name.ends_with('.') {
                return Err(Error { at: start, kind: ErrorKind::ListName(inside.to_string()) });
            }
            // A list among words keeps the spaces around it, as words do.
            if words {
                push_text(&mut steps, gap.to_string());
            }
            steps.push(Step::List { name: name.to_string(), random });
            words = true;
            i = close + 1;
            continue;
        }
        while i < chars.len() && !chars[i].1.is_whitespace() {
            i += 1;
        }
        let end = chars.get(i).map_or(text.len(), |c| c.0);
        let word = &text[chars[start].0..end];
        if word == "WAIT" {
            // The number after it.
            let mut j = i;
            while j < chars.len() && chars[j].1.is_whitespace() {
                j += 1;
            }
            let from = j;
            while j < chars.len() && !chars[j].1.is_whitespace() {
                j += 1;
            }
            let number = &text[chars.get(from).map_or(text.len(), |c| c.0)..chars.get(j).map_or(text.len(), |c| c.0)];
            match number.parse::<u32>() {
                Ok(ms) if ms <= MAX_WAIT => steps.push(Step::Wait(ms)),
                _ => return Err(Error { at: start, kind: ErrorKind::WaitNumber }),
            }
            i = j;
            words = false;
            continue;
        }
        match press(word) {
            Ok(Some(step)) => {
                steps.push(step);
                words = false;
            }
            Ok(None) => {
                let s = if words { format!("{gap}{word}") } else { word.to_string() };
                push_text(&mut steps, s);
                words = true;
            }
            Err(kind) => return Err(Error { at: start, kind }),
        }
    }
    Ok(steps)
}

/// Text after text is one step.
fn push_text(steps: &mut Vec<Step>, s: String) {
    if s.is_empty() {
        return;
    }
    match steps.last_mut() {
        Some(Step::Text(t)) => t.push_str(&s),
        _ => steps.push(Step::Text(s)),
    }
}

/// A key's name as shown: `Ctrl+H`, `Tab`, `F5`.
fn key_name(vk: u16) -> String {
    match vk {
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0xA0 => "Shift".into(),
        0xA2 => "Ctrl".into(),
        0xA4 => "Alt".into(),
        0x5B => "Win".into(),
        0x2C => "PrtScn".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0x14 => "CapsLock".into(),
        0x90 => "NumLock".into(),
        0x91 => "ScrollLock".into(),
        _ => match NAMES.iter().find(|&&(_, v)| v == vk) {
            Some((n, _)) => {
                let mut c = n.chars();
                c.next().map_or_else(String::new, |f| f.to_string() + &c.as_str().to_lowercase())
            }
            None => format!("{vk:#04x}"),
        },
    }
}

/// The steps as they will be done, for the editor: `Ctrl+H  “amanha”  Tab`.
pub fn describe(steps: &[Step]) -> String {
    steps
        .iter()
        .map(|s| match s {
            Step::Text(t) => format!("“{t}”"),
            Step::Wait(ms) => format!("{ms} ms"),
            Step::List { name, random } => format!("<{}{name}>", if *random { "?" } else { "" }),
            Step::Press { mods, key } => {
                let mut out = String::new();
                for (m, name) in [(CTRL, "Ctrl"), (SHIFT, "Shift"), (ALT, "Alt"), (WIN, "Win")] {
                    if mods & m != 0 {
                        out += name;
                        out.push('+');
                    }
                }
                match key {
                    Key::Vk(vk) => out += &key_name(*vk),
                    Key::Char(c) => out.extend(c.to_uppercase()),
                }
                out
            }
        })
        .collect::<Vec<_>>()
        .join("  ")
}

/// What is sent: a key down or up, or a UTF-16 unit of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    Key { vk: u16, down: bool },
    Unit(u16),
}

/// The sending of a sequence: what goes in one go, and the pauses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Send(Vec<Out>),
    Sleep(u32),
}

/// The virtual keys of the modifiers, in the order they go down.
const MOD_KEYS: [(u8, u16); 4] = [(CTRL, 0xA2), (SHIFT, 0xA0), (ALT, 0xA4), (WIN, 0x5B)];

/// What to send for `steps`, with `delay` ms between steps. `char_key`
/// finds the key of a character on the keyboard in use (its virtual key,
/// and 1 Shift, 2 Ctrl, 4 Alt). A step whose key is not on the keyboard is
/// left out.
///
/// Text is typed with the keys that type it, as a person would (Shift
/// included; `caps`: Caps Lock is on, so letters need the other case), and
/// only the characters the keyboard has no plain key for (Alt Gr, dead keys,
/// other alphabets) are sent as Unicode characters: many programs and games
/// read keys and drop those.
pub fn plan(steps: &[Step], delay: u32, caps: bool, char_key: &dyn Fn(char) -> Option<(u16, u8)>) -> Vec<Action> {
    let mut out = Vec::new();
    for (n, step) in steps.iter().enumerate() {
        if n > 0 && delay > 0 && !matches!(step, Step::Wait(_)) && !matches!(steps[n - 1], Step::Wait(_)) {
            out.push(Action::Sleep(delay));
        }
        match step {
            Step::Wait(ms) => out.push(Action::Sleep(*ms)),
            Step::Text(t) => out.push(Action::Send(type_text(t, caps, char_key))),
            // Lists are read before (`crate::lists::Lists::fill`): one left is nothing.
            Step::List { .. } => {}
            Step::Press { mods, key } => {
                let (vk, extra) = match *key {
                    Key::Vk(vk) => (vk, 0),
                    Key::Char(c) if c.is_ascii_alphanumeric() => (c.to_ascii_uppercase() as u16, 0),
                    Key::Char(c) => match char_key(c) {
                        // What the keyboard needs for the character (Shift for
                        // "?"), with Ctrl and Alt as given.
                        Some((vk, need)) => {
                            let m = (need & 1) * SHIFT + ((need >> 1) & 1) * CTRL + ((need >> 2) & 1) * ALT;
                            (vk, m)
                        }
                        None => continue,
                    },
                };
                let mods = mods | extra;
                let mut keys = Vec::new();
                let held: Vec<u16> = MOD_KEYS.iter().filter(|(m, _)| mods & m != 0).map(|&(_, k)| k).collect();
                keys.extend(held.iter().map(|&vk| Out::Key { vk, down: true }));
                keys.push(Out::Key { vk, down: true });
                keys.push(Out::Key { vk, down: false });
                keys.extend(held.iter().rev().map(|&vk| Out::Key { vk, down: false }));
                out.push(Action::Send(keys));
            }
        }
    }
    out
}

/// The keys (or Unicode characters) that type `text`.
fn type_text(text: &str, caps: bool, char_key: &dyn Fn(char) -> Option<(u16, u8)>) -> Vec<Out> {
    let mut out = Vec::new();
    for c in text.chars() {
        match char_key(c).filter(|&(_, need)| need & !1 == 0 && c != '\n' && c != '\r') {
            Some((vk, need)) => {
                // Caps Lock turns the case of letters round.
                let cased = c.is_lowercase() || c.is_uppercase();
                let shift = (need & 1 != 0) != (caps && cased);
                if shift {
                    out.push(Out::Key { vk: 0xA0, down: true });
                }
                out.push(Out::Key { vk, down: true });
                out.push(Out::Key { vk, down: false });
                if shift {
                    out.push(Out::Key { vk: 0xA0, down: false });
                }
            }
            None => {
                let mut units = [0u16; 2];
                out.extend(c.encode_utf16(&mut units).iter().map(|&u| Out::Unit(u)));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> Step {
        Step::Text(s.into())
    }
    fn key(mods: u8, vk: u16) -> Step {
        Step::Press { mods, key: Key::Vk(vk) }
    }

    #[test]
    fn the_example_reads() {
        let steps = parse("CTRL+H amanha TAB amanhã ENTER").unwrap();
        assert_eq!(steps, [Step::Press { mods: CTRL, key: Key::Char('H') }, text("amanha"), key(0, 0x09), text("amanhã"), key(0, 0x0D)]);
        assert_eq!(describe(&steps), "Ctrl+H  “amanha”  Tab  “amanhã”  Enter");
    }

    #[test]
    fn words_keep_their_spaces_and_quotes_are_exact() {
        assert_eq!(parse("bom  dia TAB").unwrap(), [text("bom  dia"), key(0, 0x09)]);
        assert_eq!(parse(r#""TAB" " olá " a\b "x\"y""#).unwrap(), [text("TAB olá a\\bx\"y")]);
        assert_eq!(parse("Tab tab").unwrap(), [text("Tab tab")], "key names are in capitals");
        assert_eq!(parse("  ").unwrap(), []);
        assert_eq!(parse("A B").unwrap(), [text("A B")]);
    }

    #[test]
    fn combinations_and_waits() {
        assert_eq!(parse("ctrl+shift+s").unwrap(), [Step::Press { mods: CTRL | SHIFT, key: Key::Char('s') }]);
        assert_eq!(parse("ALT+F4 WIN+D").unwrap(), [key(ALT, 0x73), Step::Press { mods: WIN, key: Key::Char('D') }]);
        assert_eq!(parse("Ctrl+Tab CTRL++").unwrap(), [key(CTRL, 0x09), Step::Press { mods: CTRL, key: Key::Char('+') }]);
        assert_eq!(parse("WIN F24 C++").unwrap(), [key(0, 0x5B), key(0, 0x87), text("C++")]);
        assert_eq!(parse("a WAIT 300 b").unwrap(), [text("a"), Step::Wait(300), text("b")]);
    }

    #[test]
    fn lists_are_named_between_angle_brackets() {
        let list = |name: &str, random| Step::List { name: name.into(), random };
        let steps = parse("CTRL+f <frases 1> ENTER").unwrap();
        assert_eq!(steps, [Step::Press { mods: CTRL, key: Key::Char('f') }, list("frases 1", false), key(0, 0x0D)]);
        assert_eq!(describe(&steps), "Ctrl+F  <frases 1>  Enter");
        assert_eq!(parse("<? nomes >").unwrap(), [list("nomes", true)]);
        // Among words, the spaces around stay; a < inside a word is text.
        assert_eq!(parse("Olá <nomes>, bom dia").unwrap(), [text("Olá "), list("nomes", false), text(", bom dia")]);
        assert_eq!(parse("<a> <b>").unwrap(), [list("a", false), text(" "), list("b", false)]);
        assert_eq!(parse("a<b \"<\"").unwrap(), [text("a<b<")]);
        assert_eq!(parse("x <nomes").unwrap_err(), Error { at: 2, kind: ErrorKind::UnclosedList });
        assert_eq!(parse("<>").unwrap_err().kind, ErrorKind::ListName(String::new()));
        assert_eq!(parse("<a:b>").unwrap_err().kind, ErrorKind::ListName("a:b".into()));
        assert_eq!(parse("<??a>").unwrap_err().kind, ErrorKind::ListName("??a".into()));
    }

    #[test]
    fn text_goes_by_its_keys_when_the_keyboard_has_them() {
        // A pretend keyboard: letters plain, "!" with Shift, "@" with Alt Gr.
        let board = |c: char| match c {
            'a'..='z' => Some((c.to_ascii_uppercase() as u16, 0)),
            'A'..='Z' => Some((c as u16, 1)),
            '!' => Some((0x31, 1)),
            '@' => Some((0x32, 6)),
            _ => None,
        };
        let down = |vk| Out::Key { vk, down: true };
        let up = |vk| Out::Key { vk, down: false };
        let sent = |text: &str, caps| match &plan(&[Step::Text(text.into())], 0, caps, &board)[..] {
            [Action::Send(outs)] => outs.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            sent("aB!", false),
            [down(0x41), up(0x41), down(0xA0), down(0x42), up(0x42), up(0xA0), down(0xA0), down(0x31), up(0x31), up(0xA0)]
        );
        // Caps Lock on: letters the other way round, "!" as before.
        assert_eq!(sent("aB!", true)[..6], [down(0xA0), down(0x41), up(0x41), up(0xA0), down(0x42), up(0x42)]);
        // Alt Gr, dead keys and the like go as Unicode characters.
        assert_eq!(sent("@ã", false), [Out::Unit('@' as u16), Out::Unit('ã' as u16)]);
    }

    #[test]
    fn errors_say_where() {
        assert_eq!(parse("x CTRL+XYZ").unwrap_err(), Error { at: 2, kind: ErrorKind::UnknownKey("XYZ".into()) });
        assert_eq!(parse("ok \"no end").unwrap_err().kind, ErrorKind::Unclosed);
        assert_eq!(parse("WAIT").unwrap_err().kind, ErrorKind::WaitNumber);
        assert_eq!(parse("WAIT 99999999").unwrap_err().kind, ErrorKind::WaitNumber);
        assert!(!parse("CTRL+XYZ").unwrap_err().message().is_empty());
    }

    #[test]
    fn plans_hold_the_modifiers_around_the_key() {
        let steps = parse("CTRL+H ã WAIT 50 CTRL+? TAB").unwrap();
        // "?" is Shift+the key 0xDB on this pretend keyboard.
        let plan = plan(&steps, 20, false, &|c| (c == '?').then_some((0xDB, 1)));
        let down = |vk| Out::Key { vk, down: true };
        let up = |vk| Out::Key { vk, down: false };
        assert_eq!(
            plan,
            [
                Action::Send(vec![down(0xA2), down(0x48), up(0x48), up(0xA2)]),
                Action::Sleep(20),
                Action::Send(vec![Out::Unit('ã' as u16)]),
                Action::Sleep(50),
                Action::Send(vec![down(0xA2), down(0xA0), down(0xDB), up(0xDB), up(0xA0), up(0xA2)]),
                Action::Sleep(20),
                Action::Send(vec![down(0x09), up(0x09)]),
            ]
        );
        // A character the keyboard does not have is left out.
        assert_eq!(super::plan(&parse("CTRL+ç").unwrap(), 0, false, &|_| None), []);
    }
}
