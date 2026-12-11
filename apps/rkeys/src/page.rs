//! The page: the programs and their macros, the editor of the macro selected
//! and the chooser of programs. It keeps the table of macros and saves it;
//! the window hands the table to the engine (`engine.rs`) when it changes.

use crate::commands::Command;
use crate::i18n::{tf, tr};
use crate::keys::{self, Trigger};
use crate::macros::{self, Macro, Program, Rule, Table};
use crate::picker::Candidate;
use crate::settings::MAX_DELAY;
use crate::ui::gfx::{Gfx, Rect};
use crate::ui::theme::Theme;
use crate::ui::view::{self, Drawn, Hot};
use rt_core::textedit::TextEdit;
use rt_ui::page::{Dialogs, Effects};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::MouseScrollDelta;
use winit::keyboard::{Key as WKey, NamedKey};

/// How long after the last change the table is saved.
const SAVE_AFTER: Duration = Duration::from_millis(700);

/// The pauses between steps offered, in ms.
pub const DELAYS: [u32; 14] = [0, 5, 10, 20, 30, 50, 75, 100, 150, 200, 300, 500, 750, MAX_DELAY];

/// What a thread of the page reports.
pub enum Event {
    /// The programs that can be chosen (for the chooser opened `round`).
    Candidates(u64, Vec<Candidate>),
}

pub type Sender = Arc<dyn Fn(Event) + Send + Sync>;

/// How a macro that started went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    Done,
    /// Another window came in front.
    Stopped,
    /// A list it names is missing or empty: nothing was typed.
    NoList(String),
}

/// Opens a folder in Explorer.
fn open_folder(folder: &std::path::Path) -> bool {
    #[cfg(windows)]
    return rt_sys::win::launch(folder);
    #[cfg(not(windows))]
    {
        let _ = folder;
        false
    }
}

/// The chooser of programs, over the page.
#[derive(Default)]
pub struct Picking {
    /// None while the programs are read.
    pub list: Option<Vec<Candidate>>,
    pub scroll: usize,
    pub sel: Option<usize>,
    round: u64,
}

pub struct KeysPage {
    pub table: Table,
    dir: PathBuf,
    /// The program selected, and its macro selected.
    pub prog: Option<usize>,
    pub mac: Option<usize>,
    /// The sequence of the macro selected, being edited.
    pub edit: TextEdit,
    /// The sequence's box has the keyboard.
    pub editing: bool,
    /// The caret is in its visible half.
    pub caret: bool,
    caret_at: Instant,
    pub picking: Option<Picking>,
    /// The pause between steps, in ms.
    pub delay: u32,
    /// No macro starts.
    pub paused: bool,
    /// rkeys runs as administrator.
    pub admin: bool,
    /// The last macro started, or a note, for the status bar.
    pub note: Option<String>,
    pub prog_scroll: usize,
    pub mac_scroll: usize,
    pub hot: Hot,
    /// What the last frame drew, to find what the pointer is on.
    pub drawn: Drawn,
    /// What the page asks of the window (see `rt_ui::page`).
    pub fx: Effects,
    /// The macros changed: the engine needs them.
    pub table_changed: bool,
    /// The table changed and is not saved yet: when.
    unsaved: Option<Instant>,
    pointer_at: Option<(f32, f32)>,
    round: u64,
    send: Sender,
}

impl KeysPage {
    pub fn new(dir: PathBuf, delay: u32, paused: bool, admin: bool, send: Sender) -> KeysPage {
        let table = macros::load(&dir);
        let mut page = KeysPage {
            table,
            dir,
            prog: None,
            mac: None,
            edit: TextEdit::default(),
            editing: false,
            caret: true,
            caret_at: Instant::now(),
            picking: None,
            delay,
            paused,
            admin,
            note: None,
            prog_scroll: 0,
            mac_scroll: 0,
            hot: Hot::None,
            drawn: Drawn::default(),
            fx: Effects::default(),
            table_changed: true,
            unsaved: None,
            pointer_at: None,
            round: 0,
            send,
        };
        page.select_program(if page.table.programs.is_empty() { None } else { Some(0) });
        page
    }

