//! Macros: what is typed and the commands run while recording, to play again. They are kept by name in `macros.txt`,
//! a step per line.

use super::commands::{Chord, Command};
use super::input::{Key, KeyInput};
use super::keys::{chord_text, read_chord_any};
use super::{Answer, App, Focus, Host, PaletteMode};
use crate::i18n::{tf, tr};
use crate::tools::text::{json_escape, json_unescape};
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const MACROS_FILE: &str = "macros.txt";
const TEMPLATE: &str = "# Macros of rpad. \"## name\" starts one; its steps follow, one per line:\n\
#   text \"what is typed\"\n\
#   key Ctrl+Right\n\
#   run MoveLineDown\n\
# The names of the commands are in shortcuts.txt, which can also give a macro its keys (Ctrl+Alt+1 = Macro.Name).\n";
/// The most times one is played, and for how long.
pub const MAX_TIMES: usize = 100_000;
const MAX_TIME: Duration = Duration::from_secs(20);
/// Saved macros that have a command.
pub const MAX_SAVED: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Text(String),
    Key(KeyInput),
    Run(Command),
}

#[derive(Default)]
pub struct Macros {
    pub recording: Option<Vec<Step>>,
    pub last: Vec<Step>,
    pub playing: bool,
    /// Played more than once: a search that starts over ends it.
    repeating: bool,
    /// Something that ends the playing happened: why.
    halt: Option<String>,
    /// Inside a command or a key already recorded as one step.
    inside: bool,
}

impl Macros {
    /// Neither recording nor playing.
    pub fn idle(&self) -> bool {
        self.recording.is_none() && !self.playing
    }

    fn record(&mut self, s: Step) {
        let Some(r) = &mut self.recording else { return };
        match (r.last_mut(), &s) {
            (Some(Step::Text(t)), Step::Text(more)) => t.push_str(more),
            _ => r.push(s),
        }
    }

    /// The length of the recording, to go back to with [`Macros::rewind`] when what was recorded runs again.
    pub fn mark(&self) -> Option<Vec<Step>> {
        self.recording.clone()
    }

    pub fn rewind(&mut self, to: Option<Vec<Step>>) {
        if self.recording.is_some() && to.is_some() {
            self.recording = to;
        }
    }
}

/// While a macro plays nothing is asked: what would ask gets the answer that changes nothing, and the macro ends.
struct Unattended<'a> {
    host: &'a dyn Host,
    asked: Cell<bool>,
    error: RefCell<Option<String>>,
}

impl Unattended<'_> {
    fn ask(&self) {
        self.asked.set(true);
    }
}

impl Host for Unattended<'_> {
    fn ask_save(&self, _: &str) -> Answer {
        self.ask();
        Answer::Cancel
    }
    fn confirm(&self, _: &str, _: &str) -> bool {
        self.ask();
        false
    }
    fn info(&self, _: &str, _: &str) {}
    fn error(&self, _: &str, text: &str) {
        *self.error.borrow_mut() = Some(text.lines().next().unwrap_or("").to_string());
    }
    fn open_dialog(&self, _: Option<&Path>) -> Vec<PathBuf> {
        self.ask();
        Vec::new()
    }
    fn save_dialog(&self, _: &str, _: Option<&Path>) -> Option<PathBuf> {
        self.ask();
        None
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        self.ask();
        None
    }
    fn choose_font(&self, _: &str, _: f32) -> Option<(String, f32)> {
        self.ask();
        None
    }
    fn clipboard_get(&self) -> Option<String> {
        self.host.clipboard_get()
    }
    fn clipboard_set(&self, text: &str) {
        self.host.clipboard_set(text)
    }
    fn reveal(&self, _: &Path) {}
}

