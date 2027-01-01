//! rpad: a portable, offline text editor for Windows and Linux.
//!
//! The window is driven by winit and every frame is rendered on the CPU
//! (tiny-skia + ab_glyph) into a softbuffer surface, so the program needs no
//! GPU runtime, DLLs beyond the operating system, or bundled assets. Frames
//! are produced only in response to input, timers (caret blink) or
//! background work.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod asking;
mod doc;
mod i18n;
mod input;
mod io;
mod links;
#[cfg(not(windows))]
mod linux;
mod menus;
#[cfg(windows)]
mod notepad;
mod render;
mod search;
mod storage;
mod syntax;
mod tools;
mod trace;
mod ui;
#[cfg(windows)]
mod win;

use app::commands::{Command, M};
use app::input::{Key, KeyInput};
use app::settings::{Settings, ThemePref};
use app::{Answer, App, Focus, Host};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ui::gfx::{Color, Gfx, Rect};
use ui::{Input, Role, UiAction, WId, Widget};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Fullscreen, Theme as WinTheme, Window, WindowId};

const DEFAULT_ACCENT: u32 = 0x0067C0;
const TOOLTIP_DELAY: Duration = Duration::from_millis(600);
const DISK_CHECK: Duration = Duration::from_secs(2);

enum UserEvent {
    A11y(accesskit_winit::Event),
    /// Background work finished (search in files, match counting).
    Wake,
    /// A step of Check for Updates.
    Update(rt_ui::update::Step),
    /// A print job ended: the document's name, and the pages printed or why not.
    #[cfg(windows)]
    Printed(String, Result<u32, String>),
    /// The change of who runs in place of Notepad ended: what was asked (on) and how it went.
    #[cfg(windows)]
    Notepad(bool, Result<(), String>),
    #[cfg(windows)]
    Win(win::WinMsg),
    #[cfg(not(windows))]
    Shell(linux::shell::Msg),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        UserEvent::A11y(e)
    }
}

// ---------------------------------------------------------------- host

/// Native dialogs and services for the application logic.
struct WinHost {
    #[cfg(windows)]
    hwnd: windows_sys::Win32::Foundation::HWND,
    /// A message (title, text) to show in the window, in its theme.
    message: std::cell::RefCell<Option<(String, String, rt_gfx::dialog::Icon)>>,
    /// While on, questions are drawn in the window (see `asking`).
    drawn: asking::Drawn,
}

/// The system's own dialogs: used while the window is not on screen (a quit from the notification area,
/// files opened at start).
trait Sys {
    fn ask_save(&self, name: &str) -> Answer;
    fn confirm(&self, title: &str, text: &str) -> bool;
    fn error(&self, title: &str, text: &str);
    fn open_dialog(&self, dir: Option<&Path>) -> Vec<PathBuf>;
    fn save_dialog(&self, name: &str, dir: Option<&Path>) -> Option<PathBuf>;
    fn pick_folder(&self) -> Option<PathBuf>;
    fn choose_font(&self, face: &str, size: f32) -> Option<(String, f32)>;
    fn clipboard_get(&self) -> Option<String>;
    fn clipboard_set(&self, text: &str);
    fn reveal(&self, path: &Path);
}

impl Host for WinHost {
    fn ask_save(&self, name: &str) -> Answer {
        if !self.drawn.on.get() {
            return Sys::ask_save(self, name);
        }
        match self.drawn.reply(asking::Req::AskSave(name.to_string())) {
            Some(asking::Reply::Answer(a)) => a,
            _ => Answer::Cancel,
        }
    }
    fn confirm(&self, title: &str, text: &str) -> bool {
        if !self.drawn.on.get() {
            return Sys::confirm(self, title, text);
        }
        matches!(self.drawn.reply(asking::Req::Confirm(title.to_string(), text.to_string())), Some(asking::Reply::Yes(true)))
    }
    fn info(&self, title: &str, text: &str) {
        *self.message.borrow_mut() = Some((title.to_string(), text.to_string(), rt_gfx::dialog::Icon::None));
    }
    fn error(&self, title: &str, text: &str) {
        if self.drawn.on.get() {
            *self.message.borrow_mut() = Some((title.to_string(), text.to_string(), rt_gfx::dialog::Icon::Error));
        } else {
            Sys::error(self, title, text);
        }
    }
    fn open_dialog(&self, dir: Option<&Path>) -> Vec<PathBuf> {
        if !self.drawn.on.get() {
            return Sys::open_dialog(self, dir);
        }
        match self.drawn.reply(asking::Req::Open(dir.map(Path::to_path_buf))) {
            Some(asking::Reply::Paths(p)) => p,
            _ => Vec::new(),
        }
    }
    fn save_dialog(&self, name: &str, dir: Option<&Path>) -> Option<PathBuf> {
        if !self.drawn.on.get() {
            return Sys::save_dialog(self, name, dir);
        }
        match self.drawn.reply(asking::Req::Save(name.to_string(), dir.map(Path::to_path_buf))) {
            Some(asking::Reply::Paths(p)) => p.into_iter().next(),
            _ => None,
        }
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        if !self.drawn.on.get() {
            return Sys::pick_folder(self);
        }
        match self.drawn.reply(asking::Req::Folder) {
            Some(asking::Reply::Paths(p)) => p.into_iter().next(),
            _ => None,
        }
    }
    fn choose_font(&self, face: &str, size: f32) -> Option<(String, f32)> {
        if !self.drawn.on.get() {
            return Sys::choose_font(self, face, size);
        }
        match self.drawn.reply(asking::Req::Font(face.to_string(), size)) {
            Some(asking::Reply::Font(f)) => f,
            _ => None,
        }
    }
    fn clipboard_get(&self) -> Option<String> {
        Sys::clipboard_get(self)
    }
    fn clipboard_set(&self, text: &str) {
        Sys::clipboard_set(self, text);
    }
    fn reveal(&self, path: &Path) {
        Sys::reveal(self, path);
    }
}

#[cfg(windows)]
impl Sys for WinHost {
    fn ask_save(&self, name: &str) -> Answer {
        use win::dialogs::{message, Answer as A, Buttons, Icon};
        match message(self.hwnd, "rpad", &i18n::tf("Do you want to save changes to {}?", &[name]), Buttons::YesNoCancel, Icon::Warning) {
            A::Yes => Answer::Yes,
            A::No => Answer::No,
            _ => Answer::Cancel,
        }
    }
    fn confirm(&self, title: &str, text: &str) -> bool {
        use win::dialogs::{message, Answer as A, Buttons, Icon};
        matches!(message(self.hwnd, title, text, Buttons::OkCancel, Icon::Question), A::Ok | A::Yes)
    }
    fn error(&self, title: &str, text: &str) {
        use win::dialogs::{message, Buttons, Icon};
        message(self.hwnd, title, text, Buttons::Ok, Icon::Error);
    }
    fn open_dialog(&self, dir: Option<&Path>) -> Vec<PathBuf> {
        win::dialogs::open_files(self.hwnd, dir)
    }
    fn save_dialog(&self, name: &str, dir: Option<&Path>) -> Option<PathBuf> {
        win::dialogs::save_file(self.hwnd, name, dir)
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        win::dialogs::pick_folder(self.hwnd, &i18n::tr("Choose the folder to search"))
    }
    fn choose_font(&self, face: &str, size: f32) -> Option<(String, f32)> {
        win::dialogs::choose_font(self.hwnd, face, size)
    }
    fn clipboard_get(&self) -> Option<String> {
        win::get_clipboard()
    }
    fn clipboard_set(&self, text: &str) {
        win::set_clipboard(text);
    }
    fn reveal(&self, path: &Path) {
        win::reveal_in_explorer(path);
    }
}