    /// The data folder (macros, lists).
    pub fn dir(&self) -> &std::path::Path {
        &self.dir
    }

    pub fn program(&self) -> Option<&Program> {
        self.prog.and_then(|p| self.table.programs.get(p))
    }

    pub fn selected(&self) -> Option<&Macro> {
        self.program().and_then(|p| self.mac.and_then(|m| p.macros.get(m)))
    }

    fn selected_mut(&mut self) -> Option<&mut Macro> {
        let (p, m) = (self.prog?, self.mac?);
        self.table.programs.get_mut(p)?.macros.get_mut(m)
    }

    // ------------------------------------------------------------ changes

    /// The table changed: the engine gets it now, the file a moment later.
    fn changed(&mut self) {
        self.table_changed = true;
        self.unsaved = Some(Instant::now());
        self.fx.menus();
        self.fx.redraw();
    }

    /// Saves the table if it changed a while ago (`now`: whatever the time).
    pub fn save_due(&mut self, now: bool) {
        let Some(at) = self.unsaved else { return };
        if !now && at.elapsed() < SAVE_AFTER {
            return;
        }
        self.unsaved = None;
        if let Err(e) = macros::save(&self.dir, &self.table) {
            self.fx
                .info("rkeys", &tf("Cannot write the macros to {}: {}", &[&macros::file(&self.dir).display().to_string(), &e.to_string()]));
        }
    }

    /// When the page next needs time: to save, or to blink the caret.
    pub fn next_due(&self) -> Option<Instant> {
        let save = self.unsaved.map(|t| t + SAVE_AFTER);
        let blink = self.editing.then(|| self.caret_at + view::BLINK);
        match (save, blink) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// Time passes: saves, blinks.
    pub fn tick(&mut self) {
        self.save_due(false);
        if self.editing && self.caret_at.elapsed() >= view::BLINK {
            self.caret = !self.caret;
            self.caret_at = Instant::now();
            self.fx.redraw();
        }
    }

    fn wake_caret(&mut self) {
        self.caret = true;
        self.caret_at = Instant::now();
    }

    pub fn select_program(&mut self, p: Option<usize>) {
        let p = p.filter(|&p| p < self.table.programs.len());
        self.prog = p;
        self.mac_scroll = 0;
        let first = self.program().is_some_and(|p| !p.macros.is_empty()).then_some(0);
        self.select_macro(first);
    }

    pub fn select_macro(&mut self, m: Option<usize>) {
        let count = self.program().map_or(0, |p| p.macros.len());
        self.mac = m.filter(|&m| m < count);
        self.edit = TextEdit::new(self.selected().map_or("", |m| m.text.as_str()));
        self.editing = false;
        self.fx.menus();
        self.fx.redraw();
    }

    /// A new macro for the program selected, on the first key it does not use.
    pub fn new_macro(&mut self) {
        let Some(p) = self.prog else { return };
        let used = self.table.programs[p].used();
        let Some(t) = (0..keys::TRIGGERS.len() as Trigger).find(|t| !used.contains(t)) else {
            self.note = Some(tr("Every key already has a macro in this program."));
            self.fx.redraw();
            return;
        };
        self.table.programs[p].macros.push(Macro { trigger: t, rule: Rule::Any, text: String::new() });
        let m = self.table.programs[p].macros.len() - 1;
        self.select_macro(Some(m));
        self.editing = true;
        self.wake_caret();
        self.changed();
    }

    pub fn delete_macro(&mut self, dialogs: &mut dyn Dialogs) {
        let (Some(p), Some(m)) = (self.prog, self.mac) else { return };
        let mac = &self.table.programs[p].macros[m];
        if !mac.text.trim().is_empty() {
            let text = tf("Delete the macro of {}?\n\n{}", &[&keys::label(mac.trigger), &mac.text]);
            if !dialogs.confirm(&tr("Delete Macro"), &text) {
                return;
            }
        }
        self.table.programs[p].macros.remove(m);
        let left = self.table.programs[p].macros.len();
        self.select_macro(if left == 0 { None } else { Some(m.min(left - 1)) });
        self.changed();
    }

    pub fn remove_program(&mut self, dialogs: &mut dyn Dialogs) {
        let Some(p) = self.prog else { return };
        let prog = &self.table.programs[p];
        let text = tf("Forget {} and its macros ({})?", &[&prog.name, &prog.macros.len().to_string()]);
        if !prog.macros.is_empty() && !dialogs.confirm(&tr("Remove Program"), &text) {
            return;
        }
        self.table.programs.remove(p);
        let left = self.table.programs.len();
        self.select_program(if left == 0 { None } else { Some(p.min(left - 1)) });
        self.changed();
    }

    /// Gives the macro selected another key (none that another macro of the
    /// program has).
    pub fn set_trigger(&mut self, t: Trigger) {
        let Some(p) = self.prog else { return };
        let taken = self.table.programs[p].macros.iter().enumerate().any(|(i, m)| m.trigger == t && Some(i) != self.mac);
        if taken {
            return;
        }
        if let Some(m) = self.selected_mut() {
            m.trigger = t;
            self.changed();
        }
    }

    pub fn set_rule(&mut self, r: Rule) {
        if let Some(m) = self.selected_mut() {
            m.rule = r;
            self.changed();
        }
    }

    /// The sequence box changed: the macro gets its text.
    fn edited(&mut self) {
        let text = self.edit.text.clone();
        if let Some(m) = self.selected_mut() {
            if m.text != text {
                m.text = text;
                self.changed();
            }
        }
        self.wake_caret();
        self.fx.redraw();
    }

    pub fn step_delay(&mut self, longer: bool) {
        let i = DELAYS.iter().position(|&d| d >= self.delay).unwrap_or(DELAYS.len() - 1);
        let i = if longer { (i + 1).min(DELAYS.len() - 1) } else { i.saturating_sub(1) };
        if DELAYS[i] != self.delay {
            self.delay = DELAYS[i];
            self.table_changed = true;
            self.fx.save();
            self.fx.menus();
            self.fx.redraw();
        }
    }

    // ------------------------------------------------------------ the engine

    /// A macro started, or did not.
    pub fn fired(&mut self, program: &str, trigger: Trigger, typed: Typed) {
        let time = rt_sys::local_time();
        let when = format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second);
        let key = keys::label(trigger);
        self.note = Some(match typed {
            Typed::Done => tf("{} {} in {}", &[&when, &key, program]),
            Typed::Stopped => tf("{} {} in {}: stopped, another window came in front", &[&when, &key, program]),
            Typed::NoList(name) => tf("{} {} in {}: the list <{}> is missing or empty", &[&when, &key, program, &name]),
        });
        self.fx.redraw();
    }

