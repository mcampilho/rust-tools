//! The page of rpause: the list of programs, pausing and starting them again
//! on threads of their own, and the page's drawing, keyboard and mouse.
//!
//! The page does not own the window. What it needs from it (draw again,
//! show a message, rebuild the menus, save the settings) it notes in `fx`;
//! asking the user goes through the `Dialogs` the window passes in; what the
//! threads report comes back as an [`Event`] through the [`Sender`].

use crate::app::{App, Busy, Row, Status};
use crate::category::Category;
use crate::commands::{self, Command};
use crate::i18n::{tf, tr};
use crate::model::{self, Group, Rights, Svc};
use crate::snapshot;
use crate::state::{self, Mode, Paused};
use crate::ui::gfx::{Gfx, Rect};
use crate::ui::theme::Theme;
use crate::ui::view::{self, Hot, Layout};
use rt_sys::procs;
use rt_ui::page::{Dialogs, Effects};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::MouseScrollDelta;
use winit::keyboard::{Key as WKey, NamedKey};
use winit::window::CursorIcon;

/// How many programs are closed at the same time: each may wait for its
/// windows to close.
const THREADS: usize = 8;

/// How often the list looks again at what runs, while shown and idle.
pub const REFRESH_EVERY: Duration = Duration::from_secs(3);

/// What the threads report.
pub enum Event {
    /// The processes and services running now.
    Snapshot(snapshot::Snapshot),
    /// The work of this generation starts on a program (its key).
    Starting(u64, String),
    /// A program's work is done.
    Done(u64, String, Status),
    /// The work of this generation is done.
    Finished(u64),
}

/// Where the threads send their events (to the window's event loop).
pub type Sender = Arc<dyn Fn(Event) + Send + Sync>;

/// One program for a work thread.
struct Job {
    key: String,
    ids: Vec<u32>,
    /// What to start again, and the processes suspended (to let run).
    again: Vec<model::Again>,
    pids: Vec<(u32, Option<u64>)>,
    /// Closed: the processes that were asked to close, which may still be
    /// ending (a browser with many tabs takes a while); they are waited for
    /// before it starts again.
    closing: Vec<(u32, Option<u64>)>,
    /// Closed, and started again by hand meanwhile: nothing to start.
    running_again: bool,
    /// A service: stopped, paused, started and resumed through Windows.
    service: Option<String>,
    /// The services stopped with it (they need it), in the order to stop them.
    dependents: Vec<String>,
    /// How it was paused (to start again: started or resumed).
    mode: Mode,
    /// rpause runs as administrator (what ran so can be started again).
    admin: bool,
}

impl Job {
    fn new(key: &str) -> Job {
        Job {
            key: key.to_string(),
            ids: Vec::new(),
            again: Vec::new(),
            pids: Vec::new(),
            closing: Vec::new(),
            running_again: false,
            service: None,
            dependents: Vec::new(),
            mode: Mode::Closed,
            admin: false,
        }
    }
}

pub struct PausePage {
    pub app: App,
    pub layout: Layout,
    pub hot: Hot,
    pub dragging: bool,
    /// The scroll bar dragged is the services' one.
    drag_services: bool,
    /// The widths the user gave the columns, and the line being dragged.
    pub columns: rt_ui::columns::Widths,
    resizer: rt_ui::columns::Resizer,
    pub cursor_icon: CursorIcon,
    /// What the page asks of the window (see `rt_ui::page`).
    pub fx: Effects,
    /// The programs paused, as `paused.txt` holds them.
    pub paused: Vec<Paused>,
    /// Where `paused.txt` is.
    data_dir: PathBuf,
    /// The desktop's shell (Explorer) is listed.
    pub show_shell: bool,
    /// rpause runs as administrator.
    pub admin: bool,
    /// The services running, from the last look (also those not listed: a
    /// service is stopped with those that need it only if all of them are
    /// listed).
    services: Vec<Svc>,
    names: snapshot::Names,
    generation: u64,
    /// When the work started, for what turns while it runs.
    started: Option<Instant>,
    /// A look at the processes is under way, and when the last one came.
    looking: bool,
    pub last_look: Option<Instant>,
    /// The last place of the pointer, to look at again what it is on.
    pointer_at: Option<(f32, f32)>,
    send: Sender,
}

impl PausePage {
    pub fn new(mut app: App, data_dir: PathBuf, show_shell: bool, send: Sender) -> PausePage {
        let paused = state::load(&data_dir);
        let admin = snapshot::admin();
        app.set_admin(admin);
        commands::set_admin(admin);
        PausePage {
            app,
            layout: Layout::default(),
            hot: Hot::None,
            dragging: false,
            drag_services: false,
            columns: rt_ui::columns::Widths::default(),
            resizer: rt_ui::columns::Resizer::default(),
            cursor_icon: CursorIcon::Default,
            fx: Effects::default(),
            paused,
            data_dir,
            show_shell,
            admin,
            services: Vec::new(),
            names: snapshot::Names::default(),
            generation: 0,
            started: None,
            looking: false,
            last_look: None,
            pointer_at: None,
            send,
        }
    }