#[cfg(not(windows))]
impl Sys for WinHost {
    fn ask_save(&self, name: &str) -> Answer {
        linux::dialogs::ask_save(&i18n::tf("Do you want to save changes to {}?", &[name]))
    }
    fn confirm(&self, title: &str, text: &str) -> bool {
        linux::dialogs::confirm(title, text)
    }
    fn error(&self, title: &str, text: &str) {
        linux::dialogs::error(title, text);
    }
    fn open_dialog(&self, dir: Option<&Path>) -> Vec<PathBuf> {
        linux::dialogs::open_files(dir)
    }
    fn save_dialog(&self, name: &str, dir: Option<&Path>) -> Option<PathBuf> {
        linux::dialogs::save_file(name, dir)
    }
    fn pick_folder(&self) -> Option<PathBuf> {
        linux::dialogs::pick_folder(&i18n::tr("Choose the folder to search"))
    }
    fn choose_font(&self, face: &str, size: f32) -> Option<(String, f32)> {
        linux::dialogs::choose_font(face, size)
    }
    fn clipboard_get(&self) -> Option<String> {
        linux::get_clipboard()
    }
    fn clipboard_set(&self, text: &str) {
        linux::set_clipboard(text);
    }
    fn reveal(&self, path: &Path) {
        linux::reveal(path);
    }
}

// ---------------------------------------------------------------- shell

struct Win {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    adapter: accesskit_winit::Adapter,
    #[cfg(windows)]
    menu: Option<win::menu::MenuBar>,
}

struct Shell {
    app: App,
    gfx: Gfx,
    input: Input,
    widgets: Vec<Widget>,
    win: Option<Win>,
    host: WinHost,
    proxy: EventLoopProxy<UserEvent>,
    mods: ModifiersState,
    cursor: Option<(f32, f32)>,
    system_dark: bool,
    accent: Color,
    theme_pref: Option<ThemePref>,
    /// Recent files the menu was built with.
    #[cfg(windows)]
    menu_recent: Vec<PathBuf>,
    /// Pressed widget (activates on release over the same widget).
    pressed: Option<WId>,
    editor_drag: bool,
    /// The bar between two views is being dragged.
    split_drag: bool,
    /// A tab is pressed: which one, where, and whether it is being dragged.
    tab_press: Option<(usize, f32, bool)>,
    hover_since: Instant,
    blink: Option<Duration>,
    blink_at: Instant,
    focused: bool,
    last_autoscroll: Instant,
    /// Redraw once edits settle (folds and outline are recomputed lazily).
    idle_redraw: Option<Instant>,
    /// Files arrived from another launch: draw once the window is ready (visible, not minimized, with a
    /// size), or at this time at the latest.
    ready_redraw: Option<Instant>,
    /// When to look again for files other programs changed.
    disk_check: Instant,
    seen_edit: Instant,
    ime_rect: Option<Rect>,
    cursor_icon: CursorIcon,
    args: Vec<PathBuf>,
    /// Resident mode: closing the window hides it to the notification area.
    tray: bool,
    hidden: bool,
    /// The window was last maximized: done when it is first shown.
    maximize_on_show: bool,
    /// Theme the native menus were last drawn with (dark or not).
    menu_dark: Option<bool>,
    #[cfg(not(windows))]
    shell: Option<linux::shell::Shell>,
    /// The message shown over the window (About, the help...), and where
    /// its panel and OK button were drawn.
    dialog: Option<(String, String, rt_gfx::dialog::Icon, Rect, Rect)>,
    /// A question, or the Open, Save, folder or font window, drawn over the window (see `asking`).
    asking: Option<asking::Asking>,
    /// The Print dialog, drawn over the window, and what it prints.
    #[cfg(windows)]
    printing: Option<(rt_ui::printing::PrintDialog, rt_ui::print::TextJob)>,
    /// The Default app panel (File › Windows Integration).
    #[cfg(windows)]
    assoc: Option<rt_ui::assoc::AssocPanel>,
}

fn theme_for(pref: ThemePref) -> Option<WinTheme> {
    match pref {
        ThemePref::Dark => Some(WinTheme::Dark),
        ThemePref::Light => Some(WinTheme::Light),
        ThemePref::System => None,
    }
}

impl Shell {
    fn theme(&self) -> ui::theme::Theme {
        let dark = match self.app.settings.theme {
            ThemePref::Dark => true,
            ThemePref::Light => false,
            ThemePref::System => self.system_dark,
        };
        ui::theme::Theme::new(dark, self.accent)
    }

    fn redraw(&self) {
        if let Some(w) = &self.win {
            w.window.request_redraw();
        }
    }

    fn top_layer(&self) -> u8 {
        self.widgets.iter().map(|w| w.layer).max().unwrap_or(0)
    }

    fn hit(&self, x: f32, y: f32) -> Option<&Widget> {
        let layer = self.top_layer();
        self.widgets.iter().rev().filter(|w| w.layer == layer && w.role != Role::Label && w.enabled).find(|w| w.rect.contains(x, y))
    }

    fn widget(&self, id: WId) -> Option<&Widget> {
        self.widgets.iter().find(|w| w.id == id)
    }

    fn update_hot(&mut self) -> bool {
        let hot = self.cursor.and_then(|(x, y)| self.hit(x, y)).filter(|w| w.action != UiAction::Editor).map(|w| w.id);
        if hot != self.input.hot {
            self.input.hot = hot;
            self.input.tooltip = None;
            self.hover_since = Instant::now();
            return true;
        }
        false
    }

    fn reset_blink(&mut self) {
        self.input.caret_on = true;
        self.blink_at = Instant::now();
    }

    /// Where Check for Updates sends its steps.
    fn update_sender(&self) -> Box<dyn Fn(rt_ui::update::Step) + Send> {
        let p = std::sync::Mutex::new(self.proxy.clone());
        Box::new(move |s| {
            if let Ok(p) = p.lock() {
                let _ = p.send_event(UserEvent::Update(s));
            }
        })
    }

    /// Runs `f` (what the user started) with its questions drawn in the window, when it is on screen;
    /// a question left unanswered is shown, and `again` runs once it is answered.
    fn drawn_run(&mut self, again: asking::Again, f: impl FnOnce(&mut Self)) {
        let outer = self.host.drawn.on.get();
        if outer || self.win.is_none() || self.hidden {
            return f(self);
        }
        if self.asking.is_some() || self.print_open() {
            // One question at a time: what else arrives meanwhile (a menu, the tray) waits.
            return;
        }
        self.host.drawn.on.set(true);
        let recorded = self.app.macros.mark();
        self.app.replay = None;
        f(self);
        self.host.drawn.on.set(false);
        match self.host.drawn.take_asked() {
            Some(req) => {
                // A key or a click runs again as the command it ran (the palette it came from is closed).
                let again = match (again, self.app.replay.take()) {
                    (asking::Again::Key(_) | asking::Again::Action(_), Some(app::Replay::Command(c))) => asking::Again::Command(c),
                    (asking::Again::Key(_) | asking::Again::Action(_), Some(app::Replay::Prompt(k, t))) => asking::Again::Prompt(k, t),
                    (a, _) => a,
                };
                // A macro being recorded takes it when it runs again (the text of a palette does not).
                if !matches!(again, asking::Again::Prompt(..)) {
                    self.app.macros.rewind(recorded);
                }
                self.asking = Some(asking::Asking::new(req, again));
                self.pressed = None;
                self.editor_drag = false;
                self.split_drag = false;
                self.tab_press = None;
                self.input.hot = None;
                self.input.tooltip = None;
                self.update_cursor_icon();
                self.redraw();
            }
            None => self.host.drawn.clear(),
        }
    }

