//! Reading a folder tree from the disk, the fastest way there is: the index
//! of Everything (`everything`), the NTFS table read directly (`ntfs`), or
//! folder by folder through the system. Shared by rsize and rdup, with the
//! tree they are read into (`model`), the drives to offer (`volumes`) and
//! how sizes and dates are shown (`format`). Its visible strings are in
//! `rt-core/src/strings.txt`.
//!
//! Folder by folder:
//!
//! A pool of worker threads lists folders, and one coordinator thread adds
//! what they find to the [`Tree`] and gives them the subfolders to read next.
//! Reading folders in parallel matters most on SSDs and network shares, where
//! each listing waits on the device or the server.
//!
//! The listing itself is per system:
//! - Windows (`win.rs`): `GetFileInformationByHandleEx` with
//!   `FileIdBothDirectoryInfo`, which returns a folder's entries with their
//!   sizes, space on the disk, dates, numbers and reparse tags in 64 KB batches.
//! - Linux and others (`unix.rs`): `readdir` and `lstat`, without crossing
//!   into other file systems.
//!
//! A file with several names (hard links) is counted once, on Windows only on
//! a local NTFS volume. Symbolic links, junctions and mount points are listed
//! but not followed, and neither are the folders that are only in the cloud.
//!
//! On an NTFS volume of Windows, the reading is kept (`reading`) and the next
//! one takes from it every folder in which nothing changed since, as the
//! volume's change journal tells (`journal`): no administrator rights needed.
//! Only the programs that call [`keep_readings`] do this.

// The MFT reader is plain parsing, tested on every system; only Windows
// opens volumes with it.
#[cfg_attr(not(windows), allow(dead_code))]
pub mod ntfs;
// The same for the answers of Everything.
#[cfg_attr(not(windows), allow(dead_code))]
pub mod everything;
#[cfg_attr(not(windows), allow(dead_code))]
mod journal;
#[cfg_attr(not(windows), allow(dead_code))]
mod reading;
#[cfg(not(windows))]
mod unix;
#[cfg(windows)]
mod win;

pub mod format;
pub mod model;
pub mod volumes;
pub mod wire;

use crate::model::{Entry, Id, Kind, Tree, F_HARDLINK, F_UNREADABLE};
use crate::reading::Listing;
use rt_core::i18n;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How a tree was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Folder by folder, through the operating system.
    System,
    /// The NTFS Master File Table, read directly (Windows, administrator).
    Ntfs,
    /// The index of a running Everything (Windows).
    Everything,
    /// The NTFS table, read by the privileged service for a tool that is not elevated.
    Service,
    /// The last reading, and from the disk only the folders that changed since (Windows, NTFS).
    Changes,
}

/// An entry as a lister returns it.
pub(crate) struct Raw {
    pub entry: Entry,
    /// The path to read next, for a folder to enter.
    pub descend: Option<PathBuf>,
    /// (device, inode) of a file with more than one name (Unix).
    pub link_key: Option<(u64, u64)>,
    /// The file reference of a folder or a file on NTFS (0: not known, or a link).
    pub id: u64,
}

/// Per-scan settings for the lister.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ctx {
    /// The device of the scanned folder (Unix: other devices are not entered).
    #[cfg_attr(windows, allow(dead_code))]
    pub dev: u64,
    /// The folder's own date is wanted (the reading will be kept).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub dates: bool,
    /// The files' numbers tell one file from another (Windows: a local NTFS volume).
    #[cfg_attr(not(windows), allow(dead_code))]
    pub numbers: bool,
}

/// Hashes the numbers of files, which are different already: only mixes them,
/// as there are millions.
#[derive(Default)]
struct NumberHash(u64);

impl std::hash::Hasher for NumberHash {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(u64::from(b));
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(29) ^ n).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

/// What the coordinator has done so far.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    /// Folders that could not be read.
    pub errors: u64,
    /// The folder read last.
    pub current: String,
}

