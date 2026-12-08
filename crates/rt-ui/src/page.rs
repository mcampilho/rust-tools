//! What a page of an app does outside its own drawing, so the same page can
//! sit in the window of a small app and in the window of a suite (rcare).
//!
//! A page owns its state, its work threads and its drawing in a rectangle of
//! the window. It does not own the window: when it needs the window to do
//! something (draw again, show a message, rebuild the menus) it notes it in
//! its [`Effects`], and the window takes them after each call.

/// What a page asks of the window.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Effects {
    /// The page changed: draw it again.
    pub redraw: bool,
    /// What the menus show (enabled, ticked) may have changed.
    pub menu_dirty: bool,
    /// A message to show: title and text.
    pub info: Option<(String, String)>,
    /// Something the settings keep changed (the folders chosen…): save them.
    pub save: bool,
}

/// The modifier keys down.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl From<winit::keyboard::ModifiersState> for Mods {
    fn from(m: winit::keyboard::ModifiersState) -> Mods {
        Mods { ctrl: m.control_key(), shift: m.shift_key(), alt: m.alt_key() }
    }
}

/// What a page asks of the system and the user, answered at once: the window
/// passes the implementation (`SystemDialogs`, or another in tests).
pub trait Dialogs {
    /// Asks before doing something that cannot be undone from here; true for yes.
    fn confirm(&mut self, title: &str, text: &str) -> bool;
    /// Asks for a folder.
    fn pick_folder(&mut self, title: &str) -> Option<std::path::PathBuf>;
    /// Asks where to save a file: its suggested name, and the kind of file
    /// (a name such as "CSV files" and a pattern such as `*.csv`).
    fn save_file(&mut self, name: &str, kind: (&str, &str), dir: Option<&std::path::Path>) -> Option<std::path::PathBuf>;
    /// Asks for files (any kind, several at once); none when cancelled or not offered here.
    fn open_files(&mut self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }
    /// Asks for one file of the kinds `filters` (a name and patterns such as
    /// `*.zip;*.7z`), starting in `dir`.
    fn open_file(&mut self, dir: Option<&std::path::Path>, filters: &[(&str, &str)]) -> Option<std::path::PathBuf> {
        let _ = (dir, filters);
        self.open_files().into_iter().next()
    }
}

/// The dialogs of the system, over the window `hwnd` (Windows) or alone (Linux).
pub struct SystemDialogs {
    #[cfg(windows)]
    pub hwnd: rt_sys::win::HWND,
}

#[cfg(windows)]
impl Dialogs for SystemDialogs {
    fn confirm(&mut self, title: &str, text: &str) -> bool {
        use rt_sys::win::dialogs::{message, Answer, Buttons, Icon};
        message(self.hwnd, title, text, Buttons::OkCancel, Icon::Warning) == Answer::Ok
    }
    fn pick_folder(&mut self, title: &str) -> Option<std::path::PathBuf> {
        rt_sys::win::dialogs::pick_folder(self.hwnd, title)
    }
    fn save_file(&mut self, name: &str, kind: (&str, &str), dir: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        let filter = rt_sys::win::dialogs::filter(&[(kind.0.to_string(), kind.1)]);
        rt_sys::win::dialogs::save_file(self.hwnd, name, dir, &filter)
    }
    fn open_files(&mut self) -> Vec<std::path::PathBuf> {
        // A filter must end in two NULs: every file.
        rt_sys::win::dialogs::open_files(self.hwnd, None, &rt_sys::win::dialogs::filter(&[("*.*".to_string(), "*.*")]))
    }
    fn open_file(&mut self, dir: Option<&std::path::Path>, filters: &[(&str, &str)]) -> Option<std::path::PathBuf> {
        let list: Vec<(String, &str)> = filters.iter().map(|(n, p)| (n.to_string(), *p)).collect();
        rt_sys::win::dialogs::open_file(self.hwnd, dir, &rt_sys::win::dialogs::filter(&list))
    }
}