    /// Opens the folder of the lists in Explorer (made first if need be).
    fn open_lists(&mut self) {
        let folder = crate::lists::folder(&self.dir);
        if std::fs::create_dir_all(&folder).is_err() || !open_folder(&folder) {
            self.fx.info("rkeys", &tf("Cannot open the lists folder: {}", &[&folder.display().to_string()]));
        }
    }

    /// A program was found by its name in another folder: it is there now.
    pub fn moved(&mut self, old: &std::path::Path, new: PathBuf) {
        if let Some(p) = self.table.programs.iter_mut().find(|p| macros::same_path(&p.path, old)) {
            p.path = new;
            self.changed();
        }
    }

    // ------------------------------------------------------------ the chooser

    pub fn add_program(&mut self) {
        self.round += 1;
        self.picking = Some(Picking { round: self.round, ..Picking::default() });
        self.editing = false;
        let (send, round, admin) = (self.send.clone(), self.round, self.admin);
        std::thread::spawn(move || {
            let me = std::env::current_exe().unwrap_or_default();
            let list = crate::picker::candidates(&crate::picker::look(), admin, &me, &mut |p| crate::picker::name_of(p));
            send(Event::Candidates(round, list));
        });
        self.fx.redraw();
    }

    pub fn event(&mut self, e: Event) {
        match e {
            Event::Candidates(round, list) => {
                if let Some(pk) = self.picking.as_mut().filter(|p| p.round == round) {
                    pk.sel = list.iter().position(|c| !c.locked);
                    pk.list = Some(list);
                    self.fx.redraw();
                }
            }
        }
    }