    // ------------------------------------------------------------ looking

    /// Looks at the processes running, on a thread.
    pub fn look(&mut self) {
        if self.looking {
            return;
        }
        self.looking = true;
        let send = self.send.clone();
        std::thread::spawn(move || send(Event::Snapshot(snapshot::take())));
    }

    /// The list again, from what runs now (also used by the tests).
    pub fn take_snapshot(&mut self, snap: &snapshot::Snapshot) {
        let f = snapshot::filter(self.show_shell, self.admin, snap.service_pids.clone());
        let mut groups: Vec<Group> = model::group(&snap.procs, &f);
        groups.extend(model::service_groups(&snap.services, &snap.procs, &f));
        self.services = snap.services.clone();
        let names = &mut self.names;
        let mut name = |key: &str, path: &std::path::Path| names.of(key, path);
        self.app.refresh(groups, &self.paused, &mut name);
        self.fx.menus();
        self.fx.redraw();
        self.update_pointer();
    }

    /// Time to look again (shown, idle, and a while since the last look).
    pub fn due(&self) -> bool {
        self.app.busy.is_none() && !self.looking && self.last_look.is_none_or(|t| t.elapsed() >= REFRESH_EVERY)
    }

    fn save_state(&mut self) -> bool {
        match state::save(&self.data_dir, &self.paused) {
            Ok(()) => true,
            Err(e) => {
                self.fx.info("rpause", &tf("Cannot write what was paused to {}: {}", &[&self.data_dir.display().to_string(), &e]));
                false
            }
        }
    }

    // ------------------------------------------------------------ work

    fn start_busy(&mut self, what: u8, total: usize) {
        self.generation += 1;
        self.app.busy = Some(Busy { what, total, ..Busy::default() });
        self.app.note = None;
        self.started = Some(Instant::now());
        self.fx.menus();
        self.fx.redraw();
    }

    /// The names of the programs `items`, one a line, for a question.
    fn list(&self, items: &[usize]) -> String {
        items.iter().map(|&i| format!("  {}", self.app.items[i].name)).collect::<Vec<_>>().join("\n")
    }

    /// Closes (`mode` Closed; `force`: ends at once) or suspends the
    /// programs ticked, or stops the services ticked (`services`). What is
    /// needed to start them again is written to disk first.
    pub fn pause(&mut self, mode: Mode, force: bool, services: bool, dialogs: &mut dyn Dialogs) {
        if self.app.busy.is_some() {
            return;
        }
        let items = if force {
            self.app.to_end()
        } else if services {
            self.app.to_stop()
        } else {
            self.app.to_pause()
        };
        if items.is_empty() {
            return;
        }
        if services {
            let text = tf(
                "These services will be stopped, and first the services running that need them. RESTART SERVICES starts them all again.\n\n{}",
                &[&self.list(&items)],
            );
            if !dialogs.confirm(&tr("Stop Services"), &text) {
                return;
            }
        } else if mode == Mode::Closed {
            let text = if force {
                tf("End these programs now, without asking them? What they have not saved is lost.\n\n{}", &[&self.list(&items)])
            } else {
                tf(
                    "Close these programs? rpause asks each one to close, as its close button would, and can start them again afterwards as they were.\n\n{}",
                    &[&self.list(&items)],
                )
            };
            let title = if force { tr("End Now") } else { tr("Kill Processes") };
            if !dialogs.confirm(&title, &text) {
                return;
            }
        }
        // Everything paused now, for what was started by another of them.
        let all: Vec<(String, Vec<u32>)> =
            items.iter().filter_map(|&i| self.app.items[i].group.as_ref().map(|g| (g.key.clone(), g.ids()))).collect();
        let when = state::now();
        let mut jobs = Vec::new();
        let mut refused: Vec<(usize, String)> = Vec::new();
        for &i in &items {
            let it = &self.app.items[i];
            let Some(g) = &it.group else { continue };
            // A service: stopped with those that need it, only when rpause
            // would list them all.
            let (service, dependents) = match &g.service {
                Some(svc) => match self.service_plan(svc) {
                    Ok(d) => (Some(svc.name.clone()), d),
                    Err(why) => {
                        refused.push((i, why));
                        continue;
                    }
                },
                None => (None, Vec::new()),
            };
            let record = Paused {
                key: it.key.clone(),
                name: it.name.clone(),
                path: it.path.clone(),
                category: it.category,
                mode,
                when,
                pids: g.procs.iter().map(|p| (p.id, p.started)).collect(),
                again: if service.is_some() { Vec::new() } else { model::agains(g, &procs::launch_of, &all) },
                service: service.clone(),
                dependents: dependents.clone(),
            };
            jobs.push(Job { ids: g.ids(), service, dependents, mode, ..Job::new(&it.key) });
            self.paused.retain(|p| p.key != record.key);
            self.paused.push(record);
        }
        for (i, why) in refused {
            self.app.items[i].status = Status::Failed(why);
        }
        if jobs.is_empty() {
            self.finished();
            return;
        }
        if !self.save_state() {
            let keys: HashSet<&String> = jobs.iter().map(|j| &j.key).collect();
            self.paused.retain(|p| !keys.contains(&p.key));
            return;
        }
        for &i in &items {
            let key = self.app.items[i].key.clone();
            if !jobs.iter().any(|j| j.key == key) {
                continue;
            }
            self.app.restarted.remove(&key);
            let it = &mut self.app.items[i];
            it.status = Status::Working;
            it.paused = self.paused.iter().find(|p| p.key == key).cloned();
        }
        self.start_busy(
            if force {
                3
            } else if services {
                4
            } else if mode == Mode::Closed {
                0
            } else {
                1
            },
            jobs.len(),
        );
        let (send, round) = (self.send.clone(), self.generation);
        run_jobs(jobs, send, round, move |job| match (mode, force) {
            _ if job.service.is_some() => stop_service(job),
            (Mode::Suspended, _) => suspend_all(&job.ids),
            (Mode::Closed, false) => {
                if procs::close(&job.ids).is_empty() {
                    Status::Closed
                } else {
                    Status::NotClosed
                }
            }
            (Mode::Closed, true) => {
                let left = procs::end(&job.ids);
                if left.is_empty() {
                    Status::Closed
                } else {
                    Status::Failed(tf("{} processes did not end", &[&left.len().to_string()]))
                }
            }
        });
    }