/// A finished (or stopped) scan.
pub struct Scan {
    pub tree: Tree,
    pub method: Method,
    pub elapsed: Duration,
    /// False when it was stopped: folders not read yet count as empty.
    pub complete: bool,
    /// The folder is on a local NTFS volume that could have been read
    /// directly with administrator rights.
    pub admin_would_help: bool,
}

pub enum Event {
    Progress(Progress),
    Done(Result<Box<Scan>, String>),
}

/// A scan running in the background.
pub struct Handle {
    cancel: Arc<AtomicBool>,
}

impl Handle {
    /// Stops the scan; it then finishes with what it has read.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Starts scanning `root` in the background. `sink` receives progress about
/// ten times a second, then the result.
pub fn start(root: PathBuf, sink: Box<dyn Fn(Event) + Send>) -> Handle {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let lang = i18n::lang();
    std::thread::spawn(move || {
        i18n::set_lang(lang);
        let result = scan(&root, &flag, &|p| sink(Event::Progress(p.clone())));
        sink(Event::Done(result.map(Box::new)));
    });
    Handle { cancel }
}

/// The form of a path the scanner uses: absolute, and on Windows with
/// backslashes and a backslash after a drive letter (`C:` is the current
/// folder on C:, not its root).
pub fn normalize(root: &Path) -> PathBuf {
    let abs = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
    if cfg!(windows) {
        let mut s = abs.to_string_lossy().replace('/', "\\");
        if s.len() == 2 && s.ends_with(':') {
            s.push('\\');
        }
        PathBuf::from(s)
    } else {
        abs
    }
}

/// A folder to read: its path, its node, its file reference.
type Job = (PathBuf, Id, u64);

struct Queue {
    jobs: Mutex<(Vec<Job>, bool)>,
    ready: Condvar,
}

impl Queue {
    fn push(&self, job: Job) {
        if let Ok(mut q) = self.jobs.lock() {
            q.0.push(job);
            self.ready.notify_one();
        }
    }

    fn stop(&self) {
        if let Ok(mut q) = self.jobs.lock() {
            q.1 = true;
            q.0.clear();
            self.ready.notify_all();
        }
    }

    /// The next job, or None once stopped.
    fn pop(&self) -> Option<Job> {
        let mut q = self.jobs.lock().ok()?;
        loop {
            if q.1 {
                return None;
            }
            if let Some(j) = q.0.pop() {
                return Some(j);
            }
            q = self.ready.wait(q).ok()?;
        }
    }
}

type Listed = (Job, std::io::Result<Listing>);

/// Where the readings are kept, once a program asked for it.
static READINGS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Keeps the readings done folder by folder, for the next one to read only
/// what changed: in the program's own folder when it is portable, else in
/// `%LOCALAPPDATA%\\rust-tools\\readings`, which the tools share. Windows only.
pub fn keep_readings(location: &rt_core::store::Location) {
    let dir = if location.portable {
        location.file("readings")
    } else {
        std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("rust-tools").join("readings"))
    };
    if let Some(d) = dir.filter(|_| cfg!(windows)) {
        let _ = READINGS.set(d);
    }
}

/// Where a reading is kept, and from how many entries it is worth it.
struct Keep<'a> {
    dir: &'a Path,
    least: usize,
}

/// The ways to read a folder besides the system's, tried in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ways {
    /// The index of a running Everything (Windows).
    pub everything: bool,
    /// The NTFS table, read directly (Windows, administrator).
    pub ntfs: bool,
    /// The last reading, for the folders that did not change (Windows, NTFS), if it is kept.
    pub last: bool,
}

impl Ways {
    pub const ALL: Ways = Ways { everything: true, ntfs: true, last: true };
    /// Folder by folder only.
    pub const SYSTEM: Ways = Ways { everything: false, ntfs: false, last: false };
}

