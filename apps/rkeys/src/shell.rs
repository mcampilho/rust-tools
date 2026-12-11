//! The window (Windows): the event loop, the menus, the notification-area
//! icon, and the engine fed with the macros.

use rkeys::commands::{self, Command};
use rkeys::engine::{Engine, Report};
use rkeys::i18n::{self, tf, tr};
use rkeys::page::{shortcuts_text, KeysPage};
use rkeys::settings::Settings;
use rkeys::storage;
use rkeys::ui::gfx::{Color, Gfx, Rect};
use rkeys::ui::theme::Theme;
use rt_ui::page::{Answered, Questions};
use rt_ui::Message;
use std::num::NonZeroU32;
use std::rc::Rc;
use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{Theme as WinTheme, Window, WindowId};

enum UserEvent {
    /// A step of Check for Updates.
    Update(rt_ui::update::Step),
    A11y(accesskit_winit::Event),
    Page(rkeys::page::Event),
    Engine(Report),
    Win(rt_sys::win::WinMsg),
}

impl From<accesskit_winit::Event> for UserEvent {
    fn from(e: accesskit_winit::Event) -> Self {
        UserEvent::A11y(e)
    }
}

const IDENT: rt_sys::win::Ident = rt_sys::win::Ident { name: "rkeys", copydata: 0x524B_4559 }; // "RKEY"

/// The tray menu's entries.
const TRAY_OPEN: u32 = 1;
const TRAY_PAUSE: u32 = 2;
const TRAY_EXIT: u32 = 3;

struct Win {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
    adapter: accesskit_winit::Adapter,
    hwnd: rt_sys::win::HWND,
    menu: Option<rt_sys::win::menu::MenuBar<Command>>,
}

