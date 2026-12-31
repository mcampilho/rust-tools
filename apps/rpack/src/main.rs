//! rpack: a portable archiver.
//!
//! The window is driven by winit and drawn on the CPU (tiny-skia + ab_glyph)
//! into a softbuffer surface. It browses the drives and folders, and the
//! archives in them. Opening, extracting, testing and hashing run on
//! background threads; the window reads how far they got from their
//! `Meter` and is told when they end through the event loop.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use rpack::app::{AddForm, App, Ask, Busy, Col, Crumb, Field, Place, Row, Task};
use rpack::archive::{self, Error, Listing, Meter};
use rpack::commands::{self, Command, ALL_HASHES};
use rpack::create::{self, Kind as NewKind, Made, Spec};
use rpack::extract::{self, Each, EachDest, Job, Overwrite, Report};
use rpack::format;
use rpack::hash::{self, Algo, Sums};
use rpack::i18n::{self, tf, tr};
use rpack::settings::Settings;
use rpack::shellmenu;
use rpack::storage;
use rpack::ui::gfx::{Color, Gfx, Rect};
use rpack::ui::theme::Theme;
use rpack::ui::view::{self, Hot, Layout, Page};
use rt_scan::volumes::{self, Volume};
use rt_ui::page::{Answered, Questions};
use rt_ui::Message;

/// What asked a question, done again when the answer is yes.
#[derive(Clone, Copy, Debug)]
enum Again {
    Command(Command),
    /// The Add to Archive form's OK.
    Submit,
    /// The Add to Archive form's folder button.
    FormFolder,
}

/// Work on an archive that may turn out to be encrypted: done again with the password.
#[derive(Clone)]
enum Locked {
    Open(PathBuf),
    Extract(Job, Option<PathBuf>),
    Test,
    Hash(Vec<Algo>),
    /// Several archives, and how those before went.
    Each(Task, EachDest, Vec<PathBuf>, Vec<Each>),
}
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Theme as WinTheme, Window, WindowId};

mod input;
mod menus;
mod render;

enum UserEvent {
    /// A step of Check for Updates.
    Update(rt_ui::update::Step),
    A11y(accesskit_winit::Event),
    /// The drives, and the one to select (coming up from it).
    Drives(Vec<Volume>, Option<PathBuf>),
    /// The files of an Explorer menu entry have stopped arriving: do it (for this generation of the batch).
    Batch(u64),
    /// The mail program could not open a message (the MAPI code; 0: there is none).
    #[cfg_attr(not(windows), allow(dead_code))]
    MailFailed(u32),
    /// How many folders and files are in some folders of the one shown: (folder, path, folders, files).
    Counts(PathBuf, Vec<(PathBuf, u64, u64)>),
    /// An archive listed (or not), for the work of this generation.
    Opened(u64, PathBuf, Result<Listing, Error>),
    /// Extracting ended: how it went, where to, and the file to open after
    /// (a file opened from the list).
    Extracted(u64, Result<Report, Error>, PathBuf, Option<PathBuf>),
    Tested(u64, Result<Report, Error>),
    /// Several archives extracted (or tested) from the browser.
    EachDone(u64, Task, Vec<Each>),
    Hashed(u64, Vec<Algo>, Result<Vec<Sums>, Error>),
    /// Archives made: each with where it went and how it went.
    Created(u64, Vec<(PathBuf, Result<Made, Error>)>),
    /// The work of this generation ended in a panic (a damaged archive that
    /// a decoder did not expect).
    Failed(u64, String),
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
const IDENT: rt_sys::win::Ident = rt_sys::win::Ident { name: "rpack", copydata: 0x5250_414B }; // "RPAK"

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
    app: App,
    settings: Settings,
    location: storage::Location,
    gfx: Gfx,
    win: Option<Win>,
    proxy: EventLoopProxy<UserEvent>,
    /// Stops the thread that counts what is in the folders shown.
    count_stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    mods: ModifiersState,
    cursor: Option<(f32, f32)>,
    system_dark: bool,
    accent: Option<Color>,
    menu_dark: Option<bool>,
    menu_dirty: bool,
    menu_rebuild: bool,
    layout: Layout,
    hot: Hot,
    /// Dragging the scroll bar's thumb.
    dragging: bool,
    /// The line between two headers being dragged.
    resizer: rt_ui::columns::Resizer,
    /// The last click on a row, to see a double click.
    last_click: Option<(Instant, usize)>,
    cursor_icon: CursorIcon,
    /// The work running is of this generation; events of older ones are ignored.
    generation: u64,
    /// Files opened from the list are extracted into numbered folders here.
    temp_count: u32,
    /// The work running, or waiting for a password.
    doing: Option<Locked>,
    /// The password of the archive open (only here, never written).
    password: Option<String>,
    /// An in-app message (About, Keyboard shortcuts, a report), and the text
    /// Ctrl+C copies from it when it is not the whole message.
    dialog: Option<Message>,
    dialog_copy: Option<String>,
    /// The question shown and what asked it: drawn in the window's theme.
    questions: Questions<Again>,
    /// The last hashes calculated, for Save Hashes.
    last_sums: Option<(Vec<Algo>, Vec<Sums>)>,
    /// What to do with the hashes being calculated, besides showing them (from Explorer's menu).
    after_hash: Option<(shellmenu::Action, Vec<PathBuf>)>,
    /// What Explorer's menu asked for, gathered while its processes arrive (one per file).
    batch: Option<(shellmenu::Action, Vec<PathBuf>)>,
    batch_gen: u64,
    /// The archive made to be sent by email, and sent when it is ready.
    mail_pending: Option<PathBuf>,
    #[cfg(not(windows))]
    menu: rpack::ui::menu::Menu,
    /// Resident mode (`--tray`): closing the window hides it to the
    /// notification area.
    tray: bool,
    hidden: bool,
    maximize_on_show: bool,
    /// Starts with the session (as `rpack --tray`).
    autostart: bool,
    /// "Open with rpack" is on the Explorer menu of archives, for this rpack.exe.
    #[cfg(windows)]
    integrated: bool,
    /// The Default app panel (File › Windows Integration).
    #[cfg(windows)]
    assoc: Option<rt_ui::assoc::AssocPanel>,
    #[cfg(not(windows))]
    resident: Option<rt_sys::linux::shell::Shell>,
}

/// The folder for files opened from the list, emptied when rpack ends.
fn temp_root() -> PathBuf {
    std::env::temp_dir().join(format!("rpack-{}", std::process::id()))
}

/// What went wrong, as shown.
fn error_text(e: &Error) -> String {
    match e {
        Error::Io(why) => tf("Could not read or write: {}", &[why]),
        Error::Unknown => tr("This is not an archive that rpack can open."),
        Error::Corrupt(why) => tf("The archive is damaged: {}", &[why]),
        Error::Unsupported(what) => tf("Not supported: {}", &[what]),
        Error::Password => tr("Encrypted: a password is needed."),
        Error::WrongPassword => tr("The password is wrong, or the archive is damaged."),
        Error::Stopped => tr("Stopped."),
    }
}