    /// Starts again the programs paused, or the services stopped
    /// (`services`): those ticked, or all of them.
    pub fn restart(&mut self, services: bool) {
        if self.app.busy.is_some() {
            return;
        }
        let items = if services { self.app.to_restart_services() } else { self.app.to_restart() };
        if items.is_empty() {
            return;
        }
        let keys: HashSet<String> = items.iter().map(|&i| self.app.items[i].key.clone()).collect();
        let mut jobs = Vec::new();
        for &i in &items {
            let it = &self.app.items[i];
            let Some(p) = &it.paused else { continue };
            let again: Vec<model::Again> = model::to_start(&p.again, &keys).into_iter().cloned().collect();
            let closed = p.mode == Mode::Closed;
            // Running, but not the processes that were closed: started again
            // by hand meanwhile. A service stopped that runs: started again.
            let by_hand = match &p.service {
                Some(_) => it.group.is_some(),
                None => it.group.as_ref().is_some_and(|g| !model::still_closing(p, g)),
            };
            jobs.push(Job {
                again,
                pids: if closed { Vec::new() } else { p.pids.clone() },
                closing: if closed && p.service.is_none() { p.pids.clone() } else { Vec::new() },
                running_again: closed && by_hand,
                service: p.service.clone(),
                dependents: p.dependents.clone(),
                mode: p.mode,
                admin: self.admin,
                ..Job::new(&it.key)
            });
        }
        for &i in &items {
            self.app.items[i].status = Status::Working;
        }
        self.start_busy(2, jobs.len());
        let (send, round) = (self.send.clone(), self.generation);
        run_jobs(jobs, send, round, start_again);
    }

    /// The services to stop with `svc` (those running that need it), or why
    /// it cannot be stopped.
    fn service_plan(&self, svc: &Svc) -> Result<Vec<String>, String> {
        let deps = rt_sys::services::dependents(&svc.name)?;
        let windir = snapshot::filter(false, false, HashSet::new()).windir;
        for d in &deps {
            let listed = self.services.iter().any(|s| s.name.eq_ignore_ascii_case(d) && model::service_shown(s, &windir));
            if !listed {
                return Err(tf("The service {} needs it, and rpause does not stop that one.", &[d]));
            }
        }
        Ok(deps)
    }

    /// Forgets the programs closed, ticked (or all), without starting them.
    pub fn forget(&mut self, dialogs: &mut dyn Dialogs) {
        let items: Vec<usize> = self
            .app
            .to_restart()
            .into_iter()
            .chain(self.app.to_restart_services())
            .filter(|&i| self.app.items[i].paused.as_ref().is_some_and(|p| p.mode == Mode::Closed))
            .collect();
        if items.is_empty() {
            return;
        }
        let text = tf("rpause will not start these programs again:\n\n{}", &[&self.list(&items)]);
        if !dialogs.confirm(&tr("Forget"), &text) {
            return;
        }
        let keys: HashSet<String> = items.iter().map(|&i| self.app.items[i].key.clone()).collect();
        self.paused.retain(|p| !keys.contains(&p.key));
        self.save_state();
        self.look();
    }

    /// What a thread reported.
    pub fn event(&mut self, event: Event) {
        match event {
            Event::Snapshot(snap) => {
                self.looking = false;
                self.last_look = Some(Instant::now());
                // During the work the statuses come from it.
                if self.app.busy.is_none() {
                    self.take_snapshot(&snap);
                }
            }
            Event::Starting(round, key) if round == self.generation => {
                let name = self.app.items.iter().find(|it| it.key == key).map(|it| it.name.clone()).unwrap_or_default();
                if let Some(b) = &mut self.app.busy {
                    b.name = name;
                }
                self.fx.redraw();
            }
            Event::Done(round, key, status) if round == self.generation => self.done(&key, status),
            Event::Finished(round) if round == self.generation => self.finished(),
            Event::Starting(..) | Event::Done(..) | Event::Finished(..) => {}
        }
    }

