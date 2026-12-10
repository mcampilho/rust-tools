//! The processes running now, read from the system (`rt_sys::procs`), and
//! the names of the programs.

use crate::model::{Filter, Proc, Svc};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What runs now: the processes and the services.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub procs: Vec<Proc>,
    /// The services running or paused (all of them: which are listed is
    /// for [`crate::model::service_shown`]).
    pub services: Vec<Svc>,
    /// The processes of every service running.
    pub service_pids: HashSet<u32>,
}

/// Every process this program can see, with its details, and the services.
pub fn take() -> Snapshot {
    let windows = rt_sys::procs::with_windows();
    let procs: Vec<Proc> = rt_sys::procs::processes()
        .into_iter()
        .map(|p| {
            let d = rt_sys::procs::details(p.id);
            Proc {
                id: p.id,
                parent: p.parent,
                name: p.name,
                path: p.path,
                window: windows.contains(&p.id),
                mine: d.mine,
                // Without its token, rpause cannot tell: it leaves it alone.
                elevated: d.elevated.unwrap_or(true),
                this_session: d.this_session,
                memory: d.memory.unwrap_or(0),
                started: d.started,
            }
        })
        .collect();
    let all = rt_sys::services::list();
    let service_pids = all.iter().map(|s| s.pid).filter(|&p| p != 0).collect();
    let services = all
        .into_iter()
        .filter(|s| s.can_stop && matches!(s.state, rt_sys::services::State::Running | rt_sys::services::State::Paused))
        .map(|s| {
            let path = rt_sys::services::program(&s.command, &rt_sys::services::expand).unwrap_or_default();
            Svc {
                company: company(&path),
                paused: s.state == rt_sys::services::State::Paused,
                can_pause: s.can_pause,
                own_process: !s.shared,
                pid: s.pid,
                name: s.name,
                display: s.display,
                path,
            }
        })
        .collect();
    Snapshot { procs, services, service_pids }
}

/// The company of a program, read once for each.
fn company(path: &Path) -> Option<String> {
    static SEEN: Mutex<Option<HashMap<PathBuf, Option<String>>>> = Mutex::new(None);
    if path.as_os_str().is_empty() {
        return None;
    }
    let mut seen = SEEN.lock().ok()?;
    let seen = seen.get_or_insert_with(HashMap::new);
    seen.entry(path.to_path_buf()).or_insert_with(|| rt_sys::procs::company(path)).clone()
}

/// Whether rpause runs as administrator (Windows: elevated; Linux: root).
pub fn admin() -> bool {
    #[cfg(windows)]
    return rt_sys::win::elevated();
    #[cfg(not(windows))]
    std::fs::read_to_string("/proc/self/status")
        .is_ok_and(|s| s.lines().any(|l| l.starts_with("Uid:") && l.split_whitespace().nth(2) == Some("0")))
}

/// What decides which processes are shown, for this program on this system.
pub fn filter(show_shell: bool, admin: bool, service_pids: HashSet<u32>) -> Filter {
    let windir = if cfg!(windows) {
        std::env::var("windir").or_else(|_| std::env::var("SystemRoot")).unwrap_or_else(|_| r"C:\Windows".into())
    } else {
        String::new()
    };
    Filter {
        me: std::process::id(),
        shell: rt_sys::procs::shell_process(),
        show_shell,
        windir: windir.trim_end_matches('\\').to_lowercase(),
        admin,
        service_pids,
    }
}

/// The names of programs, read once each: the description in the program
/// (Windows), else the file's name without `.exe`.
#[derive(Default)]
pub struct Names(HashMap<String, String>);

impl Names {
    pub fn of(&mut self, key: &str, path: &Path) -> String {
        if let Some(n) = self.0.get(key) {
            return n.clone();
        }
        let name = rt_sys::procs::description(path).unwrap_or_else(|| plain_name(path));
        self.0.insert(key.to_string(), name.clone());
        name
    }
}

/// A program's name from its file: `chrome.exe` → `chrome`.
pub fn plain_name(path: &Path) -> String {
    let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match file.len().checked_sub(4).filter(|&i| file.is_char_boundary(i) && file[i..].eq_ignore_ascii_case(".exe")) {
        Some(i) => file[..i].to_string(),
        None => file,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(plain_name(Path::new(&crate::model::tests::native(r"C:\x\Chrome.EXE"))), "Chrome");
        assert_eq!(plain_name(Path::new("/usr/bin/firefox")), "firefox");
        assert_eq!(plain_name(Path::new("é.exe")), "é");
    }

    /// This test is among the processes, as one of this user's.
    #[test]
    fn this_process_is_read() {
        let me = std::process::id();
        let all = take();
        let p = all.procs.iter().find(|p| p.id == me).expect("this process");
        assert_eq!(p.mine, Some(true));
        assert!(p.this_session && p.memory > 0);
        assert!(crate::model::shown(p, &Filter { me: 0, ..filter(false, false, HashSet::new()) }));
        assert!(!crate::model::shown(p, &filter(false, false, HashSet::new())));
        // Windows runs services; none of them is security software once listed.
        if cfg!(windows) {
            assert!(!all.services.is_empty() && !all.service_pids.is_empty());
            let f = filter(false, true, all.service_pids.clone());
            for g in crate::model::service_groups(&all.services, &all.procs, &f) {
                let s = g.service.as_ref().unwrap();
                assert!(!crate::model::security(&s.name, &s.path, s.company.as_deref()), "{s:?}");
            }
        }
    }
}
