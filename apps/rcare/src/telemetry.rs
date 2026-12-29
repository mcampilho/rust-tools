//! What Windows sends to Microsoft or keeps for its AI, and can be told not
//! to: diagnostic data beyond the required, the advertising ID, the activity
//! history, Copilot, Recall… Only settings Microsoft documents (its policies,
//! and one of the user's own settings). Turning one off writes numbers in the
//! registry; what was there is noted in a copy first, and turning it on puts
//! exactly that back. Nothing is uninstalled and no service or task is touched.

use std::path::Path;

/// One number in the registry that turns an option off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Under `HKEY_LOCAL_MACHINE`; otherwise the user's.
    pub machine: bool,
    pub key: &'static str,
    pub name: &'static str,
    pub off: u32,
}

const fn machine(key: &'static str, name: &'static str, off: u32) -> Entry {
    Entry { machine: true, key, name, off }
}

const fn user(key: &'static str, name: &'static str, off: u32) -> Entry {
    Entry { machine: false, key, name, off }
}

/// An option of the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opt {
    /// Stable name, written in the copy.
    pub id: &'static str,
    /// Its name and what turning it off does (translation keys).
    pub label: &'static str,
    pub about: &'static str,
    /// All of these at once turn it off.
    pub entries: &'static [Entry],
    /// The first build of Windows that has it.
    pub min_build: u32,
    /// What the question adds: something that cannot be undone.
    pub warning: Option<&'static str>,
}

impl Opt {
    /// Whether changing it needs administrator rights: the machine's keys, and the policies of the user.
    pub fn needs_admin(&self) -> bool {
        self.entries.iter().any(|e| e.machine || e.key.to_ascii_lowercase().starts_with("software\\policies\\"))
    }
}

const COLLECTION: &str = "Software\\Policies\\Microsoft\\Windows\\DataCollection";
const SYSTEM: &str = "Software\\Policies\\Microsoft\\Windows\\System";
const TYPING: &str = "Software\\Microsoft\\InputPersonalization";

pub const OPTIONS: &[Opt] = &[
    Opt {
        id: "diagnostics",
        label: "Optional diagnostic data",
        about: "Windows sends Microsoft only the diagnostic data it calls required. Home and Pro have no way to send none.",
        entries: &[machine(COLLECTION, "AllowTelemetry", 1)],
        min_build: 0,
        warning: None,
    },
    Opt {
        id: "feedback",
        label: "Feedback requests",
        about: "Windows no longer asks what you think of it.",
        entries: &[machine(COLLECTION, "DoNotShowFeedbackNotifications", 1)],
        min_build: 0,
        warning: None,
    },
    Opt {
        id: "advertising",
        label: "Advertising ID",
        about: "Apps no longer get a number that identifies you for advertising.",
        entries: &[machine("Software\\Policies\\Microsoft\\Windows\\AdvertisingInfo", "DisabledByGroupPolicy", 1)],
        min_build: 0,
        warning: None,
    },
    Opt {
        id: "activity",
        label: "Activity history",
        about: "Windows no longer keeps or sends the list of the apps, files and sites you open.",
        entries: &[
            machine(SYSTEM, "EnableActivityFeed", 0),
            machine(SYSTEM, "PublishUserActivities", 0),
            machine(SYSTEM, "UploadUserActivities", 0),
        ],
        min_build: 0,
        warning: None,
    },
    Opt {
        id: "tailored",
        label: "Tailored experiences",
        about: "The diagnostic data is not used to choose tips, ads and recommendations for you.",
        entries: &[user("Software\\Policies\\Microsoft\\Windows\\CloudContent", "DisableTailoredExperiencesWithDiagnosticData", 1)],
        min_build: 0,
        warning: None,
    },
    Opt {
        id: "typing",
        label: "Learning from typing and ink",
        about: "Windows no longer learns your words from what you type and write by hand.",
        entries: &[user(TYPING, "RestrictImplicitTextCollection", 1), user(TYPING, "RestrictImplicitInkCollection", 1)],
        min_build: 0,
        warning: None,
    },
    Opt {
        id: "copilot",
        label: "Windows Copilot",
        about:
            "Turns off the Copilot built into Windows and its taskbar button. The newer Copilot is an app of its own: see Uninstall Apps.",
        entries: &[user("Software\\Policies\\Microsoft\\Windows\\WindowsCopilot", "TurnOffWindowsCopilot", 1)],
        min_build: 19044,
        warning: None,
    },
    Opt {
        id: "recall",
        label: "Recall snapshots",
        about: "Windows does not keep pictures of the screen for Recall (Copilot+ PCs, Windows 11 24H2 and later).",
        entries: &[machine("Software\\Policies\\Microsoft\\Windows\\WindowsAI", "DisableAIDataAnalysis", 1)],
        min_build: 26100,
        warning: Some("Windows deletes the snapshots Recall has already kept: turning it on again does not bring them back."),
    },
];