struct Shell {
    page: KeysPage,
    engine: Engine,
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
    dialog: Option<Message>,
    questions: Questions<Command>,
    /// Resident mode (`--tray`): closing the window hides it.
    tray: bool,
    hidden: bool,
    maximize_on_show: bool,
    autostart: bool,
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
        self.settings.delay = self.page.delay;
        self.settings.paused = self.page.paused;
        let store = self.settings.to_store();
        self.location.save(&store);
        self.page.save_due(true);
    }

    /// Takes what the page asked of the window, and gives the engine the
    /// macros when they changed.
    fn after_page(&mut self) {
        if std::mem::take(&mut self.page.table_changed) {
            self.engine.set(&self.page.table, self.page.paused, self.page.delay);
            self.update_tip();
        }
        let fx = self.page.fx.take();
        if fx.menu_dirty {
            self.menu_dirty = true;
        }
        if let Some((title, text)) = fx.info {
            self.questions.forget();
            self.dialog = Some(Message::new(&title, &text));
        }
        if fx.redraw {
            self.redraw();
        }
        if fx.save {
            self.save_settings();
        }
    }

    /// The icon's tooltip says whether the macros are on.
    fn update_tip(&self) {
        if let (true, Some(w)) = (self.tray, &self.win) {
            let tip = if self.page.paused { format!("rkeys — {}", tr("Macros paused.")) } else { "rkeys".to_string() };
            rt_sys::win::tray::show(w.hwnd, &tip);
        }
    }

    fn dialogs(&self) -> rt_ui::page::SystemDialogs {
        rt_ui::page::SystemDialogs { hwnd: self.win.as_ref().map_or(std::ptr::null_mut(), |w| w.hwnd) }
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
            Command::RestartAdmin => {
                self.save_settings();
                if rt_sys::win::restart_elevated(&admin_args(self.tray, &self.location)) {
                    self.quit(el);
                }
            }
            Command::Autostart => match rt_sys::autostart::set("rkeys", !self.autostart) {
                Ok(()) => self.autostart = rt_sys::autostart::enabled("rkeys"),
                Err(e) => self.info("rkeys", &tf("Cannot change how it starts: {}", &[&e])),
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
            Command::CheckUpdates => rt_ui::update::check("rkeys", env!("CARGO_PKG_VERSION"), self.update_sender()),
            Command::About => {
                let text = tf(
                    "rkeys {}\n\nKey macros for each program: a key types, in the program in front, the keys and text you gave it. Written in Rust.\nNo telemetry, no network access.\n\nMIT License.",
                    &[env!("CARGO_PKG_VERSION")],
                );
                self.info(&tr("About rkeys"), &text);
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
        // account's rkeys with that account's session.
        if c == Command::Autostart && rt_sys::procs::other_account() {
            return false;
        }
        self.page.enabled(c)
    }

    fn info(&mut self, title: &str, text: &str) {
        self.questions.forget();
        self.dialog = Some(Message::new(title, text));
        self.redraw();
    }

    fn ask(&mut self, q: Message) {
        self.dialog = Some(q);
        self.redraw();
    }

    fn answer(&mut self, el: &ActiveEventLoop, yes: bool) {
        self.dialog = None;
        let a = self.questions.answer(yes);
        self.answered(el, a);
        self.redraw();
    }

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

    fn who(&self) -> rt_ui::update::Who {
        rt_ui::update::Who {
            app: "rkeys",
            version: env!("CARGO_PKG_VERSION"),
            hwnd: self.win.as_ref().map_or(std::ptr::null_mut(), |w| w.hwnd),
        }
    }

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
        if let Some(w) = &self.win {
            rt_sys::win::tray::remove(w.hwnd);
        }
        el.exit();
    }

    fn close(&mut self, el: &ActiveEventLoop) {
        if self.tray {
            self.hide();
        } else {
            self.quit(el);
        }
    }

    /// Hides the window to the notification area; the macros go on.
    fn hide(&mut self) {
        self.save_settings();
        if let Some(w) = &self.win {
            w.window.set_visible(false);
        }
        self.hidden = true;
        self.page.editing = false;
        self.gfx.resize(1, 1);
        self.gfx.trim_cache();
    }

    fn show(&mut self) {
        if let Some(w) = &self.win {
            if std::mem::take(&mut self.maximize_on_show) {
                w.window.set_maximized(true);
            }
            w.window.set_visible(true);
            w.window.set_minimized(false);
            rt_ui::window::focus(&w.window);
        }
        self.hidden = false;
        self.autostart = rt_sys::autostart::enabled("rkeys");
        self.menu_dirty = true;
        self.redraw();
    }

    fn tray_menu(&mut self, el: &ActiveEventLoop) {
        let Some(hwnd) = self.win.as_ref().map(|w| w.hwnd) else { return };
        use rt_sys::win::tray::{popup, Item};
        let (open, pause, exit) = (tr("Open rkeys"), self.tray_pause_label(), tr("Exit"));
        let items = [Item::new(TRAY_OPEN, &open), Item::new(TRAY_PAUSE, &pause), Item::SEPARATOR, Item::new(TRAY_EXIT, &exit)];
        match popup(hwnd, &items, TRAY_OPEN) {
            Some(TRAY_OPEN) => self.show(),
            Some(TRAY_PAUSE) => self.command(el, Command::PauseMacros),
            Some(TRAY_EXIT) => self.quit(el),
            _ => {}
        }
    }

    fn tray_pause_label(&self) -> String {
        if self.page.paused {
            tr("&Resume Macros")
        } else {
            Command::PauseMacros.label()
        }
    }

    fn open_window(&mut self, el: &ActiveEventLoop) -> bool {
        let (w, h, maximized) = self.settings.window.unwrap_or((1040.0, 700.0, false));
        let attrs = Window::default_attributes()
            .with_title("rkeys")
            .with_inner_size(LogicalSize::new(w.max(760.0), h.max(560.0)))
            .with_min_inner_size(LogicalSize::new(760.0, 560.0))
            .with_maximized(maximized && !self.tray)
            .with_window_icon(rt_ui::window::icon(rkeys::ui::appicon::render))
            .with_theme(Some(rt_ui::window::theme(self.dark())))
            .with_visible(false);
        let Some((window, surface)) = rt_ui::window::create(el, attrs, "rkeys") else { return false };
        let adapter = accesskit_winit::Adapter::with_event_loop_proxy(el, &window, self.proxy.clone());
        let hwnd = rt_ui::window::hwnd_of(&window);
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
        }
        self.maximize_on_show = maximized && self.tray;
        self.win = Some(Win { window, surface, adapter, hwnd, menu: None });
        self.update_tip();
        true
    }

    // ------------------------------------------------------------ input

    fn key(&mut self, el: &ActiveEventLoop, event: &winit::event::KeyEvent) {
        if let Some(d) = &self.dialog {
            if d.is_question() {
                if let Some(yes) = Message::answer_on(&event.logical_key) {
                    self.answer(el, yes);
                }
            } else if Message::closes_on(&event.logical_key) {
                self.dialog = None;
                self.redraw();
            }
            return;
        }
        let ctrl = self.mods.control_key();
        let shift = self.mods.shift_key();
        let alt = self.mods.alt_key();
        let logical = if ctrl || alt {
            use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
            event.key_without_modifiers()
        } else {
            event.logical_key.clone()
        };
        let cmd = self.page.key(ctrl, shift, alt, logical, event.text.as_deref());
        self.after_page();
        if let Some(cmd) = cmd {
            self.command(el, cmd);
        }
    }

    fn press(&mut self, el: &ActiveEventLoop, x: f32, y: f32) {
        if let Some(d) = &self.dialog {
            if d.is_question() {
                if let Some(yes) = d.answer_at(x, y) {
                    self.answer(el, yes);
                }
            } else if d.closes_at(x, y) {
                self.dialog = None;
                self.redraw();
            }
            return;
        }
        let cmd = self.page.press(x, y, self.mods.shift_key());
        self.after_page();
        if let Some(cmd) = cmd {
            self.command(el, cmd);
        }
    }

    // ------------------------------------------------------------ menus

    fn sync_menu(&mut self) {
        let Some(win) = &mut self.win else { return };
        if !self.menu_dirty && win.menu.is_some() {
            return;
        }
        self.menu_dirty = false;
        if win.menu.is_none() || self.menu_rebuild {
            self.menu_rebuild = false;
            let tree = commands::menu_tree();
            rt_sys::win::set_mnemonics(&rt_ui::window::mnemonics_of(&tree));
            win.menu = Some(rt_sys::win::menu::MenuBar::install(win.hwnd, tree));
        }
        let me = &*self;
        if let Some(m) = me.win.as_ref().and_then(|w| w.menu.as_ref()) {
            m.sync(|c| me.checked(c), |c| me.enabled(c));
        }
    }

    fn apply_window_theme(&self) {
        if let Some(w) = &self.win {
            rt_ui::window::apply_theme(&w.window, self.dark());
        }
    }

    fn sync_menu_theme(&mut self, dark: bool) {
        if self.menu_dark == Some(dark) {
            return;
        }
        self.menu_dark = Some(dark);
        if let Some(w) = &self.win {
            rt_ui::window::menu_theme(w.hwnd, dark);
        }
    }

    // ------------------------------------------------------------ drawing

    fn render(&mut self) {
        let dark = self.dark();
        let theme = Theme::new(dark, self.accent);
        let s = self.scale();
        let Some(win) = &mut self.win else { return };
        let size = win.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if win.surface.resize(w, h).is_err() {
            return;
        }
        self.gfx.resize(w.get(), h.get());
        let full = Rect::new(0.0, 0.0, w.get() as f32, h.get() as f32);
        self.page.render(&mut self.gfx, full, &theme, s);
        if let Some(f) = self.questions.files() {
            f.draw(&mut self.gfx, full, &rt_ui::controls::Palette::new(dark, self.accent), s);
        }
        if let Some(d) = &mut self.dialog {
            d.draw(&mut self.gfx, full, &theme.dialog_style(), s);
        }
        let Some(win) = &mut self.win else { return };
        rt_ui::window::present(&mut win.surface, &self.gfx);
        self.gfx.trim_cache();
        self.sync_menu();
        self.sync_menu_theme(dark);
        let title = if self.page.paused { format!("rkeys — {}", tr("Macros paused.")) } else { "rkeys".to_string() };
        if let Some(w) = &self.win {
            if w.window.title() != title {
                w.window.set_title(&title);
            }
        }
        let tree = self.tree();
        if let Some(win) = &mut self.win {
            win.adapter.update_if_active(|| tree);
        }
    }

    fn tree(&self) -> accesskit::TreeUpdate {
        use accesskit::{Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
        let root = NodeId(0);
        let mut nodes = Vec::new();
        let mut children = Vec::new();
        let mut focus = self.page.accessibility(&mut nodes, &mut children).unwrap_or(root);
        if let Some(dl) = &self.dialog {
            let mut dn = Node::new(Role::Dialog);
            dn.set_label(dl.title.clone());
            let labels = dl.labels();
            dn.set_children(std::iter::once(NodeId(5)).chain((0..labels.len()).map(|i| NodeId(6 + i as u64))).collect::<Vec<_>>());
            let mut tn = Node::new(Role::Label);
            tn.set_value(dl.spoken_text());
            nodes.extend([(NodeId(4), dn), (NodeId(5), tn)]);
            for (i, l) in labels.iter().enumerate() {
                let mut b = Node::new(Role::Button);
                b.set_label(l.to_string());
                b.add_action(accesskit::Action::Click);
                nodes.push((NodeId(6 + i as u64), b));
            }
            children.push(NodeId(4));
            focus = NodeId(6);
        }
        let mut r = Node::new(Role::Window);
        r.set_label("rkeys");
        r.set_children(children);
        nodes.push((root, r));
        TreeUpdate { nodes, tree: Some(TreeInfo::new(root)), tree_id: TreeId::ROOT, focus }
    }
}

