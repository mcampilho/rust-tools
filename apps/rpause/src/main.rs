//! rpause: closes or suspends the programs chosen for a while, and starts
//! them again as they were.
//!
//! The window is driven by winit and drawn on the CPU (tiny-skia + ab_glyph)
//! into a softbuffer surface. Closing, suspending and starting again run on
//! threads of their own; each program's end is sent to the window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rpause::app::App;
use rpause::commands::{self, Command};
use rpause::i18n::{self, tf, tr};
use rpause::page::{shortcuts_text, PausePage};
use rpause::settings::Settings;
use rpause::storage;
use rpause::ui::gfx::{Color, Gfx, Rect};
use rpause::ui::theme::Theme;
use rt_ui::page::{Answered, Questions};
use rt_ui::Message;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
#[cfg(not(windows))]
use winit::event::MouseScrollDelta;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{CursorIcon, Theme as WinTheme, Window, WindowId};

mod input;
mod menus;
mod render;

enum UserEvent {
    /// A step of Check for Updates.
    Update(rt_ui::update::Step),
    A11y(accesskit_winit::Event),
    /// What a thread of the page reports.
    Page(rpause::page::Event),
    #[cfg(windows)]
    Win(rt_sys::win::WinMsg),
    /// The tray icon and other launches (Linux).
    #[cfg(not(windows))]
    Shell(rt_sys::linux::shell::Msg),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        UserEvent::A11y(e)
    }
}

#[cfg(windows)]
const IDENT: rt_sys::win::Ident = rt_sys::win::Ident { name: "rpause", copydata: 0x5250_5345 }; // "RPSE"

struct Win {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    adapter: accesskit_winit::Adapter,
    #[cfg(windows)]
    hwnd: rt_sys::win::HWND,
    #[cfg(windows)]
    menu: Option<rt_sys::win::menu::MenuBar<Command>>,
}

struct Shell {
    page: PausePage,
    settings: Settings,
    location: storage::Location,
    gfx: Gfx,
    win: Option<Win>,
    proxy: EventLoopProxy<UserEvent>,
    mods: ModifiersState,
    cursor: Option<(f32, f32)>,
    system_dark: bool,
    accent: Option<Color>,
    menu_dark: Option<bool>,
    menu_dirty: bool,
    menu_rebuild: bool,
    cursor_icon: CursorIcon,
    dialog: Option<Message>,
    /// The question shown and what asked it: drawn in the window's theme.
    questions: Questions<Command>,
    /// Resident mode (`--tray`): closing the window hides it to the
    /// notification area; the next launch or the icon shows it.
    tray: bool,
    hidden: bool,
    maximize_on_show: bool,
    /// Starts with the session (as `rpause --tray`).
    autostart: bool,
    #[cfg(not(windows))]
    resident: Option<rt_sys::linux::shell::Shell>,
    #[cfg(not(windows))]
    menu: rpause::ui::menu::Menu,
}

impl Shell {
    fn scale(&self) -> f32 {
        self.win.as_ref().map_or(1.0, |w| w.window.scale_factor() as f32)
    }

    fn dark(&self) -> bool {
        match self.settings.theme {
            1 => false,
            2 => true,
            _ => self.system_dark,
        }
    }

    fn redraw(&self) {
        if let Some(w) = &self.win {
            w.window.request_redraw();
        }
    }

    fn apply_language(&mut self) {
        i18n::set_lang(self.settings.language.unwrap_or_else(i18n::system_lang));
        self.gfx.clear_cache();
        self.menu_rebuild = true;
        self.menu_dirty = true;
    }

    fn save_settings(&mut self) {
        if let Some(w) = &self.win {
            rt_ui::window::remember_size(&w.window, &mut self.settings.window);
        }
        // The programs ticked are remembered once the list has been read.
        if !self.page.app.items.is_empty() {
            self.settings.ticks = self.page.app.ticked_names();
        }
        self.settings.show_background = self.page.app.show_background;
        self.settings.show_shell = self.page.show_shell;
        self.settings.hide_services = !self.page.app.show_services;
        self.settings.columns = self.page.columns.clone();
        let store = self.settings.to_store();
        self.location.save(&store);
    }