/// The macros of the file, and the lines that could not be used.
pub fn parse(text: &str) -> (Vec<(String, Vec<Step>)>, Vec<String>) {
    let all = Command::all();
    let mut out: Vec<(String, Vec<Step>)> = Vec::new();
    let mut problems = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_start_matches('\u{feff}').trim();
        if let Some(name) = line.strip_prefix("##") {
            out.push((name.trim().to_string(), Vec::new()));
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let step = match word {
            "text" => rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')).and_then(|t| json_unescape(t).ok()).map(Step::Text),
            "key" => read_chord_any(rest).and_then(|c| {
                let key = Key::from_chord_name(&c.key)?;
                Some(Step::Key(KeyInput { key, ctrl: c.ctrl, shift: c.shift, alt: c.alt, text: None }))
            }),
            "run" => all.iter().find(|c| c.id().eq_ignore_ascii_case(rest)).filter(|c| recorded(**c)).map(|c| Step::Run(*c)),
            _ => None,
        };
        match (step, out.last_mut()) {
            (Some(s), Some(m)) => m.1.push(s),
            _ => problems.push(tf("Line {}: \"{}\" is not a step of a macro", &[&(i + 1).to_string(), line])),
        }
    }
    (out, problems)
}

pub fn serialize(name: &str, steps: &[Step]) -> String {
    let mut s = format!("\n## {name}\n");
    for step in steps {
        match step {
            Step::Text(t) => s.push_str(&format!("text \"{}\"\n", json_escape(t))),
            Step::Key(k) => s.push_str(&format!("key {}\n", chord_text(&chord_of(k)))),
            Step::Run(c) => s.push_str(&format!("run {}\n", c.id())),
        }
    }
    s
}

pub fn chord_of(k: &KeyInput) -> Chord {
    Chord { ctrl: k.ctrl, shift: k.shift, alt: k.alt, key: k.key.chord_name() }
}

/// Whether a command is a step of a macro: not the macros' own, nor what ends the program or belongs to the window.
fn recorded(c: Command) -> bool {
    use Command::*;
    !matches!(
        c,
        MacroRecord
            | MacroPlay
            | MacroPlayMany
            | MacroSave
            | MacroList
            | MacroEdit
            | MacroSaved(_)
            | OpenRecent(_)
            | CommandPalette
            | Exit
            | CheckUpdates
            | Print
            | Autostart
            | ExplorerMenu
            | DefaultEditor
            | ReplaceNotepad
            | ReplaceNotepadAll
    )
}

impl App {
    /// Runs what a key does, recorded as that key unless it ran a command (recorded as the command).
    pub fn key(&mut self, k: &KeyInput, host: &dyn Host) -> bool {
        if self.macros.recording.is_none() {
            return self.key_run(k, host);
        }
        // In the palette of commands only the command chosen counts.
        let choosing = self.palette.as_ref().is_some_and(|p| p.mode == PaletteMode::Commands);
        let in_field = self.focus != Focus::Editor && !choosing;
        let before = self.macros.recording.as_ref().map_or(0, Vec::len);
        self.macros.inside = in_field;
        let used = self.key_run(k, host);
        self.macros.inside = false;
        let ran = self.macros.recording.as_ref().is_some_and(|r| r.len() != before);
        // What a field does not use may still be a shortcut: recorded as the key too.
        if used && !choosing && !ran && !self.macro_key(k) {
            self.macros.record(Step::Key(KeyInput { text: None, ..k.clone() }));
        }
        used
    }

    /// Whether the key is a shortcut of something that is not recorded.
    fn macro_key(&self, k: &KeyInput) -> bool {
        super::commands::lookup(&chord_of(k)).is_some_and(|c| !recorded(c))
    }

    /// Typed text (from the keyboard or an IME commit).
    pub fn text_input(&mut self, s: &str, host: &dyn Host) {
        if self.macros.recording.is_some() && !self.palette.as_ref().is_some_and(|p| p.mode == PaletteMode::Commands) {
            let t: String = s.chars().filter(|c| !c.is_control()).collect();
            if !t.is_empty() {
                self.macros.record(Step::Text(t));
            }
        }
        self.text_run(s, host);
    }

    pub fn dispatch(&mut self, cmd: Command, host: &dyn Host) {
        let outer = self.macros.recording.is_some() && !self.macros.inside;
        if outer && recorded(cmd) {
            self.macros.record(Step::Run(cmd));
            self.macros.inside = true;
        }
        self.dispatch_run(cmd, host);
        if outer {
            self.macros.inside = false;
        }
    }

    /// Ends the macro being played; false when none is.
    pub(super) fn halt_macro(&mut self, why: String, only_repeating: bool) -> bool {
        let m = &mut self.macros;
        let halts = m.playing && (m.repeating || !only_repeating);
        if halts {
            m.halt = Some(why);
        }
        halts
    }