/// The errors of a report, one per line (the first ones).
fn errors_text(r: &Report) -> String {
    const SHOWN: usize = 15;
    let mut lines: Vec<String> =
        r.errors.iter().take(SHOWN).map(|(p, e)| if p.is_empty() { error_text(e) } else { format!("{p}: {}", error_text(e)) }).collect();
    if r.errors.len() > SHOWN {
        lines.push(tf("…and {} more.", &[&format::count((r.errors.len() - SHOWN) as u64)]));
    }
    lines.join("\n")
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// What happened to extracted files already there, and links left out.
fn extract_notes(r: &Report) -> String {
    let mut note = String::new();
    let mut add = |s: String| {
        note.push(' ');
        note.push_str(&s);
    };
    if r.skipped > 0 {
        add(tf("{} were already there and were left as they were.", &[&format::count(r.skipped)]));
    }
    if r.renamed > 0 {
        add(tf("{} were already there: the new ones have a number added.", &[&format::count(r.renamed)]));
    }
    if r.left_out > 0 {
        add(tf("{} links were left out.", &[&format::count(r.left_out)]));
    }
    note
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
        self.settings.overwrite = self.app.overwrite;
        self.settings.open_after = self.app.open_after;
        self.settings.columns = self.app.columns.clone();
        self.settings.column_widths = self.app.widths.clone();
        self.settings.spec = self.app.spec.clone();
        if let Some(f) = self.app.disk_folder() {
            self.settings.folder = Some(f);
        }
        let store = self.settings.to_store();
        self.location.save(&store);
    }

    // ------------------------------------------------------------ browsing

    /// Lists the drives on a thread (a sleeping or network drive can take
    /// seconds); `select` is the drive to select.
    fn load_drives(&self, select: Option<PathBuf>) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let _ = proxy.send_event(UserEvent::Drives(volumes::list(), select));
        });
    }

    /// Goes to a place of the path; `select` is the row to select there.
    fn go(&mut self, to: Crumb, select: Option<PathBuf>) {
        match to {
            Crumb::Drives => self.load_drives(select),
            Crumb::Folder(dir) => self.show_folder(&dir, select.as_deref()),
            Crumb::Node(n) => self.app.enter(n),
        }
        self.app.note = None;
        self.menu_dirty = true;
        self.redraw();
    }

    fn show_folder(&mut self, dir: &Path, select: Option<&Path>) {
        if let Err(why) = self.app.show_folder(dir, select) {
            self.app.note = Some(tf("Could not open {}: {}", &[&dir.display().to_string(), &why]));
        }
        self.count_folders();
        self.redraw();
    }

    /// Counts the folders and files inside the folders shown, on a thread, when those columns are on.
    fn count_folders(&mut self) {
        use std::sync::atomic::{AtomicBool, Ordering};
        if let Some(stop) = self.count_stop.take() {
            stop.store(true, Ordering::Relaxed);
        }
        let Place::Folder(dir) = self.app.place.clone() else { return };
        let shown = self.app.visible_columns();
        if !shown.contains(&Col::Folders) && !shown.contains(&Col::Files) {
            return;
        }
        let todo: Vec<PathBuf> = self.app.disk.iter().filter(|d| d.dir && d.folders.is_none()).map(|d| d.path.clone()).collect();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        self.count_stop = Some(stop.clone());
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let mut batch = Vec::new();
            let mut last = std::time::Instant::now();
            for p in todo {
                let (folders, files) = rpack::app::count_inside(&p, &stop);
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                batch.push((p, folders, files));
                if last.elapsed() > std::time::Duration::from_millis(250) {
                    let _ = proxy.send_event(UserEvent::Counts(dir.clone(), std::mem::take(&mut batch)));
                    last = std::time::Instant::now();
                }
            }
            if !batch.is_empty() {
                let _ = proxy.send_event(UserEvent::Counts(dir, batch));
            }
        });
    }

    fn go_up(&mut self) {
        if let Some((to, select)) = self.app.up_target() {
            self.go(to, select);
        }
    }

    /// Opens the row at the cursor: a drive or folder is shown, an archive
    /// opened, any other file opened with its program.
    fn open_row(&mut self) {
        match self.app.cursor.and_then(|c| self.app.rows.get(c).copied()) {
            Some(Row::Up) => self.go_up(),
            Some(Row::Dir(n)) => self.app.enter(n),
            Some(Row::File(e)) => self.open_entry(e),
            Some(Row::Disk(i)) => {
                let d = self.app.disk[i].clone();
                if d.dir {
                    self.show_folder(&d.path, None);
                } else if archive::is_archive(&d.path) {
                    self.open_archive(d.path);
                } else {
                    open_path(&d.path);
                }
            }
            None => {}
        }
    }

    // ------------------------------------------------------------ work

    /// Starts work on a background thread with a meter of its own.
    #[allow(clippy::too_many_arguments)]
    fn start(
        &mut self,
        task: Task,
        path: PathBuf,
        count: usize,
        total: u64,
        by_read: bool,
        work: impl FnOnce(&Meter, u64, EventLoopProxy<UserEvent>) + Send + 'static,
    ) {
        self.generation += 1;
        let gen = self.generation;
        let meter = Arc::new(Meter::with_password(self.password.clone()));
        self.app.ask = None;
        self.app.busy = Some(Busy { task, meter: meter.clone(), started: Instant::now(), total, by_read, path, count });
        self.app.note = None;
        self.dragging = false;
        let proxy = self.proxy.clone();
        let lang = i18n::lang();
        std::thread::spawn(move || {
            i18n::set_lang(lang);
            let p = proxy.clone();
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&meter, gen, p)));
            if let Err(why) = run {
                let why =
                    why.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| why.downcast_ref::<String>().cloned()).unwrap_or_default();
                let _ = proxy.send_event(UserEvent::Failed(gen, why));
            }
        });
        self.menu_dirty = true;
        self.redraw();
    }

    /// Ends the work of `gen`; false when it is not the one running.
    fn finish(&mut self, gen: u64) -> bool {
        if gen != self.generation {
            return false;
        }
        self.app.busy = None;
        self.menu_dirty = true;
        self.redraw();
        true
    }

    /// Asks for the password when that is what stopped the work; false when it is something else.
    fn ask_password(&mut self, path: &Path, e: &Error) -> bool {
        let wrong = *e == Error::WrongPassword;
        if !(wrong || *e == Error::Password) || self.doing.is_none() {
            return false;
        }
        self.app.ask = Some(Ask { name: file_name(path), wrong, password: Field::default(), show: false });
        self.hot = Hot::None;
        self.dragging = false;
        // The mail or Explorer's menu may have brought the work: the window may be small or behind.
        self.redraw();
        true
    }

    /// The answer to the question for a password: the work again, or not.
    fn unlock(&mut self, yes: bool) {
        let typed = match &self.app.ask {
            Some(a) if yes && a.password.text.is_empty() => return,
            Some(a) => a.password.text.clone(),
            None => return,
        };
        self.app.ask = None;
        let doing = self.doing.take();
        if !yes {
            self.password = None;
            self.after_hash = None;
            if let Some(Locked::Each(task, _, paths, mut before)) = doing {
                before.extend(paths.into_iter().map(|p| Each { archive: p, dest: PathBuf::new(), result: Err(Error::Password) }));
                self.each_told(task, before);
            }
            self.redraw();
            return;
        }
        self.password = Some(typed);
        match doing {
            Some(Locked::Open(p)) => self.open_with(p),
            Some(Locked::Extract(job, open)) => self.extract(job, open),
            Some(Locked::Test) => self.test(),
            Some(Locked::Hash(algos)) => self.hash(algos),
            Some(Locked::Each(task, to, paths, before)) => self.each_of(task, to, paths, before),
            None => {}
        }
        self.redraw();
    }

    fn open_archive(&mut self, path: PathBuf) {
        if self.app.busy.is_some() {
            return;
        }
        // The password known is of the archive open.
        if self.app.opened.as_ref().is_none_or(|o| o.path != path) {
            self.password = None;
        }
        self.open_with(path);
    }

    fn open_with(&mut self, path: PathBuf) {
        self.doing = Some(Locked::Open(path.clone()));
        self.dialog = None;
        let size = std::fs::metadata(&path).map_or(0, |m| m.len());
        let p = path.clone();
        self.start(Task::Opening, path, 1, size, true, move |meter, gen, proxy| {
            let result = archive::open(&p, meter);
            let _ = proxy.send_event(UserEvent::Opened(gen, p, result));
        });
    }

    fn opened(&mut self, gen: u64, path: PathBuf, result: Result<Listing, Error>) {
        if !self.finish(gen) {
            return;
        }
        match result {
            Ok(listing) => {
                // The folder on disk stays behind it: "up" from its root goes back there.
                if let Some(dir) = path.parent() {
                    if self.app.disk_folder().as_deref() != Some(dir) {
                        let _ = self.app.show_folder(dir, Some(&path));
                    }
                }
                self.app.set_opened(path, listing);
                self.save_settings();
            }
            Err(Error::Stopped) => {}
            Err(e) if self.ask_password(&path, &e) => {}
            Err(e) => self.app.note = Some(format!("{}: {}", file_name(&path), error_text(&e))),
        }
    }

    /// The same for the archive open.
    fn ask_opened(&mut self, e: &Error) -> bool {
        let Some(p) = self.app.opened.as_ref().map(|o| o.path.clone()) else { return false };
        self.ask_password(&p, e)
    }

    fn extract(&mut self, job: Job, open: Option<PathBuf>) {
        let Some(o) = &self.app.opened else { return };
        if self.app.busy.is_some() {
            return;
        }
        let (path, listing) = (o.path.clone(), o.listing.clone());
        let total = self.app.job_size(job.wanted.as_deref());
        let dest = job.dest.clone();
        self.doing = Some(Locked::Extract(job.clone(), open.clone()));
        self.start(Task::Extracting, path.clone(), 1, total, false, move |meter, gen, proxy| {
            let result = extract::extract(&path, &listing, &job, meter);
            let _ = proxy.send_event(UserEvent::Extracted(gen, result, dest, open));
        });
    }

    fn extracted(&mut self, gen: u64, result: Result<Report, Error>, dest: PathBuf, open: Option<PathBuf>) {
        if !self.finish(gen) {
            return;
        }
        let r = match result {
            Ok(r) => r,
            Err(Error::Stopped) => {
                self.app.note = Some(tr("Extracting was stopped."));
                return;
            }
            Err(e) => {
                if self.ask_opened(&e) {
                    return;
                }
                self.info(&tr("Extract"), &error_text(&e));
                return;
            }
        };
        // A file opened from the list.
        if let Some(file) = open {
            match r.errors.first() {
                None if file.exists() => open_path(&file),
                _ => self.info(&tr("Open"), &errors_text(&r)),
            }
            return;
        }
        let note = tf("{} files extracted ({}) to {}.", &[&format::count(r.files), &format::size(r.bytes), &dest.display().to_string()])
            + &extract_notes(&r);
        self.app.note = Some(note.clone());
        if !r.errors.is_empty() {
            let text = format!(
                "{}\n\n{}\n\n{}",
                tf("{} files could not be extracted:", &[&format::count(r.errors.len() as u64)]),
                errors_text(&r),
                note
            );
            self.info(&tr("Extract"), &text);
        } else if self.app.open_after && r.files + r.dirs > 0 {
            open_path(&dest);
        }
    }

    fn test(&mut self) {
        let Some(o) = &self.app.opened else { return };
        if self.app.busy.is_some() {
            return;
        }
        let (path, listing) = (o.path.clone(), o.listing.clone());
        let total = listing.size();
        self.doing = Some(Locked::Test);
        self.start(Task::Testing, path.clone(), 1, total, false, move |meter, gen, proxy| {
            let result = extract::test(&path, &listing, meter);
            let _ = proxy.send_event(UserEvent::Tested(gen, result));
        });
    }

    fn tested(&mut self, gen: u64, result: Result<Report, Error>) {
        if !self.finish(gen) {
            return;
        }
        let text = match result {
            Ok(r) if r.errors.is_empty() => {
                tf("No errors were found.\n\n{} files, {}.", &[&format::count(r.files), &format::size(r.bytes)])
            }
            Ok(r) => format!(
                "{}\n\n{}\n\n{}",
                tf("{} errors were found.", &[&format::count(r.errors.len() as u64)]),
                errors_text(&r),
                tf("{} files are fine.", &[&format::count(r.files)])
            ),
            Err(Error::Stopped) => {
                self.app.note = Some(tr("The test was stopped."));
                return;
            }
            Err(e) if self.ask_opened(&e) => return,
            Err(e) => error_text(&e),
        };
        self.info(&tr("Test"), &text);
    }

    /// Extracts (or tests) the archives selected in a folder, each on its own.
    fn each(&mut self, task: Task, to: EachDest) {
        let paths = self.app.chosen_archives();
        if paths.is_empty() || self.app.busy.is_some() {
            return;
        }
        self.password = None;
        self.each_of(task, to, paths, Vec::new());
    }

    fn each_of(&mut self, task: Task, to: EachDest, paths: Vec<PathBuf>, before: Vec<Each>) {
        self.doing = Some(Locked::Each(task, to.clone(), Vec::new(), before));
        let total = paths.iter().map(|p| std::fs::metadata(p).map_or(0, |m| m.len())).sum();
        let overwrite = self.app.overwrite;
        let first = paths[0].clone();
        let count = paths.len();
        self.start(task, first, count, total, true, move |meter, gen, proxy| {
            let results = if task == Task::Testing {
                extract::test_each(&paths, meter)
            } else {
                extract::extract_each(&paths, &to, overwrite, meter)
            };
            let _ = proxy.send_event(UserEvent::EachDone(gen, task, results));
        });
    }

    fn each_done(&mut self, gen: u64, task: Task, results: Vec<Each>) {
        if !self.finish(gen) {
            return;
        }
        let Some(Locked::Each(_, to, _, mut before)) = self.doing.take() else { return };
        // Those that want a password wait for it, one question for all.
        let stopped = results.last().is_some_and(|e| e.result == Err(Error::Stopped));
        let locked = |e: &Each| !stopped && matches!(e.result, Err(Error::Password | Error::WrongPassword));
        let (wait, done): (Vec<Each>, Vec<Each>) = results.into_iter().partition(locked);
        before.extend(done);
        if let Some(first) = wait.first() {
            let (path, why) = (
                first.archive.clone(),
                if wait.iter().any(|e| e.result == Err(Error::Password)) { Error::Password } else { Error::WrongPassword },
            );
            self.doing = Some(Locked::Each(task, to, wait.into_iter().map(|e| e.archive).collect(), before));
            self.ask_password(&path, &why);
            return;
        }
        self.each_told(task, before);
    }

    /// Says how each archive went.
    fn each_told(&mut self, task: Task, results: Vec<Each>) {
        if results.last().is_some_and(|e| e.result == Err(Error::Stopped)) {
            self.app.note = Some(if task == Task::Testing { tr("The test was stopped.") } else { tr("Extracting was stopped.") });
        }
        let mut lines = Vec::new();
        let mut trouble = false;
        for e in results.iter().filter(|e| e.result != Err(Error::Stopped)) {
            let name = file_name(&e.archive);
            lines.push(match &e.result {
                Ok(r) if task == Task::Testing && r.errors.is_empty() => {
                    format!("{name}: {}", tf("no errors ({} files).", &[&format::count(r.files)]))
                }
                Ok(r) if task == Task::Testing => {
                    trouble = true;
                    format!("{name}: {}\n{}", tf("{} errors were found.", &[&format::count(r.errors.len() as u64)]), errors_text(r))
                }
                Ok(r) => {
                    trouble |= !r.errors.is_empty();
                    let mut l = format!(
                        "{name}: {}",
                        tf(
                            "{} files extracted ({}) to {}.",
                            &[&format::count(r.files), &format::size(r.bytes), &e.dest.display().to_string()]
                        )
                    ) + &extract_notes(r);
                    if !r.errors.is_empty() {
                        l.push('\n');
                        l.push_str(&errors_text(r));
                    }
                    l
                }
                Err(err) => {
                    trouble = true;
                    format!("{name}: {}", error_text(err))
                }
            });
        }
        if lines.is_empty() {
            return;
        }
        let title = if task == Task::Testing { tr("Test") } else { tr("Extract") };
        if task == Task::Testing || trouble || lines.len() > 1 {
            self.info(&title, &lines.join("\n\n"));
        } else {
            self.app.note = Some(lines.remove(0));
        }
        if task == Task::Extracting {
            if let (true, Some(dir)) = (self.app.open_after && !trouble && results.len() == 1, results.first().map(|e| e.dest.clone())) {
                open_path(&dir);
            }
            // The new folders show in the folder on disk.
            if let Place::Folder(dir) = self.app.place.clone() {
                let select = results.first().map(|e| e.archive.clone());
                let _ = self.app.show_folder(&dir, select.as_deref());
            }
        }
    }

    /// Calculates hashes of what is chosen: files and folders on disk, or
    /// entries of the archive (all of it when nothing is selected).
    fn hash(&mut self, algos: Vec<Algo>) {
        if self.app.busy.is_some() || !view::can_hash(&self.app) {
            return;
        }
        self.doing = Some(Locked::Hash(algos.clone()));
        if self.app.in_archive() {
            let Some(o) = &self.app.opened else { return };
            let (path, listing) = (o.path.clone(), o.listing.clone());
            let wanted = self.app.wanted();
            let total = self.app.job_size(wanted.as_deref());
            let count = hash::count_files(&listing, wanted.as_deref());
            self.start(Task::Hashing, path.clone(), count, total, false, move |meter, gen, proxy| {
                let want = |i: usize| wanted.as_ref().is_none_or(|w| w[i]);
                let result = hash::entries(&path, &listing, &want, &algos, meter);
                let _ = proxy.send_event(UserEvent::Hashed(gen, algos, result));
            });
        } else {
            let paths = self.app.disk_chosen();
            let Some(first) = paths.first().cloned() else { return };
            let count = paths.len();
            self.start(Task::Hashing, first, count, 0, false, move |meter, gen, proxy| {
                let result = hash::disk(&paths, &algos, meter);
                let _ = proxy.send_event(UserEvent::Hashed(gen, algos, result));
            });
        }
    }

    fn hashed(&mut self, gen: u64, algos: Vec<Algo>, result: Result<Vec<Sums>, Error>) {
        if !self.finish(gen) {
            return;
        }
        let sums = match result {
            Ok(s) => s,
            Err(Error::Stopped) => {
                self.app.note = Some(tr("Stopped."));
                return;
            }
            Err(e) => {
                if self.app.in_archive() && self.ask_opened(&e) {
                    return;
                }
                self.info(&tr("Hashes"), &error_text(&e));
                return;
            }
        };
        // Shown: the first files; copied with Ctrl+C: all of them.
        const SHOWN: usize = 8;
        let block = |s: &Sums| -> String {
            let name = if s.name.is_empty() { tr("(the rest of the archive)") } else { s.name.clone() };
            let mut t = format!("{name}   ({})", format::size(s.size));
            match &s.sums {
                Ok(v) => {
                    for (a, h) in v {
                        t.push_str(&format!("\n{}\t{h}", a.name()));
                    }
                }
                Err(e) => t.push_str(&format!("\n{}", error_text(e))),
            }
            t
        };
        let all: Vec<String> = sums.iter().map(block).collect();
        let mut shown: Vec<String> = all.iter().take(SHOWN).cloned().collect();
        if all.len() > SHOWN {
            shown.push(tf("…and {} more.", &[&format::count((all.len() - SHOWN) as u64)]));
        }
        if sums.is_empty() {
            shown.push(tr("There are no files to hash."));
        } else {
            shown.push(tr("Ctrl+C copies the hashes; Save Hashes, under the Hashes button, writes them to a file."));
        }
        let total: u64 = sums.iter().map(|s| s.size).sum();
        let title = tf("Hashes · {} files · {}", &[&format::count(sums.len() as u64), &format::size(total)]);
        self.info(&title, &shown.join("\n\n"));
        self.dialog_copy = Some(all.join("\n\n"));
        if let Some((action, files)) = self.after_hash.take() {
            let text = self.finish_hashes(action, &files, &sums);
            let title = if action == shellmenu::Action::HashToFile { tr("Hashes") } else { tr("Check against the .sha256 file") };
            self.info(&title, &text);
            self.dialog_copy = None;
        }
        self.last_sums = Some((algos, sums));
    }

    /// Writes the last hashes in the form `sha256sum -c` reads.
    fn save_hashes(&mut self) {
        let Some((algos, sums)) = self.last_sums.clone() else { return };
        let name = format!(
            "{}.{}",
            if sums.len() == 1 { sums[0].name.rsplit('/').next().unwrap_or("hashes").to_string() } else { "hashes".into() },
            if algos.len() == 1 { algos[0].ext() } else { "txt" }
        );
        let dir = self.app.disk_folder();
        let all = tr("All files");
        let chosen = self.drawn(Again::Command(Command::SaveHashes), |d| {
            use rt_ui::page::Dialogs;
            d.save_file(&name, (&all, "*.*"), dir.as_deref())
        });
        let Some(path) = chosen else { return };
        let text = hash::sum_file(&sums, &algos);
        self.app.note = Some(match std::fs::write(&path, text) {
            Ok(()) => tf("The hashes were saved to {}.", &[&path.display().to_string()]),
            Err(e) => tf("Could not save {}: {}", &[&path.display().to_string(), &e.to_string()]),
        });
        if let Place::Folder(d) = self.app.place.clone() {
            let _ = self.app.show_folder(&d, Some(&path));
        }
    }

    /// Opens the "Add to archive" form for what is chosen on disk.
    fn open_add_form(&mut self) {
        let paths = self.app.disk_chosen();
        let Some(dir) = self.app.disk_folder() else { return };
        if paths.is_empty() {
            return;
        }
        self.app.add = Some(AddForm::new(paths, dir, self.app.spec.clone()));
        self.hot = Hot::None;
        self.redraw();
    }

    /// Adds what is chosen to an archive of `kind` beside it, at once.
    fn quick_add(&mut self, kind: NewKind) {
        let paths = self.app.disk_chosen();
        let Some(dir) = self.app.disk_folder() else { return };
        if paths.is_empty() {
            return;
        }
        let spec = Spec { kind, ..self.app.spec.clone() };
        let dest = rpack::app::free_path(&dir.join(create::suggested_name(&paths, kind)));
        self.create(vec![(paths, dest)], spec);
    }

    /// Each file or folder chosen into an archive of its own, as last chosen.
    fn add_each(&mut self) {
        let paths = self.app.disk_chosen();
        let Some(dir) = self.app.disk_folder() else { return };
        let mut form = AddForm::new(paths, dir, self.app.spec.clone());
        form.each = true;
        if form.spec.kind.needs_one_file() && form.paths.iter().any(|p| !p.is_file()) {
            form.spec.kind = NewKind::SevenZ;
        }
        let spec = form.spec.clone();
        self.create(form.targets(), spec);
    }

    /// Makes the archive the form describes (asking before replacing one).
    fn submit_form(&mut self) {
        let Some(f) = self.app.add.clone() else { return };
        if !f.ready() {
            return;
        }
        if !f.spec().portable_password() {
            self.info(&tr("Add to Archive"), &tr("The password of a zip can only have letters without accents, digits and signs: other programs would not open it. A 7z takes any."));
            return;
        }
        let targets = f.targets();
        if let [(_, dest)] = &targets[..] {
            if dest.exists()
                && !self.confirm(&tr("Add to Archive"), &tf("{} is already there. Replace it?", &[&file_name(dest)]), Again::Submit)
            {
                return;
            }
        }
        self.app.spec = f.spec.clone();
        self.app.add = None;
        self.create(targets, f.spec());
    }

    /// Makes archives in the background: (what to put in, where).
    fn create(&mut self, targets: Vec<(Vec<PathBuf>, PathBuf)>, spec: Spec) {
        if targets.is_empty() || self.app.busy.is_some() {
            return;
        }
        let first = targets[0].1.clone();
        let count = targets.len();
        self.start(Task::Creating, first, count, 0, false, move |meter, gen, proxy| {
            let total: u64 = targets.iter().map(|(p, _)| create::gather(p).0.iter().map(|i| i.size).sum::<u64>()).sum();
            meter.total.store(total, std::sync::atomic::Ordering::Relaxed);
            let mut results = Vec::new();
            for (paths, dest) in &targets {
                let r = create::create(paths, dest, &spec, meter);
                let stop = r == Err(Error::Stopped);
                results.push((dest.clone(), r));
                if stop {
                    break;
                }
            }
            let _ = proxy.send_event(UserEvent::Created(gen, results));
        });
    }

    fn created(&mut self, gen: u64, results: Vec<(PathBuf, Result<Made, Error>)>) {
        if !self.finish(gen) {
            return;
        }
        if let Some(mail) = self.mail_pending.take() {
            if results.iter().any(|(d, r)| *d == mail && r.is_ok()) {
                self.send_mail(mail);
                return;
            }
        }
        let mut lines = Vec::new();
        let mut trouble = false;
        for (dest, r) in &results {
            let name = file_name(dest);
            lines.push(match r {
                Ok(m) => {
                    let mut l = tf(
                        "{} created: {} files, {} → {}.",
                        &[&name, &format::count(m.files), &format::size(m.bytes), &format::size(m.size)],
                    );
                    if m.links > 0 {
                        l.push(' ');
                        l.push_str(&tf("{} links were left out.", &[&format::count(m.links)]));
                    }
                    if !m.skipped.is_empty() {
                        trouble = true;
                        l.push('\n');
                        l.push_str(&tf("{} files could not be read and were left out:", &[&format::count(m.skipped.len() as u64)]));
                        for (p, why) in m.skipped.iter().take(10) {
                            l.push_str(&format!("\n{p}: {why}"));
                        }
                    }
                    l
                }
                Err(Error::Stopped) => tr("Stopped."),
                Err(e) => {
                    trouble = true;
                    format!("{name}: {}", error_text(e))
                }
            });
        }
        // The new archives show in the folder.
        if let Place::Folder(dir) = self.app.place.clone() {
            let select = results.iter().find(|(_, r)| r.is_ok()).map(|(d, _)| d.clone());
            let _ = self.app.show_folder(&dir, select.as_deref());
        }
        if trouble || lines.len() > 1 {
            self.info(&tr("Add to Archive"), &lines.join("\n\n"));
        } else if let Some(l) = lines.pop() {
            self.app.note = Some(l);
        }
    }

    /// Asks before doing something that cannot be undone from here, in a
    /// question drawn in the window (in its theme): no for now; on yes, `again`
    /// runs once more and this same question is then yes.
    fn confirm(&mut self, title: &str, question: &str, again: Again) -> bool {
        use rt_ui::page::Dialogs;
        self.drawn(again, |d| d.confirm(title, question).then_some(())).is_some()
    }

    /// The answer to the question shown: yes does again what asked it, or
    /// takes the update's next step.
    fn answer(&mut self, el: &ActiveEventLoop, yes: bool) {
        self.dialog = None;
        let a = self.questions.answer(yes);
        self.answered(el, a);
        self.redraw();
    }

    /// What an answer (to a question or a file dialog) asks for.
    fn answered(&mut self, el: &ActiveEventLoop, a: Answered<Again>) {
        match a {
            Answered::Run(again) => {
                match again {
                    Again::Command(cmd) => self.command(el, cmd),
                    Again::Submit => self.submit_form(),
                    Again::FormFolder => self.form_folder(),
                }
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

    /// Asks through the dialogs drawn in the window: `ask` gets them; when it
    /// asked something not yet answered, that shows and `again` waits for it.
    fn drawn<T>(&mut self, again: Again, ask: impl FnOnce(&mut rt_ui::page::DrawnDialogs) -> Option<T>) -> Option<T> {
        let sys = rt_ui::page::SystemDialogs {
            #[cfg(windows)]
            hwnd: self.win.as_ref().map_or(std::ptr::null_mut(), |w| w.hwnd),
        };
        let mut d = self.questions.dialogs(sys);
        let r = ask(&mut d);
        if let Some(q) = self.questions.after(d, again) {
            self.dialog = Some(q);
            self.dialog_copy = None;
        }
        if self.questions.waiting() {
            self.dragging = false;
            self.redraw();
        }
        r
    }

    /// The Add to Archive form's folder: where the archive goes.
    fn form_folder(&mut self) {
        if let Some(dir) = self.pick_folder(&tr("Choose where to put the archive"), Again::FormFolder) {
            if let Some(f) = self.app.add.as_mut() {
                f.dir = dir;
            }
        }
    }

    /// The app, for Check for Updates.
    fn who(&self) -> rt_ui::update::Who {
        rt_ui::update::Who {
            app: "rpack",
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
                self.dialog = Some(self.questions.ask_update(&title, &text, then));
                self.dialog_copy = None;
                self.dragging = false;
                self.redraw();
            }
        }
    }

    /// The paths of what is chosen: files on disk, or entries of the archive.
    fn chosen_paths(&self) -> Vec<String> {
        if self.app.in_archive() {
            let Some(o) = &self.app.opened else { return Vec::new() };
            let mut rows = self.app.chosen();
            if rows.is_empty() {
                rows.extend(self.app.cursor.and_then(|c| self.app.rows.get(c).copied()));
            }
            rows.into_iter()
                .filter_map(|r| match r {
                    Row::Dir(n) => Some(o.tree.path(n)),
                    Row::File(e) => Some(o.listing.entries[e].path.clone()),
                    _ => None,
                })
                .collect()
        } else {
            self.app.disk_chosen().iter().map(|p| p.display().to_string()).collect()
        }
    }

    /// Moves what is chosen on disk to the Recycle Bin, after asking.
    fn recycle(&mut self) {
        let paths = self.app.disk_chosen();
        if paths.is_empty() || self.app.place == Place::Drives {
            return;
        }
        let what = if paths.len() == 1 { file_name(&paths[0]) } else { tf("{} items", &[&format::count(paths.len() as u64)]) };
        let question = if cfg!(windows) { tf("Move {} to the Recycle Bin?", &[&what]) } else { tf("Move {} to the trash?", &[&what]) };
        if !self.confirm(&rt_core::i18n::strip_mnemonic(&Command::Recycle.label()), &question, Again::Command(Command::Recycle)) {
            return;
        }
        let failed: Vec<String> = paths.iter().filter_map(|p| rt_sys::recycle(p).err().map(|e| format!("{}: {e}", file_name(p)))).collect();
        if let Place::Folder(dir) = self.app.place.clone() {
            let _ = self.app.show_folder(&dir, None);
        }
        if !failed.is_empty() {
            self.info(&rt_core::i18n::strip_mnemonic(&Command::Recycle.label()), &failed.join("\n"));
        }
    }

    /// Opens the entry of a file row with its program: extracted first into
    /// a folder of its own in the temporary folder.
    fn open_entry(&mut self, e: usize) {
        let Some(o) = &self.app.opened else { return };
        let entry = &o.listing.entries[e];
        self.temp_count += 1;
        let dest = temp_root().join(self.temp_count.to_string());
        let Some(file) = extract::safe_path(&dest, entry.name()) else { return };
        let mut wanted = vec![false; o.listing.entries.len()];
        wanted[e] = true;
        let job = Job { dest, wanted: Some(wanted), strip: o.tree.path(self.app.folder), overwrite: Overwrite::Replace };
        self.extract(job, Some(file));
    }

    fn update_title(&self) {
        let Some(w) = &self.win else { return };
        let title = match (&self.app.place, &self.app.opened) {
            (Place::Archive, Some(o)) => format!("{} - rpack", file_name(&o.path)),
            (Place::Folder(d), _) => format!("{} - rpack", file_name(d)),
            _ => "rpack".to_string(),
        };
        if w.window.title() != title {
            w.window.set_title(&title);
        }
    }

    // ------------------------------------------------------------ commands

    fn command(&mut self, el: &ActiveEventLoop, cmd: Command) {
        if !self.enabled(cmd) {
            return;
        }
        match cmd {
            Command::OpenArchive => {
                if let Some(p) = self.pick_archive(Again::Command(cmd)) {
                    self.open_archive(p);
                }
            }
            Command::CloseArchive => {
                if let Some(o) = self.app.opened.as_ref() {
                    let (dir, path) = (o.path.parent().map(Path::to_path_buf), o.path.clone());
                    match dir {
                        Some(d) => self.go(Crumb::Folder(d), Some(path)),
                        None => self.go(Crumb::Drives, None),
                    }
                }
            }
            Command::Exit => self.quit(el),
            Command::Autostart => match rt_sys::autostart::set("rpack", !self.autostart) {
                Ok(()) => self.autostart = rt_sys::autostart::enabled("rpack"),
                Err(e) => self.info("rpack", &tf("Cannot change how it starts: {}", &[&e])),
            },
            #[cfg(windows)]
            Command::ExplorerMenu => self.integration(if self.integrated { Integration::Unregister } else { Integration::Register }),
            #[cfg(windows)]
            Command::DefaultViewer => {
                self.assoc = Some(rt_ui::assoc::AssocPanel::new(rpack::assoc::spec(), &tr("Open with rpack")));
                self.dragging = false;
                self.redraw();
            }
            Command::OpenItem => self.open_row(),
            Command::Up => self.go_up(),
            Command::Refresh => match self.app.place.clone() {
                Place::Folder(d) => {
                    let select = self.app.cursor.and_then(|c| match self.app.rows.get(c) {
                        Some(Row::Disk(i)) => Some(self.app.disk[*i].path.clone()),
                        _ => None,
                    });
                    self.show_folder(&d, select.as_deref());
                }
                Place::Drives => self.load_drives(None),
                Place::Archive => {
                    if let Some(p) = self.app.opened.as_ref().map(|o| o.path.clone()) {
                        self.open_archive(p);
                    }
                }
            },
            Command::SelectAll => self.app.select_all(),
            Command::AddDialog => self.open_add_form(),
            Command::AddTo7z => self.quick_add(NewKind::SevenZ),
            Command::AddToZip => self.quick_add(NewKind::Zip),
            Command::AddEach => self.add_each(),
            Command::Extract => {
                if self.app.in_archive() {
                    if let Some(job) = self.app.dest().and_then(|d| self.app.job(d)) {
                        self.extract(job, None);
                    }
                } else {
                    self.each(Task::Extracting, EachDest::Smart);
                }
            }
            Command::ExtractHere => self.each(Task::Extracting, EachDest::Here),
            Command::ExtractNamed => self.each(Task::Extracting, EachDest::Named),
            Command::ExtractTo => {
                if let Some(dir) = self.pick_folder(&tr("Choose where to extract"), Again::Command(cmd)) {
                    if self.app.in_archive() {
                        self.app.dest = Some(dir.clone());
                        if let Some(job) = self.app.job(dir) {
                            self.extract(job, None);
                        }
                    } else {
                        self.each(Task::Extracting, EachDest::Into(dir));
                    }
                }
            }
            Command::Reveal => {
                if let Some(p) = self.app.disk_chosen().first() {
                    rt_sys::reveal(p);
                } else if let Some(o) = &self.app.opened {
                    rt_sys::reveal(&o.path);
                }
            }
            Command::CopyPath => {
                let paths = self.chosen_paths();
                if !paths.is_empty() {
                    rt_sys::set_clipboard_text(&paths.join("\n"));
                    self.app.note = Some(tr("Copied to the clipboard."));
                }
            }
            Command::Recycle => self.recycle(),
            Command::ChooseFolder => {
                if let Some(dir) = self.pick_folder(&tr("Choose where to extract"), Again::Command(cmd)) {
                    self.app.dest = Some(dir);
                }
            }
            Command::Test => {
                if self.app.in_archive() {
                    self.test();
                } else {
                    self.each(Task::Testing, EachDest::Smart);
                }
            }
            Command::Stop => {
                if let Some(b) = &self.app.busy {
                    b.meter.stop();
                }
            }
            Command::Overwrite(i) => self.app.overwrite = Overwrite::ALL[(i as usize).min(2)],
            Command::OpenAfter => self.app.open_after = !self.app.open_after,
            Command::Hash(ALL_HASHES) => self.hash(Algo::ALL.to_vec()),
            Command::Hash(i) => {
                if let Some(&a) = Algo::ALL.get(i as usize) {
                    self.hash(vec![a]);
                }
            }
            Command::SaveHashes => self.save_hashes(),
            Command::Column(i) => {
                if let Some(&c) = Col::CHOICES.get(i as usize) {
                    self.app.toggle_column(c);
                    self.count_folders();
                    self.save_settings();
                }
            }
            Command::Toolbar => {
                self.settings.toolbar = !self.settings.toolbar;
                self.save_settings();
            }
            Command::Theme(t) => {
                self.settings.theme = t;
                self.apply_window_theme();
            }
            Command::UiLanguage(i) => {
                self.settings.language = (i as usize).checked_sub(1).and_then(|k| i18n::Lang::ALL.get(k)).copied();
                self.apply_language();
            }
            Command::Shortcuts => self.info(&tr("Keyboard shortcuts"), &shortcuts_text()),
            Command::CheckUpdates => rt_ui::update::check("rpack", env!("CARGO_PKG_VERSION"), self.update_sender()),
            Command::About => {
                let text = tf(
                    "rpack {}\n\nOpens, tests and extracts archives, written in Rust.\nNo telemetry, no network access.\n\nMIT License.",
                    &[env!("CARGO_PKG_VERSION")],
                );
                self.info(&tr("About rpack"), &text);
            }
        }
        self.menu_dirty = true;
        self.redraw();
    }

    fn checked(&self, c: Command) -> bool {
        match c {
            Command::Column(i) => Col::CHOICES.get(i as usize).is_some_and(|c| self.app.visible_columns().contains(c)),
            Command::Theme(t) => self.settings.theme == t,
            Command::Toolbar => self.settings.toolbar,
            Command::UiLanguage(0) => self.settings.language.is_none(),
            Command::UiLanguage(i) => self.settings.language == i18n::Lang::ALL.get(i as usize - 1).copied(),
            Command::Overwrite(i) => Overwrite::ALL.get(i as usize) == Some(&self.app.overwrite),
            Command::OpenAfter => self.app.open_after,
            Command::Autostart => self.autostart,
            #[cfg(windows)]
            Command::ExplorerMenu => self.integrated,
            _ => false,
        }
    }

    /// The toolbar's buttons, or `None` when it is hidden.
    fn toolbar_items(&self) -> Option<Vec<rt_ui::toolbar::Item<Command>>> {
        self.settings.toolbar.then(|| commands::toolbar(&|c| self.enabled(c)))
    }
    fn enabled(&self, c: Command) -> bool {
        let idle = self.app.busy.is_none();
        let archive = idle && self.app.in_archive();
        match c {
            Command::OpenArchive | Command::Refresh => idle,
            Command::CloseArchive | Command::ChooseFolder => archive,
            Command::Extract | Command::Test | Command::ExtractTo => idle && view::can_extract(&self.app),
            Command::ExtractHere | Command::ExtractNamed => idle && !self.app.in_archive() && !self.app.chosen_archives().is_empty(),
            Command::AddDialog | Command::AddTo7z | Command::AddToZip => idle && view::can_add(&self.app),
            Command::AddEach => idle && view::can_add(&self.app) && self.app.disk_chosen().len() > 1,
            Command::Reveal => idle && (self.app.opened.is_some() || !self.app.disk_chosen().is_empty()),
            Command::CopyPath => idle && !self.chosen_paths().is_empty(),
            Command::Recycle => idle && matches!(self.app.place, Place::Folder(_)) && !self.app.disk_chosen().is_empty(),
            Command::SelectAll => idle && !self.app.rows.is_empty(),
            Command::Column(i) => Col::CHOICES.get(i as usize).is_some_and(|c| self.app.column_applies(*c)),
            Command::OpenItem => idle && self.app.cursor.is_some(),
            Command::Up => idle && self.app.up_target().is_some(),
            Command::Hash(_) => idle && view::can_hash(&self.app),
            Command::SaveHashes => idle && self.last_sums.is_some(),
            Command::Stop => !idle,
            _ => true,
        }
    }

    /// A panel over the page (the Default app panel) takes the mouse and the keys.
    #[cfg(windows)]
    fn assoc_open(&self) -> bool {
        self.assoc.is_some()
    }

    #[cfg(not(windows))]
    fn assoc_open(&self) -> bool {
        false
    }

    /// The Default app panel closes: the menu shows what it changed.
    #[cfg(windows)]
    fn close_assoc(&mut self) {
        self.assoc = None;
        self.integrated = integrated_here();
        self.menu_dirty = true;
        self.redraw();
    }

    /// Runs a Windows Integration action from the menu and shows the result.
    #[cfg(windows)]
    fn integration(&mut self, action: Integration) {
        let text = match integrate(action) {
            Ok(t) | Err(t) => t,
        };
        self.integrated = integrated_here();
        self.menu_dirty = true;
        self.info(&tr("Windows Integration"), &text);
    }

    fn info(&mut self, title: &str, text: &str) {
        self.questions.forget();
        self.dialog = Some(Message::new(title, text));
        self.dialog_copy = None;
        self.dragging = false;
        self.redraw();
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
        if let Some(b) = &self.app.busy {
            b.meter.stop();
        }
        self.save_settings();
        let _ = std::fs::remove_dir_all(temp_root());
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

    /// Hides the window to the notification area; a task goes on.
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
        self.dragging = false;
        // Release the frame buffer while hidden.
        self.gfx.resize(1, 1);
        self.gfx.trim_cache();
    }

    /// Shows the window (from the icon or another launch) with `path` (an
    /// archive or a folder), or the folder shown read again.
    fn show(&mut self, el: &ActiveEventLoop, path: Option<PathBuf>) {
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
        let was_hidden = std::mem::take(&mut self.hidden);
        self.autostart = rt_sys::autostart::enabled("rpack");
        self.menu_dirty = true;
        match path {
            Some(p) => self.open_given(p),
            None if was_hidden && self.enabled(Command::Refresh) => self.command(el, Command::Refresh),
            None => {}
        }
        self.redraw();
    }

    /// Opens what was asked for: a folder is shown, anything else opened as an archive.
    fn open_given(&mut self, p: PathBuf) {
        if p.is_dir() {
            self.show_folder(&p, None);
        } else {
            if let Some(dir) = p.parent().filter(|d| d.is_dir()) {
                let _ = self.app.show_folder(dir, Some(&p));
            }
            self.open_archive(p);
        }
    }

    fn pick_archive(&mut self, again: Again) -> Option<PathBuf> {
        let dir = self.app.disk_folder();
        let (archives, all) = (tr("Archives"), tr("All files"));
        self.drawn(again, |d| {
            use rt_ui::page::Dialogs;
            d.open_file(dir.as_deref(), &[(&archives, &archive_patterns()), (&all, "*")])
        })
    }

    fn pick_folder(&mut self, title: &str, again: Again) -> Option<PathBuf> {
        self.drawn(again, |d| {
            use rt_ui::page::Dialogs;
            d.pick_folder(title)
        })
    }

    /// Compresses the files into a zip in the temporary folder, to attach it to a new email.
    fn email(&mut self, files: Vec<PathBuf>) {
        let dir = std::env::temp_dir().join(format!("rpack-{}", std::process::id())).join("mail");
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let dest = rpack::app::free_path(&dir.join(create::suggested_name(&files, NewKind::Zip)));
        self.mail_pending = Some(dest.clone());
        let spec = Spec { kind: NewKind::Zip, ..self.app.spec.clone() };
        self.create(vec![(files, dest)], spec);
    }

    /// Opens a new email in the user's mail program with the archive attached.
    fn send_mail(&mut self, archive: PathBuf) {
        #[cfg(windows)]
        {
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                let subject = file_name(&archive);
                if let Err(e) = rt_sys::win::mail::compose(&subject, &[archive]) {
                    let _ = proxy.send_event(UserEvent::MailFailed(e));
                }
            });
        }
        #[cfg(not(windows))]
        let _ = archive;
    }

    /// Adds files an Explorer menu entry was started for; acts when no more arrive for a moment.
    /// (Explorer's menu exists only in Windows.)
    #[cfg_attr(not(windows), allow(dead_code))]
    fn gather(&mut self, action: shellmenu::Action, files: Vec<PathBuf>) {
        match &mut self.batch {
            Some((a, list)) if *a == action => list.extend(files),
            _ => self.batch = Some((action, files)),
        }
        self.schedule_batch();
    }

    fn schedule_batch(&mut self) {
        self.batch_gen += 1;
        let (gen, proxy) = (self.batch_gen, self.proxy.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            let _ = proxy.send_event(UserEvent::Batch(gen));
        });
    }

    /// Does what Explorer's menu asked for the files: shows their folder with them selected, then
    /// acts as the menu or the buttons of that folder would.
    fn run_batch(&mut self, el: &ActiveEventLoop, action: shellmenu::Action, files: Vec<PathBuf>) {
        use shellmenu::Action as A;
        let Some(first) = files.first().cloned() else { return };
        self.show(el, None);
        if self.app.busy.is_some() {
            self.info("rpack", &tr("rpack is busy: try again when it has finished."));
            return;
        }
        if action == A::Open {
            self.open_given(first);
            return;
        }
        let Some(dir) = first.parent().filter(|d| d.is_dir()) else { return };
        if self.app.show_folder(dir, Some(&first)).is_err() {
            return;
        }
        for (i, row) in self.app.rows.iter().enumerate() {
            if let Row::Disk(d) = row {
                self.app.selected[i] = files.contains(&self.app.disk[*d].path);
            }
        }
        match action {
            A::Open => {}
            A::Extract => self.command(el, Command::ExtractTo),
            A::ExtractHere => self.command(el, Command::ExtractHere),
            A::ExtractNamed => self.command(el, Command::ExtractNamed),
            A::Test => self.command(el, Command::Test),
            A::Add => self.command(el, Command::AddDialog),
            A::Add7z => self.command(el, Command::AddTo7z),
            A::AddZip => self.command(el, Command::AddToZip),
            A::Email => self.email(files),
            A::Hash(Some(i)) => self.command(el, Command::Hash(i as u8)),
            A::Hash(None) => self.command(el, Command::Hash(ALL_HASHES)),
            A::HashToFile | A::HashCheck => {
                self.after_hash = Some((action, files));
                self.hash(vec![Algo::Sha256]);
            }
        }
        self.redraw();
    }

    /// What to do with finished hashes besides showing them: write `.sha256` files, or compare.
    fn finish_hashes(&mut self, action: shellmenu::Action, files: &[PathBuf], sums: &[Sums]) -> String {
        let mut lines = Vec::new();
        for p in files {
            let name = file_name(p);
            let mine: Vec<Sums> = sums
                .iter()
                .filter(|s| s.name == name || s.name.starts_with(&format!("{name}/")))
                .map(|s| Sums { name: s.name.clone(), size: s.size, sums: s.sums.clone() })
                .collect();
            let side = |ext: &str| {
                let mut o = p.clone().into_os_string();
                o.push(ext);
                PathBuf::from(o)
            };
            if action == shellmenu::Action::HashToFile {
                let path = side(".sha256");
                lines.push(match std::fs::write(&path, hash::sum_file(&mine, &[Algo::Sha256])) {
                    Ok(()) => tf("The hashes were saved to {}.", &[&path.display().to_string()]),
                    Err(e) => tf("Could not save {}: {}", &[&path.display().to_string(), &e.to_string()]),
                });
                continue;
            }
            let text = [".sha256", ".sha256sum"].iter().find_map(|e| std::fs::read_to_string(side(e)).ok());
            let got = mine.first().and_then(|s| s.sums.as_ref().ok()).and_then(|v| v.first()).map(|(_, h)| h.clone());
            lines.push(match (text, got) {
                (None, _) => tf("{}: there is no .sha256 file beside it.", &[&name]),
                (Some(t), Some(got)) => match hash::sum_for(&t, &name) {
                    Some(want) if want.eq_ignore_ascii_case(&got) => tf("{}: the SHA-256 matches.", &[&name]),
                    Some(_) => tf("{}: the SHA-256 does NOT match.", &[&name]),
                    None => tf("{}: the .sha256 file has no line for it.", &[&name]),
                },
                (Some(_), None) => tf("{}: it could not be read.", &[&name]),
            });
        }
        lines.join("\n")
    }

    fn open_window(&mut self, el: &ActiveEventLoop) -> bool {
        let (w, h, maximized) = self.settings.window.unwrap_or((980.0, 680.0, false));
        let attrs = Window::default_attributes()
            .with_title("rpack")
            .with_inner_size(LogicalSize::new(w.max(480.0), h.max(360.0)))
            .with_min_inner_size(LogicalSize::new(480.0, 360.0))
            // Maximizing shows the window on Windows: a resident start, which
            // stays hidden, maximizes when it is first shown.
            .with_maximized(maximized && !self.tray)
            .with_window_icon(rt_ui::window::icon(rpack::ui::appicon::render))
            .with_theme(Some(rt_ui::window::theme(self.dark())))
            .with_visible(false);
        let Some((window, surface)) = rt_ui::window::create(el, attrs, "rpack") else { return false };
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
                rt_sys::win::tray::show(hwnd, "rpack");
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

/// The archives the open dialog shows.
fn archive_patterns() -> String {
    rpack::app::archive_extensions().iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";")
}