/// The numbers now in the registry, one for each entry (None: not there).
pub type Values = Vec<Option<u32>>;

/// Whether these numbers turn the option off: all of them do. (Diagnostic data at 0, an Enterprise level, is less still.)
pub fn is_off(opt: &Opt, values: &[Option<u32>]) -> bool {
    values.len() == opt.entries.len()
        && opt.entries.iter().zip(values).all(|(e, v)| *v == Some(e.off) || (e.name == "AllowTelemetry" && *v == Some(0)))
}

/// An option as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub opt: &'static Opt,
    /// Nothing here forbids it (Windows' own Settings may still have it off).
    pub on: bool,
    /// This Windows has it.
    pub here: bool,
}

pub fn items(build: u32, read: impl Fn(&Entry) -> Option<u32>) -> Vec<Item> {
    OPTIONS
        .iter()
        .map(|opt| {
            let values: Values = opt.entries.iter().map(&read).collect();
            Item { opt, on: !is_off(opt, &values), here: build >= opt.min_build }
        })
        .collect()
}

// ------------------------------------------------------------ the copy

/// The copy: for each option rcare turned off, the numbers that were there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Copy {
    pub items: Vec<(String, Values)>,
}

impl Copy {
    pub const FILE: &'static str = "telemetry.txt";

    /// One line each: the option, a tab, its numbers in order (`-`: not there). Other lines are left out.
    pub fn parse(text: &str) -> Copy {
        let items = text
            .lines()
            .filter_map(|l| {
                let (id, rest) = l.split_once('\t')?;
                let opt = OPTIONS.iter().find(|o| o.id == id)?;
                let values: Option<Values> =
                    rest.split_whitespace().map(|w| if w == "-" { Some(None) } else { w.parse().ok().map(Some) }).collect();
                values.filter(|v| v.len() == opt.entries.len()).map(|v| (id.to_string(), v))
            })
            .collect();
        Copy { items }
    }

    pub fn text(&self) -> String {
        let mut s = String::from("# rcare: options of Telemetry and AI turned off, and the registry's numbers before (-: not there)\n");
        for (id, values) in &self.items {
            let v: Vec<String> = values.iter().map(|v| v.map_or("-".into(), |n| n.to_string())).collect();
            s.push_str(&format!("{id}\t{}\n", v.join(" ")));
        }
        s
    }

    pub fn get(&self, id: &str) -> Option<&Values> {
        self.items.iter().find(|(n, _)| n == id).map(|(_, v)| v)
    }

    /// Notes the numbers of an option that is on, in place of older ones.
    pub fn remember(&mut self, id: &str, values: Values) {
        self.forget(id);
        self.items.push((id.to_string(), values));
    }

    pub fn forget(&mut self, id: &str) {
        self.items.retain(|(n, _)| n != id);
    }

    pub fn load(dir: &Path) -> Copy {
        std::fs::read_to_string(dir.join(Self::FILE)).map(|t| Copy::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(Self::FILE), self.text())
    }
}

// ------------------------------------------------------------ changing

/// Where the numbers are: the registry, or a stand-in in the tests.
pub trait Store {
    /// Err: there is something there that is not a number.
    fn get(&self, e: &Entry) -> Result<Option<u32>, String>;
    /// None takes the number away.
    fn put(&mut self, e: &Entry, v: Option<u32>) -> Result<(), String>;
}

/// Turns an option off (its numbers go to the copy first) or on (they come
/// back; without a copy, Windows' default: no number). When one cannot be
/// written, those already written are put back.
pub fn set(opt: &Opt, on: bool, store: &mut dyn Store, dir: &Path) -> Result<(), String> {
    let now = opt.entries.iter().map(|e| store.get(e)).collect::<Result<Values, _>>()?;
    let mut copy = Copy::load(dir);
    let to: Values = if on {
        copy.get(opt.id).cloned().filter(|v| !is_off(opt, v)).unwrap_or_else(|| vec![None; opt.entries.len()])
    } else {
        if !is_off(opt, &now) {
            copy.remember(opt.id, now.clone());
            copy.save(dir).map_err(|e| crate::i18n::tf("Could not keep a copy: {}", &[&e.to_string()]))?;
        }
        opt.entries.iter().map(|e| Some(e.off)).collect()
    };
    for (i, (e, v)) in opt.entries.iter().zip(&to).enumerate() {
        if let Err(why) = store.put(e, *v) {
            for (e, v) in opt.entries.iter().zip(&now).take(i) {
                let _ = store.put(e, *v);
            }
            return Err(why);
        }
    }
    if on {
        copy.forget(opt.id);
        // The numbers are back already: an old line left in the copy does no harm.
        let _ = copy.save(dir);
    }
    Ok(())
}