/// Scans `root` the fastest way available, calling `progress` now and then.
/// Returns an error only when `root` itself cannot be read.
pub fn scan(root: &Path, cancel: &AtomicBool, progress: &dyn Fn(&Progress)) -> Result<Scan, String> {
    scan_with(root, Ways::ALL, cancel, progress)
}

/// Scans `root`, trying the `ways` first, then folder by folder.
pub fn scan_with(root: &Path, ways: Ways, cancel: &AtomicBool, progress: &dyn Fn(&Progress)) -> Result<Scan, String> {
    let start = Instant::now();
    let root = normalize(root);
    let meta = std::fs::metadata(&root).map_err(|e| e.to_string())?;
    if !meta.is_dir() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotADirectory).to_string());
    }
    let stopped = |method: Method| -> Result<Scan, String> {
        let mut tree = Tree::new(&root.to_string_lossy(), mtime_of(&meta));
        tree.finish();
        Ok(Scan { tree, method, elapsed: start.elapsed(), complete: false, admin_would_help: false })
    };
    #[allow(unused_mut)]
    let mut admin_would_help = false;
    #[cfg(windows)]
    if ways.everything {
        match everything::scan_index(&root, cancel, progress) {
            Ok(tree) => {
                return Ok(Scan { tree, method: Method::Everything, elapsed: start.elapsed(), complete: true, admin_would_help: false })
            }
            Err(everything::Skip::Stopped) => return stopped(Method::Everything),
            Err(everything::Skip::NotRunning | everything::Skip::NotIndexed) => {}
        }
    }
    #[cfg(windows)]
    if ways.ntfs {
        // Not elevated: the service, when it runs, reads the table for us.
        if !rt_svc::access::is_elevated() {
            match wire::scan_via_service(&root, cancel, progress) {
                Ok(tree) => {
                    return Ok(Scan { tree, method: Method::Service, elapsed: start.elapsed(), complete: true, admin_would_help: false })
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return stopped(Method::Service),
                Err(_) => {}
            }
        }
        let label = |pct: u64| i18n::tf("Reading the NTFS table… {}%", &[&pct.to_string()]);
        match ntfs::scan_volume(&root, cancel, progress, &label) {
            Ok(tree) => return Ok(Scan { tree, method: Method::Ntfs, elapsed: start.elapsed(), complete: true, admin_would_help: false }),
            Err(ntfs::Skip::Stopped) => return stopped(Method::Ntfs),
            Err(ntfs::Skip::Denied) => admin_would_help = true,
            // Not NTFS, or something unexpected in the table: read folder by folder.
            Err(ntfs::Skip::NotNtfs | ntfs::Skip::Failed(_)) => {}
        }
    }
    let _ = &stopped;
    let keep = READINGS.get().filter(|_| ways.last).map(|d| Keep { dir: d, least: 5_000 });
    let mut s = by_folder(&root, &meta, keep, cancel, progress)?;
    // Reading only what changed is as fast as the table.
    s.admin_would_help = admin_would_help && s.method != Method::Changes;
    s.elapsed = start.elapsed();
    Ok(s)
}

/// What a kept reading needs while the folders are read.
#[derive(Default)]
struct Kept {
    /// Where to write it, and what it is of (None: it is not kept).
    save: Option<(PathBuf, reading::Head)>,
    writer: reading::Writer,
    /// The last one, and the folders that changed since.
    last: Option<(reading::Reading, HashSet<u64>)>,
}

impl Kept {
    /// Looks at the volume's journal, before anything is read, and loads the last reading.
    #[cfg(windows)]
    fn open(root: &Path, dir: &Path, cancel: &AtomicBool) -> Option<Kept> {
        let v = journal::Volume::open(root)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let file = reading::file_in(dir, v.serial, v.root, rt_svc::access::is_elevated());
        let mut at = v.position()?;
        let last = reading::Reading::load(&file, now)
            .filter(|r| (r.head.serial, r.head.root) == (v.serial, v.root))
            .and_then(|r| v.changed_since(r.head.at, cancel).map(|(set, now)| (r, set, now)))
            .map(|(r, set, now)| {
                at = now;
                (r, set)
            });
        let head = reading::Head { serial: v.serial, root: v.root, at, taken: last.as_ref().map_or(now, |(r, _)| r.head.taken) };
        Some(Kept { save: Some((file, head)), writer: Default::default(), last })
    }