    /// Takes what the page asked of the window, and its pointer's shape.
    fn after_page(&mut self) {
        let fx = self.page.fx.take();
        if fx.menu_dirty {
            self.menu_dirty = true;
        }
        if let Some((title, text)) = fx.info {
            self.questions.forget();
            self.page.dragging = false;
            self.dialog = Some(Message::new(&title, &text));
        }
        if fx.redraw {
            self.redraw();
        }
        if fx.save {
            self.save_settings();
        }
        let icon = self.page.cursor_icon;
        if icon != self.cursor_icon {
            self.cursor_icon = icon;
            if let Some(w) = &self.win {
                w.window.set_cursor(icon);
            }
        }
    }

    /// The system's dialogs, over this window.
    fn dialogs(&self) -> rt_ui::page::SystemDialogs {
        rt_ui::page::SystemDialogs {
            #[cfg(windows)]
            hwnd: self.win.as_ref().map_or(std::ptr::null_mut(), |w| w.hwnd),
        }
    }

    fn update_title(&self) {
        let Some(w) = &self.win else { return };
        let n = self.page.app.paused_count();
        let title = if n > 0 { format!("rpause — {}", tf("{} paused", &[&n.to_string()])) } else { "rpause".to_string() };
        if w.window.title() != title {
            w.window.set_title(&title);
        }
    }

    // ------------------------------------------------------------ commands

    fn command(&mut self, el: &ActiveEventLoop, cmd: Command) {
        if !self.enabled(cmd) {
            return;
        }
        let mut dialogs = self.questions.dialogs(self.dialogs());
        let done = self.page.command(cmd, &mut dialogs);
        if done {
            self.after_page();
        }
        if let Some(q) = self.questions.after(dialogs, cmd) {
            self.ask(q);
        }
        if done {
            return;
        }
        match cmd {
            Command::Exit => self.quit(el),
            #[cfg(windows)]
            Command::RestartAdmin => {
                // The new one opens its own window; this one gives way (its
                // settings saved), so that only one is resident.
                self.save_settings();
                if rt_sys::win::restart_elevated(&admin_args(self.tray, &self.location)) {
                    self.quit(el);
                }
            }
            Command::Autostart => match rt_sys::autostart::set("rpause", !self.autostart) {
                Ok(()) => self.autostart = rt_sys::autostart::enabled("rpause"),
                Err(e) => self.info("rpause", &tf("Cannot change how it starts: {}", &[&e])),
            },
            Command::Theme(t) => {
                self.settings.theme = t;
                self.apply_window_theme();
            }
            Command::UiLanguage(i) => {
                self.settings.language = (i as usize).checked_sub(1).and_then(|k| i18n::Lang::ALL.get(k)).copied();
                self.apply_language();
            }
            Command::Shortcuts => self.info(&tr("Keyboard shortcuts"), &shortcuts_text()),
            Command::CheckUpdates => rt_ui::update::check("rpause", env!("CARGO_PKG_VERSION"), self.update_sender()),
            Command::About => {
                let text = tf(
                    "rpause {}\n\nCloses or suspends the programs you choose for a while, and starts them again as they were, written in Rust.\nNo telemetry, no network access.\n\nMIT License.",
                    &[env!("CARGO_PKG_VERSION")],
                );
                self.info(&tr("About rpause"), &text);
            }
            _ => {}
        }
        self.menu_dirty = true;
        self.redraw();
    }

    fn checked(&self, c: Command) -> bool {
        match c {
            Command::Theme(t) => self.settings.theme == t,
            Command::UiLanguage(0) => self.settings.language.is_none(),
            Command::UiLanguage(i) => self.settings.language == i18n::Lang::ALL.get(i as usize - 1).copied(),
            Command::Autostart => self.autostart,
            c => self.page.checked(c),
        }
    }

    fn enabled(&self, c: Command) -> bool {
        // Run as another account (an administrator's), it would start that
        // account's rpause with that account's session.
        if c == Command::Autostart && rt_sys::procs::other_account() {
            return false;
        }
        self.page.enabled(c)
    }