    /// The program chosen: selected if known, else added with a first macro.
    pub fn pick(&mut self, i: usize) {
        let Some(c) = self.picking.as_ref().and_then(|p| p.list.as_ref()).and_then(|l| l.get(i)).cloned() else { return };
        if c.locked {
            return;
        }
        self.picking = None;
        if let Some(p) = self.table.programs.iter().position(|p| macros::same_path(&p.path, &c.path)) {
            self.select_program(Some(p));
            return;
        }
        let path = c.path.clone();
        self.table.programs.push(Program { path: c.path, name: c.name, macros: Vec::new() });
        self.table.programs.sort_by_key(|p| p.name.to_lowercase());
        let p = self.table.programs.iter().position(|q| macros::same_path(&q.path, &path));
        self.select_program(p);
        self.new_macro();
    }

    // ------------------------------------------------------------ commands

    pub fn enabled(&self, c: Command) -> bool {
        match c {
            Command::RemoveProgram | Command::NewMacro => self.prog.is_some(),
            Command::DeleteMacro => self.mac.is_some(),
            Command::SlowerSteps => self.delay < MAX_DELAY,
            Command::FasterSteps => self.delay > 0,
            _ => true,
        }
    }

    pub fn checked(&self, c: Command) -> bool {
        c == Command::PauseMacros && self.paused
    }

    /// Runs the page's own commands; false for those of the window.
    pub fn command(&mut self, cmd: Command, dialogs: &mut dyn Dialogs) -> bool {
        match cmd {
            Command::AddProgram => self.add_program(),
            Command::RemoveProgram => self.remove_program(dialogs),
            Command::NewMacro => self.new_macro(),
            Command::DeleteMacro => self.delete_macro(dialogs),
            Command::PauseMacros => {
                self.paused = !self.paused;
                self.table_changed = true;
                self.note = Some(if self.paused { tr("Macros paused.") } else { tr("Macros on.") });
                self.fx.save();
                self.fx.menus();
                self.fx.redraw();
            }
            Command::SlowerSteps => self.step_delay(true),
            Command::FasterSteps => self.step_delay(false),
            Command::Syntax => self.fx.info(&tr("How to Write Sequences"), &syntax_text()),
            Command::OpenLists => self.open_lists(),
            _ => return false,
        }
        true
    }

    // ------------------------------------------------------------ drawing

    pub fn render(&mut self, g: &mut Gfx, area: Rect, th: &Theme, s: f32) {
        self.drawn = view::draw(g, self, area, th, s);
        // Keep the scroll within what is shown.
        let fix = |scroll: &mut usize, rows: usize, page: usize| *scroll = (*scroll).min(rows.saturating_sub(page.max(1)));
        fix(&mut self.prog_scroll, self.table.programs.len(), self.drawn.prog_rows);
        let macs = self.program().map_or(0, |p| p.macros.len());
        fix(&mut self.mac_scroll, macs, self.drawn.mac_rows);
        if let Some(pk) = &mut self.picking {
            let n = pk.list.as_ref().map_or(0, Vec::len);
            fix(&mut pk.scroll, n, self.drawn.pick_rows);
        }
    }

    // ------------------------------------------------------------ keyboard