    /// The folder `job` from the last reading, when nothing in it changed.
    /// Each is given once: whatever the file says, nothing is entered in circles.
    fn listing(&mut self, job: &Job) -> Option<Listing> {
        let (r, changed) = self.last.as_mut()?;
        if job.2 == 0 || !changed.insert(job.2) {
            return None;
        }
        r.listing(job.2, &job.0, &mut self.writer)
    }

    /// Whether the folder with this number may be asked of `listing`.
    fn has(&self, id: u64) -> bool {
        self.last.as_ref().is_some_and(|(_, changed)| id != 0 && !changed.contains(&id))
    }
}

/// Reads `root` folder by folder; with `keep`, from the last reading what did not change.
fn by_folder(
    root: &Path,
    meta: &std::fs::Metadata,
    keep: Option<Keep>,
    cancel: &AtomicBool,
    progress: &dyn Fn(&Progress),
) -> Result<Scan, String> {
    let start = Instant::now();
    #[cfg(windows)]
    let mut kept = keep.as_ref().and_then(|k| Kept::open(root, k.dir, cancel)).unwrap_or_default();
    #[cfg(not(windows))]
    let mut kept = Kept::default();
    #[cfg(windows)]
    let numbers = win::numbers_tell_files_apart(root);
    #[cfg(not(windows))]
    let numbers = false;
    let ctx = Ctx { dev: device_of(meta), dates: kept.save.is_some(), numbers };
    let mut tree = Tree::new(&root.to_string_lossy(), mtime_of(meta));
    let top: Job = (root.to_path_buf(), 0, kept.save.as_ref().map_or(0, |(_, h)| h.root));
    // The root must be readable; anything below may fail on its own.
    let first = match kept.listing(&top) {
        Some(l) => l,
        None => {
            let l = list(root, ctx).map_err(|e| e.to_string())?;
            kept.writer.add(top.2, &l);
            l
        }
    };

    let queue = Arc::new(Queue { jobs: Mutex::new((Vec::new(), false)), ready: Condvar::new() });
    let (tx, rx) = mpsc::channel::<Listed>();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    for _ in 0..workers {
        let (q, tx) = (queue.clone(), tx.clone());
        std::thread::spawn(move || {
            while let Some(job) = q.pop() {
                let r = list(&job.0, ctx);
                if tx.send((job, r)).is_err() {
                    break;
                }
            }
        });
    }
    drop(tx);

    let mut p = Progress::default();
    let mut links: HashSet<(u64, u64)> = HashSet::new();
    // Windows does not say in a listing which files have other names: all are looked up.
    let mut files: HashSet<u64, std::hash::BuildHasherDefault<NumberHash>> = HashSet::default();
    let mut pending = 0usize;
    let mut last = Instant::now();
    // Folders to take from the last reading, here; the others go to the workers.
    let mut known: Vec<Job> = Vec::new();
    let mut add = |tree: &mut Tree, p: &mut Progress, id: Id, l: Listing, pending: &mut usize, kept: &Kept, known: &mut Vec<Job>| {
        let raws = l.raws;
        if l.mtime != 0 && id != 0 {
            tree.set_mtime(id, l.mtime);
        }
        let mut entries = Vec::with_capacity(raws.len());
        let mut descend = Vec::new();
        for (i, mut r) in raws.into_iter().enumerate() {
            let known_file = r.entry.kind == Kind::File && r.id != 0 && !files.insert(r.id);
            if known_file || r.link_key.is_some_and(|key| !links.insert(key)) {
                r.entry.size = 0;
                r.entry.alloc = 0;
                r.entry.flags |= F_HARDLINK;
            }
            match r.entry.kind {
                Kind::Dir => p.dirs += 1,
                _ => {
                    p.files += 1;
                    p.bytes += r.entry.size;
                }
            }
            if let Some(path) = r.descend {
                descend.push((i, path, r.id));
            }
            entries.push(r.entry);
        }
        let first = tree.add_children(id, &entries);
        for (i, path, number) in descend {
            let job = (path, first + i as Id, number);
            if kept.has(number) {
                known.push(job);
            } else {
                queue.push(job);
                *pending += 1;
            }
        }
    };
    add(&mut tree, &mut p, 0, first, &mut pending, &kept, &mut known);
    p.current = root.to_string_lossy().into_owned();
    progress(&p);

    let mut complete = true;
    while pending > 0 || !known.is_empty() {
        if cancel.load(Ordering::Relaxed) {
            complete = false;
            break;
        }
        if let Some(job) = known.pop() {
            match kept.listing(&job) {
                Some(l) => add(&mut tree, &mut p, job.1, l, &mut pending, &kept, &mut known),
                // Not in the last reading (or taken already): from the disk.
                None => {
                    queue.push(job);
                    pending += 1;
                }
            }
            continue;
        }
        let Ok(((path, id, number), result)) = rx.recv_timeout(Duration::from_millis(100)) else { continue };
        pending -= 1;
        match result {
            Ok(l) => {
                kept.writer.add(number, &l);
                add(&mut tree, &mut p, id, l, &mut pending, &kept, &mut known)
            }
            Err(_) => {
                tree.set_flag(id, F_UNREADABLE);
                p.errors += 1;
            }
        }
        if last.elapsed() >= Duration::from_millis(100) {
            last = Instant::now();
            p.current = path.to_string_lossy().into_owned();
            progress(&p);
        }
    }
    queue.stop();
    if let (Some((file, head)), Some(k)) = (&kept.save, &keep) {
        // Only a cache: when it cannot be written, the next reading is a full one.
        if complete && kept.writer.entries >= k.least && kept.writer.save(head, file).is_ok() {
            reading::prune(k.dir);
        }
    }
    tree.finish();
    let method = if kept.last.is_some() { Method::Changes } else { Method::System };
    Ok(Scan { tree, method, elapsed: start.elapsed(), complete, admin_would_help: false })
}