#[cfg(not(windows))]
impl Dialogs for SystemDialogs {
    fn confirm(&mut self, title: &str, text: &str) -> bool {
        rt_sys::linux::dialogs::confirm(title, text)
    }
    fn pick_folder(&mut self, title: &str) -> Option<std::path::PathBuf> {
        rt_sys::linux::dialogs::pick_folder(title)
    }
    fn save_file(&mut self, name: &str, _kind: (&str, &str), dir: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        rt_sys::linux::dialogs::save_file(name, dir)
    }
    fn open_file(&mut self, dir: Option<&std::path::Path>, filters: &[(&str, &str)]) -> Option<std::path::PathBuf> {
        let list: Vec<(String, &str)> = filters.iter().map(|(n, p)| (n.to_string(), *p)).collect();
        rt_sys::linux::dialogs::open_files(dir, &list, false).into_iter().next()
    }
}

/// What a page asked of [`DrawnDialogs`]: shown by the window, drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Request {
    Confirm(String, String),
    Folder(String),
    /// The suggested name, the kind of file (name, pattern) and the folder.
    Save(String, (String, String), Option<std::path::PathBuf>),
    Open,
    /// One file: the folder and the kinds of file.
    OpenOne(Option<std::path::PathBuf>, Vec<(String, String)>),
}

/// The dialogs a page gets from a window that draws them (in its theme:
/// Windows' message box has no dark mode, and its file dialogs follow only
/// the system's theme). A question or a file dialog is noted and answered no
/// (or nothing) for now; the window shows it ([`Questions::after`]) and, when
/// the user answers, runs the same command again, and the same request then
/// gets that answer. A command that asks several things in turn (a folder,
/// then whether to go on) gets them one by one, each answer kept until the
/// command runs without asking anything new.
pub struct DrawnDialogs {
    pub sys: SystemDialogs,
    approved: Vec<(Request, Vec<std::path::PathBuf>)>,
    asked: Option<Request>,
}

impl DrawnDialogs {
    /// The answer given to `r` (taken: once per run), or `r` noted as asked.
    fn answer(&mut self, r: Request) -> Option<Vec<std::path::PathBuf>> {
        if let Some(i) = self.approved.iter().position(|(q, _)| *q == r) {
            return Some(self.approved.remove(i).1);
        }
        self.asked.get_or_insert(r);
        None
    }
}

impl Dialogs for DrawnDialogs {
    fn confirm(&mut self, title: &str, text: &str) -> bool {
        self.answer(Request::Confirm(title.to_string(), text.to_string())).is_some()
    }
    fn pick_folder(&mut self, title: &str) -> Option<std::path::PathBuf> {
        self.answer(Request::Folder(title.to_string()))?.into_iter().next()
    }
    fn save_file(&mut self, name: &str, kind: (&str, &str), dir: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        self.answer(Request::Save(name.to_string(), (kind.0.to_string(), kind.1.to_string()), dir.map(Into::into)))?.into_iter().next()
    }
    fn open_files(&mut self) -> Vec<std::path::PathBuf> {
        self.answer(Request::Open).unwrap_or_default()
    }
    fn open_file(&mut self, dir: Option<&std::path::Path>, filters: &[(&str, &str)]) -> Option<std::path::PathBuf> {
        let filters = filters.iter().map(|(n, p)| (n.to_string(), p.to_string())).collect();
        self.answer(Request::OpenOne(dir.map(Into::into), filters))?.into_iter().next()
    }
}

/// The window's side of [`DrawnDialogs`]: the request shown and the command
/// (`C`) that made it, run again with the answer; or a question of Check for
/// Updates. A file dialog it shows is [`Questions::files`]: the window draws
/// it and passes it the pointer and the keys, and hands what they give to
/// [`Questions::files_outcome`].
pub struct Questions<C> {
    asked: Option<(Request, C)>,
    approved: Vec<(Request, Vec<std::path::PathBuf>)>,
    update: Option<crate::update::Then>,
    files: Option<crate::files::FileDialog>,
}

impl<C> Default for Questions<C> {
    fn default() -> Self {
        Questions { asked: None, approved: Vec::new(), update: None, files: None }
    }
}

/// What the answer to a question asks the window to do.
#[derive(Debug)]
pub enum Answered<C> {
    Nothing,
    /// Draw again: the file dialog changed, or went away.
    Redraw,
    /// Run the command again: its question is now answered.
    Run(C),
    /// Hand it to [`crate::update::then`].
    Update(crate::update::Then),
}

impl<C> Questions<C> {
    /// The dialogs for one command; each answer given so far in its chain is
    /// given once by each, until [`Questions::done`].
    pub fn dialogs(&mut self, sys: SystemDialogs) -> DrawnDialogs {
        DrawnDialogs { sys, approved: self.approved.clone(), asked: None }
    }