    /// One program is done: its row changes colour, and what was saved of it follows.
    fn done(&mut self, key: &str, status: Status) {
        let keep = match &status {
            Status::Closed | Status::Suspended => true,
            // Asked to close and still running: it may be ending yet (a
            // browser with many tabs), or asking something. What starts it
            // again is kept, so it stays in the list: it can still be
            // started again once it ends, or forgotten.
            Status::NotClosed => true,
            Status::Restarted => {
                self.app.restarted.insert(key.to_string());
                false
            }
            // Pausing that did not work leaves it running; starting that
            // did not work keeps it, to try again.
            Status::Failed(_) => self.app.busy.as_ref().is_some_and(|b| b.what == 2),
            Status::Running | Status::Working => true,
        };
        if !keep {
            self.paused.retain(|p| p.key != key);
            self.save_state();
        }
        // Started again: unticked (also in the ticks kept through refreshes),
        // so the next Kill does not take it unasked.
        if status == Status::Restarted {
            self.app.untick(key);
        }
        if let Some(it) = self.app.items.iter_mut().find(|it| it.key == key) {
            if !keep {
                it.paused = None;
            }
            it.status = status;
        }
        if let Some(b) = &mut self.app.busy {
            b.done += 1;
        }
        self.fx.redraw();
    }

    fn finished(&mut self) {
        self.app.busy = None;
        self.started = None;
        for it in &mut self.app.items {
            if it.status == Status::Working {
                it.status = if it.paused.is_some() { Status::Closed } else { Status::Running };
            }
        }
        let not_closed: Vec<String> = self.app.items.iter().filter(|it| it.status == Status::NotClosed).map(|it| it.name.clone()).collect();
        let failed: Vec<String> = self
            .app
            .items
            .iter()
            .filter_map(|it| match &it.status {
                Status::Failed(why) => Some(format!("  {}: {why}", it.name)),
                _ => None,
            })
            .collect();
        let mut text = String::new();
        if !not_closed.is_empty() {
            text += &tf(
                "These programs did not close (they may be asking something, such as whether to save): {}. Answer them, or tick them and use End Now.",
                &[&not_closed.join(", ")],
            );
        }
        if !failed.is_empty() {
            if !text.is_empty() {
                text += "\n\n";
            }
            text += &tr("Did not work:");
            text += "\n";
            text += &failed.join("\n");
        }
        if !text.is_empty() {
            self.fx.info("rpause", &text);
        }
        self.look();
        self.fx.menus();
        self.update_pointer();
        self.fx.redraw();
    }

    /// While working, the arc turns. True while it does: the window then
    /// asks to wake up in a few milliseconds.
    pub fn animate(&mut self) -> bool {
        let (Some(t0), Some(b)) = (self.started, &mut self.app.busy) else { return false };
        let phase = (t0.elapsed().as_secs_f32() / 1.6).fract();
        if (phase - b.phase).abs() > 0.01 {
            b.phase = phase;
            self.fx.redraw();
        }
        true
    }

    // ------------------------------------------------------------ commands

    /// Whether the command can be used now (menus and buttons).
    pub fn enabled(&self, c: Command) -> bool {
        let idle = self.app.busy.is_none();
        match c {
            Command::Refresh => idle,
            Command::Kill | Command::Suspend => idle && !self.app.to_pause().is_empty(),
            Command::Restart => idle && !self.app.to_restart().is_empty(),
            Command::StopServices => idle && !self.app.to_stop().is_empty(),
            Command::RestartServices => idle && !self.app.to_restart_services().is_empty(),
            Command::EndNow => idle && !self.app.to_end().is_empty(),
            Command::Forget => idle && self.paused.iter().any(|p| p.mode == Mode::Closed),
            Command::TickAll | Command::UntickAll | Command::TickCategory(_) => idle,
            Command::OpenFolder => self.app.selected_item().is_some_and(|it| it.path.parent().is_some_and(|d| d.is_dir())),
            Command::RestartAdmin => !self.admin,
            Command::CopyDetails => self.app.selected_item().is_some(),
            _ => true,
        }
    }