    /// The question shown was answered: the answer is kept and what asked runs again.
    fn answered(&mut self, el: &ActiveEventLoop, reply: asking::Reply) {
        let Some(a) = self.asking.take() else { return };
        self.host.drawn.answer(a.req, reply);
        self.update_cursor_icon();
        match a.again {
            asking::Again::Command(c) => self.command(el, c),
            asking::Again::Action(x) => self.action(el, x),
            asking::Again::Key(k) => self.key_input(el, k),
            asking::Again::Prompt(kind, text) => {
                let again = asking::Again::Prompt(kind.clone(), text.clone());
                self.drawn_run(again, |s| {
                    s.app.prompt_done(kind, &text, &s.host);
                    s.after_action(el);
                });
            }
            asking::Again::Quit => self.quit(el),
        }
        self.redraw();
    }

    /// The window's event while a question shows: true when it went to the question.
    fn asking_event(&mut self, el: &ActiveEventLoop, event: &WindowEvent) -> bool {
        use asking::{Reply, View};
        enum Done {
            /// Not the question's: the window handles it.
            Not,
            Quiet,
            Redraw,
            Answer(Reply),
        }
        let Some(a) = &mut self.asking else { return false };
        let done = match &mut a.view {
            View::Files(f) => match f.window_event(event, self.mods) {
                None => Done::Not,
                Some(rt_ui::files::Outcome::Nothing) => Done::Quiet,
                Some(rt_ui::files::Outcome::Redraw) => Done::Redraw,
                Some(rt_ui::files::Outcome::Chosen(p)) => Done::Answer(Reply::Paths(p)),
                Some(rt_ui::files::Outcome::Cancelled) => Done::Answer(a.refused()),
            },
            View::Font(f) => match f.window_event(event, self.mods) {
                None => Done::Not,
                Some(rt_ui::font::Outcome::Nothing) => Done::Quiet,
                Some(rt_ui::font::Outcome::Redraw) => Done::Redraw,
                Some(rt_ui::font::Outcome::Chosen(face, size)) => Done::Answer(Reply::Font(Some((face, size)))),
                Some(rt_ui::font::Outcome::Cancelled) => Done::Answer(Reply::Font(None)),
            },
            View::Message(m) => match event {
                WindowEvent::CursorMoved { position, .. } => {
                    self.cursor = Some((position.x as f32, position.y as f32));
                    Done::Quiet
                }
                WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                    match self.cursor.and_then(|(x, y)| m.button_at(x, y)) {
                        Some(i) => Done::Answer(a.button(i)),
                        None => Done::Quiet,
                    }
                }
                WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => {
                    match &event.logical_key {
                        WKey::Named(NamedKey::Enter) => Done::Answer(a.button(0)),
                        WKey::Named(NamedKey::Escape) => Done::Answer(a.refused()),
                        _ => Done::Quiet,
                    }
                }
                WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. }
                | WindowEvent::DroppedFile(_)
                | WindowEvent::Ime(_) => Done::Quiet,
                _ => Done::Not,
            },
        };
        match done {
            Done::Not => return false,
            Done::Quiet => {}
            Done::Redraw => self.redraw(),
            Done::Answer(reply) => self.answered(el, reply),
        }
        true
    }
    /// Runs a command and applies its window-level side effects.
    fn command(&mut self, el: &ActiveEventLoop, cmd: Command) {
        self.drawn_run(asking::Again::Command(cmd), |s| s.run_command(el, cmd));
    }

    fn run_command(&mut self, el: &ActiveEventLoop, cmd: Command) {
        if cmd == Command::CheckUpdates {
            rt_ui::update::check("rpad", env!("CARGO_PKG_VERSION"), self.update_sender());
            return self.after_action(el);
        }
        if cmd == Command::Autostart {
            if let Err(e) = rt_sys::autostart::set("rpad", !self.app.autostart) {
                self.host.info("rpad", &i18n::tf("Cannot change how it starts: {}", &[&e]));
            }
            self.app.autostart = rt_sys::autostart::enabled("rpad");
            self.app.menu_dirty = true;
            return self.after_action(el);
        }
        #[cfg(windows)]
        {
            if cmd == Command::Print {
                self.print_active();
                return self.after_action(el);
            }
            if cmd == Command::ReplaceNotepad {
                self.replace_notepad_user();
                return self.after_action(el);
            }
            if cmd == Command::ReplaceNotepadAll {
                self.replace_notepad();
                return self.after_action(el);
            }
            if cmd == Command::DefaultEditor {
                self.assoc = Some(rt_ui::assoc::AssocPanel::new(win::assoc::spec(), &i18n::tr("Edit with rpad")));
                self.editor_drag = false;
                return self.redraw();
            }
            let action = match cmd {
                Command::ExplorerMenu if self.app.explorer_menu => Some(Integration::Unregister),
                Command::ExplorerMenu => Some(Integration::Register),
                _ => None,
            };
            if let Some(a) = action {
                let text = match integrate(a) {
                    Ok(t) | Err(t) => t,
                };
                self.app.explorer_menu = integrated_here();
                self.app.menu_dirty = true;
                self.host.info(&i18n::tr("Windows Integration"), &text);
                return self.after_action(el);
            }
        }
        self.app.dispatch(cmd, &self.host);
        self.after_action(el);
    }

    /// File › Windows Integration › Replace Windows Notepad: for this user, by the registry of this user (no
    /// administrator rights, nothing to ask).
    #[cfg(windows)]
    fn replace_notepad_user(&mut self) {
        let Ok(exe) = std::env::current_exe() else { return };
        let on = !self.app.notepad_user;
        let result = if on { rt_sys::win::notepad::user_replace(&exe) } else { rt_sys::win::notepad::user_restore(&exe) };
        self.app.notepad_user = notepad_user();
        self.app.menu_dirty = true;
        match result {
            Ok(()) => {
                self.app.notify(i18n::tr(if on { "rpad now opens in place of Windows Notepad." } else { "Windows Notepad is back." }))
            }
            Err(e) => self.host.info("rpad", &i18n::tf("Cannot change Notepad: {}", &[&e])),
        }
    }

    /// File › Windows Integration › Replace Notepad for All Programs: asks first, then Windows asks for administrator rights
    /// (on a thread: the question can stay open); the answer comes back as `UserEvent::Notepad`.
    #[cfg(windows)]
    fn replace_notepad(&mut self) {
        use crate::app::Host;
        let on = !self.app.notepad_replaced;
        if on && !Host::confirm(&self.host, &i18n::tr("Windows Integration"), &i18n::tr("rpad will open whenever Windows or a program starts Notepad (notepad.exe), for every user of this PC. Windows will ask for administrator rights. If you move or delete rpad, Notepad will not start until you choose this again from rpad's new place (or run rpad --restore-notepad). You can give Notepad back from this same menu. Continue?")) {
            return;
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(UserEvent::Notepad(on, change_notepad(on)));
        });
    }

    /// File › Print: the active document with its highlighting and line numbers, on white paper.
    #[cfg(windows)]
    fn print_active(&mut self) {
        let doc = self.app.doc();
        let text = doc.buf.text.to_string();
        let job = rt_ui::print::TextJob {
            title: doc.display_name(),
            lines: rt_ui::print::highlighted_lines(doc.lang, &text),
            line_numbers: self.app.settings.line_numbers,
            tab: self.app.tab_width(),
            wrap: true,
            pt: 10.0,
        };
        self.printing = Some((rt_ui::printing::PrintDialog::new(&job.title), job));
        self.editor_drag = false;
        self.update_cursor_icon();
        self.redraw();
    }

    /// The Print dialog is over the window.
    fn print_open(&self) -> bool {
        #[cfg(windows)]
        return self.printing.is_some();
        #[cfg(not(windows))]
        false
    }

    /// The window's event while the Print dialog shows: true when it went to the dialog.
    #[cfg(windows)]
    fn print_event(&mut self, event: &WindowEvent) -> bool {
        use rt_ui::printing::Outcome;
        let Some((d, _)) = &mut self.printing else { return false };
        let Some(o) = d.window_event(event, self.mods) else { return false };
        match o {
            Outcome::Nothing => {}
            Outcome::Redraw => self.redraw(),
            Outcome::Cancelled => {
                self.printing = None;
                self.update_cursor_icon();
                self.redraw();
            }
            Outcome::Chosen(choice) => {
                let Some((_, job)) = self.printing.take() else { return true };
                let (title, proxy) = (job.title.clone(), std::sync::Mutex::new(self.proxy.clone()));
                let started = rt_ui::print::start_on(
                    &choice,
                    move |p| rt_ui::print::print_on(p, &[], &job),
                    move |r| {
                        if let Ok(p) = proxy.lock() {
                            let _ = p.send_event(UserEvent::Printed(title, r));
                        }
                    },
                );
                match started {
                    Ok(()) => self.app.notify(i18n::tr("Printing…")),
                    Err(e) => self.host.info("rpad", &i18n::tf("Could not print: {}", &[&e])),
                }
                self.update_cursor_icon();
                self.redraw();
            }
        }
        true
    }

    /// The Default app panel is over the window (Windows).
    fn panel_open(&self) -> bool {
        #[cfg(windows)]
        return self.assoc.is_some();
        #[cfg(not(windows))]
        false
    }

    /// The Default app panel closes: the menu shows what it changed.
    #[cfg(windows)]
    fn close_assoc(&mut self) {
        self.assoc = None;
        self.app.explorer_menu = integrated_here();
        self.app.menu_dirty = true;
        self.update_cursor_icon();
        self.redraw();
    }

    fn after_action(&mut self, el: &ActiveEventLoop) {
        self.reset_blink();
        if self.app.quit {
            self.app.quit = false;
            self.quit(el);
            return;
        }
        if self.app.close_window {
            self.app.close_window = false;
            self.close(el);
            return;
        }
        if self.app.fullscreen_request {
            self.app.fullscreen_request = false;
            if let Some(w) = &self.win {
                let fs = w.window.fullscreen().is_some();
                w.window.set_fullscreen(if fs { None } else { Some(Fullscreen::Borderless(None)) });
            }
        }
        let pref = self.app.settings.theme;
        if self.theme_pref != Some(pref) {
            self.theme_pref = Some(pref);
            if let Some(w) = &self.win {
                w.window.set_theme(theme_for(pref));
            }
        }
        self.redraw();
    }

    /// The window's close button: hides to the tray in resident mode.
    fn close(&mut self, el: &ActiveEventLoop) {
        if self.tray {
            self.hide();
        } else {
            self.quit(el);
        }
    }

    /// Hides the window to the notification area, keeping documents open.
    fn hide(&mut self) {
        self.app.autosave(&self.host);
        self.app.write_recovery(false);
        self.remember_window();
        self.app.save_settings();
        if cfg!(windows) {
            if let Some(w) = &self.win {
                w.window.set_visible(false);
            }
        } else {
            // Wayland cannot hide a window, so it is closed and made again.
            self.win = None;
            self.cursor = None;
        }
        self.hidden = true;
        self.focused = false;
        self.input.hot = None;
        self.input.tooltip = None;
        // Release the frame buffer while hidden.
        self.gfx.resize(1, 1);
        self.gfx.trim_cache();
    }

    fn show(&mut self, el: &ActiveEventLoop) {
        if self.win.is_none() && !self.open_window(el) {
            return;
        }
        if let Some(w) = &self.win {
            if std::mem::take(&mut self.maximize_on_show) {
                w.window.set_maximized(true);
            }
            w.window.set_visible(true);
            w.window.set_minimized(false);
            rt_ui::window::focus(&w.window);
        }
        self.hidden = false;
        self.app.check_external_changes();
        self.app.reveal_caret = true;
        self.reset_blink();
        self.redraw();
    }

    /// Closes the window: hot exit when crash recovery is on, otherwise
    /// asks about unsaved documents.
    fn quit(&mut self, el: &ActiveEventLoop) {
        // Saves under way finish first: the exit must not cut a write short.
        self.app.wait_saves(&self.host);
        if !self.app.settings.recovery && self.app.docs.iter().any(|d| d.is_modified()) && self.hidden {
            self.show(el);
        }
        if !self.app.settings.recovery {
            let mut ok = false;
            self.drawn_run(asking::Again::Quit, |s| ok = s.app.confirm_all(&s.host));
            if !ok {
                self.redraw();
                return;
            }
        }
        #[cfg(windows)]
        win::tray::remove(self.host.hwnd);
        #[cfg(not(windows))]
        {
            self.shell = None;
        }
        self.app.stop_fif();
        self.app.finish_replace();
        self.app.write_recovery(true);
        self.remember_window();
        self.app.save_settings();
        el.exit();
    }

    fn remember_window(&mut self) {
        if let Some(w) = &self.win {
            let maximized = w.window.is_maximized();
            if !maximized && !w.window.is_minimized().unwrap_or(false) && w.window.fullscreen().is_none() {
                let s: LogicalSize<f64> = w.window.inner_size().to_logical(w.window.scale_factor());
                self.app.settings.window = Some((s.width, s.height, false));
            } else if let Some((ww, hh, _)) = self.app.settings.window {
                self.app.settings.window = Some((ww, hh, maximized));
            } else {
                self.app.settings.window = Some((1000.0, 700.0, maximized));
            }
        }
    }

    fn open_files(&mut self, el: &ActiveEventLoop, paths: &[PathBuf]) {
        let log = self.app.location.dir.clone();
        if !paths.is_empty() {
            trace::note(
                log.as_deref(),
                &format!("received {} (hidden: {}, tabs: {})", trace::paths(paths), self.hidden, self.app.docs.len()),
            );
        }
        if self.hidden {
            self.show(el);
        } else if !paths.is_empty() {
            // A window minimized to the taskbar must come back, or the file opens where nobody sees it.
            if let Some(w) = &self.win {
                if w.window.is_minimized().unwrap_or(false) {
                    w.window.set_minimized(false);
                }
            }
        }
        for p in paths {
            let ok = self.app.open_arg(p, &self.host);
            trace::note(
                log.as_deref(),
                &format!(
                    "{} {} (tabs: {}, active: {})",
                    if ok { "opened" } else { "NOT opened" },
                    p.display(),
                    self.app.docs.len(),
                    self.app.active
                ),
            );
        }
        if let Some(w) = &self.win {
            rt_ui::window::focus(&w.window);
        }
        if !paths.is_empty() {
            // The window may still be coming out of the tray or the taskbar: the frame drawn now can be
            // lost (zero size, not yet visible) and the new tab would only show after a click. Draw again
            // as soon as the window is ready (see `timers`).
            self.ready_redraw = Some(Instant::now() + Duration::from_secs(2));
        }
        self.after_action(el);
        if !paths.is_empty() && !self.hidden {
            // The files come in through a message sent by another process, and the event loop can stay
            // asleep afterwards (neither the paint request nor the timers ran until the next click:
            // handoff.log, 2026-11-24). Draw now, here, instead of waiting for a message.
            self.render();
        }
    }

    // ------------------------------------------------------------ actions

    fn action(&mut self, el: &ActiveEventLoop, a: UiAction) {
        self.drawn_run(asking::Again::Action(a.clone()), |s| s.run_action(el, a));
    }

    fn run_action(&mut self, el: &ActiveEventLoop, a: UiAction) {
        let host = &self.host;
        let app = &mut self.app;
        match a {
            UiAction::Cmd(c) => return self.run_command(el, c),
            UiAction::Tab(i) => app.activate(i),
            UiAction::CloseTab(i) => {
                app.close_doc(i, host);
            }
            UiAction::Unpin(i) => app.toggle_pin(i),
            UiAction::NewTab => return self.command(el, Command::New),
            UiAction::TabScroll(d) => return self.command(el, if d < 0 { Command::PrevTab } else { Command::NextTab }),
            UiAction::FindOpt(i) => {
                match i {
                    0 => app.find.case = !app.find.case,
                    1 => app.find.word = !app.find.word,
                    2 => app.find.regex = !app.find.regex,
                    4 => app.toggle_only(),
                    _ => app.toggle_in_selection(),
                }
                app.find.invalidate();
            }
            UiAction::FindNext => app.find_step(true, host),
            UiAction::FindPrev => app.find_step(false, host),
            UiAction::ReplaceOne => app.replace_one(host),
            UiAction::ReplaceAll => app.replace_all(host),
            UiAction::CloseFind => app.close_find(),
            UiAction::ToggleReplace => {
                app.find.replace_mode = !app.find.replace_mode;
                if !app.find.replace_mode && app.focus == Focus::Replace {
                    app.focus = Focus::Find;
                }
            }
            UiAction::Field(f) => app.focus = f,
            UiAction::NoticeReload => {
                let i = app.active;
                app.reload(i, None, host);
            }
            UiAction::NoticeKeep => app.keep_mine(),
            UiAction::NoticeDismiss => app.doc_mut().notice = None,
            UiAction::NoticeSaveAs => {
                let i = app.active;
                app.save_doc(i, true, host);
            }
            UiAction::PaletteItem(k) => {
                if let Some(p) = app.palette.as_mut() {
                    p.sel = k;
                }
                app.palette_accept(host);
            }
            UiAction::Result(k) => {
                if let Some(r) = app.results.as_mut() {
                    r.sel = k;
                }
                app.open_result(k, host);
            }
            UiAction::CloseResults => {
                app.stop_fif();
                app.results = None;
                app.focus = Focus::Editor;
            }
            UiAction::FifSearch => app.start_fif(host),
            UiAction::FifStop => app.stop_fif(),
            UiAction::FifToggleReplace => {
                app.fif.replace_mode = !app.fif.replace_mode;
                app.focus = if app.fif.replace_mode { Focus::FifReplace } else { Focus::FifQuery };
            }
            UiAction::FifReplace => app.replace_in_files(host),
            UiAction::Suggest(k) => app.take_suggestion(k),
            UiAction::FifBrowse => {
                if let Some(d) = Host::pick_folder(host) {
                    app.fif.dir.set(&d.display().to_string());
                }
                app.focus = Focus::FifDir;
            }
            UiAction::Status(k) => return self.status_menu(el, k),
            UiAction::Outline(line) => {
                app.goto_line(line, None);
                app.focus = Focus::Editor;
            }
            #[cfg(not(windows))]
            UiAction::MenuTitle(i) => {
                if self.app.menu.top == Some(i) {
                    self.app.menu.close();
                    return self.redraw();
                }
                return self.open_menu(i, false);
            }
            #[cfg(not(windows))]
            UiAction::MenuRow(l, i) => {
                let act = self.app.menu.click(l, i);
                return self.menu_act(el, act);
            }
            UiAction::Editor | UiAction::Label(_) | UiAction::None => {}
        }
        self.after_action(el);
    }

    // ------------------------------------------------------------ keyboard

    // ------------------------------------------------------------ mouse

    // ------------------------------------------------------------ frame

    /// Next time a timer needs the loop to wake up.
    fn next_wake(&mut self) -> Option<Instant> {
        let now = Instant::now();
        let mut next: Option<Instant> = None;
        let mut at = |t: Instant| next = Some(next.map_or(t, |n: Instant| n.min(t)));
        if self.focused {
            if let Some(b) = self.blink {
                at(self.blink_at + b);
            }
        }
        if let Some(t) = self.app.recovery_due {
            at(t);
        }
        if let Some((_, t)) = &self.app.toast {
            let end = *t + Duration::from_millis(3000);
            if end > now {
                at(end);
            }
        }
        if self.input.hot.is_some() && self.input.tooltip.is_none() {
            at(self.hover_since + TOOLTIP_DELAY);
        }
        if self.editor_drag && self.app.autoscroll_needed().is_some() {
            at(self.last_autoscroll + Duration::from_millis(40));
        }
        if let Some(t) = self.idle_redraw {
            at(t);
        }
        if self.app.settings.auto_reload && !self.hidden {
            at(self.disk_check.max(now));
        }
        if self.ready_redraw.is_some() {
            at(now + Duration::from_millis(10));
        }
        if self.app.fif_running() || self.app.find.counting {
            at(now + Duration::from_millis(100));
        }
        next
    }

    /// Fires due timers.
    fn timers(&mut self) {
        let now = Instant::now();
        if self.app.last_edit != self.seen_edit {
            self.seen_edit = self.app.last_edit;
            self.idle_redraw = Some(self.app.last_edit + Duration::from_millis(350));
        }
        if let Some(t) = self.idle_redraw {
            if now >= t {
                self.idle_redraw = None;
                self.app.menu_dirty = true;
                self.redraw();
            }
        }
        if let Some(limit) = self.ready_redraw {
            let state = self.win.as_ref().map(|w| {
                let size = w.window.inner_size();
                let visible = w.window.is_visible().unwrap_or(true);
                let minimized = w.window.is_minimized().unwrap_or(false);
                (visible, minimized, size.width, size.height)
            });
            let ready = state.is_some_and(|(v, m, w, h)| v && !m && w > 0 && h > 0);
            if ready || now >= limit || self.win.is_none() {
                self.ready_redraw = None;
                let log = self.app.location.dir.clone();
                trace::note(
                    log.as_deref(),
                    &format!("redraw after hand-off: ready {ready}, (visible, minimized, w, h) {state:?}, hidden {}", self.hidden),
                );
                self.app.menu_dirty = true;
                self.redraw();
            }
        }
        if let Some(b) = self.blink {
            if self.focused && now >= self.blink_at + b {
                self.input.caret_on = !self.input.caret_on;
                self.blink_at = now;
                self.redraw();
            }
        }
        if self.app.settings.auto_reload && !self.hidden && now >= self.disk_check {
            self.disk_check = now + DISK_CHECK;
            let minimized = self.win.as_ref().is_some_and(|w| w.window.is_minimized().unwrap_or(false));
            if !minimized && self.app.auto_reload() {
                self.redraw();
            }
        }
        if self.app.recovery_due.is_some_and(|t| now >= t) {
            self.app.write_recovery(false);
        }
        if let Some((_, t)) = &self.app.toast {
            if now >= *t + Duration::from_millis(3000) {
                self.app.toast = None;
                self.redraw();
            }
        }
        if self.input.hot.is_some() && self.input.tooltip.is_none() && now >= self.hover_since + TOOLTIP_DELAY && self.pressed.is_none() {
            if self.input.hot.and_then(|h| self.widget(h)).is_some_and(|w| w.tooltip.is_some()) {
                self.input.tooltip = self.input.hot;
                self.redraw();
            } else {
                // No tooltip: stop waiting for this widget.
                self.hover_since = now + Duration::from_secs(3600);
            }
        }
        if self.editor_drag && now >= self.last_autoscroll + Duration::from_millis(40) {
            if let Some(dir) = self.app.autoscroll_needed() {
                self.last_autoscroll = now;
                self.app.scroll_rows(dir);
                let (x, y) = self.app.input.mouse;
                self.app.mouse_drag(x, y);
                self.redraw();
            }
        }
        if self.app.fif_running() || self.app.find.counting {
            self.app.pump();
            self.redraw();
        }
    }
}

