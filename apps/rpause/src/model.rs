//! The programs running, as rpause shows them: which processes are shown,
//! how they are gathered into one row per program, and which of them are
//! started again. Pure: the processes come from [`crate::snapshot`] (or from
//! the tests), so every rule here is tested without touching the system.

use crate::category::Category;
use rt_sys::procs::Launch;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A running process and what rpause needs to know of it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Proc {
    pub id: u32,
    pub parent: u32,
    /// The executable's file name (`chrome.exe`).
    pub name: String,
    pub path: PathBuf,
    /// It has a visible window (Windows).
    pub window: bool,
    /// It runs for this user: Some(false) another's, None unknown (its
    /// token cannot be read: elevated, or the system's).
    pub mine: Option<bool>,
    /// It runs with administrator rights, or rpause cannot tell (and then
    /// leaves it alone).
    pub elevated: bool,
    /// It runs in this session.
    pub this_session: bool,
    /// Memory in use, bytes.
    pub memory: u64,
    /// When it started (`rt_sys::procs::Details::started`).
    pub started: Option<u64>,
}

/// What decides which processes are shown.
#[derive(Clone, Debug, Default)]
pub struct Filter {
    /// rpause itself.
    pub me: u32,
    /// The desktop's shell (Explorer), and whether to show it.
    pub shell: u32,
    pub show_shell: bool,
    /// The Windows folder (lower case, no `\` at the end); empty on Linux.
    pub windir: String,
    /// rpause runs as administrator: programs run as administrator, and those
    /// of other users and of the system (outside the Windows folder), can be
    /// paused too.
    pub admin: bool,
    /// The processes services run in: services are listed as services, never
    /// as processes to end.
    pub service_pids: HashSet<u32>,
}

/// Security software (antivirus, firewall, endpoint protection): never
/// listed, whatever rights rpause has. Matched as whole words at the start of
/// a folder or file name of the program, and in its company.
const SECURITY: &[&str] = &[
    "bitdefender",
    "windows defender",
    "microsoft defender",
    "windows security",
    "kaspersky",
    "eset",
    "avast",
    "avg",
    "avira",
    "norton",
    "nortonlifelock",
    "gen digital",
    "symantec",
    "mcafee",
    "malwarebytes",
    "sophos",
    "trend micro",
    "crowdstrike",
    "sentinelone",
    "webroot",
    "f-secure",
    "withsecure",
    "panda security",
    "comodo",
    "emsisoft",
    "g data",
    "zonealarm",
    "check point",
    "cylance",
    "carbon black",
    "bullguard",
    "totalav",
];

/// The processes and services of security software by name (lower case,
/// without `.exe`), for those that live elsewhere.
const SECURITY_NAMES: &[&str] = &[
    "msmpeng",
    "nissrv",
    "mpdefendercoreservice",
    "mssense",
    "securityhealthservice",
    "securityhealthsystray",
    "smartscreen",
    "windefend",
    "wdnissvc",
    "sense",
    "wscsvc",
    "mpssvc",
    "mbamservice",
    "avp",
    "ekrn",
    "egui",
    "avastsvc",
    "avgsvc",
    "vsserv",
    "bdagent",
    "bdservicehost",
    "bdredline",
    "mcshield",
    "ccsvchst",
    "nortonsecurity",
    "csfalconservice",
    "sentinelagent",
];

/// Whether a program (or service) is security software: never listed.
pub fn security(name: &str, path: &Path, company: Option<&str>) -> bool {
    if SECURITY_NAMES.contains(&stem(name).as_str()) {
        return true;
    }
    // `k` begins `s` as a word: "eset, spol." and "kaspersky lab", not "esetter".
    let word = |s: &str, k: &str| s.strip_prefix(k).is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphanumeric()));
    let starts = |s: &str| SECURITY.iter().any(|k| word(s, k));
    if path.components().any(|c| starts(&c.as_os_str().to_string_lossy().to_lowercase())) {
        return true;
    }
    company.is_some_and(|c| {
        let c = c.to_lowercase();
        // Each word of the company may begin one ("Gen Digital", "Microsoft Defender").
        c.char_indices().filter(|&(i, _)| i == 0 || !c[..i].ends_with(|x: char| x.is_alphanumeric())).any(|(i, _)| starts(&c[i..]))
    })
}

