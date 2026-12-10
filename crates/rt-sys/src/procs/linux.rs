//! Processes on Linux, from `/proc` (see the parent module).

use super::{Details, Launch, Process};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn proc_dir(id: u32) -> PathBuf {
    PathBuf::from(format!("/proc/{id}"))
}

/// The fields of `/proc/<id>/stat` after the name (which may hold spaces
/// and brackets): the first is the state, the second the parent.
fn stat_fields(id: u32) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(proc_dir(id).join("stat")).ok()?;
    let after = &text[text.rfind(')')? + 1..];
    Some(after.split_whitespace().map(str::to_string).collect())
}

/// The real user of a process, from `/proc/<id>/status`.
fn uid_of(id: u32) -> Option<u32> {
    let text = std::fs::read_to_string(proc_dir(id).join("status")).ok()?;
    text.lines().find_map(|l| l.strip_prefix("Uid:")).and_then(|v| v.split_whitespace().next()?.parse().ok())
}

pub fn processes() -> Vec<Process> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    let mut out = Vec::new();
    for e in dir.flatten() {
        let Some(id) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        let Some(fields) = stat_fields(id) else { continue };
        let parent = fields.get(1).and_then(|p| p.parse().ok()).unwrap_or(0);
        let path = std::fs::read_link(proc_dir(id).join("exe")).ok();
        let comm = std::fs::read_to_string(proc_dir(id).join("comm")).map(|c| c.trim().to_string()).unwrap_or_default();
        // Kernel threads have no program: left out, as Windows leaves out
        // the processes whose path it cannot read.
        let Some(path) = path else { continue };
        let name = path.file_name().map_or(comm, |n| n.to_string_lossy().into_owned());
        out.push(Process { id, name, path, parent });
    }
    out
}

pub fn launch_of(id: u32) -> Option<Launch> {
    let raw = std::fs::read(proc_dir(id).join("cmdline")).ok()?;
    let args: Vec<String> = raw.split(|&b| b == 0).filter(|a| !a.is_empty()).map(|a| String::from_utf8_lossy(a).into_owned()).collect();
    if args.is_empty() {
        return None;
    }
    let dir = std::fs::read_link(proc_dir(id).join("cwd")).ok();
    Some(Launch { command_line: super::quote_args(&args), dir })
}

pub fn details(id: u32) -> Details {
    // SAFETY: getuid takes nothing and cannot fail.
    let me = unsafe { libc::getuid() };
    let uid = uid_of(id);
    let fields = stat_fields(id);
    let pages = std::fs::read_to_string(proc_dir(id).join("statm"))
        .ok()
        .and_then(|s| s.split_whitespace().nth(1).and_then(|v| v.parse::<u64>().ok()));
    // SAFETY: sysconf only reads a value.
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(4096);
    Details {
        mine: uid.map(|u| u == me),
        elevated: uid.map(|u| u == 0),
        this_session: true,
        memory: pages.map(|p| p * page),
        // Field 22 of stat, the 20th after the name: clock ticks since boot.
        started: fields.and_then(|f| f.get(19).and_then(|v| v.parse().ok())),
    }
}

pub fn exists(id: u32) -> bool {
    // A zombie has ended: only its parent has not read its end yet.
    stat_fields(id).is_some_and(|f| f.first().is_some_and(|s| s != "Z" && s != "X"))
}

pub fn with_windows() -> HashSet<u32> {
    HashSet::new()
}

pub fn shell_process() -> u32 {
    0
}

pub fn description(_path: &Path) -> Option<String> {
    None
}

pub fn other_account() -> bool {
    false
}

pub fn company(_path: &Path) -> Option<String> {
    None
}

fn signal(id: u32, sig: i32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(id) else { return false };
    // SAFETY: sending a signal to a process by id.
    unsafe { libc::kill(pid, sig) == 0 }
}

/// Waits up to `wait` for the processes to end; returns those still running.
fn wait_for(ids: &[u32], wait: Duration) -> Vec<u32> {
    let until = Instant::now() + wait;
    loop {
        let left: Vec<u32> = ids.iter().copied().filter(|&id| exists(id)).collect();
        if left.is_empty() || Instant::now() >= until {
            return left;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn close_within(ids: &[u32], wait: Duration) -> Vec<u32> {
    // One that cannot be asked (another user's): nothing is done.
    let running: Vec<u32> = ids.iter().copied().filter(|&id| exists(id)).collect();
    // SAFETY: getuid takes nothing and cannot fail.
    let me = unsafe { libc::getuid() };
    if me != 0 && running.iter().any(|&id| uid_of(id).is_some_and(|u| u != me)) {
        return running;
    }
    for &id in &running {
        signal(id, libc::SIGTERM);
        // A stopped process does not see SIGTERM until it runs again.
        signal(id, libc::SIGCONT);
    }
    let left = wait_for(&running, wait);
    end(&left)
}

pub fn end(ids: &[u32]) -> Vec<u32> {
    for &id in ids {
        signal(id, libc::SIGKILL);
    }
    wait_for(ids, Duration::from_secs(5))
}

pub fn suspend(id: u32) -> bool {
    signal(id, libc::SIGSTOP)
}

pub fn resume(id: u32) -> bool {
    signal(id, libc::SIGCONT)
}

pub fn start(launch: &Launch, _parent: u32) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let args = super::split_args(&launch.command_line);
    let (program, rest) = args.split_first().ok_or_else(|| "empty command line".to_string())?;
    let mut c = std::process::Command::new(program);
    c.args(rest)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        // Its own group: it does not end with this program.
        .process_group(0);
    if let Some(dir) = launch.dir.as_ref().filter(|d| d.is_dir()) {
        c.current_dir(dir);
    }
    let mut child = c.spawn().map_err(|e| e.to_string())?;
    // Its end is read when it comes, so it does not stay a zombie.
    std::thread::spawn(move || child.wait());
    Ok(())
}