    /// Does the commands that are the page's own; false for the others
    /// (Exit, theme, language, help… belong to the window).
    pub fn command(&mut self, cmd: Command, dialogs: &mut dyn Dialogs) -> bool {
        let mine = matches!(
            cmd,
            Command::Refresh
                | Command::Kill
                | Command::Suspend
                | Command::Restart
                | Command::StopServices
                | Command::RestartServices
                | Command::EndNow
                | Command::Forget
                | Command::TickAll
                | Command::UntickAll
                | Command::TickCategory(_)
                | Command::OpenFolder
                | Command::CopyDetails
                | Command::ShowBackground
                | Command::ShowShell
                | Command::ShowServices
        );
        if !mine {
            return false;
        }
        if !self.enabled(cmd) {
            return true;
        }
        match cmd {
            Command::Refresh => self.look(),
            Command::Kill => self.pause(Mode::Closed, false, false, dialogs),
            Command::Suspend => self.pause(Mode::Suspended, false, false, dialogs),
            Command::Restart => self.restart(false),
            Command::StopServices => self.pause(Mode::Closed, false, true, dialogs),
            Command::RestartServices => self.restart(true),
            Command::EndNow => self.pause(Mode::Closed, true, false, dialogs),
            Command::Forget => self.forget(dialogs),
            Command::TickAll => self.app.tick_all(true),
            Command::UntickAll => self.app.tick_all(false),
            Command::TickCategory(i) => {
                if let Some(&c) = Category::ALL.get(i as usize) {
                    self.app.toggle_category(c);
                }
            }
            Command::OpenFolder => {
                if let Some(dir) = self.app.selected_item().and_then(|it| it.path.parent().map(|d| d.to_path_buf())) {
                    open_path(&dir);
                }
            }
            Command::CopyDetails => {
                rt_sys::set_clipboard_text(&view::details_text(&self.app));
                self.app.note = Some(tr("Copied to the clipboard."));
            }
            Command::ShowBackground => {
                let on = !self.app.show_background;
                self.app.set_show_background(on);
                self.fx.save();
            }
            Command::ShowShell => {
                self.show_shell = !self.show_shell;
                self.fx.save();
                self.look();
            }
            Command::ShowServices => {
                let on = !self.app.show_services;
                self.app.set_show_services(on);
                self.fx.save();
            }
            _ => {}
        }
        self.fx.menus();
        self.fx.redraw();
        true
    }

    /// Ticked state of the page's own menu items.
    pub fn checked(&self, c: Command) -> bool {
        match c {
            Command::ShowBackground => self.app.show_background,
            Command::ShowShell => self.show_shell,
            Command::ShowServices => self.app.show_services,
            _ => false,
        }
    }

    // ------------------------------------------------------------ drawing and input

    /// Lays out and draws the page in `area`.
    pub fn render(&mut self, g: &mut Gfx, area: Rect, th: &Theme, s: f32, menu_bar: bool) {
        self.read_launches();
        self.layout = view::layout(g, &self.app, area, s, menu_bar, &self.columns);
        self.app.page = self.layout.page_rows();
        self.app.service_page = self.layout.service_rows();
        // Which buttons work, asked before drawing borrows the canvas.
        let on: Vec<(Command, bool)> = commands::ACTIONS.iter().map(|&c| (c, self.enabled(c))).collect();
        let enabled = |c: Command| on.iter().any(|&(x, e)| x == c && e);
        view::draw(g, &self.app, &self.layout, th, s, self.hot, &enabled);
    }

    /// The command lines of the program selected, read once when it is
    /// selected (for the details).
    fn read_launches(&mut self) {
        let Some(it) = self.app.selected_item() else { return };
        if self.app.launches.as_ref().is_some_and(|(k, _)| *k == it.key) {
            return;
        }
        let read = it.group.as_ref().map_or_else(Vec::new, |g| g.roots().iter().map(|p| (p.id, procs::launch_of(p.id))).collect());
        self.app.launches = Some((it.key.clone(), read));
    }

    /// A key: the command of a chord (for the window to run), or the arrows and Space in the list.
    /// `logical` is the key without the modifiers when Ctrl or Alt are down.
    pub fn key(&mut self, ctrl: bool, shift: bool, alt: bool, logical: WKey) -> Option<Command> {
        let name = match &logical {
            WKey::Character(c) if ctrl || alt => c.to_lowercase(),
            WKey::Named(NamedKey::F1) => "f1".into(),
            WKey::Named(NamedKey::F5) => "f5".into(),
            _ => String::new(),
        };
        if !name.is_empty() {
            if let Some(cmd) = commands::lookup(ctrl, shift, alt, &name) {
                return Some(cmd);
            }
        }
        let page = self.layout.page_rows() as isize;
        match logical {
            WKey::Named(NamedKey::Space) if !ctrl && !alt => {
                if let Some(r) = self.app.sel {
                    self.app.toggle_row(r);
                }
            }
            WKey::Named(NamedKey::ArrowDown) => self.app.move_sel(1),
            WKey::Named(NamedKey::ArrowUp) => self.app.move_sel(-1),
            WKey::Named(NamedKey::PageDown) => self.app.move_sel(page),
            WKey::Named(NamedKey::PageUp) => self.app.move_sel(-page),
            WKey::Named(NamedKey::Home) => self.app.move_sel(isize::MIN / 2),
            WKey::Named(NamedKey::End) => self.app.move_sel(isize::MAX / 2),
            _ => return None,
        }
        self.app.note = None;
        self.fx.menus();
        self.fx.redraw();
        None
    }