/// Programs of the system, never shown: Windows' own and the parts of a
/// Linux desktop session.
const SYSTEM: &[&str] = &[
    "system",
    "idle",
    "registry",
    "smss",
    "csrss",
    "wininit",
    "winlogon",
    "services",
    "lsass",
    "lsaiso",
    "svchost",
    "fontdrvhost",
    "dwm",
    "sihost",
    "taskhostw",
    "ctfmon",
    "conhost",
    "openconsole",
    "runtimebroker",
    "dllhost",
    "searchhost",
    "searchapp",
    "searchui",
    "searchindexer",
    "searchprotocolhost",
    "searchfilterhost",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "textinputhost",
    "applicationframehost",
    "securityhealthsystray",
    "securityhealthservice",
    "smartscreen",
    "audiodg",
    "spoolsv",
    "wudfhost",
    "msmpeng",
    "nissrv",
    "lockapp",
    "useroobebroker",
    "backgroundtaskhost",
    "wmiprvse",
    "dashost",
    "unsecapp",
    "systemd",
    "dbus-daemon",
    "dbus-broker",
    "dbus-broker-launch",
    "pipewire",
    "pipewire-pulse",
    "wireplumber",
    "pulseaudio",
    "gnome-session-binary",
    "gnome-keyring-daemon",
    "xwayland",
    "xorg",
    "xdg-desktop-portal",
    "xdg-document-portal",
    "xdg-permission-store",
    "ssh-agent",
    "gpg-agent",
    "rtkit-daemon",
];

/// Names that start so are the system's too (Linux session helpers).
const SYSTEM_PREFIXES: &[&str] = &["gvfs", "at-spi", "xdg-desktop-portal-", "ibus-", "gsd-", "evolution-", "tracker-miner"];

/// The desktop's shell, shown only when asked.
const SHELLS: &[&str] = &[
    "explorer",
    "gnome-shell",
    "plasmashell",
    "kwin_x11",
    "kwin_wayland",
    "xfce4-panel",
    "xfdesktop",
    "xfwm4",
    "cinnamon",
    "mutter",
    "budgie-panel",
    "mate-panel",
];

/// `name` without `.exe`, in lower case.
pub fn stem(name: &str) -> String {
    let lower = name.to_lowercase();
    lower.strip_suffix(".exe").map(str::to_string).unwrap_or(lower)
}

/// Whether a process is shown at all.
pub fn shown(p: &Proc, f: &Filter) -> bool {
    let name = stem(&p.name);
    if p.id == f.me || p.id <= 4 || f.service_pids.contains(&p.id) {
        return false;
    }
    // Another user's, or another session's: only as administrator.
    if !f.admin && (!p.this_session || p.mine == Some(false)) {
        return false;
    }
    if SYSTEM.contains(&name.as_str()) || SYSTEM_PREFIXES.iter().any(|s| name.starts_with(s)) {
        return false;
    }
    if SHELLS.contains(&name.as_str()) && !f.show_shell {
        return false;
    }
    if security(&p.name, &p.path, None) {
        return false;
    }
    // A program of Windows that is not this user's: the system's.
    if p.mine != Some(true) && in_windows(&p.path, &f.windir) {
        return false;
    }
    true
}

fn lower(path: &Path) -> String {
    path.display().to_string().to_lowercase()
}

fn in_windows(path: &Path, windir: &str) -> bool {
    !windir.is_empty() && lower(path).starts_with(&format!("{windir}{}", std::path::MAIN_SEPARATOR))
}

/// Folders that hold the programs of many: a program there is not one of
/// another's helpers just because it sits beside it.
fn shared_dir(dir: &Path, windir: &str) -> bool {
    let d = lower(dir);
    let d = d.trim_end_matches(['\\', '/']);
    (!windir.is_empty() && (d == windir || d.starts_with(&format!("{windir}{}", std::path::MAIN_SEPARATOR))))
        || ["/bin", "/sbin", "/usr/bin", "/usr/sbin", "/usr/local/bin", "/usr/libexec", "/usr/lib", "/snap/bin", "/app/bin"].contains(&d)
        || d.ends_with("\\scoop\\shims")
}