    /// After the command `cmd` ran with `d`: the question it asked, to show
    /// (Yes and No in the language of the app), and `cmd` waits for the
    /// answer. A file dialog it asked for is not returned but kept in
    /// [`Questions::files`].
    pub fn after(&mut self, d: DrawnDialogs, cmd: C) -> Option<crate::message::Message> {
        use crate::files::{FileDialog, Filter, Mode};
        let r = d.asked?;
        let shown = match &r {
            Request::Confirm(title, text) => {
                // What a page confirms deletes, uninstalls or changes the system: a warning.
                Some(
                    crate::message::Message::question(title, text, rt_core::i18n::tr("Yes"), rt_core::i18n::tr("No"))
                        .with_icon(crate::message::Icon::Warning),
                )
            }
            Request::Folder(title) => {
                self.files = Some(FileDialog::new(Mode::Folder, title, None, Vec::new(), ""));
                None
            }
            Request::Save(name, (kind, pattern), dir) => {
                let mut filters = vec![Filter::new(kind, pattern)];
                if !matches!(pattern.as_str(), "*" | "*.*") {
                    filters.push(Filter::all());
                }
                self.files = Some(FileDialog::new(Mode::Save, rt_core::i18n::tr("Save"), dir.as_deref(), filters, name));
                None
            }
            Request::Open => {
                self.files = Some(FileDialog::new(Mode::Open { multi: true }, rt_core::i18n::tr("Open"), None, Vec::new(), ""));
                None
            }
            Request::OpenOne(dir, filters) => {
                let filters = filters.iter().map(|(n, p)| Filter::new(n, p)).collect();
                self.files = Some(FileDialog::new(Mode::Open { multi: false }, rt_core::i18n::tr("Open"), dir.as_deref(), filters, ""));
                None
            }
        };
        self.asked = Some((r, cmd));
        shown
    }

    /// A question of Check for Updates ([`crate::update::Show::Ask`]): the
    /// message to show; on yes, [`Answered::Update`].
    pub fn ask_update(&mut self, title: &str, text: &str, then: crate::update::Then) -> crate::message::Message {
        self.forget();
        self.update = Some(then);
        crate::message::Message::question(title, text, rt_core::i18n::tr("Yes"), rt_core::i18n::tr("No"))
    }

    /// The answer to the question shown: on yes, the command to run again
    /// (its question is then yes) or the update's next step; on no, nothing.
    pub fn answer(&mut self, yes: bool) -> Answered<C> {
        if let Some(t) = self.update.take() {
            return if yes { Answered::Update(t) } else { Answered::Nothing };
        }
        match self.asked.take() {
            Some((q, cmd)) if yes => {
                self.approved.push((q, Vec::new()));
                Answered::Run(cmd)
            }
            _ => {
                self.approved.clear();
                Answered::Nothing
            }
        }
    }

    /// The file dialog shown, if one is.
    pub fn files(&mut self) -> Option<&mut crate::files::FileDialog> {
        self.files.as_mut()
    }

    /// What the file dialog's pointer or key gave: on a choice, the command
    /// to run again with it; cancelled, the dialog goes away.
    pub fn files_outcome(&mut self, o: crate::files::Outcome) -> Answered<C> {
        use crate::files::Outcome;
        match o {
            Outcome::Nothing => Answered::Nothing,
            Outcome::Redraw => Answered::Redraw,
            Outcome::Cancelled => {
                self.forget();
                Answered::Redraw
            }
            Outcome::Chosen(paths) => {
                self.files = None;
                match self.asked.take() {
                    Some((q, cmd)) => {
                        self.approved.push((q, paths));
                        Answered::Run(cmd)
                    }
                    None => Answered::Redraw,
                }
            }
        }
    }

    /// After the command ran again: when it asked nothing new, its chain of
    /// answers is over.
    pub fn done(&mut self) {
        if self.asked.is_none() {
            self.approved.clear();
        }
    }

    /// Whether a question or a file dialog waits for its answer.
    pub fn waiting(&self) -> bool {
        self.asked.is_some() || self.update.is_some()
    }

    /// The question shown went away unanswered (another message took its place).
    pub fn forget(&mut self) {
        self.asked = None;
        self.update = None;
        self.files = None;
        self.approved.clear();
    }
}
impl Effects {
    pub fn save(&mut self) {
        self.save = true;
    }

