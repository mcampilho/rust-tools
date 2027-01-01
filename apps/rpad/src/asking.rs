//! The questions and the Open, Save and folder windows, drawn in rpad's window in its theme (Windows' own
//! have no dark mode).
//!
//! The application asks through [`crate::app::Host`] and wants the answer at once, but a drawn window
//! answers later. So, while the window is visible, what the user starts (a command, a key, a click) runs
//! in "drawn" mode: a question with no answer yet is noted and gets the answer that changes nothing
//! (Cancel, No, no file), the run ends, the question is shown, and its answer is kept and the same thing
//! runs again; it asks the next question, if there is one, until nothing new is asked.

use crate::app::Answer;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;

/// What the application asked.
#[derive(Clone, Debug, PartialEq)]
pub enum Req {
    /// Save the changes to this document?
    AskSave(String),
    /// A yes-or-no question: title and text.
    Confirm(String, String),
    /// Files to open, starting in this folder.
    Open(Option<PathBuf>),
    /// Where to save: the name suggested and the folder.
    Save(String, Option<PathBuf>),
    /// The folder to search in.
    Folder,
    /// The editor's font: face and size.
    Font(String, f32),
}

/// The answer the user gave.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Answer(Answer),
    Yes(bool),
    Paths(Vec<PathBuf>),
    Font(Option<(String, f32)>),
}

/// What runs again once a question is answered.
#[derive(Clone, Debug)]
pub enum Again {
    Command(crate::app::commands::Command),
    Action(crate::ui::UiAction),
    Key(crate::app::input::KeyInput),
    /// Enter in a palette that asked for text.
    Prompt(crate::app::PromptKind, String),
    Quit,
}

/// The drawn mode of the host and the answers of the run under way.
#[derive(Default)]
pub struct Drawn {
    /// Questions are drawn (the window is visible and the user started what runs).
    pub on: Cell<bool>,
    answers: RefCell<Vec<(Req, Reply)>>,
    asked: RefCell<Option<Req>>,
}

impl Drawn {
    /// The answer already given to `req`; or, the first time it is asked, None, after noting it.
    pub fn reply(&self, req: Req) -> Option<Reply> {
        if let Some((_, r)) = self.answers.borrow().iter().find(|(q, _)| *q == req) {
            return Some(r.clone());
        }
        let mut asked = self.asked.borrow_mut();
        if asked.is_none() {
            *asked = Some(req);
        }
        None
    }

    /// The question the last run left unanswered.
    pub fn take_asked(&self) -> Option<Req> {
        self.asked.borrow_mut().take()
    }

    /// Keeps the user's answer for the next run.
    pub fn answer(&self, req: Req, reply: Reply) {
        self.answers.borrow_mut().push((req, reply));
    }

    /// Nothing more to ask: the answers are forgotten.
    pub fn clear(&self) {
        self.answers.borrow_mut().clear();
        self.asked.borrow_mut().take();
    }
}

/// A question on screen.
pub enum View {
    Message(rt_ui::message::Message),
    Files(Box<rt_ui::files::FileDialog>),
    Font(Box<rt_ui::font::FontDialog>),
}

/// The question over the window, and what runs again once it is answered.
pub struct Asking {
    pub req: Req,
    pub again: Again,
    pub view: View,
}