/// Whether `child` is one of `parent`'s own processes: the same program, or
/// one in the parent's folder or below it (a browser's crash handler).
pub fn belongs(child: &Proc, parent: &Proc, windir: &str) -> bool {
    if lower(&child.path) == lower(&parent.path) {
        return true;
    }
    let Some(dir) = parent.path.parent() else { return false };
    if shared_dir(dir, windir) {
        return false;
    }
    let prefix = lower(dir);
    let c = lower(&child.path);
    c.len() > prefix.len() && c.starts_with(&prefix) && matches!(c.as_bytes()[prefix.len()], b'\\' | b'/')
}

/// One program and its processes: one row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The main executable's path in lower case: the same program on every refresh.
    pub key: String,
    pub path: PathBuf,
    /// The executable's file name.
    pub exe: String,
    pub category: Category,
    /// Its processes, the first ones those started from outside it.
    pub procs: Vec<Proc>,
    /// rpause cannot pause it without administrator rights: shown, but it
    /// cannot be ticked.
    pub locked: bool,
    /// A service of Windows, not a program.
    pub service: Option<Svc>,
}

/// A service of Windows, as rpause lists it (one row each).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Svc {
    /// Its name, as the control manager knows it.
    pub name: String,
    pub display: String,
    /// It is paused (else running).
    pub paused: bool,
    pub can_pause: bool,
    /// It runs in a process of its own (not a `svchost` shared with others).
    pub own_process: bool,
    pub pid: u32,
    pub path: PathBuf,
    pub company: Option<String>,
}

/// Services of Windows that are listed, as they can be stopped for a while
/// without harm: search, printing, updates, telemetry, Xbox, and the like.
/// Every other service of Microsoft is left out.
const SAFE_SERVICES: &[&str] = &[
    "wsearch",
    "spooler",
    "wuauserv",
    "bits",
    "sysmain",
    "diagtrack",
    "dmwappushservice",
    "wersvc",
    "pcasvc",
    "stisvc",
    "trkwks",
    "ssdpsrv",
    "upnphost",
    "fax",
    "mapsbroker",
    "lfsvc",
    "retaildemo",
    "wisvc",
    "xblauthmanager",
    "xblgamesave",
    "xboxnetapisvc",
    "xboxgipsvc",
    "wmpnetworksvc",
    "remoteregistry",
    "cscservice",
    "wpcmonsvc",
    "phonesvc",
    "icssvc",
    "clicktorunsvc",
    "edgeupdate",
    "edgeupdatem",
    "microsoftedgeelevationservice",
];

/// Whether a program belongs to Microsoft: by the company it names; with no
/// company, by being in the Windows folder (or by having no file at all).
pub fn microsoft(company: Option<&str>, path: &Path, windir: &str) -> bool {
    match company.map(str::trim).filter(|c| !c.is_empty()) {
        Some(c) => c.to_lowercase().contains("microsoft"),
        None => path.as_os_str().is_empty() || in_windows(path, windir),
    }
}

/// Whether a service is listed: one that takes a stop, of another company
/// (or one of the [`SAFE_SERVICES`] of Windows), and never security software.
pub fn service_shown(s: &Svc, windir: &str) -> bool {
    let name = s.name.to_lowercase();
    if security(&s.name, &s.path, s.company.as_deref()) {
        return false;
    }
    SAFE_SERVICES.contains(&name.as_str()) || !microsoft(s.company.as_deref(), &s.path, windir)
}