fn list(path: &Path, ctx: Ctx) -> std::io::Result<Listing> {
    #[cfg(windows)]
    return win::list(path, ctx);
    #[cfg(not(windows))]
    return unix::list(path, ctx).map(|raws| Listing { raws, mtime: 0 });
}

#[cfg(unix)]
fn device_of(m: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::dev(m)
}

#[cfg(not(unix))]
fn device_of(_: &std::fs::Metadata) -> u64 {
    0
}

/// Seconds since 1970 of the last change.
pub(crate) fn mtime_of(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

/// Helpers for the tests of the apps that read with this crate.
pub mod testing {
    use std::path::PathBuf;

    /// A temporary folder tree, removed when dropped.
    pub struct TempTree(pub PathBuf);

    impl TempTree {
        /// A new empty folder in the temporary folder, named after `tag`.
        pub fn new(tag: &str) -> TempTree {
            let dir = std::env::temp_dir().join(format!("rt-scan-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).expect("temporary folder");
            TempTree(dir)
        }

        /// A file at `rel` (folders created as needed) of `len` bytes 'x'.
        pub fn file(&self, rel: &str, len: usize) {
            self.write(rel, &vec![b'x'; len]);
        }

        /// A file at `rel` with these contents.
        pub fn write(&self, rel: &str, data: &[u8]) {
            let p = self.0.join(rel);
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir).expect("folder");
            }
            std::fs::write(p, data).expect("file");
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Folder by folder: what the tests check, whatever else this PC has.
    pub(crate) fn sys(root: &Path, cancel: &AtomicBool, progress: &dyn Fn(&Progress)) -> Result<Scan, String> {
        scan_with(root, Ways::SYSTEM, cancel, progress)
    }

    pub(crate) use crate::testing::TempTree;

    fn child(t: &Tree, parent: Id, name: &str) -> Id {
        *t.children(parent).iter().find(|&&c| t.name(c) == name).unwrap_or_else(|| panic!("{name} not found"))
    }

    #[test]
    fn scans_a_folder_tree() {
        let tt = TempTree::new("scan");
        tt.file("a.txt", 100);
        tt.file("docs/b.md", 2000);
        tt.file("docs/deep/c.bin", 30_000);
        tt.file("docs/deep/ação ü.txt", 5);
        std::fs::create_dir_all(tt.0.join("empty")).unwrap();
        let calls = std::cell::Cell::new(0);
        let s = sys(&tt.0, &AtomicBool::new(false), &|_| calls.set(calls.get() + 1)).unwrap();
        assert!(s.complete && calls.get() >= 1);
        let t = &s.tree;
        let root = t.node(0);
        assert_eq!(root.size, 32_105);
        assert_eq!(root.files, 4);
        assert_eq!(root.dirs, 3);
        let docs = child(t, 0, "docs");
        assert_eq!(t.node(docs).size, 32_005);
        assert_eq!(t.name(t.children(0)[0]), "docs", "largest first");
        let deep = child(t, docs, "deep");
        let odd = child(t, deep, "ação ü.txt");
        assert_eq!(t.path(odd), normalize(&tt.0).join("docs").join("deep").join("ação ü.txt"));
        assert_eq!(t.node(child(t, 0, "empty")).size, 0);
        assert_eq!(t.unreadable(), 0);
    }

    #[test]
    fn a_missing_or_file_root_is_an_error() {
        let tt = TempTree::new("missing");
        assert!(sys(&tt.0.join("nope"), &AtomicBool::new(false), &|_| {}).is_err());
        tt.file("f", 1);
        assert!(sys(&tt.0.join("f"), &AtomicBool::new(false), &|_| {}).is_err());
    }

    #[test]
    fn a_cancelled_scan_keeps_what_it_read() {
        let tt = TempTree::new("cancel");
        for i in 0..20 {
            tt.file(&format!("d{i}/e/f.txt"), 10);
        }
        let s = sys(&tt.0, &AtomicBool::new(true), &|_| {}).unwrap();
        assert!(!s.complete);
        // The root was listed before the first check.
        assert_eq!(s.tree.children(0).len(), 20);
    }

    /// Times a scan of `RSIZE_BENCH_DIR`:
    /// `cargo test -p rt-scan --release --lib bench -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench() {
        let Some(dir) = std::env::var_os("RSIZE_BENCH_DIR") else { return };
        let s = scan(Path::new(&dir), &AtomicBool::new(false), &|_| {}).unwrap();
        let t = &s.tree;
        let root = t.node(0);
        println!(
            "{:?}: {} nodes, {} files, {} folders, {} bytes ({} on disk), {} unreadable, in {:.2?}",
            s.method,
            t.len(),
            root.files,
            root.dirs,
            root.size,
            root.alloc,
            t.unreadable(),
            s.elapsed
        );
    }

    /// The tree as text, folder by folder in name order: what two readings must agree on.
    #[cfg(windows)]
    fn dump(t: &Tree) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![0];
        while let Some(d) = stack.pop() {
            for &c in t.children(d) {
                let n = t.node(c);
                out.push(format!("{} {:?} {} {} {} {} {}", t.path(c).display(), n.kind, n.size, n.alloc, n.files, n.dirs, n.mtime));
                stack.push(c);
            }
        }
        out.sort();
        out
    }

    #[cfg(windows)]
    fn kept(tt: &TempTree, dir: &Path) -> Scan {
        let root = normalize(&tt.0);
        let meta = std::fs::metadata(&root).unwrap();
        by_folder(&root, &meta, Some(Keep { dir, least: 1 }), &AtomicBool::new(false), &|_| {}).unwrap()
    }

    #[cfg(windows)]
    fn again_size(tt: &TempTree, dir: &Path) -> u64 {
        let s = kept(tt, dir);
        assert_eq!(s.method, Method::Changes);
        s.tree.node(0).size
    }

    /// The names of one file: one has its size, the others are marked and add nothing.
    #[cfg(windows)]
    #[test]
    fn hard_links_count_once_on_ntfs() {
        let tt = TempTree::new("twins");
        tt.file("real/data.bin", 50_000);
        tt.file("other.bin", 50_000);
        if !win::numbers_tell_files_apart(&normalize(&tt.0)) {
            return;
        }
        std::fs::hard_link(tt.0.join("real/data.bin"), tt.0.join("twin.bin")).unwrap();
        std::fs::hard_link(tt.0.join("real/data.bin"), tt.0.join("real/again.bin")).unwrap();
        let s = sys(&tt.0, &AtomicBool::new(false), &|_| {}).unwrap();
        let t = &s.tree;
        assert_eq!((t.node(0).size, t.node(0).files), (100_000, 4), "an equal file is another file");
        let real = child(t, 0, "real");
        let names = [child(t, 0, "twin.bin"), child(t, real, "data.bin"), child(t, real, "again.bin")];
        assert_eq!(names.iter().filter(|&&n| t.node(n).flags & F_HARDLINK != 0).count(), 2);
        assert_eq!(t.node(child(t, 0, "other.bin")).flags, 0);
    }

    /// The second reading takes from the first what did not change, and says the same as a full one.
    #[cfg(windows)]
    #[test]
    fn a_kept_reading_follows_the_changes() {
        let (tt, store) = (TempTree::new("kept"), TempTree::new("kept-store"));
        for d in 0..30 {
            for f in 0..5 {
                tt.file(&format!("d{d}/s{}/f{f}.txt", d % 3), 100 + d * 10 + f);
            }
        }
        let first = kept(&tt, &store.0);
        assert_eq!(first.method, Method::System);
        if std::fs::read_dir(&store.0).unwrap().next().is_none() {
            return; // Not NTFS, or no journal here.
        }
        let same = kept(&tt, &store.0);
        assert_eq!(same.method, Method::Changes);
        assert_eq!(dump(&same.tree), dump(&first.tree));
        // Every kind of change: longer, shorter, new, deleted, renamed, a folder moved with what is in it, a new tree.
        tt.file("d1/s1/f0.txt", 90_000);
        tt.file("d2/s2/f1.txt", 0);
        tt.file("d3/new/deep/er.bin", 7000);
        std::fs::remove_file(tt.0.join("d4/s1/f2.txt")).unwrap();
        std::fs::remove_dir_all(tt.0.join("d5")).unwrap();
        std::fs::rename(tt.0.join("d6/s0/f0.txt"), tt.0.join("d6/s0/ação.txt")).unwrap();
        std::fs::rename(tt.0.join("d7"), tt.0.join("d8/moved")).unwrap();
        tt.file("d8/moved/s1/f0.txt", 5);
        std::fs::rename(tt.0.join("d9"), tt.0.join("D9 again")).unwrap();
        for _ in 0..2 {
            let again = kept(&tt, &store.0);
            assert_eq!(again.method, Method::Changes);
            let full = sys(&tt.0, &AtomicBool::new(false), &|_| {}).unwrap();
            // A folder's own date is written late to the entry its parent has: the kept one is the newer.
            let sizes = |t: &Tree| dump(t).into_iter().map(|l| l.rsplit_once(' ').unwrap().0.to_string()).collect::<Vec<_>>();
            assert_eq!(sizes(&again.tree), sizes(&full.tree));
        }
        // Two names of one file count once, read from the disk or from what was kept.
        let before = again_size(&tt, &store.0);
        std::fs::hard_link(tt.0.join("d1/s1/f0.txt"), tt.0.join("d12/twin.txt")).unwrap();
        for _ in 0..2 {
            assert_eq!(again_size(&tt, &store.0), before);
        }
        // A damaged file is as good as none.
        let file = std::fs::read_dir(&store.0).unwrap().next().unwrap().unwrap().path();
        let mut b = std::fs::read(&file).unwrap();
        let mid = b.len() / 2;
        b[mid] ^= 0xFF;
        std::fs::write(&file, b).unwrap();
        assert_eq!(kept(&tt, &store.0).method, Method::System);
        assert_eq!(kept(&tt, &store.0).method, Method::Changes);
        // Stopped: nothing half read is kept.
        let before = std::fs::read(&file).unwrap();
        let root = normalize(&tt.0);
        let stop =
            by_folder(&root, &std::fs::metadata(&root).unwrap(), Some(Keep { dir: &store.0, least: 1 }), &AtomicBool::new(true), &|_| {})
                .unwrap();
        assert!(!stop.complete);
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    /// Reads `RSIZE_BENCH_DIR` in full, then again twice from what was kept, and compares:
    /// `cargo test -p rt-scan --release --lib bench_kept -- --ignored --nocapture`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn bench_kept() {
        let Some(dir) = std::env::var_os("RSIZE_BENCH_DIR") else { return };
        let store = TempTree::new("bench-store");
        let root = normalize(Path::new(&dir));
        let meta = std::fs::metadata(&root).unwrap();
        for _ in 0..3 {
            let s = by_folder(&root, &meta, Some(Keep { dir: &store.0, least: 1 }), &AtomicBool::new(false), &|_| {}).unwrap();
            let (n, r) = (s.tree.len(), s.tree.node(0));
            let kb: u64 = std::fs::read_dir(&store.0).unwrap().flatten().map(|e| e.metadata().unwrap().len() / 1024).sum();
            println!("{:?}: {n} nodes, {} bytes, {} unreadable, {:.2?}; kept {kb} KB", s.method, r.size, s.tree.unreadable(), s.elapsed);
        }
        let full = by_folder(&root, &meta, None, &AtomicBool::new(false), &|_| {}).unwrap();
        println!("full: {} nodes, {} bytes, {:.2?}", full.tree.len(), full.tree.node(0).size, full.elapsed);
    }

    #[cfg(windows)]
    #[test]
    fn drive_roots_keep_their_backslash() {
        assert_eq!(normalize(Path::new("C:")), PathBuf::from("C:\\"));
        assert_eq!(normalize(Path::new("C:/Windows")), PathBuf::from("C:\\Windows"));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed_and_hard_links_count_once() {
        let tt = TempTree::new("links");
        tt.file("real/data.bin", 50_000);
        std::os::unix::fs::symlink(tt.0.join("real"), tt.0.join("link")).unwrap();
        std::fs::hard_link(tt.0.join("real/data.bin"), tt.0.join("twin.bin")).unwrap();
        let s = sys(&tt.0, &AtomicBool::new(false), &|_| {}).unwrap();
        let t = &s.tree;
        assert_eq!(t.node(0).size, 50_000, "the second name of the file adds nothing");
        let link = child(t, 0, "link");
        assert_eq!(t.node(link).kind, Kind::Link);
        assert!(t.children(link).is_empty());
        let names = [child(t, 0, "twin.bin"), child(t, child(t, 0, "real"), "data.bin")];
        assert_eq!(names.iter().filter(|&&n| t.node(n).flags & F_HARDLINK != 0).count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folders_are_marked() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return; // root reads everything
        }
        let tt = TempTree::new("perm");
        tt.file("locked/x", 10);
        std::fs::set_permissions(tt.0.join("locked"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let s = sys(&tt.0, &AtomicBool::new(false), &|_| {}).unwrap();
        std::fs::set_permissions(tt.0.join("locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(s.tree.unreadable(), 1);
        assert_eq!(s.tree.node(child(&s.tree, 0, "locked")).flags & F_UNREADABLE, F_UNREADABLE);
    }
}