impl Shell {
    /// Starts the single-instance socket and the tray icon.
    #[cfg(not(windows))]
    fn start_shell(&mut self) {
        let proxy = Mutex::new(self.proxy.clone());
        let labels = linux::shell::TrayLabels { tip: "rpad".into(), open: i18n::tr("Open rpad"), exit: i18n::tr("Exit") };
        let cfg = linux::shell::Config {
            app: linux::shell::APP,
            icon: ui::appicon::render,
            tray: self.tray.then_some(labels),
            listen_without_icon: true,
        };
        let shell = linux::shell::Shell::new(
            cfg,
            Box::new(move |m| {
                if let Ok(p) = proxy.lock() {
                    let _ = p.send_event(UserEvent::Shell(m));
                }
            }),
        );
        // Without an icon, a hidden window could not be reached or closed.
        self.tray = shell.has_icon();
        self.shell = Some(shell);
    }

    fn open_window(&mut self, el: &ActiveEventLoop) -> bool {
        let (w, h, maximized) = self.app.settings.window.unwrap_or((1000.0, 700.0, false));
        let attrs = Window::default_attributes()
            .with_title("rpad")
            .with_inner_size(LogicalSize::new(w.max(420.0), h.max(260.0)))
            .with_min_inner_size(LogicalSize::new(420.0, 260.0))
            // Maximizing shows the window on Windows: a resident start, which
            // stays hidden, maximizes when it is first shown.
            .with_maximized(maximized && !self.tray)
            .with_window_icon(rt_ui::window::icon(ui::appicon::render))
            .with_theme(theme_for(self.app.settings.theme))
            .with_visible(false);
        let Some((window, surface)) = rt_ui::window::create(el, attrs, "rpad") else { return false };
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(el, &window, self.proxy.clone());
        window.set_ime_allowed(true);
        #[cfg(windows)]
        {
            self.host.hwnd = rt_ui::window::hwnd_of(&window);
            let proxy = self.proxy.clone();
            let mnemonics = rt_ui::window::mnemonics_of(&app::commands::menu_tree(&[]));
            win::subclass(
                self.host.hwnd,
                &mnemonics,
                Box::new(move |m| {
                    let _ = proxy.send_event(UserEvent::Win(m));
                }),
            );
        }
        self.maximize_on_show = maximized && self.tray;
        self.theme_pref = Some(self.app.settings.theme);
        self.win = Some(Win {
            window,
            surface,
            adapter,
            #[cfg(windows)]
            menu: None,
        });
        true
    }
}