    pub fn redraw(&mut self) {
        self.redraw = true;
    }

    pub fn menus(&mut self) {
        self.menu_dirty = true;
    }

    pub fn info(&mut self, title: &str, text: &str) {
        self.info = Some((title.to_string(), text.to_string()));
        self.redraw = true;
    }

    /// What was noted so far; the page starts again from nothing.
    pub fn take(&mut self) -> Effects {
        std::mem::take(self)
    }

    pub fn is_empty(&self) -> bool {
        *self == Effects::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taking_empties_the_effects() {
        let mut e = Effects::default();
        assert!(e.is_empty());
        e.info("a", "b");
        e.menus();
        let t = e.take();
        assert!(t.redraw && t.menu_dirty && t.info == Some(("a".into(), "b".into())));
        assert!(e.is_empty());
    }

    #[test]
    fn a_question_is_drawn_then_the_command_runs_again_approved() {
        let sys = || SystemDialogs {
            #[cfg(windows)]
            hwnd: std::ptr::null_mut(),
        };
        let mut q: Questions<u8> = Questions::default();
        // The first run: no for now, and the question is shown.
        let mut d = q.dialogs(sys());
        assert!(!d.confirm("Delete", "Sure?"));
        let shown = q.after(d, 7).expect("a question");
        assert!(shown.is_question() && shown.text == "Sure?" && q.waiting());
        // Yes: the command again, and the same question is yes, once.
        assert!(matches!(q.answer(true), Answered::Run(7)));
        let mut d = q.dialogs(sys());
        assert!(d.confirm("Delete", "Sure?"));
        assert!(!d.confirm("Delete", "Sure?"), "only once");
        q.done();
        // Another question is not approved by it; no answers nothing.
        let mut d = q.dialogs(sys());
        assert!(!d.confirm("Move", "Sure?"));
        assert!(q.after(d, 8).is_some());
        assert!(matches!(q.answer(false), Answered::Nothing));
        assert!(!q.waiting());
        // A question of Check for Updates.
        let m = q.ask_update("Check for updates", "Restart?", crate::update::Then::Restart("x.exe".into()));
        assert!(m.is_question() && q.waiting());
        assert!(matches!(q.answer(true), Answered::Update(crate::update::Then::Restart(_))));
        // A command that asked nothing shows nothing.
        let d = q.dialogs(sys());
        assert!(q.after(d, 9).is_none());
    }

    #[test]
    fn a_folder_then_a_question_keep_their_answers_in_turn() {
        let sys = || SystemDialogs {
            #[cfg(windows)]
            hwnd: std::ptr::null_mut(),
        };
        // A command that asks for a folder, then whether to go on.
        let run = |d: &mut DrawnDialogs| -> Option<std::path::PathBuf> {
            let dir = d.pick_folder("Where")?;
            d.confirm("Move", "Sure?").then_some(dir)
        };
        let mut q: Questions<u8> = Questions::default();
        let mut d = q.dialogs(sys());
        assert_eq!(run(&mut d), None);
        assert!(q.after(d, 1).is_none(), "a file dialog, not a message");
        assert!(q.files().is_some() && q.waiting());
        let chosen = std::env::temp_dir();
        let Answered::Run(1) = q.files_outcome(crate::files::Outcome::Chosen(vec![chosen.clone()])) else { panic!("runs again") };
        assert!(q.files().is_none());
        // Again: the folder is given, the question is asked.
        let mut d = q.dialogs(sys());
        assert_eq!(run(&mut d), None);
        assert!(q.after(d, 1).is_some_and(|m| m.is_question()));
        q.done();
        assert!(matches!(q.answer(true), Answered::Run(1)));
        // And again: both answers are given.
        let mut d = q.dialogs(sys());
        assert_eq!(run(&mut d), Some(chosen));
        assert!(q.after(d, 1).is_none());
        q.done();
        let mut d = q.dialogs(sys());
        assert_eq!(run(&mut d), None, "the chain is over");
        // Cancelling a file dialog forgets the chain.
        assert!(q.after(d, 1).is_none());
        assert!(matches!(q.files_outcome(crate::files::Outcome::Cancelled), Answered::Redraw));
        assert!(!q.waiting() && q.files().is_none());
    }
}
