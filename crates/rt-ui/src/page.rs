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
}

/// The dialogs a page gets from a window that draws its questions (in its
/// theme: Windows' message box has no dark mode). A question is noted and
/// answered no for now; the window shows it ([`Questions::after`]) and, when
/// the user says yes, runs the same command again, and the same question is
/// then answered yes. The rest are the system's dialogs.
pub struct DrawnDialogs {
    pub sys: SystemDialogs,
    approved: Option<(String, String)>,
    asked: Option<(String, String)>,
}

impl Dialogs for DrawnDialogs {
    fn confirm(&mut self, title: &str, text: &str) -> bool {
        if self.approved.as_ref().is_some_and(|(t, x)| t == title && x == text) {
            self.approved = None;
            return true;
        }
        self.asked.get_or_insert_with(|| (title.to_string(), text.to_string()));
        false
    }
    fn pick_folder(&mut self, title: &str) -> Option<std::path::PathBuf> {
        self.sys.pick_folder(title)
    }
    fn save_file(&mut self, name: &str, kind: (&str, &str), dir: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
        self.sys.save_file(name, kind, dir)
    }
    fn open_files(&mut self) -> Vec<std::path::PathBuf> {
        self.sys.open_files()
    }
}

/// The window's side of [`DrawnDialogs`]: the question shown and the command
/// (`C`) that asked it, run again on yes; or a question of Check for Updates.
pub struct Questions<C> {
    asked: Option<((String, String), C)>,
    approved: Option<(String, String)>,
    update: Option<crate::update::Then>,
}

impl<C> Default for Questions<C> {
    fn default() -> Self {
        Questions { asked: None, approved: None, update: None }
    }
}

/// What the answer to a question asks the window to do.
#[derive(Debug)]
pub enum Answered<C> {
    Nothing,
    /// Run the command again: its question is now yes.
    Run(C),
    /// Hand it to [`crate::update::then`].
    Update(crate::update::Then),
}

impl<C> Questions<C> {
    /// The dialogs for one command; an approved question is answered yes once
    /// by each, until [`Questions::done`].
    pub fn dialogs(&mut self, sys: SystemDialogs) -> DrawnDialogs {
        DrawnDialogs { sys, approved: self.approved.clone(), asked: None }
    }

    /// After the command `cmd` ran with `d`: the question it asked, to show
    /// (Yes and No in the language of the app), and `cmd` waits for the answer.
    pub fn after(&mut self, d: DrawnDialogs, cmd: C) -> Option<crate::message::Message> {
        let (title, text) = d.asked?;
        let m = crate::message::Message::question(&title, &text, rt_core::i18n::tr("Yes"), rt_core::i18n::tr("No"));
        self.asked = Some(((title, text), cmd));
        Some(m)
    }

    /// A question of Check for Updates ([`crate::update::Show::Ask`]): the
    /// message to show; on yes, [`Answered::Update`].
    pub fn ask_update(&mut self, title: &str, text: &str, then: crate::update::Then) -> crate::message::Message {
        self.asked = None;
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
                self.approved = Some(q);
                Answered::Run(cmd)
            }
            _ => Answered::Nothing,
        }
    }

    /// After the command ran again: an approval it did not use is dropped.
    pub fn done(&mut self) {
        self.approved = None;
    }

    /// Whether a question waits for its answer.
    pub fn waiting(&self) -> bool {
        self.asked.is_some() || self.update.is_some()
    }

    /// The question shown went away unanswered (another message took its place).
    pub fn forget(&mut self) {
        self.asked = None;
        self.update = None;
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
}