impl ApplicationHandler<UserEvent> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        #[cfg(not(windows))]
        self.start_shell();
        // Linux has no hidden window: a resident start makes it when first shown.
        let no_window = cfg!(not(windows)) && self.tray && self.args.is_empty();
        if !no_window && !self.open_window(el) {
            return;
        }
        self.sync_menu();
        // Restore the previous session, then open the command-line files.
        self.app.restore_session(&self.host);
        let args = std::mem::take(&mut self.args);
        for p in &args {
            self.app.open_arg(p, &self.host);
        }
        if let Some(e) = self.app.location.error.clone() {
            self.app.notify(e);
        }
        #[cfg(windows)]
        if self.tray {
            win::set_resident(self.host.hwnd);
            win::tray::show(self.host.hwnd, "rpad");
        }
        // Resident mode starts in the notification area unless files were given.
        if self.tray && args.is_empty() {
            self.hidden = true;
            self.focused = false;
            return;
        }
        if let Some(w) = &self.win {
            if std::mem::take(&mut self.maximize_on_show) {
                w.window.set_maximized(true);
            }
            w.window.set_visible(true);
            rt_ui::window::focus(&w.window);
        }
        self.focused = true;
        self.reset_blink();
        self.redraw();
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Wake => {
                self.app.pump();
                self.app.poll_saves(&self.host);
                self.app.poll_follow();
                self.redraw();
            }
            UserEvent::Update(s) => {
                let who = rt_ui::update::Who {
                    app: "rpad",
                    version: env!("CARGO_PKG_VERSION"),
                    #[cfg(windows)]
                    hwnd: self.host.hwnd,
                };
                // The quit asks about unsaved documents first (or keeps them for recovery).
                if rt_ui::update::step(&who, s, self.update_sender()) == rt_ui::update::Next::Quit {
                    self.quit(el);
                }
            }
            #[cfg(windows)]
            UserEvent::Printed(title, result) => {
                match result {
                    Ok(_) => self.app.notify(i18n::tf("Sent to the printer: {}", &[&title])),
                    Err(e) => self.host.info("rpad", &i18n::tf("Could not print: {}", &[&e])),
                }
                self.redraw();
            }
            #[cfg(windows)]
            UserEvent::Notepad(on, result) => {
                self.app.notepad_replaced = notepad_replaced();
                self.app.notepad_user = notepad_user();
                self.app.menu_dirty = true;
                match result {
                    Ok(()) => self.app.notify(i18n::tr(if on {
                        "rpad now opens in place of Windows Notepad."
                    } else {
                        "Windows Notepad is back."
                    })),
                    // The user said no to Windows' question: nothing to report.
                    Err(e) if e == "cancelled" => {}
                    Err(e) => self.host.info("rpad", &i18n::tf("Cannot change Notepad: {}", &[&e])),
                }
                self.redraw();
            }
            #[cfg(not(windows))]
            UserEvent::Shell(linux::shell::Msg::Open(paths)) => self.open_files(el, &paths),
            #[cfg(not(windows))]
            UserEvent::Shell(linux::shell::Msg::Quit) => self.quit(el),
            #[cfg(windows)]
            UserEvent::Win(win::WinMsg::Command(id)) => {
                let cmd = self.win.as_ref().and_then(|w| w.menu.as_ref()).and_then(|m| m.command(id));
                if let Some(c) = cmd {
                    self.command(el, c);
                }
            }
            #[cfg(windows)]
            UserEvent::Win(win::WinMsg::OpenFiles(paths)) => self.open_files(el, &paths),
            #[cfg(windows)]
            UserEvent::Win(win::WinMsg::Tray(win::tray::TrayEvent::Activate)) => self.show(el),
            #[cfg(windows)]
            UserEvent::Win(win::WinMsg::SystemTheme) => {}
            #[cfg(windows)]
            UserEvent::Win(win::WinMsg::Tray(win::tray::TrayEvent::Menu)) => {
                match win::tray::menu(self.host.hwnd, &i18n::tr("Open rpad"), &i18n::tr("Exit")) {
                    Some(1) => self.show(el),
                    Some(2) => self.quit(el),
                    _ => {}
                }
            }
            UserEvent::A11y(ev) => match ev.window_event {
                accesskit_winit::WindowEvent::InitialTreeRequested => {
                    let tree = self.tree();
                    if let Some(w) = &mut self.win {
                        w.adapter.update_if_active(|| tree);
                    }
                    self.redraw();
                }
                accesskit_winit::WindowEvent::ActionRequested(req) => {
                    let id = req.target_node.0;
                    let Some(w) = self.widget(id).cloned() else { return };
                    match (req.action, &w.action) {
                        (accesskit::Action::Focus, UiAction::Editor) => {
                            self.app.focus = Focus::Editor;
                            self.redraw();
                        }
                        (accesskit::Action::Focus, UiAction::Field(f)) => {
                            self.app.focus = *f;
                            self.redraw();
                        }
                        (accesskit::Action::Click, a) => self.action(el, a.clone()),
                        _ => {}
                    }
                }
                accesskit_winit::WindowEvent::AccessibilityDeactivated => {}
            },
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(w) = &mut self.win {
            w.adapter.process_event(&w.window, &event);
        }
        #[cfg(windows)]
        if self.print_event(&event) {
            return;
        }
        if self.asking_event(el, &event) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.close(el),
            WindowEvent::Focused(f) => {
                self.focused = f;
                self.input.focused_window = f;
                if f {
                    self.app.check_external_changes();
                    self.reset_blink();
                } else {
                    self.input.caret_on = true;
                    self.app.autosave(&self.host);
                    self.app.write_recovery(false);
                    self.remember_window();
                    self.app.save_settings();
                }
                self.redraw();
            }
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.app.reveal_caret = true;
                self.redraw();
            }
            WindowEvent::ThemeChanged(t) => {
                self.system_dark = t == WinTheme::Dark;
                self.redraw();
            }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = (position.x as f32, position.y as f32);
                self.cursor = Some((x, y));
                #[cfg(windows)]
                if let Some(p) = &mut self.assoc {
                    if p.pointer(x, y) {
                        self.redraw();
                    }
                    return;
                }
                if self.split_drag {
                    self.app.drag_split(x, y);
                    self.redraw();
                }
                if self.editor_drag {
                    if self.app.mouse_drag(x, y) {
                        self.redraw();
                    }
                    self.last_autoscroll = Instant::now() - Duration::from_millis(40);
                }
                if let Some((i, from, dragging)) = self.tab_press {
                    let slack = 6.0 * self.win.as_ref().map_or(1.0, |w| w.window.scale_factor() as f32);
                    if !dragging && (x - from).abs() > slack && i < self.app.docs.len() {
                        self.app.activate(i);
                        self.tab_press = Some((i, from, true));
                        self.pressed = None;
                        self.input.active = None;
                        self.redraw();
                    } else if dragging && self.app.drag_tab(x) {
                        self.redraw();
                    }
                }
                if self.update_hot() {
                    self.redraw();
                    #[cfg(not(windows))]
                    self.menu_pointer();
                }
                self.update_cursor_icon();
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                if self.update_hot() {
                    self.redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match state {
                ElementState::Pressed => self.mouse_press(el, button),
                ElementState::Released if button == MouseButton::Left => self.mouse_release(el),
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => self.wheel(delta),
            WindowEvent::DroppedFile(p) => self.open_files(el, &[p]),
            WindowEvent::Ime(ime) => match ime {
                Ime::Preedit(s, _) => {
                    self.app.input.preedit = s;
                    self.redraw();
                }
                Ime::Commit(s) => {
                    self.app.input.preedit.clear();
                    self.app.text_input(&s, &self.host);
                    self.after_action(el);
                }
                Ime::Disabled => {
                    self.app.input.preedit.clear();
                    self.redraw();
                }
                Ime::Enabled => {}
            },
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                if event.state == ElementState::Pressed && self.app.input.preedit.is_empty() {
                    self.key(el, &event);
                }
            }
            WindowEvent::RedrawRequested if !self.hidden => self.render(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.timers();
        match self.next_wake() {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

#[cfg(windows)]
#[derive(Clone, Copy)]
enum Integration {
    Register,
    Associate,
    Unregister,
}

/// Whether "Edit with rpad" is on the Explorer context menu, for this rpad.exe.
#[cfg(windows)]
fn integrated_here() -> bool {
    let exe = rt_sys::win::assoc::current_exe().unwrap_or_default();
    win::assoc::status(&exe) == win::assoc::Status::Here
}

/// Adds or removes rpad in Explorer (current user only); returns the
/// message to show, or an error message.
#[cfg(windows)]
fn integrate(action: Integration) -> Result<String, String> {
    use i18n::{tf, tr};
    use win::assoc;
    let exe = rt_sys::win::assoc::current_exe()?;
    let failed = |e: assoc::Error| tf("Cannot change the Windows registry (error {}).", &[&e.to_string()]);
    let verb = tr("Edit with rpad");
    match action {
        Integration::Register => {
            assoc::register(&exe, &verb).map_err(failed)?;
            Ok(tf("rpad was added to the Explorer context menu and to the “Open with” list for: {}", &[&assoc::list(&assoc::extensions())]))
        }
        Integration::Unregister => {
            assoc::unregister().map_err(failed)?;
            // The per-user Notepad replacement is the user's own registry too.
            let _ = rt_sys::win::notepad::user_restore(Path::new(&exe));
            Ok(tr("rpad was removed from Explorer and from the file associations."))
        }
        Integration::Associate => {
            let d = assoc::associate(&exe, &verb).map_err(failed)?;
            let mut parts = Vec::new();
            if !d.set.is_empty() {
                parts.push(tf("rpad is now the default editor for: {}", &[&assoc::list(&d.set)]));
            }
            if !d.already.is_empty() {
                parts.push(tf("rpad was already the default editor for: {}", &[&assoc::list(&d.already)]));
            }
            if !d.user_choice.is_empty() {
                assoc::open_default_apps();
                parts.push(tf(
                    "Windows asks you to choose the default app yourself for: {}\nIn the Settings window that opened, use “Choose default apps by file type” and pick rpad.",
                    &[&assoc::list(&d.user_choice)],
                ));
            }
            Ok(parts.join("\n\n"))
        }
    }
}

const USAGE: &str = "rpad [options] [files...]

  files          Files to open. A file that does not exist yet opens as an
                 empty tab and is created when you save it. Add :line or
                 :line:column to a name to go there (notes.txt:12:5).
  --tray         Stay resident in the notification area: closing the window
                 hides it (documents stay open) and launching rpad again,
                 or clicking the tray icon, shows it instantly. Exit from
                 the tray icon's menu or File > Exit.
  --new-window   Start a separate window instead of opening the files in
                 the running rpad window.
  --help         Show this help.

Windows only:
  --register     Add \"Edit with rpad\" to the Explorer context menu of text,
                 configuration and source files, and rpad to their \"Open
                 with\" list.
  --associate    Also make rpad the default editor for those types where
                 Windows allows it; for types whose default you chose
                 yourself, Windows Settings > Default apps opens.
  --unregister   Remove everything --register and --associate added and
                 restore the previous defaults.
  These change only the current user's settings (no administrator rights).
  --replace-notepad   Make rpad run whenever Windows or a program starts
                 Notepad (notepad.exe), for every user of this PC.
  --restore-notepad   Give Notepad back.
  These two need administrator rights (Windows asks); File > Windows
  Integration > Replace Windows Notepad does the same.

Settings are stored in %APPDATA%\\rpad (~/.config/rpad on Linux), or next
to the program when a file named rpad.portable exists there (portable mode).";

/// Whether this rpad is what runs in place of Windows Notepad.
#[cfg(windows)]
fn notepad_replaced() -> bool {
    std::env::current_exe().is_ok_and(|exe| rt_sys::win::notepad::state(&exe) == rt_sys::win::notepad::State::Ours)
}

/// Whether this rpad opens when this user asks for Notepad by name.
#[cfg(windows)]
fn notepad_user() -> bool {
    std::env::current_exe().is_ok_and(|exe| rt_sys::win::notepad::user_state(&exe) == rt_sys::win::notepad::State::Ours)
}

/// Changes who runs in place of Notepad: directly if rpad has administrator rights, else through a copy of rpad
/// that Windows asks the user about. `Err("cancelled")` when the user said no.
#[cfg(windows)]
fn change_notepad(on: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    if rt_sys::win::elevated() {
        return if on { rt_sys::win::notepad::replace(&exe) } else { rt_sys::win::notepad::restore(&exe) };
    }
    match rt_sys::win::run_elevated_wait(if on { "--replace-notepad" } else { "--restore-notepad" })? {
        0 => Ok(()),
        _ => Err(i18n::tr("it did not work; Notepad is as it was").to_string()),
    }
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // Started by Windows in place of Notepad: Notepad's command line follows the flag.
    #[cfg(windows)]
    let raw = notepad::normalize(&raw);
    // What an update left behind.
    rt_sys::update::clean_old();
    // The help goes to the console it was asked from; without one, rpad
    // starts and shows it in its own window, in its theme.
    let help = raw.iter().any(|a| a == "--help" || a == "-h" || a == "/?");
    #[cfg(windows)]
    if help && rt_sys::win::print_to_console(USAGE) {
        return;
    }
    #[cfg(not(windows))]
    if help {
        println!("{USAGE}");
        return;
    }
    #[cfg(windows)]
    {
        let flag = |f: &str| raw.iter().any(|a| a == f);
        // The copy of rpad that Windows started with administrator rights (File › Windows Integration).
        if flag("--replace-notepad") || flag("--restore-notepad") {
            let on = flag("--replace-notepad");
            let mut location = storage::detect();
            let settings = Settings::load(&location.load());
            i18n::set_lang(settings.language.unwrap_or_else(i18n::system_lang));
            let done = std::env::current_exe().map_err(|e| e.to_string()).and_then(|exe| {
                if on {
                    rt_sys::win::notepad::replace(&exe)
                } else {
                    rt_sys::win::notepad::restore(&exe)
                }
            });
            if let Err(e) = &done {
                rt_sys::win::report(&i18n::tr("Windows Integration"), &i18n::tf("Cannot change Notepad: {}", &[e]));
            }
            std::process::exit(i32::from(done.is_err()));
        }
        let action = if flag("--unregister") {
            Some(Integration::Unregister)
        } else if flag("--associate") {
            Some(Integration::Associate)
        } else if flag("--register") {
            Some(Integration::Register)
        } else {
            None
        };
        if let Some(action) = action {
            let mut location = storage::detect();
            let settings = Settings::load(&location.load());
            i18n::set_lang(settings.language.unwrap_or_else(i18n::system_lang));
            let result = integrate(action);
            let ok = result.is_ok();
            let text = match result {
                Ok(t) | Err(t) => t,
            };
            rt_sys::win::report(&i18n::tr("Windows Integration"), &text);
            std::process::exit(if ok { 0 } else { 1 });
        }
    }
    let new_window = raw.iter().any(|a| a == "--new-window") || help;
    let tray = raw.iter().any(|a| a == "--tray" || a == "/tray") && !help;
    let files: Vec<PathBuf> = raw.iter().filter(|a| !a.starts_with("--")).map(PathBuf::from).collect();

    let mut location = storage::detect();
    let store = location.load();
    let settings = Settings::load(&store);
    // A launch while a resident instance runs shows it (and opens the files
    // there); otherwise files go to a running window if single-window mode is on.
    #[cfg(windows)]
    if !new_window {
        if tray && win::resident_running() && files.is_empty() {
            win::hand_off_to_existing(&files, false);
            return;
        }
        let any = settings.single_instance && !tray;
        let log = location.dir.clone();
        if !files.is_empty() {
            let to = match win::instance_state(any) {
                Some((pid, visible, minimized)) => format!("rpad {pid} (visible: {visible}, minimized: {minimized})"),
                None => "no rpad running".into(),
            };
            trace::note(log.as_deref(), &format!("launched with {}; to {to}", trace::paths(&files)));
        }
        let handed = win::hand_off_to_existing(&files, any);
        if !files.is_empty() {
            trace::note(log.as_deref(), if handed { "handed off" } else { "not handed off: this rpad opens them" });
        }
        if handed {
            return;
        }
    }
    #[cfg(not(windows))]
    if !new_window {
        if tray && linux::shell::resident_running() && files.is_empty() {
            linux::shell::hand_off(&files, false);
            return;
        }
        if linux::shell::hand_off(&files, settings.single_instance && !tray) {
            return;
        }
    }
    let _ = new_window;

    let gfx = match Gfx::new() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("rpad: {e}");
            #[cfg(windows)]
            win::dialogs::message(
                std::ptr::null_mut(),
                "rpad",
                &format!("rpad: {e}"),
                win::dialogs::Buttons::Ok,
                win::dialogs::Icon::Error,
            );
            std::process::exit(1);
        }
    };
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("rpad: cannot start the event loop: {e}");
            std::process::exit(1);
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App::new(location, settings);
    app.apply_language();
    if let Some(problem) = app.load_keys().into_iter().next() {
        app.notify(format!("{}: {problem}", app::keys::SHORTCUTS_FILE));
    }
    app.autostart = rt_sys::autostart::enabled("rpad");
    #[cfg(windows)]
    {
        app.explorer_menu = integrated_here();
        app.notepad_replaced = notepad_replaced();
        app.notepad_user = notepad_user();
    }
    let proxy = Arc::new(Mutex::new(event_loop.create_proxy()));
    app.waker = Some(Arc::new(move || {
        if let Ok(p) = proxy.lock() {
            let _ = p.send_event(UserEvent::Wake);
        }
    }));
    #[cfg(windows)]
    let (accent, system_dark, blink) =
        (win::accent().unwrap_or(DEFAULT_ACCENT), win::system_dark().unwrap_or(false), win::caret_blink_ms());
    #[cfg(not(windows))]
    let (accent, system_dark, blink) = (DEFAULT_ACCENT, linux::system_dark().unwrap_or(false), Some(530u32));
    let now = Instant::now();
    let mut shell = Shell {
        disk_check: now,
        seen_edit: app.last_edit,
        app,
        gfx,
        input: Input { caret_on: true, focused_window: true, ..Input::default() },
        widgets: Vec::new(),
        win: None,
        host: WinHost {
            #[cfg(windows)]
            hwnd: std::ptr::null_mut(),
            message: std::cell::RefCell::new(help.then(|| ("rpad".to_string(), USAGE.to_string(), rt_gfx::dialog::Icon::None))),
            drawn: asking::Drawn::default(),
        },
        proxy: event_loop.create_proxy(),
        mods: ModifiersState::empty(),
        cursor: None,
        system_dark,
        accent: Color::rgb(accent),
        theme_pref: None,
        #[cfg(windows)]
        menu_recent: Vec::new(),
        pressed: None,
        editor_drag: false,
        split_drag: false,
        tab_press: None,
        hover_since: now,
        blink: blink.map(|ms| Duration::from_millis(ms as u64)),
        blink_at: now,
        focused: true,
        last_autoscroll: now,
        idle_redraw: None,
        ready_redraw: None,
        ime_rect: None,
        cursor_icon: CursorIcon::Default,
        args: files,
        tray,
        hidden: false,
        maximize_on_show: false,
        menu_dark: None,
        #[cfg(not(windows))]
        shell: None,
        dialog: None,
        asking: None,
        #[cfg(windows)]
        printing: None,
        #[cfg(windows)]
        assoc: None,
    };
    if let Err(e) = event_loop.run_app(&mut shell) {
        eprintln!("rpad: {e}");
    }
}