impl Asking {
    pub fn new(req: Req, again: Again) -> Asking {
        use crate::i18n::{tf, tr};
        use rt_ui::files::{FileDialog, Mode};
        let view = match &req {
            Req::AskSave(name) => View::Message(rt_ui::message::Message::choice(
                "rpad",
                &tf("Do you want to save changes to {}?", &[name]),
                &[&tr("Save"), &tr("Don't Save"), &tr("Cancel")],
            )),
            Req::Confirm(title, text) => {
                View::Message(rt_ui::message::Message::question(title, text, "OK", &tr("Cancel")).with_icon(rt_ui::message::Icon::Warning))
            }
            Req::Open(dir) => {
                View::Files(Box::new(FileDialog::new(Mode::Open { multi: true }, &tr("Open"), dir.as_deref(), filters(), "")))
            }
            Req::Save(name, dir) => {
                View::Files(Box::new(FileDialog::new(Mode::Save, tr("Save As…").trim_end_matches('…'), dir.as_deref(), filters(), name)))
            }
            Req::Folder => View::Files(Box::new(FileDialog::new(Mode::Folder, &tr("Choose the folder to search"), None, Vec::new(), ""))),
            Req::Font(face, size) => View::Font(Box::new(rt_ui::font::FontDialog::new(&tr("Font"), face, *size))),
        };
        Asking { req, again, view }
    }

    /// The reply that says no (Esc, Cancel, a click on No).
    pub fn refused(&self) -> Reply {
        match self.req {
            Req::AskSave(_) => Reply::Answer(Answer::Cancel),
            Req::Confirm(..) => Reply::Yes(false),
            Req::Open(_) | Req::Save(..) | Req::Folder => Reply::Paths(Vec::new()),
            Req::Font(..) => Reply::Font(None),
        }
    }

    /// The reply of a message's button.
    pub fn button(&self, i: usize) -> Reply {
        match self.req {
            Req::AskSave(_) => Reply::Answer([Answer::Yes, Answer::No, Answer::Cancel].get(i).copied().unwrap_or(Answer::Cancel)),
            _ => Reply::Yes(i == 0),
        }
    }
}

/// The kinds of file the Open and Save windows offer (as Windows' own did).
fn filters() -> Vec<rt_ui::files::Filter> {
    use crate::i18n::tr;
    use rt_ui::files::Filter;
    vec![
        Filter::all(),
        Filter::new(&tr("Text files"), "*.txt;*.log;*.md;*.markdown"),
        Filter::new(&tr("Source code"), "*.rs;*.c;*.h;*.cpp;*.hpp;*.cs;*.java;*.js;*.ts;*.py;*.go;*.sql;*.php;*.lua;*.rb;*.kt;*.swift;*.cmake;*.mk;*.sh;*.ps1;*.bat;*.cmd"),
        Filter::new(&tr("Markup and data"), "*.xml;*.html;*.htm;*.css;*.json;*.yaml;*.yml;*.toml;*.ini;*.csproj;*.xaml;*.svg"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_noted_once_and_answered_after() {
        let d = Drawn::default();
        assert_eq!(d.reply(Req::AskSave("a".into())), None);
        assert_eq!(d.reply(Req::Folder), None, "the first question is the one shown");
        let q = d.take_asked().expect("asked");
        assert_eq!(q, Req::AskSave("a".into()));
        d.answer(q, Reply::Answer(Answer::No));
        assert_eq!(d.reply(Req::AskSave("a".into())), Some(Reply::Answer(Answer::No)));
        assert_eq!(d.reply(Req::AskSave("b".into())), None, "another document is another question");
        d.clear();
        assert_eq!(d.take_asked(), None);
        assert_eq!(d.reply(Req::AskSave("a".into())), None, "forgotten");
    }

    #[test]
    fn buttons_and_refusals() {
        let a = Asking { req: Req::AskSave("x".into()), again: Again::Quit, view: View::Message(rt_ui::message::Message::new("", "")) };
        assert_eq!(a.button(0), Reply::Answer(Answer::Yes));
        assert_eq!(a.button(1), Reply::Answer(Answer::No));
        assert_eq!(a.button(2), Reply::Answer(Answer::Cancel));
        assert_eq!(a.refused(), Reply::Answer(Answer::Cancel));
        let c = Asking { req: Req::Confirm("t".into(), "x".into()), ..a };
        assert_eq!(c.button(0), Reply::Yes(true));
        assert_eq!(c.refused(), Reply::Yes(false));
    }
}