    /// A key pressed (`text`: what it types). Returns the command of a chord.
    pub fn key(&mut self, ctrl: bool, shift: bool, alt: bool, key: WKey, text: Option<&str>) -> Option<Command> {
        if self.picking.is_some() {
            self.picker_key(&key);
            return None;
        }
        if self.editing && self.field_key(ctrl, shift, &key, text) {
            return None;
        }
        let name = match &key {
            WKey::Named(NamedKey::Delete) => Some("del".to_string()),
            WKey::Named(NamedKey::F1) => Some("f1".to_string()),
            WKey::Character(c) => Some(c.to_lowercase()),
            _ => None,
        };
        if let Some(cmd) = name.and_then(|n| crate::commands::lookup(ctrl, shift, alt, &n)) {
            return Some(cmd);
        }
        if ctrl || alt {
            return None;
        }
        let macs = self.program().map_or(0, |p| p.macros.len());
        let progs = self.table.programs.len();
        match key {
            WKey::Named(NamedKey::ArrowDown) if macs > 0 => self.select_macro(Some(self.mac.map_or(0, |m| (m + 1).min(macs - 1)))),
            WKey::Named(NamedKey::ArrowUp) if macs > 0 => self.select_macro(Some(self.mac.map_or(0, |m| m.saturating_sub(1)))),
            WKey::Named(NamedKey::PageDown) if progs > 0 => self.select_program(Some(self.prog.map_or(0, |p| (p + 1).min(progs - 1)))),
            WKey::Named(NamedKey::PageUp) if progs > 0 => self.select_program(Some(self.prog.map_or(0, |p| p.saturating_sub(1)))),
            WKey::Named(NamedKey::Enter | NamedKey::F2) if self.mac.is_some() => {
                self.editing = true;
                self.edit.select_all();
                self.wake_caret();
                self.fx.redraw();
            }
            WKey::Named(NamedKey::Delete) if self.mac.is_some() => return Some(Command::DeleteMacro),
            _ => {}
        }
        None
    }

    /// Keys for the sequence's box; true when it used the key.
    fn field_key(&mut self, ctrl: bool, shift: bool, key: &WKey, text: Option<&str>) -> bool {
        let e = &mut self.edit;
        match key {
            WKey::Named(NamedKey::Escape | NamedKey::Enter | NamedKey::Tab) => {
                self.editing = false;
                self.fx.redraw();
            }
            WKey::Named(NamedKey::Backspace) => e.delete(false, ctrl),
            WKey::Named(NamedKey::Delete) => e.delete(true, ctrl),
            WKey::Named(NamedKey::ArrowLeft) => e.move_caret(true, false, ctrl, shift),
            WKey::Named(NamedKey::ArrowRight) => e.move_caret(false, false, ctrl, shift),
            WKey::Named(NamedKey::Home) => e.move_caret(true, true, false, shift),
            WKey::Named(NamedKey::End) => e.move_caret(false, true, false, shift),
            WKey::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => e.select_all(),
            WKey::Character(c) if ctrl && c.eq_ignore_ascii_case("c") => {
                let s = e.selected_text().to_string();
                if !s.is_empty() {
                    rt_sys::set_clipboard_text(&s);
                }
            }
            WKey::Character(c) if ctrl && c.eq_ignore_ascii_case("x") => {
                let s = e.cut();
                if !s.is_empty() {
                    rt_sys::set_clipboard_text(&s);
                }
            }
            WKey::Character(c) if ctrl && c.eq_ignore_ascii_case("v") => {
                if let Some(s) = rt_sys::clipboard_text() {
                    e.insert(&s);
                }
            }
            _ if ctrl => return false,
            _ => match text {
                Some(t) if !t.chars().any(char::is_control) && !t.is_empty() => e.insert(t),
                _ => return false,
            },
        }
        self.edited();
        true
    }

    fn picker_key(&mut self, key: &WKey) {
        let Some(pk) = &mut self.picking else { return };
        let n = pk.list.as_ref().map_or(0, Vec::len);
        match key {
            WKey::Named(NamedKey::Escape) => self.picking = None,
            WKey::Named(NamedKey::ArrowDown) if n > 0 => pk.sel = Some(pk.sel.map_or(0, |s| (s + 1).min(n - 1))),
            WKey::Named(NamedKey::ArrowUp) if n > 0 => pk.sel = Some(pk.sel.map_or(0, |s| s.saturating_sub(1))),
            WKey::Named(NamedKey::Enter) => {
                if let Some(s) = pk.sel {
                    self.pick(s);
                }
            }
            _ => return,
        }
        // The row selected stays in view.
        if let (Some(pk), rows) = (&mut self.picking, self.drawn.pick_rows.max(1)) {
            if let Some(s) = pk.sel {
                if s < pk.scroll {
                    pk.scroll = s;
                } else if s >= pk.scroll + rows {
                    pk.scroll = s + 1 - rows;
                }
            }
        }
        self.fx.redraw();
    }