    /// What the pointer is on; `blocked` while a message is open.
    pub fn pointer(&mut self, x: f32, y: f32, blocked: bool) {
        self.pointer_at = Some((x, y));
        let l = &self.layout;
        let hot = if blocked {
            Hot::None
        } else if let Some(i) = l.actions.iter().position(|r| r.w > 0.0 && r.contains(x, y)) {
            Hot::Action(i)
        } else if let Some(i) = l.kinds.iter().position(|r| r.w > 0.0 && r.contains(x, y)) {
            Hot::Kind(i)
        } else if l.header.contains(x, y) && rt_ui::columns::Resizer::over(&l.spans(), x, l.row_h / 26.0) {
            Hot::Grip
        } else if l.details.contains(x, y) {
            Hot::Details
        } else if let Some(r) = l.row_at(&self.app, x, y) {
            let (x0, x1) = l.check_area(&self.app, r);
            if x >= x0 && x < x1 && self.app.busy.is_none() {
                Hot::Check(r)
            } else {
                Hot::Row(r)
            }
        } else {
            Hot::None
        };
        if hot != self.hot {
            self.hot = hot;
            self.fx.redraw();
        }
        self.cursor_icon = match hot {
            Hot::Grip => CursorIcon::EwResize,
            _ if self.resizer.dragging() => CursorIcon::EwResize,
            h if h.clickable() => CursorIcon::Pointer,
            _ if self.app.busy.is_some() => CursorIcon::Progress,
            _ => CursorIcon::Default,
        };
    }

    /// The pointer left the page.
    pub fn pointer_left(&mut self) {
        self.pointer_at = None;
        if !self.dragging && self.hot != Hot::None {
            self.hot = Hot::None;
            self.fx.redraw();
        }
    }

    /// The pointer's shape follows whether it is working.
    pub fn update_pointer(&mut self) {
        if let Some((x, y)) = self.pointer_at {
            self.pointer(x, y, false);
        }
    }

    /// A click at (x, y); `shift`: Shift is held. The command of a button,
    /// for the window to run.
    pub fn press(&mut self, x: f32, y: f32, shift: bool) -> Option<Command> {
        self.app.note = None;
        if self.layout.header.contains(x, y) && rt_ui::columns::Resizer::over(&self.layout.spans(), x, self.layout.row_h / 26.0) {
            self.hot = Hot::Grip;
        }
        match self.hot {
            Hot::Action(i) => return Some(commands::ACTIONS[i]),
            Hot::Kind(i) => return Some(Command::TickCategory(i as u8)),
            Hot::Check(r) => {
                self.app.select(r);
                self.app.toggle_row(r);
            }
            Hot::Row(r) => self.app.select(r),
            Hot::Grip => {
                let s = self.layout.row_h / 26.0;
                if let rt_ui::columns::Press::Reset(key) = self.resizer.press_with(&self.layout.spans(), x, s, shift) {
                    self.columns.reset(key);
                    self.fx.save();
                }
            }
            Hot::None => {
                let l = &self.layout;
                if l.track.contains(x, y) && self.app.split > l.page_rows() {
                    (self.dragging, self.drag_services) = (true, false);
                    self.drag_to(y);
                } else if l.service_track.contains(x, y) && self.app.rows.len() - self.app.split > l.service_rows() {
                    (self.dragging, self.drag_services) = (true, true);
                    self.drag_to(y);
                }
            }
            Hot::Details => {}
        }
        self.fx.menus();
        self.fx.redraw();
        None
    }

    pub fn release(&mut self) {
        if self.resizer.release() {
            self.fx.save();
        }
        self.dragging = false;
    }

    /// The pointer moved with the left button down: the scroll bar's thumb,
    /// or the line between two headers, follows it.
    pub fn drag(&mut self, x: f32, y: f32) {
        if self.dragging {
            self.drag_to(y);
        }
        for (key, w) in self.resizer.moved(x) {
            self.columns.set(key, w / (self.layout.row_h / 26.0).max(0.01));
            self.fx.redraw();
        }
    }

    pub fn drag_to(&mut self, y: f32) {
        let l = &self.layout;
        if self.drag_services {
            self.app.service_scroll = view::scroll_for(l.service_track, self.app.rows.len() - self.app.split, l.service_rows(), y);
        } else {
            self.app.scroll = view::scroll_for(l.track, self.app.split, l.page_rows(), y);
        }
        self.fx.redraw();
    }

    /// The mouse wheel, with the pointer at `at`.
    pub fn wheel(&mut self, g: &mut Gfx, s: f32, delta: MouseScrollDelta, at: Option<(f32, f32)>) {
        let lines = match delta {
            MouseScrollDelta::LineDelta(_, l) => -l * 3.0,
            MouseScrollDelta::PixelDelta(p) => -p.y as f32 / self.layout.row_h.max(20.0),
        };
        if at.is_some_and(|(x, y)| self.layout.details.contains(x, y)) {
            let max = (view::details_height(g, &self.app, &self.layout, s) - self.layout.details.h).max(0.0);
            self.app.details_scroll = (self.app.details_scroll + lines * 18.0 * s).clamp(0.0, max);
        } else if at.is_some_and(|(x, y)| self.layout.service_list.contains(x, y) || self.layout.service_track.contains(x, y)) {
            self.app.scroll_services_by(lines.round() as isize);
        } else {
            self.app.scroll_by(lines.round() as isize);
        }
        self.fx.redraw();
        if let Some((x, y)) = at {
            self.pointer(x, y, false);
        }
    }