/// The services listed, one row each, with the process of those that run in
/// their own. Without administrator rights they cannot be changed: locked.
pub fn service_groups(svcs: &[Svc], procs: &[Proc], f: &Filter) -> Vec<Group> {
    let mut out: Vec<Group> = svcs
        .iter()
        .filter(|s| service_shown(s, &f.windir))
        .map(|s| Group {
            key: format!("service:{}", s.name.to_lowercase()),
            path: s.path.clone(),
            exe: s.path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            category: Category::Services,
            procs: procs.iter().filter(|p| s.own_process && p.id == s.pid).cloned().collect(),
            locked: !f.admin,
            service: Some(s.clone()),
        })
        .collect();
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

impl Group {
    pub fn ids(&self) -> Vec<u32> {
        self.procs.iter().map(|p| p.id).collect()
    }

    /// The processes not started by another of its own: what is started again.
    pub fn roots(&self) -> Vec<&Proc> {
        let ids = self.ids();
        self.procs.iter().filter(|p| !ids.contains(&p.parent)).collect()
    }

    pub fn memory(&self) -> u64 {
        self.procs.iter().map(|p| p.memory).sum()
    }

    pub fn window(&self) -> bool {
        self.procs.iter().any(|p| p.window)
    }

    /// One of its processes runs with administrator rights (or rpause cannot
    /// tell).
    pub fn elevated(&self) -> bool {
        self.procs.iter().any(|p| p.elevated)
    }

    /// Shown without "Show background programs": it has a window, or is of
    /// a known kind, and is not another user's or the system's.
    pub fn foreground(&self) -> bool {
        (self.window() || self.category != Category::Other) && (self.service.is_some() || self.procs.iter().any(|p| p.mine != Some(false)))
    }
}

/// The processes shown, gathered by program: each process goes with the
/// process at the top of the chain of its parents that it [`belongs`] to.
/// Programs come in the order of their keys.
pub fn group(procs: &[Proc], f: &Filter) -> Vec<Group> {
    let shown: Vec<&Proc> = procs.iter().filter(|p| shown(p, f)).collect();
    let by_id: HashMap<u32, &Proc> = shown.iter().map(|p| (p.id, *p)).collect();
    let mut groups: HashMap<String, Group> = HashMap::new();
    for &p in &shown {
        let mut top = p;
        // Up the parents (a few hundred at most: a cycle of reused ids ends it).
        for _ in 0..256 {
            match by_id.get(&top.parent) {
                Some(&up) if up.id != top.id && belongs(top, up, &f.windir) => top = up,
                _ => break,
            }
        }
        let key = lower(&top.path);
        let g = groups.entry(key.clone()).or_insert_with(|| Group {
            key,
            path: top.path.clone(),
            exe: top.name.clone(),
            category: Category::of(&top.name),
            procs: Vec::new(),
            locked: false,
            service: None,
        });
        g.procs.push(p.clone());
    }
    let mut out: Vec<Group> = groups.into_values().collect();
    for g in &mut out {
        // The roots first, then by id: the order they are shown in.
        let ids = g.ids();
        g.procs.sort_by_key(|p| (ids.contains(&p.parent), p.id));
        g.locked = !f.admin && g.elevated();
    }
    out.sort_by(|a, b| a.key.cmp(&b.key));
    out
}

/// A program to start again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Again {
    pub launch: Launch,
    /// The process that had started it: its parent again, if still there.
    pub parent: u32,
    /// The program (its key) that had started it, when that program was
    /// paused with it: started again together, it starts this one itself.
    pub by: Option<String>,
    /// Whose rights it ran with: it is started again with the same.
    pub rights: Rights,
}

/// The rights a program ran with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rights {
    /// The user's, not elevated: started again so, never as administrator.
    #[default]
    User,
    /// The user's, as administrator: started again elevated (rpause must be).
    Admin,
    /// Another user's or the system's: started again only by the program
    /// that had started it, which gives it its rights.
    Other,
}

impl Rights {
    pub fn of(p: &Proc) -> Rights {
        match (p.mine, p.elevated) {
            (Some(true), false) => Rights::User,
            (Some(true), true) => Rights::Admin,
            _ => Rights::Other,
        }
    }
}

/// What to start again of `g`: each of its roots once for each command
/// line. `paused` are the programs paused at the same time (their keys and
/// processes).
pub fn agains(g: &Group, launches: &dyn Fn(u32) -> Option<Launch>, paused: &[(String, Vec<u32>)]) -> Vec<Again> {
    let mut out: Vec<Again> = Vec::new();
    for p in g.roots() {
        let Some(launch) = launches(p.id) else { continue };
        if out.iter().any(|a| a.launch.command_line == launch.command_line) {
            continue;
        }
        let by = paused.iter().find(|(key, ids)| *key != g.key && ids.contains(&p.parent)).map(|(k, _)| k.clone());
        out.push(Again { launch, parent: p.parent, by, rights: Rights::of(p) });
    }
    out
}

/// What to start of `agains` when the programs `restarting` (keys) start
/// again together: not those another of them starts itself.
pub fn to_start<'a>(agains: &'a [Again], restarting: &HashSet<String>) -> Vec<&'a Again> {
    agains.iter().filter(|a| a.by.as_ref().is_none_or(|k| !restarting.contains(k))).collect()
}