    // ------------------------------------------------------------ pointer

    pub fn pointer(&mut self, x: f32, y: f32, blocked: bool) {
        self.pointer_at = Some((x, y));
        let hot = if blocked { Hot::None } else { self.drawn.hit_at(x, y) };
        if hot != self.hot {
            self.hot = hot;
            self.fx.redraw();
        }
    }

    pub fn pointer_left(&mut self) {
        self.pointer_at = None;
        if self.hot != Hot::None {
            self.hot = Hot::None;
            self.fx.redraw();
        }
    }

    /// A click; returns the command of a button.
    pub fn press(&mut self, x: f32, y: f32, shift: bool) -> Option<Command> {
        let hot = self.drawn.hit_at(x, y);
        if self.picking.is_some() && !matches!(hot, Hot::Pick(_) | Hot::PickCancel) {
            // A click outside the chooser closes it.
            if !self.drawn.picker.contains(x, y) {
                self.picking = None;
                self.fx.redraw();
            }
            return None;
        }
        if hot == Hot::Field {
            let at = self.drawn.offset_in_field(&self.edit.text, x);
            self.editing = true;
            self.edit.set_caret(at, shift);
            self.wake_caret();
            self.fx.redraw();
            return None;
        }
        if self.editing {
            self.editing = false;
            self.fx.redraw();
        }
        self.activate(hot)
    }

    /// What a click (or a screen reader) on `hot` does.
    fn activate(&mut self, hot: Hot) -> Option<Command> {
        match hot {
            Hot::Action(i) => return crate::commands::ACTIONS.get(i).copied(),
            Hot::Remove => return Some(Command::RemoveProgram),
            Hot::Delete => return Some(Command::DeleteMacro),
            Hot::Slower => return Some(Command::SlowerSteps),
            Hot::Faster => return Some(Command::FasterSteps),
            Hot::Program(p) => self.select_program(Some(p)),
            Hot::Macro(m) => self.select_macro(Some(m)),
            Hot::Chip(t) => self.set_trigger(t),
            Hot::Rule(r) => self.set_rule(Rule::ALL[r as usize]),
            Hot::Field => {
                self.editing = true;
                self.wake_caret();
            }
            Hot::Pick(i) => self.pick(i),
            Hot::PickCancel => self.picking = None,
            Hot::None => {}
        }
        self.fx.redraw();
        None
    }