/// The registry of this computer, and of the user of the desktop: rcare may
/// run as another account (the administrator Windows asked for).
#[cfg(windows)]
pub struct Registry {
    /// That user's key under `HKEY_USERS`, when it is not this process's user.
    other: Option<String>,
}

#[cfg(windows)]
impl Registry {
    pub fn new() -> Registry {
        let me = rt_sys::win::user_sid();
        let desktop = rt_sys::win::session_user().and_then(|n| rt_sys::win::sid_of(&n));
        Registry { other: desktop.filter(|d| me.as_ref().is_some_and(|m| m != d)) }
    }

    fn place(&self, e: &Entry) -> (rt_sys::win::reg::Root, String) {
        use rt_sys::win::reg::Root;
        match &self.other {
            _ if e.machine => (Root::LocalMachine, e.key.to_string()),
            Some(sid) => (Root::Users, format!("{sid}\\{}", e.key)),
            None => (Root::CurrentUser, e.key.to_string()),
        }
    }
}

#[cfg(windows)]
impl Default for Registry {
    fn default() -> Self {
        Registry::new()
    }
}

#[cfg(windows)]
impl Store for Registry {
    fn get(&self, e: &Entry) -> Result<Option<u32>, String> {
        use rt_sys::win::reg::{Key, Value, View};
        let (root, key) = self.place(e);
        match Key::open(root, &key, View::Bits64).and_then(|k| k.value(e.name)) {
            None => Ok(None),
            Some(Value::Dword(v)) => Ok(Some(v)),
            Some(other) => Err(format!("{}: {}", e.name, other.text())),
        }
    }

    fn put(&mut self, e: &Entry, v: Option<u32>) -> Result<(), String> {
        use rt_sys::win::reg::Root;
        use windows_sys::Win32::System::Registry::{
            RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, HKEY_USERS, REG_DWORD,
        };
        let (root, key) = self.place(e);
        let root = match root {
            Root::LocalMachine => HKEY_LOCAL_MACHINE,
            Root::CurrentUser => HKEY_CURRENT_USER,
            Root::Users => HKEY_USERS,
        };
        let k: Vec<u16> = key.encode_utf16().chain([0]).collect();
        let n: Vec<u16> = e.name.encode_utf16().chain([0]).collect();
        let rc = match v {
            // SAFETY: NUL-terminated key and name; the data is a DWORD of 4 bytes.
            Some(v) => unsafe { RegSetKeyValueW(root, k.as_ptr(), n.as_ptr(), REG_DWORD, (&v as *const u32).cast(), 4) },
            // SAFETY: NUL-terminated key and value names.
            None => match unsafe { RegDeleteKeyValueW(root, k.as_ptr(), n.as_ptr()) } {
                2 => 0, // It was not there.
                rc => rc,
            },
        };
        if rc == 0 {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(rc as i32).to_string())
        }
    }
}