/// Opens a file with its program, or a folder in the file manager.
fn open_path(p: &Path) {
    #[cfg(windows)]
    rt_sys::win::shell_open(&p.to_string_lossy());
    #[cfg(not(windows))]
    rt_sys::linux::xdg_open(p.as_os_str().to_os_string());
}

fn shortcuts_text() -> String {
    let rows = [
        ("Enter", tr("Open the folder, archive or file selected")),
        ("Backspace", tr("Back to the folder above")),
        ("F5", tr("Read the folder again")),
        ("Ctrl+O", tr("Open an archive")),
        ("Ctrl+W", tr("Close the archive")),
        ("Ctrl+A", tr("Select everything in the folder")),
        ("Ctrl+E", tr("Extract the selection, or everything")),
        ("Ctrl+Shift+E", tr("Extract to a folder you choose")),
        ("Ctrl+T", tr("Test the archive")),
        ("Esc", tr("Stop")),
        ("↑ ↓  PgUp PgDn  Home End", tr("Move in the list (Shift selects)")),
    ];
    rows.iter().map(|(k, v)| format!("{k}\t{v}")).collect::<Vec<_>>().join("\n")
}

/// Starts resident mode on Linux: without an icon, a hidden window could not
/// be reached or closed, so rpack then runs as a normal window.
#[cfg(not(windows))]
fn start_resident(shell: &mut Shell) {
    let proxy = std::sync::Mutex::new(shell.proxy.clone());
    let send = Box::new(move |m| {
        if let Ok(p) = proxy.lock() {
            let _ = p.send_event(UserEvent::Shell(m));
        }
    });
    shell.resident = rt_ui::resident::start("rpack", rpack::ui::appicon::render, tr("Open rpack"), tr("Exit"), send);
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
        if self.batch.is_some() {
            self.schedule_batch();
        }
        if self.tray && self.batch.is_none() {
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
            UserEvent::Drives(v, select) => {
                if self.app.busy.is_none() {
                    self.app.show_drives(v, select.as_deref());
                }
                self.menu_dirty = true;
                self.redraw();
            }
            UserEvent::Counts(dir, counts) => {
                if self.app.place == Place::Folder(dir) {
                    self.app.set_counts(&counts);
                    self.redraw();
                }
            }
            UserEvent::Opened(gen, path, result) => self.opened(gen, path, result),
            UserEvent::Extracted(gen, result, dest, open) => self.extracted(gen, result, dest, open),
            UserEvent::Tested(gen, result) => self.tested(gen, result),
            UserEvent::EachDone(gen, task, results) => self.each_done(gen, task, results),
            UserEvent::Hashed(gen, algos, result) => self.hashed(gen, algos, result),
            UserEvent::Created(gen, results) => self.created(gen, results),
            UserEvent::Failed(gen, why) => {
                if self.finish(gen) {
                    self.info("rpack", &error_text(&Error::Corrupt(why)));
                }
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
            #[cfg(windows)]
            UserEvent::Win(rt_sys::win::WinMsg::OpenFiles(paths)) => match batch_of(&paths) {
                Some((action, files)) => self.gather(action, files),
                None => self.show(el, paths.into_iter().next()),
            },
            UserEvent::Batch(gen) if gen == self.batch_gen => {
                if self.app.busy.is_some() || self.app.ask.is_some() || self.after_hash.is_some() || self.mail_pending.is_some() {
                    // The one before is not done: the files wait their turn.
                    self.schedule_batch();
                } else if let Some((action, files)) = self.batch.take() {
                    self.run_batch(el, action, files);
                }
            }
            UserEvent::Batch(_) => {}
            UserEvent::MailFailed(e) => {
                let text = if e == 0 {
                    tr("No mail program is set up on this computer.")
                } else {
                    tf("The mail program could not open a message (error {}).", &[&e.to_string()])
                };
                self.info(&tr("Compress and send by email..."), &text);
            }
            #[cfg(windows)]
            UserEvent::Win(rt_sys::win::WinMsg::Tray(rt_sys::win::tray::TrayEvent::Activate)) => self.show(el, None),
            #[cfg(windows)]
            UserEvent::Win(rt_sys::win::WinMsg::Tray(rt_sys::win::tray::TrayEvent::Menu)) => {
                if let Some(hwnd) = self.win.as_ref().map(|w| w.hwnd) {
                    match rt_sys::win::tray::menu(hwnd, &tr("Open rpack"), &tr("Exit")) {
                        Some(1) => self.show(el, None),
                        Some(2) => self.quit(el),
                        _ => {}
                    }
                }
            }
            #[cfg(not(windows))]
            UserEvent::Shell(rt_sys::linux::shell::Msg::Open(paths)) => self.show(el, paths.into_iter().next()),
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
                        self.app.click(i as usize, false, false);
                    }
                    let _ = el;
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
            WindowEvent::DroppedFile(p) if self.app.busy.is_none() => {
                if p.is_dir() {
                    self.show_folder(&p, None);
                } else {
                    self.open_archive(p);
                }
            }
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } => {
                if event.state == ElementState::Pressed {
                    self.key(el, &event);
                }
            }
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
                #[cfg(not(windows))]
                if self.menu_pointer(el, x, y) {
                    return;
                }
                if self.dragging {
                    self.drag_to(y);
                }
                let moved = self.resizer.moved(x);
                for &(key, w) in &moved {
                    self.app.widths.set(key, w / self.scale().max(0.01));
                }
                if !moved.is_empty() {
                    self.redraw();
                }
                self.pointer(x, y);
            }
            WindowEvent::CursorLeft { .. } => {
                self.cursor = None;
                if !self.dragging && self.hot != Hot::None {
                    self.hot = Hot::None;
                    self.redraw();
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => match state {
                ElementState::Pressed => {
                    #[cfg(windows)]
                    if let (Some(p), Some((x, y))) = (&mut self.assoc, self.cursor) {
                        let hwnd = self.win.as_ref().map_or(std::ptr::null_mut(), |w| w.hwnd);
                        match p.click(hwnd, x, y) {
                            rt_ui::assoc::Outcome::Close => self.close_assoc(),
                            rt_ui::assoc::Outcome::Redraw => self.redraw(),
                            rt_ui::assoc::Outcome::Nothing => {}
                        }
                        return;
                    }
                    if let Some((x, y)) = self.cursor {
                        self.press(el, x, y);
                    }
                }
                ElementState::Released => {
                    self.dragging = false;
                    if self.resizer.release() {
                        self.save_settings();
                    }
                }
            },
            #[cfg(not(windows))]
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } if self.menu.is_open() => {
                self.menu.close();
                self.redraw();
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Right, .. }
                if self.dialog.is_none() && self.app.add.is_none() && self.app.ask.is_none() && !self.assoc_open() =>
            {
                if let Hot::Header(_) = self.hot {
                    self.columns_menu(el);
                }
                if let Hot::Row(i) = self.hot {
                    if !self.app.selected.get(i).copied().unwrap_or(false) {
                        self.app.click(i, false, false);
                    }
                    self.app.cursor = Some(i);
                    self.menu_dirty = true;
                    self.redraw();
                    if self.app.rows[i] != Row::Up {
                        self.context_menu(el);
                    }
                }
            }
            #[cfg(windows)]
            WindowEvent::MouseWheel { delta, .. } if self.assoc.is_some() => {
                let s = self.scale();
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y,
                    MouseScrollDelta::PixelDelta(p) => -p.y as f32 / (30.0 * s),
                };
                if self.assoc.as_mut().is_some_and(|p| p.wheel(lines, s)) {
                    self.redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.dialog.is_none() && self.app.add.is_none() && self.app.ask.is_none() => {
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
                if view::page(&self.app) != Page::Browse {
                    return;
                }
                let rows = match delta {
                    MouseScrollDelta::LineDelta(_, l) => (-l * 3.0).round() as isize,
                    MouseScrollDelta::PixelDelta(p) => (-p.y as f32 / self.layout.row_h.max(20.0)).round() as isize,
                };
                self.app.scroll_by(rows);
                self.redraw();
                if let Some((x, y)) = self.cursor {
                    self.pointer(x, y);
                }
            }
            WindowEvent::RedrawRequested if !self.hidden => self.render(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // The work page moves even between events.
        if self.app.busy.is_some() {
            el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(150)));
            self.redraw();
        } else {
            el.set_control_flow(ControlFlow::Wait);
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

#[cfg(windows)]
fn integrated_here() -> bool {
    let exe = rt_sys::win::assoc::current_exe().unwrap_or_default();
    rpack::assoc::status(&exe) == rpack::assoc::Status::Here
}

/// Adds or removes rpack in Explorer (current user only); returns the
/// message to show, or an error message.
#[cfg(windows)]
fn integrate(action: Integration) -> Result<String, String> {
    use rpack::assoc;
    let exe = rt_sys::win::assoc::current_exe()?;
    let failed = |e: assoc::Error| tf("Cannot change the Windows registry (error {}).", &[&e.to_string()]);
    let verb = tr("Open with rpack");
    match action {
        Integration::Register => {
            assoc::register(&exe, &verb).map_err(failed)?;
            shellmenu::register(&exe).map_err(failed)?;
            Ok(tf(
                "rpack was added to the Explorer context menu and to the “Open with” list for: {}",
                &[&assoc::list(&assoc::extensions())],
            ))
        }
        Integration::Unregister => {
            assoc::unregister().map_err(failed)?;
            shellmenu::unregister().map_err(failed)?;
            Ok(tr("rpack was removed from Explorer and from the file associations."))
        }
        Integration::Associate => {
            let d = assoc::associate(&exe, &verb).map_err(failed)?;
            let mut parts = Vec::new();
            if !d.set.is_empty() {
                parts.push(tf("rpack is now the default viewer for: {}", &[&assoc::list(&d.set)]));
            }
            if !d.already.is_empty() {
                parts.push(tf("rpack was already the default viewer for: {}", &[&assoc::list(&d.already)]));
            }
            if !d.user_choice.is_empty() {
                assoc::open_default_apps();
                parts.push(tf(
                    "Windows asks you to choose the default app yourself for: {}\nIn the Settings window that opened, use “Choose default apps by file type” and pick rpack.",
                    &[&assoc::list(&d.user_choice)],
                ));
            }
            Ok(parts.join("\n\n"))
        }
    }
}

/// Starts the first of the paths an Explorer menu entry passes on; the rest are the files.
const BATCH_MARK: &str = r"\\?\rpack-do\";

/// The action and files in what a launch handed over, if it came from Explorer's menu.
#[cfg_attr(not(windows), allow(dead_code))]
fn batch_of(paths: &[PathBuf]) -> Option<(shellmenu::Action, Vec<PathBuf>)> {
    let key = paths.first()?.to_str()?.strip_prefix(BATCH_MARK)?;
    Some((shellmenu::Action::from_key(key)?, paths[1..].to_vec()))
}

const USAGE: &str = "rpack [archive | folder] [--tray] [--new-window]
       rpack --register | --associate | --unregister (Windows)
       rpack --do <action> <file> (Windows; what Explorer's menu runs)

  Browses drives and folders, and opens, tests and extracts archives: zip,
  tar, and files compressed whole with gzip, bzip2, xz, lzma, lzip, zstd, lz4
  or brotli (also around a tar: .tar.gz, .tar.xz, .tar.zst...). The format is
  found from the file's contents, whatever its name. Also calculates hashes:
  CRC-32, CRC-64, XXH64, MD5, SHA-1, SHA-256, SHA-384, SHA-512, SHA3-256,
  BLAKE2sp and BLAKE3.

  archive       Open this archive.
  folder        Show this folder. Without either, rpack shows the folder
                shown last.
  --tray        Stay resident in the notification area: closing the window
                hides it, and the icon (or starting rpack again) shows it.
                Exit from the icon's menu or File > Exit. File > Start with
                Windows starts it this way with the session.
  --new-window  Open a separate window even when rpack is resident.

Windows only (current user only, no administrator rights):
  --register    Add \"Open with rpack\" and the cascading rpack menu (extract, test,
                add, email, hashes) to the Explorer context menu of archives,
                and rpack to their \"Open with\" list.
  --associate   Also make rpack the default app for those types where
                Windows allows it.
  --do          What the rpack menu of Explorer runs for each file chosen: open,
                extract, extract-here, extract-named, test, add, add-7z, add-zip,
                email, hash-all, hash-<n> (n: 0 to 10), hash-file, hash-check.
  --unregister  Remove everything --register and --associate added and
                restore the previous defaults.

Settings are stored in the user's settings folder (%APPDATA%\\rpack on
Windows, ~/.config/rpack on Linux), or next to the program when a file named
rpack.portable exists there (portable mode).";

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    // What an update left behind.
    rt_sys::update::clean_old();
    // The help goes to the console it was asked from; without one, rpack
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
            rt_sys::win::report(&tr("Windows Integration"), &text);
            std::process::exit(if ok { 0 } else { 1 });
        }
    }
    // `--do <action>` (Explorer's menu): the action, and the file it was started for.
    let action = raw.iter().position(|a| a == "--do").and_then(|i| raw.get(i + 1)).and_then(|k| shellmenu::Action::from_key(k));
    let skip = raw.iter().position(|a| a == "--do").map_or(usize::MAX, |i| i + 1);
    let arg = raw.iter().enumerate().find(|(i, a)| *i != skip && !a.starts_with("--") && *a != "/tray").map(|(_, a)| PathBuf::from(a));
    let tray = raw.iter().any(|a| a == "--tray" || a == "/tray") && !help;
    let new_window = raw.iter().any(|a| a == "--new-window") || help;
    // A resident rpack shows itself (with the archive or folder asked for).
    let mut given: Vec<PathBuf> = arg.iter().map(|p| std::path::absolute(p).unwrap_or_else(|_| p.clone())).collect();
    // An Explorer menu entry: the action goes first, marked. Explorer starts one process per
    // selected file: the first to find no rpack becomes it (the others wait for it, and hand
    // their file over), and it waits for the files before it acts.
    let mut first_batch = None;
    if let Some(a) = action {
        given.insert(0, PathBuf::from(format!("{BATCH_MARK}{}", a.key())));
        #[cfg(windows)]
        {
            if !rt_sys::win::hand_off(&IDENT, &given, true, true) {
                let lock = rt_sys::win::single_start("rpack-explorer-menu");
                if !lock {
                    // Another process is starting rpack: hand over to it when it is ready.
                    let end = Instant::now() + Duration::from_secs(5);
                    while Instant::now() < end {
                        std::thread::sleep(Duration::from_millis(60));
                        if rt_sys::win::hand_off(&IDENT, &given, true, true) {
                            return;
                        }
                    }
                }
                first_batch = Some((a, given[1..].to_vec()));
            } else {
                return;
            }
        }
        #[cfg(not(windows))]
        {
            first_batch = Some((a, given[1..].to_vec()));
        }
    }
    #[cfg(windows)]
    if action.is_none() && !new_window && rt_sys::win::hand_off(&IDENT, &given, false, true) {
        return;
    }
    #[cfg(not(windows))]
    if action.is_none() && !new_window && rt_sys::linux::shell::hand_off("rpack", &given, false) {
        return;
    }
    let mut location = storage::detect();
    let store = location.load();
    let settings = Settings::load(&store);
    let gfx = match Gfx::new() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("rpack: {e}");
            std::process::exit(1);
        }
    };
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("rpack: cannot start the event loop: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App::new();
    app.overwrite = settings.overwrite;
    app.columns = settings.columns.clone();
    app.widths = settings.column_widths.clone();
    app.open_after = settings.open_after;
    app.spec = settings.spec.clone();
    let start_folder = settings.folder.clone();
    let mut shell = Shell {
        app,
        settings,
        location,
        gfx,
        win: None,
        proxy: event_loop.create_proxy(),
        count_stop: None,
        mods: ModifiersState::empty(),
        cursor: None,
        system_dark: rt_sys::system_dark().unwrap_or(false),
        accent: rt_sys::accent().map(Color::rgb),
        menu_dark: None,
        menu_dirty: true,
        menu_rebuild: true,
        layout: Layout::default(),
        hot: Hot::None,
        dragging: false,
        resizer: rt_ui::columns::Resizer::default(),
        last_click: None,
        cursor_icon: CursorIcon::Default,
        generation: 0,
        temp_count: 0,
        doing: None,
        password: None,
        dialog: help.then(|| Message::new("rpack", USAGE)),
        questions: Questions::default(),
        dialog_copy: None,
        last_sums: None,
        after_hash: None,
        batch: first_batch,
        batch_gen: 0,
        mail_pending: None,
        #[cfg(not(windows))]
        menu: rpack::ui::menu::Menu::default(),
        tray,
        hidden: false,
        maximize_on_show: false,
        autostart: rt_sys::autostart::enabled("rpack"),
        #[cfg(windows)]
        integrated: integrated_here(),
        #[cfg(windows)]
        assoc: None,
        #[cfg(not(windows))]
        resident: None,
    };
    shell.apply_language();
    // Where to start: the folder or archive asked for, the folder shown last,
    // the user's home, or the drives.
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    match arg {
        Some(_) if shell.batch.is_some() => {}
        Some(p) => shell.open_given(p),
        None => {
            let shown = [start_folder, home].into_iter().flatten().any(|d| shell.app.show_folder(&d, None).is_ok());
            if !shown {
                shell.load_drives(None);
            }
        }
    }
    if let Err(e) = event_loop.run_app(&mut shell) {
        eprintln!("rpack: {e}");
    }
    let _ = std::fs::remove_dir_all(temp_root());
}