    // ------------------------------------------------------------ screen readers

    /// The page's nodes for the screen readers. Rows are 100 + their index.
    pub fn accessibility(
        &self,
        nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
        children: &mut Vec<accesskit::NodeId>,
    ) -> Option<accesskit::NodeId> {
        use accesskit::{Node, NodeId, Role, Toggled};
        let mut focus = None;
        let mut list = Node::new(Role::List);
        list.set_label(tr("Program"));
        let mut rows = Vec::new();
        // The rows in view, in both lists.
        let top = self.app.scroll..(self.app.scroll + self.layout.page_rows()).min(self.app.split);
        let first = self.app.split + self.app.service_scroll;
        let bottom =
            if self.layout.service_list.h > 0.0 { first..(first + self.layout.service_rows()).min(self.app.rows.len()) } else { 0..0 };
        for i in top.chain(bottom) {
            let nid = NodeId(100 + i as u64);
            let mut n = Node::new(Role::CheckBox);
            let (label, on) = match self.app.rows[i] {
                Row::Category(c) => (view::category_label(c), self.app.category_tick(c).1),
                Row::Item(k) => {
                    let it = &self.app.items[k];
                    (format!("{}. {}", it.name, view::status_text_of(it)), it.ticked)
                }
            };
            n.set_label(label);
            n.set_toggled(if on { Toggled::True } else { Toggled::False });
            n.set_selected(self.app.sel == Some(i));
            n.add_action(accesskit::Action::Click);
            if self.app.sel == Some(i) {
                focus = Some(nid);
            }
            rows.push(nid);
            nodes.push((nid, n));
        }
        list.set_children(rows);
        nodes.push((NodeId(1), list));
        children.push(NodeId(1));
        let (left, right) = view::status_text(&self.app);
        let mut st = Node::new(Role::Label);
        st.set_value(format!("{left} {right}"));
        nodes.push((NodeId(3), st));
        children.push(NodeId(3));
        focus
    }

    /// A screen reader clicked the row `i`.
    pub fn accessibility_click(&mut self, i: usize) {
        self.app.select(i);
        self.app.toggle_row(i);
        self.fx.redraw();
    }
}

/// Runs `work` for each job on a few threads, telling the page as each
/// starts and ends, then that all are done.
fn run_jobs(jobs: Vec<Job>, send: Sender, round: u64, work: impl Fn(&Job) -> Status + Send + Sync + 'static) {
    std::thread::spawn(move || {
        let workers = jobs.len().clamp(1, THREADS);
        let queue = Arc::new(std::sync::Mutex::new(jobs.into_iter()));
        let work = Arc::new(work);
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                let (queue, send, work) = (queue.clone(), send.clone(), work.clone());
                std::thread::spawn(move || loop {
                    let next = queue.lock().ok().and_then(|mut q| q.next());
                    let Some(job) = next else { break };
                    send(Event::Starting(round, job.key.clone()));
                    let status = work(&job);
                    send(Event::Done(round, job.key.clone(), status));
                })
            })
            .collect();
        for h in handles {
            let _ = h.join();
        }
        send(Event::Finished(round));
    });
}

/// Suspends every process of a program; if one cannot be, those suspended
/// run again and the program is left as it was.
fn suspend_all(ids: &[u32]) -> Status {
    let mut done = Vec::new();
    for &id in ids {
        if procs::suspend(id) {
            done.push(id);
        } else if procs::alive(id, None) {
            for &d in &done {
                procs::resume(d);
            }
            return Status::Failed(tr("It cannot be suspended."));
        }
    }
    Status::Suspended
}