    fn info(&mut self, title: &str, text: &str) {
        self.questions.forget();
        self.dialog = Some(Message::new(title, text));
        self.page.dragging = false;
        self.redraw();
    }

    /// Shows a question drawn in the window; its answer comes to [`Shell::answer`].
    fn ask(&mut self, q: Message) {
        self.dialog = Some(q);
        self.page.dragging = false;
        self.redraw();
    }

    /// The answer to the question shown: yes runs its command again, approved,
    /// or takes the update's next step.
    fn answer(&mut self, el: &ActiveEventLoop, yes: bool) {
        self.dialog = None;
        let a = self.questions.answer(yes);
        self.answered(el, a);
        self.redraw();
    }

    /// What an answer (to a question or a file dialog) asks for.
    fn answered(&mut self, el: &ActiveEventLoop, a: Answered<Command>) {
        match a {
            Answered::Run(cmd) => {
                self.command(el, cmd);
                self.questions.done();
                self.redraw();
            }
            Answered::Update(then) => {
                let show = rt_ui::update::then(&self.who(), then, self.update_sender());
                self.show_update(el, show);
            }
            Answered::Redraw => self.redraw(),
            Answered::Nothing => {}
        }
    }

    /// The app, for Check for Updates.
    fn who(&self) -> rt_ui::update::Who {
        rt_ui::update::Who {
            app: "rpause",
            version: env!("CARGO_PKG_VERSION"),
            #[cfg(windows)]
            hwnd: self.win.as_ref().map_or(std::ptr::null_mut(), |w| w.hwnd),
        }
    }

    /// Shows what a step of Check for Updates says, drawn in the window.
    fn show_update(&mut self, el: &ActiveEventLoop, show: rt_ui::update::Show) {
        use rt_ui::update::Show;
        match show {
            Show::Nothing => {}
            Show::Quit => self.quit(el),
            Show::Tell(title, text, _) => self.info(&title, &text),
            Show::Ask(title, text, then) => {
                let q = self.questions.ask_update(&title, &text, then);
                self.ask(q);
            }
        }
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

    fn quit(&mut self, el: &ActiveEventLoop) {
        self.save_settings();
        #[cfg(windows)]
        if let Some(w) = &self.win {
            rt_sys::win::tray::remove(w.hwnd);
        }
        #[cfg(not(windows))]
        {
            self.resident = None;
        }
        el.exit();
    }

    /// The close button: hides to the notification area in resident mode.
    fn close(&mut self, el: &ActiveEventLoop) {
        if self.tray {
            self.hide();
        } else {
            self.quit(el);
        }
    }

    /// Hides the window to the notification area; work under way goes on.
    fn hide(&mut self) {
        self.save_settings();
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
        self.page.dragging = false;
        // Release the frame buffer while hidden.
        self.gfx.resize(1, 1);
        self.gfx.trim_cache();
    }

    /// Shows the window (from the icon or another launch), and looks again
    /// at the programs running.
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
        self.autostart = rt_sys::autostart::enabled("rpause");
        self.menu_dirty = true;
        self.page.look();
        self.after_page();
        self.redraw();
    }

    fn open_window(&mut self, el: &ActiveEventLoop) -> bool {
        let (w, h, maximized) = self.settings.window.unwrap_or((1100.0, 660.0, false));
        let attrs = Window::default_attributes()
            .with_title("rpause")
            .with_inner_size(LogicalSize::new(w.max(560.0), h.max(400.0)))
            .with_min_inner_size(LogicalSize::new(560.0, 400.0))
            // Maximizing shows the window on Windows: a resident start, which
            // stays hidden, maximizes when it is first shown.
            .with_maximized(maximized && !self.tray)
            .with_window_icon(rt_ui::window::icon(rpause::ui::appicon::render))
            .with_theme(Some(rt_ui::window::theme(self.dark())))
            .with_visible(false);
        let Some((window, surface)) = rt_ui::window::create(el, attrs, "rpause") else { return false };
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(el, &window, self.proxy.clone());
        #[cfg(windows)]
        let hwnd = rt_ui::window::hwnd_of(&window);
        #[cfg(windows)]
        {
            let proxy = self.proxy.clone();
            rt_sys::win::subclass(
                hwnd,
                &IDENT,
                &rt_ui::window::mnemonics_of(&commands::menu_tree()),
                Box::new(move |m| {
                    let _ = proxy.send_event(UserEvent::Win(m));
                }),
            );
            if self.tray {
                rt_sys::win::set_resident(hwnd, &IDENT);
                rt_sys::win::tray::show(hwnd, "rpause");
            }
        }
        self.maximize_on_show = maximized && self.tray;
        self.win = Some(Win {
            window,
            surface,
            adapter,
            #[cfg(windows)]
            hwnd,
            #[cfg(windows)]
            menu: None,
        });
        true
    }
}