/// Whether some of the processes a program had when it was paused still run
/// in `g` (same id, started at the same time): it has not ended yet.
pub fn still_closing(p: &crate::state::Paused, g: &Group) -> bool {
    g.procs.iter().any(|q| p.pids.contains(&(q.id, q.started)))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A path of the tests, written as on Windows, as this system writes it:
    /// on Linux `C:\a\b` is `/c/a/b`.
    pub fn native(s: &str) -> String {
        if cfg!(windows) {
            return s.to_string();
        }
        let b = s.as_bytes();
        let s = if b.len() > 1 && b[1] == b':' { format!("/{}{}", s[..1].to_lowercase(), &s[2..]) } else { s.to_string() };
        s.replace('\\', "/")
    }

    pub fn proc(id: u32, parent: u32, path: &str, window: bool) -> Proc {
        let path = PathBuf::from(native(path));
        Proc {
            id,
            parent,
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            path,
            window,
            mine: Some(true),
            elevated: false,
            this_session: true,
            memory: 1000 * id as u64,
            started: Some(id as u64),
        }
    }

    pub fn filter() -> Filter {
        Filter { me: 99, shell: 2, show_shell: false, windir: native(r"c:\windows"), admin: false, service_pids: HashSet::new() }
    }

    const CHROME: &str = r"C:\Program Files\Google\Chrome\Application\chrome.exe";

    /// A desktop: Explorer (2) started Chrome (10) with its helpers and
    /// crash handler, Windows Terminal (20) with PowerShell (21) and its
    /// console host, a tool of the user's, and processes of the system.
    pub fn desktop() -> Vec<Proc> {
        vec![
            proc(2, 1, r"C:\Windows\explorer.exe", true),
            proc(10, 2, CHROME, true),
            proc(11, 10, CHROME, false),
            proc(12, 10, CHROME, false),
            proc(13, 10, r"C:\Program Files\Google\Chrome\Application\131.0\chrome_crashpad_handler.exe", false),
            proc(20, 2, r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.21\WindowsTerminal.exe", true),
            proc(21, 20, r"C:\Program Files\PowerShell\7\pwsh.exe", false),
            proc(22, 21, r"C:\Windows\System32\conhost.exe", false),
            proc(30, 2, r"C:\Users\me\tools\mytool.exe", false),
            proc(31, 2, r"C:\Users\me\tools\window.exe", true),
            Proc { mine: None, ..proc(40, 1, r"C:\Windows\System32\csrss.exe", false) },
            Proc { mine: None, ..proc(41, 1, r"C:\Windows\System32\wbem\WmiPrvSE.exe", false) },
            Proc { mine: None, elevated: true, ..proc(50, 2, r"C:\Tools\admin-tool.exe", true) },
            Proc { mine: Some(false), ..proc(60, 1, r"C:\Program Files\Other\app.exe", true) },
            Proc { this_session: false, ..proc(61, 1, r"C:\Program Files\Other\session.exe", true) },
            proc(99, 2, r"C:\Users\me\rpause.exe", true),
        ]
    }

    #[test]
    fn what_is_shown() {
        let f = filter();
        let names: Vec<u32> = desktop().iter().filter(|p| shown(p, &f)).map(|p| p.id).collect();
        // Not Explorer, the console host, the system's, another user's or
        // session's, nor rpause; the elevated tool is shown (not tickable).
        assert_eq!(names, [10, 11, 12, 13, 20, 21, 30, 31, 50]);
        let f = Filter { show_shell: true, ..filter() };
        // (Process ids up to 4 are the system's, whatever their name.)
        let explorer = proc(1234, 1, r"C:\Windows\explorer.exe", true);
        assert!(shown(&explorer, &f));
        assert!(!shown(&explorer, &filter()));
        // As administrator: also other users' and sessions', never the
        // system's in the Windows folder, nor a service's process.
        let f = Filter { admin: true, service_pids: [31].into(), ..filter() };
        let names: Vec<u32> = desktop().iter().filter(|p| shown(p, &f)).map(|p| p.id).collect();
        assert_eq!(names, [10, 11, 12, 13, 20, 21, 30, 50, 60, 61]);
    }

    #[test]
    fn security_software_is_never_shown() {
        let f = Filter { admin: true, ..filter() };
        for path in [
            r"C:\Program Files\Bitdefender\Bitdefender Security\bdagent.exe",
            r"C:\ProgramData\Microsoft\Windows Defender\Platform\4.18\MsMpEng.exe",
            r"C:\Program Files\Malwarebytes\Anti-Malware\mbamtray.exe",
            r"C:\Program Files (x86)\Kaspersky Lab\avp.exe",
        ] {
            assert!(!shown(&proc(500, 2, path, true), &f), "{path}");
        }
        assert!(security("x.exe", Path::new("/opt/x"), Some("ESET, spol. s r.o.")));
        assert!(security("x.exe", Path::new("/opt/x"), Some("NortonLifeLock Inc.")));
        assert!(!security("chrome.exe", Path::new(CHROME), Some("Google LLC")));
        // A word that only starts like one is not one.
        assert!(!security("avgle.exe", Path::new("/opt/avgle/avgle"), Some("Esetter Ltd")));
    }

    #[test]
    fn the_rights_to_start_again_with() {
        let p = proc(10, 2, CHROME, true);
        assert_eq!(Rights::of(&p), Rights::User);
        assert_eq!(Rights::of(&Proc { elevated: true, ..p.clone() }), Rights::Admin);
        assert_eq!(Rights::of(&Proc { mine: Some(false), ..p.clone() }), Rights::Other);
        assert_eq!(Rights::of(&Proc { mine: None, elevated: true, ..p }), Rights::Other);
    }

    #[test]
    fn which_services_are_listed() {
        let w = &native(r"c:\windows");
        let svc = |name: &str, path: &str, company: Option<&str>| Svc {
            name: name.into(),
            display: name.into(),
            paused: false,
            can_pause: false,
            own_process: true,
            pid: 7,
            path: PathBuf::from(native(path)),
            company: company.map(Into::into),
        };
        let ms = Some("Microsoft Corporation");
        assert!(service_shown(&svc("AcmeSvc", r"C:\Program Files\Acme\svc.exe", Some("Acme")), w));
        // No company: by where it is.
        assert!(service_shown(&svc("Tool", r"C:\Tools\svc.exe", None), w));
        assert!(!service_shown(&svc("Odd", r"C:\Windows\System32\odd.exe", None), w));
        // Microsoft's: only the safe ones.
        assert!(service_shown(&svc("Spooler", r"C:\Windows\System32\spoolsv.exe", ms), w));
        assert!(service_shown(&svc("wuauserv", r"C:\Windows\system32\svchost.exe", ms), w));
        assert!(!service_shown(&svc("Dhcp", r"C:\Windows\system32\svchost.exe", ms), w));
        assert!(!service_shown(&svc("WinDefend", r"C:\ProgramData\Microsoft\Windows Defender\MsMpEng.exe", ms), w));
        // Microsoft's outside Windows (Office, Edge…): not unless safe.
        assert!(!service_shown(&svc("SomeMsSvc", r"C:\Program Files\Microsoft\x.exe", ms), w));
        assert!(service_shown(
            &svc("ClickToRunSvc", r"C:\Program Files\Common Files\Microsoft Shared\ClickToRun\OfficeClickToRun.exe", ms),
            w
        ));
        // Security software, whoever made it.
        assert!(!service_shown(&svc("VSSERV", r"C:\Program Files\Bitdefender\vsserv.exe", Some("Bitdefender")), w));
        // One row each, its process only when it is its own.
        let f = Filter { admin: true, ..filter() };
        let shared = Svc { own_process: false, ..svc("AcmeShared", r"C:\Acme\host.exe", Some("Acme")) };
        let groups =
            service_groups(&[svc("AcmeSvc", r"C:\Acme\svc.exe", Some("Acme")), shared], &[proc(7, 1, r"C:\Acme\svc.exe", false)], &f);
        assert_eq!(
            groups.iter().map(|g| (g.key.as_str(), g.procs.len(), g.locked)).collect::<Vec<_>>(),
            [("service:acmeshared", 0, false), ("service:acmesvc", 1, false)]
        );
        assert!(service_groups(&[svc("AcmeSvc", r"C:\Acme\svc.exe", Some("Acme"))], &[], &filter())[0].locked);
    }

    #[test]
    fn processes_gathered_by_program() {
        let groups = group(&desktop(), &filter());
        let show: Vec<(String, Vec<u32>)> = groups.iter().map(|g| (g.exe.clone(), g.ids())).collect();
        assert_eq!(
            show,
            [
                ("chrome.exe".to_string(), vec![10, 11, 12, 13]),
                ("pwsh.exe".to_string(), vec![21]),
                ("WindowsTerminal.exe".to_string(), vec![20]),
                ("admin-tool.exe".to_string(), vec![50]),
                ("mytool.exe".to_string(), vec![30]),
                ("window.exe".to_string(), vec![31]),
            ]
        );
        let chrome = &groups[0];
        assert_eq!(chrome.category, Category::Browsers);
        assert_eq!(chrome.roots().iter().map(|p| p.id).collect::<Vec<_>>(), [10]);
        assert_eq!(chrome.memory(), 46_000);
        assert!(chrome.foreground() && chrome.window());
        // A tool without a window, of no known kind, is in the background.
        assert!(!groups[4].foreground());
        assert!(groups[3].elevated() && !chrome.elevated());
    }

    /// Programs in Windows' folders or in /usr/bin are not each other's
    /// helpers because they sit side by side.
    #[test]
    fn shared_folders_do_not_join_programs() {
        let w = &native(r"c:\windows");
        let cmd = proc(1, 0, r"C:\Windows\System32\cmd.exe", false);
        let notepad = proc(2, 1, r"C:\Windows\System32\notepad.exe", true);
        assert!(!belongs(&notepad, &cmd, w));
        let bash = proc(1, 0, "/usr/bin/bash", false);
        let vim = proc(2, 1, "/usr/bin/vim", false);
        assert!(!belongs(&vim, &bash, ""));
        let ff = proc(1, 0, "/usr/lib/firefox/firefox", true);
        let helper = proc(2, 1, "/usr/lib/firefox/crashreporter", false);
        assert!(belongs(&helper, &ff, ""));
        // A folder whose name only starts the same is another.
        let a = proc(1, 0, r"C:\Apps\Tool\tool.exe", true);
        let b = proc(2, 1, r"C:\Apps\Tool2\other.exe", true);
        assert!(!belongs(&b, &a, w));
    }

    fn launch(line: &str) -> Launch {
        Launch { command_line: line.into(), dir: Some(PathBuf::from(native(r"C:\work"))) }
    }

    #[test]
    fn what_starts_again() {
        let groups = group(&desktop(), &filter());
        let (chrome, pwsh, terminal) = (&groups[0], &groups[1], &groups[2]);
        let launches = |id: u32| match id {
            10 => Some(launch(r#""C:\…\chrome.exe" --profile-directory=Default"#)),
            20 => Some(launch("wt.exe")),
            21 => Some(launch("pwsh.exe -NoLogo")),
            _ => Some(launch("helper")),
        };
        let paused = vec![(chrome.key.clone(), chrome.ids()), (terminal.key.clone(), terminal.ids()), (pwsh.key.clone(), pwsh.ids())];
        let a = agains(chrome, &launches, &paused);
        assert_eq!(a, [Again { launch: launches(10).unwrap(), parent: 2, by: None, rights: Rights::User }]);
        // PowerShell was started by the terminal paused with it.
        let p = agains(pwsh, &launches, &paused);
        assert_eq!(p[0].by.as_deref(), Some(terminal.key.as_str()));
        // With the terminal, the terminal starts it; alone, it starts itself.
        let both: HashSet<String> = [terminal.key.clone(), pwsh.key.clone()].into();
        assert!(to_start(&p, &both).is_empty());
        let alone: HashSet<String> = [pwsh.key.clone()].into();
        assert_eq!(to_start(&p, &alone).len(), 1);
        // Paused alone, PowerShell has no program of its own that started it.
        let p = agains(pwsh, &launches, &[(pwsh.key.clone(), pwsh.ids())]);
        assert_eq!(p[0].by, None);
    }

    #[test]
    fn the_same_command_line_starts_once() {
        let procs = [proc(10, 2, CHROME, true), proc(11, 3, CHROME, true), proc(12, 4, CHROME, true)];
        let groups = group(&procs, &filter());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].roots().len(), 3);
        let launches = |id: u32| Some(launch(if id == 12 { "chrome.exe --app=x" } else { "chrome.exe" }));
        let a = agains(&groups[0], &launches, &[]);
        assert_eq!(a.iter().map(|a| a.launch.command_line.as_str()).collect::<Vec<_>>(), ["chrome.exe", "chrome.exe --app=x"]);
        // A process whose command line cannot be read is not started again.
        assert!(agains(&groups[0], &|_| None, &[]).is_empty());
    }
}