    pub fn wheel(&mut self, delta: MouseScrollDelta, at: Option<(f32, f32)>) {
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, y) => -y * 3.0,
            MouseScrollDelta::PixelDelta(p) => -(p.y as f32) / 26.0,
        };
        let step = |scroll: &mut usize| {
            *scroll = if lines < 0.0 { scroll.saturating_sub((-lines).ceil() as usize) } else { *scroll + lines.ceil() as usize };
        };
        let Some((x, y)) = at else { return };
        if let Some(pk) = &mut self.picking {
            step(&mut pk.scroll);
        } else if self.drawn.prog_list.contains(x, y) {
            step(&mut self.prog_scroll);
        } else if self.drawn.mac_list.contains(x, y) {
            step(&mut self.mac_scroll);
        } else {
            return;
        }
        self.fx.redraw();
        if let Some((x, y)) = self.pointer_at {
            // What is under the pointer moved.
            self.hot = self.drawn.hit_at(x, y);
        }
    }

    // ------------------------------------------------------------ screen readers

    /// The things a screen reader can click, with their names.
    fn access_items(&self) -> Vec<(Hot, String, accesskit::Role)> {
        use accesskit::Role;
        let mut out: Vec<(Hot, String, Role)> = Vec::new();
        for (i, c) in crate::commands::ACTIONS.iter().enumerate() {
            out.push((Hot::Action(i), view::action_label(*c, self.paused), Role::Button));
        }
        for (i, p) in self.table.programs.iter().enumerate() {
            out.push((Hot::Program(i), format!("{} ({})", p.name, p.macros.len()), Role::ListItem));
        }
        if let Some(p) = self.program() {
            for (i, m) in p.macros.iter().enumerate() {
                out.push((Hot::Macro(i), format!("{}: {}", keys::label(m.trigger), m.text), Role::ListItem));
            }
        }
        if let Some(pk) = &self.picking {
            for (i, c) in pk.list.iter().flatten().enumerate() {
                out.push((Hot::Pick(i), c.name.clone(), Role::ListItem));
            }
        }
        out
    }

    /// The page's nodes for the screen readers (100 + the index of each).
    pub fn accessibility(
        &self,
        nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
        children: &mut Vec<accesskit::NodeId>,
    ) -> Option<accesskit::NodeId> {
        use accesskit::{Node, NodeId, Role};
        let mut focus = None;
        for (i, (hot, label, role)) in self.access_items().into_iter().enumerate() {
            let id = NodeId(100 + i as u64);
            let mut n = Node::new(role);
            n.set_label(label);
            n.add_action(accesskit::Action::Click);
            let selected = match hot {
                Hot::Program(p) => self.prog == Some(p),
                Hot::Macro(m) => self.mac == Some(m),
                Hot::Pick(k) => self.picking.as_ref().is_some_and(|pk| pk.sel == Some(k)),
                _ => false,
            };
            n.set_selected(selected);
            if selected && (self.picking.is_some() == matches!(hot, Hot::Pick(_))) {
                focus = Some(id);
            }
            nodes.push((id, n));
            children.push(id);
        }
        if self.mac.is_some() {
            let mut n = Node::new(Role::TextInput);
            n.set_label(tr("Sequence"));
            n.set_value(self.edit.text.clone());
            nodes.push((NodeId(2), n));
            children.push(NodeId(2));
            if self.editing {
                focus = Some(NodeId(2));
            }
        }
        let mut st = Node::new(Role::Label);
        st.set_value(view::status_text(self));
        nodes.push((NodeId(3), st));
        children.push(NodeId(3));
        focus
    }

    /// A screen reader clicked the node `i` (100 + `i`); the command of a button.
    pub fn accessibility_click(&mut self, i: usize) -> Option<Command> {
        let hot = self.access_items().get(i).map(|(h, ..)| *h)?;
        self.activate(hot)
    }
}

/// How sequences are written (Help › How to Write Sequences).
pub fn syntax_text() -> String {
    tr("A key starts its macro only while the program it belongs to is in front, in the window state chosen. It then types the sequence in that program.\n\nKeys: names in capitals, such as ENTER, TAB, ESC, SPACE, BACKSPACE, DELETE, INSERT, HOME, END, PGUP, PGDN, UP, DOWN, LEFT, RIGHT, F1 to F24.\nCombinations: CTRL+H, CTRL+SHIFT+S, ALT+F4, WIN+D.\nText: anything else is typed as it is; words in a row keep the spaces between them.\nExact text: in double quotes, \"TAB\" types the word TAB, and \" a \" keeps its spaces.\nPauses: WAIT 300 waits 300 milliseconds.\n\nExample: CTRL+H amanha TAB amanhã ENTER\n\nShift, Ctrl, Alt, Alt Gr and Windows start their macro when pressed and let go alone. Fn cannot be used: most keyboards never send it to Windows.")
        + "\n\n"
        + &tr("Lists: <phrases 1> types the next line of the list phrases 1, one more each time the key is pressed; <?phrases 1> types a line at random. A list is a text file with one item per line, phrases 1.txt, in the lists folder (File › Open Lists Folder), and serves every program.\nExample: CTRL+F <phrases 1> ENTER")
}