/// Lets run again a program suspended (its processes still there), or
/// starts it again from its command lines.
/// Waits up to `wait` for the processes `pids` to end; true when none is left.
fn wait_ended(pids: &[(u32, Option<u64>)], wait: std::time::Duration) -> bool {
    let until = Instant::now() + wait;
    loop {
        if !pids.iter().any(|(id, t)| procs::alive(*id, *t)) {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Stops a service, first those that need it. If it cannot be, those
/// stopped for it run again.
fn stop_service(job: &Job) -> Status {
    use rt_sys::services::{self as sv, SERVICE_WAIT};
    let Some(name) = &job.service else { return Status::Failed(String::new()) };
    let undo = |stopped: &[String]| {
        for d in stopped.iter().rev() {
            let _ = sv::start(d, SERVICE_WAIT);
        }
    };
    for (k, d) in job.dependents.iter().enumerate() {
        if let Err(e) = sv::stop(d, SERVICE_WAIT) {
            undo(&job.dependents[..k]);
            return Status::Failed(format!("{d}: {e}"));
        }
    }
    match sv::stop(name, SERVICE_WAIT) {
        Ok(()) => Status::Closed,
        Err(e) => {
            undo(&job.dependents);
            Status::Failed(e)
        }
    }
}

/// Starts a service stopped (then those stopped with it), or lets a paused
/// one run.
fn start_service(job: &Job, name: &str) -> Status {
    use rt_sys::services::{self as sv, SERVICE_WAIT};
    if job.mode == Mode::Suspended {
        return match sv::resume(name, SERVICE_WAIT) {
            Ok(()) => Status::Restarted,
            Err(e) => Status::Failed(e),
        };
    }
    if !job.running_again {
        if let Err(e) = sv::start(name, SERVICE_WAIT) {
            return Status::Failed(e);
        }
    }
    let failed: Vec<String> =
        job.dependents.iter().rev().filter_map(|d| sv::start(d, SERVICE_WAIT).err().map(|e| format!("{d}: {e}"))).collect();
    if failed.is_empty() {
        Status::Restarted
    } else {
        Status::Failed(failed.join("; "))
    }
}

/// The process to start a program again from, by the rights it ran with:
/// its parent when that is still the same and has those rights; else
/// Explorer (the user's) or rpause itself (administrator). None: it cannot
/// be started so.
fn parent_for(a: &model::Again, admin: bool) -> Result<u32, String> {
    let alive = a.parent != 0 && procs::alive(a.parent, None);
    let d = if alive { procs::details(a.parent) } else { procs::Details::default() };
    match a.rights {
        Rights::User => Ok(if alive && d.elevated == Some(false) && d.mine == Some(true) { a.parent } else { 0 }),
        Rights::Admin if !admin => Err(tr("It ran as administrator: restart rpause as administrator to start it.")),
        Rights::Admin => Ok(if alive && d.elevated == Some(true) { a.parent } else { std::process::id() }),
        Rights::Other if alive => Ok(a.parent),
        Rights::Other => Err(tr("It ran as another user, and what had started it is gone.")),
    }
}

fn start_again(job: &Job) -> Status {
    if let Some(name) = &job.service {
        return start_service(job, name);
    }
    if job.running_again {
        return Status::Restarted;
    }
    // Still ending: it is waited for, so that the new one is not handed to
    // the old one as it goes (a browser passes its command line to the
    // instance running).
    if !wait_ended(&job.closing, procs::CLOSE_WAIT) {
        return Status::NotClosed;
    }
    let alive: Vec<u32> = job.pids.iter().filter(|(id, t)| procs::alive(*id, *t)).map(|(id, _)| *id).collect();
    if !alive.is_empty() {
        let failed = alive.iter().filter(|&&id| !procs::resume(id)).count();
        return if failed == 0 { Status::Restarted } else { Status::Failed(tr("It cannot be let run again.")) };
    }
    if job.again.is_empty() {
        return Status::Failed(tr("Its command line could not be read: start it yourself."));
    }
    let mut errors = Vec::new();
    for a in &job.again {
        // With the rights it had, never more: a program of the user's never
        // inherits rpause's administrator rights.
        match parent_for(a, job.admin).and_then(|parent| procs::start(&a.launch, parent)) {
            Ok(_) => {}
            Err(e) => errors.push(e),
        }
    }
    if errors.len() == job.again.len() {
        Status::Failed(errors.join("; "))
    } else {
        Status::Restarted
    }
}

/// Opens a folder in the file manager.
fn open_path(p: &std::path::Path) {
    #[cfg(windows)]
    rt_sys::win::shell_open(&p.to_string_lossy());
    #[cfg(not(windows))]
    rt_sys::linux::xdg_open(p.as_os_str().to_os_string());
}

/// The keys of the page, for the Keyboard shortcuts panel.
pub fn shortcuts_text() -> String {
    let rows = [
        ("F5".to_string(), tr("Look again at the programs running")),
        ("Ctrl+K".to_string(), tr("Close the programs ticked")),
        ("Ctrl+P".to_string(), tr("Suspend the programs ticked")),
        ("Ctrl+R".to_string(), tr("Start the programs paused again")),
        ("Ctrl+Shift+K".to_string(), tr("End the programs ticked now")),
        ("Ctrl+Shift+S".to_string(), tr("Stop the services ticked")),
        ("Ctrl+Shift+R".to_string(), tr("Start the services stopped again")),
        ("↑ ↓  PgUp PgDn  Home End".to_string(), tr("Move in the list")),
        (tr("Space"), tr("Tick or untick the row selected")),
        ("Ctrl+A".to_string(), tr("Tick everything")),
        ("Ctrl+Shift+A".to_string(), tr("Untick everything")),
        ("Ctrl+E".to_string(), tr("Open the folder")),
        ("Ctrl+Shift+C".to_string(), tr("Copy the details")),
    ];
    rows.iter().map(|(k, v)| format!("{k}\t{v}")).collect::<Vec<_>>().join("\n")
}