/// Starts resident mode on Linux: without an icon, a hidden window could not
/// be reached or closed, so rpause then runs as a normal window.
#[cfg(not(windows))]
fn start_resident(shell: &mut Shell) {
    let proxy = std::sync::Mutex::new(shell.proxy.clone());
    let send = Box::new(move |m| {
        if let Ok(p) = proxy.lock() {
            let _ = p.send_event(UserEvent::Shell(m));
        }
    });
    shell.resident = rt_ui::resident::start("rpause", rpause::ui::appicon::render, tr("Open rpause"), tr("Exit"), send);
    shell.tray = shell.resident.is_some();
}

impl ApplicationHandler<UserEvent> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        #[cfg(not(windows))]
        if self.tray && self.resident.is_none() {
            start_resident(self);
        }
        // A resident start stays in the notification area; Linux has no
        // hidden window, so it is made when first shown.
        if !(cfg!(not(windows)) && self.tray) && !self.open_window(el) {
            return;
        }
        self.sync_menu();
        if self.tray {
            self.hidden = true;
            return;
        }
        if let Some(w) = &self.win {
            if std::mem::take(&mut self.maximize_on_show) {
                w.window.set_maximized(true);
            }
            w.window.set_visible(true);
            rt_ui::window::focus(&w.window);
        }
        self.redraw();
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Page(e) => {
                self.page.event(e);
                self.after_page();
            }
            #[cfg(windows)]
            UserEvent::Win(rt_sys::win::WinMsg::Command(id)) => {
                let cmd = self.win.as_ref().and_then(|w| w.menu.as_ref()).and_then(|m| m.command(id));
                if let Some(c) = cmd {
                    self.command(el, c);
                }
            }
            #[cfg(windows)]
            UserEvent::Win(rt_sys::win::WinMsg::SystemTheme) => {
                let dark = rt_sys::system_dark().unwrap_or(false);
                self.accent = rt_sys::accent().map(Color::rgb);
                if dark != self.system_dark {
                    self.system_dark = dark;
                    self.apply_window_theme();
                }
                self.redraw();
            }
            // Another launch, or the tray icon: the window shows.
            #[cfg(windows)]
            UserEvent::Win(rt_sys::win::WinMsg::OpenFiles(_)) => self.show(el),
            #[cfg(windows)]
            UserEvent::Win(rt_sys::win::WinMsg::Tray(rt_sys::win::tray::TrayEvent::Activate)) => self.show(el),
            #[cfg(windows)]
            UserEvent::Win(rt_sys::win::WinMsg::Tray(rt_sys::win::tray::TrayEvent::Menu)) => {
                if let Some(hwnd) = self.win.as_ref().map(|w| w.hwnd) {
                    match rt_sys::win::tray::menu(hwnd, &tr("Open rpause"), &tr("Exit")) {
                        Some(1) => self.show(el),
                        Some(2) => self.quit(el),
                        _ => {}
                    }
                }
            }
            #[cfg(not(windows))]
            UserEvent::Shell(rt_sys::linux::shell::Msg::Open(_)) => self.show(el),
            #[cfg(not(windows))]
            UserEvent::Shell(rt_sys::linux::shell::Msg::Quit) => self.quit(el),
            UserEvent::Update(s) => {
                let show = rt_ui::update::plan(&self.who(), s);
                self.show_update(el, show);
            }
            UserEvent::A11y(ev) => match ev.window_event {
                accesskit_winit::WindowEvent::ActionRequested(req) if req.action == accesskit::Action::Click => {
                    let id = req.target_node.0;
                    let question = self.dialog.as_ref().is_some_and(Message::is_question);
                    if question && (id == 6 || id == 7) {
                        self.answer(el, id == 6);
                    } else if id == 6 {
                        self.dialog = None;
                    } else if let Some(i) = id.checked_sub(100) {
                        self.page.accessibility_click(i as usize);
                    }
                    self.after_page();
                    self.redraw();
                }
                accesskit_winit::WindowEvent::InitialTreeRequested => {
                    let tree = self.tree();
                    if let Some(w) = &mut self.win {
                        w.adapter.update_if_active(|| tree);
                    }
                }
                _ => {}
            },
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(w) = &mut self.win {
            w.adapter.process_event(&w.window, &event);
        }
        // A file dialog drawn over the window takes the pointer and the keys.
        if let Some(o) = self.questions.files().and_then(|f| f.window_event(&event, self.mods)) {
            let a = self.questions.files_outcome(o);
            self.answered(el, a);
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.close(el),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.redraw(),
            WindowEvent::ThemeChanged(t) => {
                self.system_dark = t == WinTheme::Dark;
                self.redraw();
            }
            WindowEvent::Focused(false) => self.save_settings(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                if event.state == ElementState::Pressed {
                    self.key(el, &event);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let (x, y) = (position.x as f32, position.y as f32);
                self.cursor = Some((x, y));
                #[cfg(not(windows))]
                if self.menu_pointer(el, x, y) {
                    return;
                }
                self.page.drag(x, y);
                self.page.pointer(x, y, self.dialog.is_some());
                self.after_page();
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.page.pointer_left();
                self.after_page();
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => {
                    if let Some((x, y)) = self.cursor {
                        self.press(el, x, y);
                    }
                }
                ElementState::Released => {
                    self.page.release();
                    self.after_page();
                }
            },
            #[cfg(not(windows))]
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } if self.menu.is_open() => {
                self.menu.close();
                self.redraw();
            }
            WindowEvent::MouseWheel { delta, .. } if self.dialog.is_none() => {
                #[cfg(not(windows))]
                {
                    let down = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y < 0.0,
                        MouseScrollDelta::PixelDelta(p) => p.y < 0.0,
                    };
                    let step = rt_ui::menus::wheel(&mut self.menu, self.cursor, down);
                    if self.menu_step(el, step) {
                        return;
                    }
                }
                let s = self.scale();
                self.page.wheel(&mut self.gfx, s, delta, self.cursor);
                self.after_page();
            }
            WindowEvent::RedrawRequested if !self.hidden => self.render(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        const FRAME: std::time::Duration = std::time::Duration::from_millis(40);
        // While working, the arc turns, so it shows it is busy.
        if self.page.animate() {
            self.after_page();
            el.set_control_flow(ControlFlow::WaitUntil(std::time::Instant::now() + FRAME));
            return;
        }
        // Shown: the list follows the programs that start and end.
        if self.hidden || self.win.is_none() {
            el.set_control_flow(ControlFlow::Wait);
            return;
        }
        if self.page.due() {
            self.page.look();
        }
        el.set_control_flow(ControlFlow::WaitUntil(std::time::Instant::now() + rpause::page::REFRESH_EVERY));
    }
}

