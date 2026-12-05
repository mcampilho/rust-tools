//! "Check for Updates…" in every app: the check and the download on a
//! thread of their own, and the questions on the way, in the system's own
//! message boxes (zenity or kdialog on Linux). Nothing goes to the network
//! unless the user asks (see `rt_sys::update`).
//!
//! The app sends the steps back to its event loop and hands each one to
//! [`step`], which asks what to ask and says what the app does next.

use rt_core::i18n::{tf, tr};
use rt_sys::update::{self, Found, Release};

/// What comes back from the threads.
#[derive(Debug)]
pub enum Step {
    Checked(Result<Found, String>),
    /// The version installed, or why not.
    Installed(String, Result<std::path::PathBuf, String>),
}

/// What the app does after a step.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// Ends: it starts again (or Scoop updates it).
    Quit,
}

/// The app's identity, and where its messages go.
pub struct Who {
    pub app: &'static str,
    pub version: &'static str,
    /// The window the questions belong to (Windows).
    #[cfg(windows)]
    pub hwnd: rt_sys::win::HWND,
}

/// Starts a check; its answer comes through `send`.
pub fn check(app: &'static str, version: &'static str, send: Box<dyn Fn(Step) + Send>) {
    std::thread::spawn(move || send(Step::Checked(update::check(app, version))));
}

fn install(who: &Who, rel: Release, send: Box<dyn Fn(Step) + Send>) {
    let (app, version) = (who.app, who.version);
    std::thread::spawn(move || {
        let r = update::install(app, version, &rel);
        send(Step::Installed(rel.version, r));
    });
}

fn info(who: &Who, title: &str, text: &str) {
    #[cfg(windows)]
    {
        use rt_sys::win::dialogs::{message, Buttons, Icon};
        message(who.hwnd, title, text, Buttons::Ok, Icon::Info);
    }
    #[cfg(not(windows))]
    {
        let _ = who;
        rt_sys::linux::dialogs::info(title, text);
    }
}

fn error(who: &Who, title: &str, text: &str) {
    #[cfg(windows)]
    {
        use rt_sys::win::dialogs::{message, Buttons, Icon};
        message(who.hwnd, title, text, Buttons::Ok, Icon::Error);
    }
    #[cfg(not(windows))]
    {
        let _ = who;
        rt_sys::linux::dialogs::error(title, text);
    }
}

fn ask(who: &Who, title: &str, text: &str) -> bool {
    #[cfg(windows)]
    {
        use rt_sys::win::dialogs::{message, Answer, Buttons, Icon};
        message(who.hwnd, title, text, Buttons::OkCancel, Icon::Question) == Answer::Ok
    }
    #[cfg(not(windows))]
    {
        let _ = who;
        rt_sys::linux::dialogs::confirm(title, text)
    }
}

/// What a step asks the app to show or do. A window that draws its own
/// messages (in its theme) shows `Tell` and `Ask` itself and, on yes, hands
/// the `Then` to [`then`]; [`step`] does it all with the system's boxes.
#[derive(Debug)]
pub enum Show {
    Nothing,
    /// Ends: it starts again (or Scoop updates it).
    Quit,
    /// A message: title, text, and whether it says something went wrong.
    Tell(String, String, bool),
    /// A question: title, text, and what to do on yes.
    Ask(String, String, Then),
}

/// What to do when the user says yes to a [`Show::Ask`].
#[derive(Debug)]
pub enum Then {
    /// Close, and let Scoop update the app.
    Scoop,
    Install(Release),
    /// Start the new version from this program, and close.
    Restart(std::path::PathBuf),
}

/// What to show for one step; nothing is asked or started here.
pub fn plan(who: &Who, s: Step) -> Show {
    let title = tr("Check for updates").to_string();
    match s {
        Step::Checked(Ok(Found::UpToDate)) => {
            Show::Tell(title, tf("You have the latest version of {} ({}).", &[who.app, who.version]), false)
        }
        Step::Checked(Ok(Found::Newer(rel))) => {
            let news = tf("{} {} is available (you have {}).", &[who.app, &rel.version, who.version]);
            if update::installed_by_scoop(who.app) {
                let text = format!(
                    "{news}\n\n{}",
                    tf(
                        "{} was installed with Scoop. Update it with Scoop now? {} closes, and Scoop updates it in a console window.",
                        &[who.app, who.app]
                    )
                );
                return Show::Ask(title, text, Then::Scoop);
            }
            let text = format!(
                "{news}\n\n{}\n{}",
                tr("Download and install it now? The download is checked against its published SHA-256 sum."),
                tf("What is new: {}", &[&rel.page])
            );
            Show::Ask(title, text, Then::Install(rel))
        }
        Step::Checked(Err(e)) => Show::Tell(title, tf("Could not check for updates: {}", &[&e]), true),
        Step::Installed(v, Ok(exe)) => {
            Show::Ask(title, tf("{} was updated to {}. Start the new version now?", &[who.app, &v]), Then::Restart(exe))
        }
        Step::Installed(_, Err(e)) => Show::Tell(title, tf("The update failed, and nothing was changed: {}", &[&e]), true),
    }
}

/// Does what the user said yes to; the next steps come through `send`.
/// Returns `Quit`, a message (it failed) or nothing.
pub fn then(who: &Who, t: Then, send: Box<dyn Fn(Step) + Send>) -> Show {
    let title = tr("Check for updates").to_string();
    match t {
        Then::Scoop => match update::scoop_update(who.app) {
            Ok(()) => Show::Quit,
            Err(e) => Show::Tell(title, tf("Scoop could not be started: {}", &[&e]), true),
        },
        Then::Install(rel) => {
            install(who, rel, send);
            Show::Nothing
        }
        Then::Restart(exe) => match update::restart(&exe) {
            Ok(()) => Show::Quit,
            Err(e) => Show::Tell(title, tf("It could not be started: {}", &[&e]), true),
        },
    }
}

/// Handles one step with the system's message boxes: tells, asks, and starts
/// the next one through `send`.
pub fn step(who: &Who, s: Step, send: Box<dyn Fn(Step) + Send>) -> Next {
    let mut show = plan(who, s);
    let mut send = Some(send);
    loop {
        show = match show {
            Show::Nothing => return Next::Nothing,
            Show::Quit => return Next::Quit,
            Show::Tell(title, text, false) => {
                info(who, &title, &text);
                return Next::Nothing;
            }
            Show::Tell(title, text, true) => {
                error(who, &title, &text);
                return Next::Nothing;
            }
            Show::Ask(title, text, t) => {
                if !ask(who, &title, &text) {
                    return Next::Nothing;
                }
                match send.take() {
                    Some(s) => then(who, t, s),
                    None => return Next::Nothing,
                }
            }
        };
    }
}