    pub(super) fn toggle_recording(&mut self) {
        if self.macros.playing {
            return;
        }
        match self.macros.recording.take() {
            None => {
                self.macros.recording = Some(Vec::new());
                self.macros.inside = false;
                self.close_suggestions();
                self.notify(tr("Recording a macro: what you type and the commands you run"));
            }
            Some(steps) if steps.is_empty() => self.notify(tr("Nothing was recorded")),
            Some(steps) => {
                self.notify(tf("Macro recorded: {} step(s)", &[&steps.len().to_string()]));
                self.macros.last = steps;
            }
        }
    }

    /// Plays the last macro `times` times, or until the end of the document.
    pub(super) fn play_macro(&mut self, times: Option<usize>, host: &dyn Host) {
        if self.macros.playing {
            return;
        }
        if self.macros.recording.is_some() {
            return self.notify(tr("Stop recording first"));
        }
        let steps = self.macros.last.clone();
        if steps.is_empty() {
            return self.notify(tr("No macro was recorded yet"));
        }
        let quiet = Unattended { host, asked: Cell::new(false), error: RefCell::new(None) };
        self.focus = Focus::Editor;
        self.macros.playing = true;
        self.macros.repeating = times != Some(1);
        self.macros.halt = None;
        let doc = self.doc().id;
        // What each document had before: its changes become one step to undo.
        let mut before = Vec::new();
        for d in self.docs.iter_mut() {
            d.buf.seal();
            before.push((d.id, d.buf.undo_steps(), d.buf.marks.clone()));
        }
        let started = Instant::now();
        let mut done = 0;
        let mut why = None;
        'times: while done < times.unwrap_or(MAX_TIMES).min(MAX_TIMES) {
            let (left, line) = (self.chars_left(), self.caret_line());
            for s in &steps {
                match s {
                    Step::Text(t) => {
                        for c in t.chars() {
                            self.text_run(c.encode_utf8(&mut [0; 4]), &quiet);
                        }
                    }
                    Step::Key(k) => {
                        self.key_run(k, &quiet);
                    }
                    Step::Run(c) => self.dispatch_run(*c, &quiet),
                }
                if quiet.asked.get() {
                    why = Some(tr("a step asks a question"));
                }
                why = why.or_else(|| self.macros.halt.take()).or_else(|| quiet.error.borrow_mut().take());
                if why.is_some() {
                    break 'times;
                }
            }
            done += 1;
            if times.is_none() {
                // Arriving at the end of a last line that has text, from another line: that line is still to be done.
                let b = &self.doc().buf;
                let unseen = self.caret_line() > line && !b.line_text(self.caret_line()).is_empty();
                let now = self.chars_left();
                if self.doc().id != doc || now >= left || (now == 0 && !unseen) {
                    break;
                }
            }
            if started.elapsed() > MAX_TIME {
                why = Some(tr("it was taking too long"));
                break;
            }
        }
        self.macros.playing = false;
        if self.palette.take().is_some() {
            self.focus = Focus::Editor;
        }
        for (id, since, marks) in before {
            if let Some(d) = self.docs.iter_mut().find(|d| d.id == id) {
                d.buf.join_undo(since, marks);
            }
        }
        self.reveal_caret = true;
        self.menu_dirty = true;
        self.notify(match why {
            Some(w) => tf("Macro played {} time(s), then it stopped: {}", &[&done.to_string(), &w]),
            None => tf("Macro played {} time(s)", &[&done.to_string()]),
        });
    }

    fn caret_line(&self) -> usize {
        let b = &self.doc().buf;
        b.line_of(b.primary_sel().head)
    }

    fn chars_left(&self) -> usize {
        let b = &self.doc().buf;
        b.len() - b.primary_sel().head
    }

    /// Reads the saved macros and the shortcuts again, and tells what is wrong with the shortcuts.
    pub fn load_keys(&mut self) -> Vec<String> {
        let macros = self.location.read_text(MACROS_FILE).map(|t| parse(&t).0).unwrap_or_default();
        let names = macros.into_iter().map(|m| m.0).take(MAX_SAVED).collect();
        let problems = super::keys::install(names, self.location.read_text(super::keys::SHORTCUTS_FILE).as_deref());
        self.menu_rebuild = true;
        self.menu_dirty = true;
        problems
    }

    /// `path` was just saved: the shortcuts and the macros count at once.
    pub(super) fn keys_file_saved(&mut self, path: &Path, host: &dyn Host) {
        let is = |name: &str| {
            path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name))
                && self.location.file(name).is_some_and(|f| match (std::fs::canonicalize(&f), std::fs::canonicalize(path)) {
                    (Ok(a), Ok(b)) => a == b,
                    _ => false,
                })
        };
        let (shortcuts, macros) = (is(super::keys::SHORTCUTS_FILE), is(MACROS_FILE));
        if !shortcuts && !macros {
            return;
        }
        let mut problems = self.load_keys();
        if macros {
            problems = self.location.read_text(MACROS_FILE).map(|t| parse(&t).1).unwrap_or_default();
        }
        let title = if macros { tr("Macros") } else { tr("Keyboard shortcuts") };
        if !problems.is_empty() {
            let more = problems.len().saturating_sub(12);
            problems.truncate(12);
            if more > 0 {
                problems.push(tf("… and {} more", &[&more.to_string()]));
            }
            host.info(&title, &tf("Some lines of the file need a look:\n\n{}", &[&problems.join("\n")]));
        } else if shortcuts {
            self.notify(tr("The new shortcuts are in use"));
        }
    }

    pub(super) fn save_macro(&mut self, name: &str, host: &dyn Host) {
        let name = name.trim().replace(['\n', '='], " ");
        if name.is_empty() {
            return;
        }
        let old = self.location.read_text(MACROS_FILE).unwrap_or_else(|| TEMPLATE.to_string());
        if parse(&old).0.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            return host.info(&tr("Macros"), &tf("There is already a macro called \"{}\".", &[&name]));
        }
        let new = format!("{}\n{}", old.trim_end(), serialize(&name, &self.macros.last));
        match self.location.write_text(MACROS_FILE, &new) {
            Ok(()) => {
                self.load_keys();
                self.notify(tf("Macro \"{}\" saved", &[&name]));
            }
            Err(e) => host.error(&tr("Macros"), &e.to_string()),
        }
    }

    /// Plays the `i`th saved macro, which becomes the last one.
    pub(super) fn play_saved(&mut self, i: u8, host: &dyn Host) {
        let all = self.location.read_text(MACROS_FILE).map(|t| parse(&t).0).unwrap_or_default();
        let Some((_, steps)) = all.into_iter().nth(i as usize) else { return };
        if self.macros.idle() {
            self.macros.last = steps;
        }
        self.play_macro(Some(1), host);
    }

    /// Opens one of the files the user edits, made with `template` the first time.
    pub(super) fn edit_own_file(&mut self, file: &str, title: &str, template: &dyn Fn() -> String, host: &dyn Host) {
        let Some(path) = self.location.file(file) else {
            return host.info(title, &tr("No settings folder is available on this system."));
        };
        if !path.exists() {
            if let Err(e) = self.location.write_text(file, &template()) {
                return host.error(title, &tf("Cannot create {}: {}", &[&path.display().to_string(), &e.to_string()]));
            }
        }
        self.open_path(&path, host);
    }

    pub(super) fn edit_macros_file(&mut self, host: &dyn Host) {
        self.edit_own_file(MACROS_FILE, &tr("Macros"), &|| TEMPLATE.to_string(), host);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_written_and_read_back() {
        let key = |key, ctrl, shift| Step::Key(KeyInput { key, ctrl, shift, alt: false, text: None });
        let steps = vec![
            Step::Text("  \"a\"\\ é".into()),
            key(Key::Home, false, false),
            key(Key::Right, true, true),
            key(Key::Escape, false, false),
            Step::Run(Command::MoveLineDown),
            Step::Run(Command::SetEol(1)),
        ];
        let (got, problems) = parse(&format!("{TEMPLATE}{}{}", serialize("One", &steps), serialize("Two", &steps[..1])));
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], ("One".to_string(), steps));
        let (_, problems) = parse("text \"x\"\n## a\ntext x\nkey Foo\nrun Nothing\nrun MacroPlay\nplay");
        assert_eq!(problems.len(), 6, "{problems:#?}");
    }
}