/// The arguments of an rpause opened again as administrator: its own window
/// (the resident one, if any, is this one, which closes), resident if this
/// one was, and this user's data folder: elevated with an administrator's
/// account, its own would be that account's.
#[cfg(windows)]
fn admin_args(tray: bool, location: &storage::Location) -> String {
    let mut args = String::from("--new-window");
    if tray {
        args += " --tray";
    }
    if let (Some(dir), false) = (&location.dir, location.portable) {
        args += &format!(" --data-dir \"{}\"", dir.display());
    }
    args
}

/// The folder given with `--data-dir`.
fn data_dir_arg(raw: &[String]) -> Option<std::path::PathBuf> {
    let i = raw.iter().position(|a| a == "--data-dir")?;
    raw.get(i + 1).filter(|d| !d.is_empty()).map(std::path::PathBuf::from)
}

const USAGE: &str = "rpause [--tray] [--new-window] [--admin]

  Closes or suspends the programs you tick for a while, so that they do not
  get in the way of another, and starts them again afterwards, all or some,
  as they were: with the same command line, in the same folder.

  Before a program is closed, how it was started is written to paused.txt
  in the settings folder, so it can be started again even after rpause or
  the computer was restarted.

  --tray        Stay resident in the notification area: closing the window
                hides it, and the icon (or starting rpause again) shows it.
                Exit from the icon's menu or File > Exit. File > Start with
                Windows starts it this way with the session.
  --new-window  Open a separate window even when rpause is resident.
  --admin       Run as administrator (Windows asks first): programs run as
                administrator, those of other users, and services, can then
                be paused too. Programs are always started again with the
                rights they had.
  --data-dir D  Keep the settings and what was paused in the folder D
                (given by rpause to its elevated self).