/// The keyboard shortcuts, as Help shows them.
pub fn shortcuts_text() -> String {
    let mut lines: Vec<String> = crate::commands::BINDINGS.iter().map(|(k, c)| format!("{k}\t{}", view::plain(&c.label()))).collect();
    lines.push(format!("↑ ↓\t{}", tr("Another macro")));
    lines.push(format!("PgUp PgDn\t{}", tr("Another program")));
    lines.push(format!("Enter, F2\t{}", tr("Edit the sequence")));
    lines.push(format!("Esc\t{}", tr("Stop editing")));
    lines.join("\n")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    struct Yes;
    impl Dialogs for Yes {
        fn confirm(&mut self, _: &str, _: &str) -> bool {
            true
        }
        fn pick_folder(&mut self, _: &str) -> Option<PathBuf> {
            None
        }
        fn save_file(&mut self, _: &str, _: (&str, &str), _: Option<&std::path::Path>) -> Option<PathBuf> {
            None
        }
    }

    /// A page with the sample table, in a folder of its own under target/.
    pub fn sample(name: &str) -> KeysPage {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("test-page").join(name);
        let _ = std::fs::remove_dir_all(&dir);
        macros::save(&dir, &crate::macros::tests::sample()).unwrap();
        KeysPage::new(dir, 20, false, false, Arc::new(|_| {}))
    }

    #[test]
    fn macros_are_added_edited_and_saved() {
        let mut p = sample("edit");
        assert_eq!((p.prog, p.mac), (Some(0), Some(0)));
        assert_eq!(p.edit.text, "CTRL+H amanha TAB amanhã ENTER");
        p.new_macro();
        let m = p.mac.unwrap();
        // The first key rpad has no macro for.
        assert_eq!(p.selected().unwrap().trigger, 0);
        assert!(p.editing);
        assert!(p.key(false, false, false, WKey::Character("x".into()), Some("x")).is_none());
        p.key(false, false, false, WKey::Character("y".into()), Some("y"));
        p.key(false, false, false, WKey::Named(NamedKey::Backspace), None);
        assert_eq!(p.selected().unwrap().text, "x");
        // A key another macro has is refused; another is taken.
        p.set_trigger(keys::of_id("f10").unwrap());
        assert_eq!(p.selected().unwrap().trigger, 0);
        p.set_trigger(keys::of_id("f12").unwrap());
        p.set_rule(Rule::Maximized);
        p.save_due(true);
        let saved = macros::load(&p.dir);
        let mac = &saved.programs[0].macros[m];
        assert_eq!((mac.trigger, mac.rule, mac.text.as_str()), (keys::of_id("f12").unwrap(), Rule::Maximized, "x"));
        p.delete_macro(&mut Yes);
        p.save_due(true);
        assert_eq!(macros::load(&p.dir).programs[0].macros.len(), 3);
        p.remove_program(&mut Yes);
        assert_eq!(p.table.programs.len(), 1);
        assert_eq!(p.program().unwrap().name, "rview");
    }

    #[test]
    fn a_program_chosen_is_added_with_a_macro() {
        let mut p = sample("pick");
        p.add_program();
        let round = p.picking.as_ref().unwrap().round;
        let list = vec![
            Candidate { name: "Admin tool".into(), path: PathBuf::from(r"C:\x\admin.exe"), locked: true },
            Candidate { name: "Notes".into(), path: PathBuf::from(r"C:\x\notes.exe"), locked: false },
        ];
        p.event(Event::Candidates(round, list));
        assert_eq!(p.picking.as_ref().unwrap().sel, Some(1));
        p.pick(0);
        assert!(p.picking.is_some(), "locked");
        p.pick(1);
        assert!(p.picking.is_none());
        assert_eq!(p.program().unwrap().name, "Notes");
        assert_eq!(p.program().unwrap().macros.len(), 1);
        assert!(p.editing);
        // Known already: selected.
        p.add_program();
        let round = p.picking.as_ref().unwrap().round;
        p.event(Event::Candidates(
            round,
            vec![Candidate { name: "rpad".into(), path: PathBuf::from(r"c:\tools\rpad\RPAD.exe"), locked: false }],
        ));
        p.pick(0);
        assert_eq!(p.program().unwrap().name, "rpad");
        assert_eq!(p.table.programs.len(), 3);
    }

    #[test]
    fn the_delay_steps() {
        let mut p = sample("delay");
        p.step_delay(true);
        assert_eq!(p.delay, 30);
        for _ in 0..20 {
            p.step_delay(false);
        }
        assert_eq!(p.delay, 0);
        assert!(!p.enabled(Command::FasterSteps));
    }
}