impl ApplicationHandler<UserEvent> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        if !self.open_window(el) {
            return;
        }
        self.sync_menu();
        if self.tray {
            self.hidden = true;
        } else {
            self.show();
        }
        if !self.engine.running() {
            self.info("rkeys", &tr("Windows did not let rkeys watch the keyboard: the macros cannot start."));
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Page(e) => {
                self.page.event(e);
                self.after_page();
            }
            UserEvent::Engine(Report::Fired { program, trigger, typed }) => {
                self.page.fired(&program, trigger, typed);
                self.after_page();
            }
            UserEvent::Engine(Report::Moved { old, new }) => {
                self.page.moved(&old, new);
                self.after_page();
            }
            UserEvent::Win(rt_sys::win::WinMsg::Command(id)) => {
                let cmd = self.win.as_ref().and_then(|w| w.menu.as_ref()).and_then(|m| m.command(id));
                if let Some(c) = cmd {
                    self.command(el, c);
                }
            }
            UserEvent::Win(rt_sys::win::WinMsg::SystemTheme) => {
                let dark = rt_sys::system_dark().unwrap_or(false);
                self.accent = rt_sys::accent().map(Color::rgb);
                if dark != self.system_dark {
                    self.system_dark = dark;
                    self.apply_window_theme();
                }
                self.redraw();
            }
            UserEvent::Win(rt_sys::win::WinMsg::OpenFiles(_)) => self.show(),
            UserEvent::Win(rt_sys::win::WinMsg::Tray(rt_sys::win::tray::TrayEvent::Activate)) => self.show(),
            UserEvent::Win(rt_sys::win::WinMsg::Tray(rt_sys::win::tray::TrayEvent::Menu)) => self.tray_menu(el),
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
                        if let Some(cmd) = self.page.accessibility_click(i as usize) {
                            self.command(el, cmd);
                        }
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
                self.page.pointer(x, y, self.dialog.is_some());
                self.after_page();
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                self.page.pointer_left();
                self.after_page();
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                if let Some((x, y)) = self.cursor {
                    self.press(el, x, y);
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.dialog.is_none() => {
                self.page.wheel(delta, self.cursor);
                self.after_page();
            }
            WindowEvent::RedrawRequested if !self.hidden => self.render(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.page.tick();
        self.after_page();
        match self.page.next_due() {
            Some(t) => el.set_control_flow(ControlFlow::WaitUntil(t)),
            None => el.set_control_flow(ControlFlow::Wait),
        }
    }
}

/// The arguments of an rkeys opened again as administrator: its own window,
/// resident if this one was, and this user's data folder.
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

const USAGE: &str = "rkeys [--tray] [--new-window] [--admin]

  Key macros for each program. A key pressed while a program is in front
  types, in that program, the keys and text you gave it: for instance F10
  in rpad types CTRL+H amanha TAB amanhã ENTER. Each program has its own
  macros, kept in macros.txt in the settings folder.

  Keys that start macros: F1-F12, Esc, PrtScn, ScrLk, Pause, Insert, Home,
  PgUp, Delete, End, PgDn, Backspace, Tab, Caps Lock, Enter, Num Lock, and
  Shift, Ctrl, Alt, Alt Gr and Windows pressed and let go alone. Fn cannot
  be used: most keyboards never send it to Windows.

  --tray        Stay resident in the notification area: closing the window
                hides it, and the macros go on. The icon (or starting rkeys
                again) shows it. File > Start with Windows starts it this
                way with the session.
  --new-window  Open a separate window even when rkeys is resident.
  --admin       Run as administrator (Windows asks first): macros can then
                type in programs run as administrator too.
  --data-dir D  Keep the settings and the macros in the folder D (given by
                rkeys to its elevated self).

Settings are stored in %APPDATA%\\rkeys, or next to the program when a file
named rkeys.portable exists there (portable mode).";

pub fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    rt_sys::update::clean_old();
    let help = raw.iter().any(|a| a == "--help" || a == "-h" || a == "/?");
    if help && rt_sys::win::print_to_console(USAGE) {
        return;
    }
    let tray = raw.iter().any(|a| a == "--tray" || a == "/tray") && !help;
    let new_window = raw.iter().any(|a| a == "--new-window") || help;
    let mut location = storage::detect();
    if let Some(dir) = data_dir_arg(&raw) {
        location.dir = Some(dir);
        location.portable = false;
    }
    if raw.iter().any(|a| a == "--admin")
        && !help
        && !rt_sys::win::elevated()
        && rt_sys::win::restart_elevated(&admin_args(tray, &location))
    {
        return;
    }
    // A resident rkeys shows itself instantly.
    if !new_window && rt_sys::win::hand_off(&IDENT, &[], false, true) {
        return;
    }
    let store = location.load();
    let settings = Settings::load(&store);
    let gfx = match Gfx::new() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("rkeys: {e}");
            std::process::exit(1);
        }
    };
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("rkeys: cannot start the event loop: {e}");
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
    let engine = {
        let proxy = std::sync::Mutex::new(event_loop.create_proxy());
        Engine::start(data_dir.clone(), move |r| {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Engine(r));
            }
        })
    };
    let admin = rt_sys::win::elevated();
    commands::set_admin(admin);
    let page = KeysPage::new(data_dir, settings.delay, settings.paused, admin, sender);
    let mut shell = Shell {
        page,
        engine,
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
        dialog: help.then(|| Message::new("rkeys", USAGE)),
        questions: Questions::default(),
        tray,
        hidden: false,
        maximize_on_show: false,
        autostart: rt_sys::autostart::enabled("rkeys"),
    };
    shell.apply_language();
    shell.after_page();
    if let Err(e) = event_loop.run_app(&mut shell) {
        eprintln!("rkeys: {e}");
    }
}
