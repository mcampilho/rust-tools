//! The engine (Windows): the keyboard hook, which decides for each key with
//! [`crate::watch`], and the thread that types the macros.
//!
//! The hook must answer at once, so it only looks up the window in front and
//! the table; the sequence is typed by the sender thread, which stops when
//! another program comes in front.

use crate::keys::Trigger;
use crate::lists::Lists;
use crate::macros::{self, Rule, Table};
use crate::page::Typed;
use crate::sequence::{self, Action, Out, Step};
use crate::watch::{self, Watch, MASK};
use rt_sys::win::keys::{self as sys, Event, Input};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// What the engine tells the window.
pub enum Report {
    /// A macro was typed, or not (see [`Typed`]).
    Fired { program: String, trigger: Trigger, typed: Typed },
    /// A program was found by its name in another folder.
    Moved { old: PathBuf, new: PathBuf },
}

/// A program as the hook looks it up.
struct Prog {
    path: PathBuf,
    name: String,
    macros: Vec<(Trigger, Rule, Arc<Vec<Step>>)>,
}

#[derive(Default)]
struct Shared {
    table: Table,
    /// Whether each program's path holds a file (else it is found by name).
    exists: Vec<bool>,
    progs: Vec<Prog>,
    paused: bool,
    delay: u32,
}

/// A macro to type.
struct Job {
    steps: Arc<Vec<Step>>,
    delay: u32,
    /// The program in front: typing stops if another comes in front.
    pid: u32,
    thread: u32,
    program: String,
    trigger: Trigger,
    /// Alt, Alt Gr or Windows, to let go after the mask, before typing.
    mask: Option<u16>,
    moved: Option<(PathBuf, PathBuf)>,
}

pub struct Engine {
    shared: Arc<Mutex<Shared>>,
    hook: Option<sys::Hook>,
}

impl Engine {
    /// Starts the hook and the sender; `report` is called on the sender's thread.
    /// `dir`: the data folder, where the lists are.
    pub fn start(dir: PathBuf, report: impl Fn(Report) + Send + 'static) -> Engine {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let pending = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        {
            let pending = pending.clone();
            std::thread::Builder::new()
                .name("macro sender".into())
                .spawn(move || {
                    let mut lists = Lists::load(&dir);
                    let mut seed = Seed::new();
                    for job in rx {
                        type_job(&job, &mut lists, &mut || seed.next(), &report);
                        pending.fetch_sub(1, Ordering::SeqCst);
                    }
                })
                .ok();
        }
        let hook = {
            let shared = shared.clone();
            let mut watch = Watch::default();
            let mut cache: Option<(usize, u32, Option<PathBuf>)> = None;
            sys::hook(move |e| match e {
                Event::Mouse => {
                    watch.mouse();
                    false
                }
                Event::Key(k) => {
                    let key = watch::Key { vk: k.vk, scan: k.scan, down: k.down, ours: k.ours };
                    let out = watch.key(key, Instant::now(), &sys::is_down, |t| find(&shared, &mut cache, t));
                    if let Some((mut job, mask)) = out.fire {
                        job.mask = mask;
                        // One macro at a time: while one types, others are left out.
                        if pending.fetch_add(1, Ordering::SeqCst) > 0 {
                            job.steps = Arc::new(Vec::new());
                            job.moved = None;
                        }
                        if send(&tx, job).is_err() {
                            pending.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    out.keep
                }
            })
        };
        Engine { shared, hook }
    }

    /// Whether Windows let the hook in.
    pub fn running(&self) -> bool {
        self.hook.is_some()
    }

    /// The macros, and how they are typed.
    pub fn set(&self, table: &Table, paused: bool, delay: u32) {
        let exists = table.programs.iter().map(|p| p.path.is_file()).collect();
        let progs = table
            .programs
            .iter()
            .map(|p| Prog {
                path: p.path.clone(),
                name: p.name.clone(),
                // Only the macros that read well.
                macros: p.macros.iter().filter_map(|m| Some((m.trigger, m.rule, Arc::new(m.steps().ok()?)))).collect(),
            })
            .collect();
        if let Ok(mut s) = self.shared.lock() {
            *s = Shared { table: table.clone(), exists, progs, paused, delay };
        }
    }
}

fn send(tx: &Sender<Job>, job: Job) -> Result<(), ()> {
    tx.send(job).map_err(|_| ())
}

/// The macro of key `t` for the window in front (on the hook's thread).
fn find(shared: &Mutex<Shared>, cache: &mut Option<(usize, u32, Option<PathBuf>)>, t: Trigger) -> Option<Job> {
    let s = shared.lock().ok()?;
    if s.paused || s.progs.is_empty() {
        return None;
    }
    let front = sys::front()?;
    if front.minimized {
        return None;
    }
    let path = match cache {
        Some((w, pid, path)) if *w == front.window && *pid == front.pid => path.clone(),
        _ => {
            let path = sys::path_of(front.pid);
            *cache = Some((front.window, front.pid, path.clone()));
            path
        }
    }?;
    let exists =
        |p: &std::path::Path| s.table.programs.iter().position(|q| q.path == p).and_then(|i| s.exists.get(i).copied()).unwrap_or(true);
    let i = s.table.find(&path, &exists)?;
    let prog = s.progs.get(i)?;
    let (_, _, steps) = prog.macros.iter().find(|(trigger, rule, _)| *trigger == t && rule.fits(front.maximized))?;
    let moved = (!macros::same_path(&prog.path, &path)).then(|| (prog.path.clone(), path.clone()));
    Some(Job {
        steps: steps.clone(),
        delay: s.delay,
        pid: front.pid,
        thread: front.thread,
        program: prog.name.clone(),
        trigger: t,
        mask: None,
        moved,
    })
}

/// Types a macro (on the sender's thread).
fn type_job(job: &Job, lists: &mut Lists, seed: &mut dyn FnMut() -> u64, report: &dyn Fn(Report)) {
    if let Some(vk) = job.mask {
        sys::send(&[Input::Key { vk: MASK, down: true }, Input::Key { vk: MASK, down: false }, Input::Key { vk, down: false }]);
    }
    if job.steps.is_empty() {
        return;
    }
    let steps = match lists.fill(&job.steps, seed) {
        Ok(steps) => steps,
        Err(name) => {
            report(Report::Fired { program: job.program.clone(), trigger: job.trigger, typed: Typed::NoList(name) });
            return;
        }
    };
    let plan = sequence::plan(&steps, job.delay, sys::caps_lock(), &|c| sys::key_for_char(c, job.thread));
    let mut ok = true;
    for a in plan {
        // Never into another program.
        if sys::front().map(|f| f.pid) != Some(job.pid) {
            ok = false;
            break;
        }
        match a {
            Action::Sleep(ms) => std::thread::sleep(std::time::Duration::from_millis(ms as u64)),
            Action::Send(outs) => {
                let inputs: Vec<Input> = outs
                    .iter()
                    .map(|o| match *o {
                        Out::Key { vk, down } => Input::Key { vk, down },
                        Out::Unit(u) => Input::Unit(u),
                    })
                    .collect();
                if !sys::send(&inputs) {
                    ok = false;
                    break;
                }
            }
        }
    }
    let typed = if ok { Typed::Done } else { Typed::Stopped };
    report(Report::Fired { program: job.program.clone(), trigger: job.trigger, typed });
    if let Some((old, new)) = &job.moved {
        report(Report::Moved { old: old.clone(), new: new.clone() });
    }
}

/// Numbers for the lists at random (xorshift, from the clock).
struct Seed(u64);

impl Seed {
    fn new() -> Seed {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        Seed(t | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}