/// The options as they are on this computer.
#[cfg(windows)]
pub fn read() -> Vec<Item> {
    use rt_sys::win::reg::{Key, Root, View};
    let build = Key::open(Root::LocalMachine, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", View::Bits64)
        .and_then(|k| k.number("CurrentBuildNumber"))
        .unwrap_or(0) as u32;
    let reg = Registry::new();
    items(build, |e| reg.get(e).ok().flatten())
}

#[cfg(not(windows))]
pub fn read() -> Vec<Item> {
    Vec::new()
}

/// Turns an option of this computer off or on.
#[cfg(windows)]
pub fn set_here(opt: &Opt, on: bool, dir: &Path) -> Result<(), String> {
    set(opt, on, &mut Registry::new(), dir)
}

#[cfg(not(windows))]
pub fn set_here(_opt: &Opt, _on: bool, _dir: &Path) -> Result<(), String> {
    Err("Windows only".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Fake {
        values: HashMap<&'static str, u32>,
        /// Writing this one fails.
        locked: Option<&'static str>,
    }

    impl Store for Fake {
        fn get(&self, e: &Entry) -> Result<Option<u32>, String> {
            Ok(self.values.get(e.name).copied())
        }
        fn put(&mut self, e: &Entry, v: Option<u32>) -> Result<(), String> {
            if self.locked == Some(e.name) {
                return Err("locked".into());
            }
            match v {
                Some(v) => self.values.insert(e.name, v),
                None => self.values.remove(e.name),
            };
            Ok(())
        }
    }

    fn opt(id: &str) -> &'static Opt {
        OPTIONS.iter().find(|o| o.id == id).expect("the option")
    }

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rcare-telemetry-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn options_are_whole() {
        for (i, o) in OPTIONS.iter().enumerate() {
            assert!(!o.entries.is_empty());
            assert!(OPTIONS.iter().skip(i + 1).all(|p| p.id != o.id && p.label != o.label));
            assert!(o.entries.iter().all(|e| e.key.starts_with("Software\\")));
        }
        assert!(!opt("typing").needs_admin(), "the user's own setting");
        assert!(opt("copilot").needs_admin(), "the user's policies are written by administrators only");
    }

    #[test]
    fn off_and_exactly_back() {
        let d = dir("back");
        let o = opt("activity");
        // One number was there already, two were not.
        let mut s = Fake { values: HashMap::from([("PublishUserActivities", 1), ("Another", 7)]), locked: None };
        let before = s.values.clone();
        set(o, false, &mut s, &d).unwrap();
        assert!(o.entries.iter().all(|e| s.values[e.name] == 0));
        assert_eq!(Copy::load(&d).get("activity"), Some(&vec![None, Some(1), None]));
        // Turned off again: the copy still has what was there at first.
        set(o, false, &mut s, &d).unwrap();
        assert_eq!(Copy::load(&d).get("activity"), Some(&vec![None, Some(1), None]));
        set(o, true, &mut s, &d).unwrap();
        assert_eq!(s.values, before);
        assert_eq!(Copy::load(&d).get("activity"), None);
        // Off, but not by rcare: on is Windows' default.
        let mut s = Fake { values: HashMap::from([("AllowTelemetry", 0)]), locked: None };
        assert!(is_off(opt("diagnostics"), &[Some(0)]));
        set(opt("diagnostics"), true, &mut s, &d).unwrap();
        assert!(s.values.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failure_leaves_nothing_half_done() {
        let d = dir("half");
        let mut s = Fake { values: HashMap::new(), locked: Some("UploadUserActivities") };
        assert_eq!(set(opt("activity"), false, &mut s, &d), Err("locked".into()));
        assert!(s.values.is_empty());
        // Without a copy nothing is written: here its folder is a file.
        std::fs::create_dir_all(&d).unwrap();
        let file = d.join("file");
        std::fs::write(&file, "x").unwrap();
        s.locked = None;
        assert!(set(opt("activity"), false, &mut s, &file).is_err() && s.values.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_is_on_and_here() {
        let off = |e: &Entry| (e.name == "EnableActivityFeed" || e.name == "TurnOffWindowsCopilot").then_some(e.off);
        let list = items(19045, off);
        let get = |id: &str| list.iter().find(|i| i.opt.id == id).unwrap();
        assert!(get("activity").on, "one of three is not off");
        assert!(!get("copilot").on && get("copilot").here);
        assert!(!get("recall").here, "Windows 10 has no Recall");
        assert!(items(26100, |_| None).iter().all(|i| i.here && i.on));
    }

    #[test]
    fn the_copy_as_text() {
        let mut c = Copy::default();
        c.remember("typing", vec![Some(0), None]);
        c.remember("recall", vec![None]);
        assert_eq!(Copy::parse(&c.text()), c);
        assert_eq!(Copy::parse("typing\t1\nnothing\t1\ntyping\tx y\nno tab").items, []);
    }

    /// The registry for real, on a key of the test's own.
    #[test]
    #[cfg(windows)]
    fn the_registry() {
        use windows_sys::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
        let mut r = Registry { other: None };
        let e = user("Software\\rust-tools-test-telemetry", "A", 1);
        assert_eq!(r.get(&e), Ok(None));
        r.put(&e, None).unwrap();
        r.put(&e, Some(5)).unwrap();
        assert_eq!(r.get(&e), Ok(Some(5)));
        // The same key as the desktop's user sees it.
        let other = Registry { other: rt_sys::win::user_sid() };
        assert_eq!(other.get(&e), Ok(Some(5)));
        r.put(&e, None).unwrap();
        assert_eq!(r.get(&e), Ok(None));
        let k: Vec<u16> = e.key.encode_utf16().chain([0]).collect();
        // SAFETY: a NUL-terminated name of the test's own key.
        assert_eq!(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, k.as_ptr()) }, 0);
        assert_eq!(read().len(), OPTIONS.len());
    }
}