Settings are stored in the user's settings folder (%APPDATA%\\rpause on
Windows, ~/.config/rpause on Linux), or next to the program when a file
named rpause.portable exists there (portable mode).";

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // What an update left behind.
    rt_sys::update::clean_old();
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
    let tray = raw.iter().any(|a| a == "--tray" || a == "/tray") && !help;
    let new_window = raw.iter().any(|a| a == "--new-window") || help;
    let mut location = storage::detect();
    if let Some(dir) = data_dir_arg(&raw) {
        location.dir = Some(dir);
        location.portable = false;
    }
    // As administrator: this one opens an elevated one in its place.
    #[cfg(windows)]
    if raw.iter().any(|a| a == "--admin")
        && !help
        && !rt_sys::win::elevated()
        && rt_sys::win::restart_elevated(&admin_args(tray, &location))
    {
        return;
    }
    // A resident rpause shows itself instantly.
    #[cfg(windows)]
    if !new_window && rt_sys::win::hand_off(&IDENT, &[], false, true) {
        return;
    }
    #[cfg(not(windows))]
    if !new_window && rt_sys::linux::shell::hand_off("rpause", &[], false) {
        return;
    }
    let store = location.load();
    let settings = Settings::load(&store);
    let gfx = match Gfx::new() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("rpause: {e}");
            std::process::exit(1);
        }
    };
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("rpause: cannot start the event loop: {e}");
            std::process::exit(1);
        }
    };
    let data_dir = location
        .dir
        .clone()
        .or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf())))
        .unwrap_or_else(std::env::temp_dir);
    let sender = {
        let proxy = std::sync::Mutex::new(event_loop.create_proxy());
        Arc::new(move |e| {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Page(e));
            }
        })
    };
    let app = App::new(&settings.ticks, settings.show_background, !settings.hide_services);
    let mut shell = Shell {
        page: PausePage::new(app, data_dir, settings.show_shell, sender),
        settings,
        location,
        gfx,
        win: None,
        proxy: event_loop.create_proxy(),
        mods: ModifiersState::empty(),
        cursor: None,
        system_dark: rt_sys::system_dark().unwrap_or(false),
        accent: rt_sys::accent().map(Color::rgb),
        menu_dark: None,
        menu_dirty: true,
        menu_rebuild: true,
        cursor_icon: CursorIcon::Default,
        dialog: help.then(|| Message::new("rpause", USAGE)),
        questions: Questions::default(),
        tray,
        hidden: false,
        maximize_on_show: false,
        autostart: rt_sys::autostart::enabled("rpause"),
        #[cfg(not(windows))]
        resident: None,
        #[cfg(not(windows))]
        menu: rpause::ui::menu::Menu::default(),
    };
    shell.page.columns = shell.settings.columns.clone();
    shell.apply_language();
    // A first look at once, unless it starts hidden (it looks when shown).
    if !tray {
        shell.page.look();
    }
    if let Err(e) = event_loop.run_app(&mut shell) {
        eprintln!("rpause: {e}");
    }
}
