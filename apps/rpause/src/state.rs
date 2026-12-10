//! What was paused, kept on disk (`paused.txt` beside the settings) before
//! anything is closed: rpause can start the programs again after it was
//! closed itself, or after the computer was restarted.
//!
//! The file is text, one block per program:
//!
//! ```text
//! [paused]
//! key=c:\program files\google\chrome\application\chrome.exe
//! name=Google Chrome
//! path=C:\Program Files\Google\Chrome\Application\chrome.exe
//! category=browsers
//! mode=closed
//! when=1765400000
//! pid=1234 133780000000000000
//! again=5678→-→C:\Users\me→"C:\…\chrome.exe" --profile-directory=Default
//! ```
//!
//! `again` is the parent, the program that started it (or `-`), the
//! working folder (or `-`) and the command line, tab-separated (`→` above);
//! `again-admin` one that ran as administrator, `again-other` another
//! user's or the system's. A service has `service=<name>` and a
//! `dependent=<name>` for each service stopped with it, to start after it.
//! In every value `\` is written `\\`, a new line `\n` and a tab `\t`.

use crate::category::Category;
use crate::model::{Again, Rights};
use rt_sys::procs::Launch;
use std::path::{Path, PathBuf};

/// How a program was paused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Closed: started again from its command lines.
    Closed,
    /// Suspended: its processes are let run again.
    Suspended,
}

/// A program paused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paused {
    pub key: String,
    pub name: String,
    pub path: PathBuf,
    pub category: Category,
    pub mode: Mode,
    /// When, in seconds since 1970.
    pub when: u64,
    /// Its processes (id and when it started): those to let run again
    /// when it was suspended.
    pub pids: Vec<(u32, Option<u64>)>,
    /// What to start again when it was closed (or when its suspended
    /// processes ended meanwhile).
    pub again: Vec<Again>,
    /// A service (its name): stopped or paused through Windows, and
    /// started or resumed so.
    pub service: Option<String>,
    /// The services stopped with it because they need it, in the order they
    /// were stopped: started again after it, the other way round.
    pub dependents: Vec<String>,
}

/// The name of the file, in the settings folder.
pub const FILE: &str = "paused.txt";

fn escape(s: &str) -> String {
    s.replace('\\', r"\\").replace('\n', r"\n").replace('\t', r"\t")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

/// The records as the file holds them.
pub fn to_text(all: &[Paused]) -> String {
    let mut out = String::from("# rpause: programs paused, to start again. Written by rpause.\n");
    for p in all {
        out += "\n[paused]\n";
        out += &format!("key={}\nname={}\npath={}\n", escape(&p.key), escape(&p.name), escape(&p.path.display().to_string()));
        out += &format!("category={}\n", p.category.id());
        out += &format!("mode={}\n", if p.mode == Mode::Closed { "closed" } else { "suspended" });
        out += &format!("when={}\n", p.when);
        for (id, started) in &p.pids {
            out += &format!("pid={id} {}\n", started.map_or("-".to_string(), |s| s.to_string()));
        }
        for a in &p.again {
            let dir = a.launch.dir.as_ref().map_or("-".to_string(), |d| escape(&d.display().to_string()));
            let by = a.by.as_deref().map_or("-".to_string(), escape);
            let key = match a.rights {
                Rights::User => "again",
                Rights::Admin => "again-admin",
                Rights::Other => "again-other",
            };
            out += &format!("{key}={}\t{by}\t{dir}\t{}\n", a.parent, escape(&a.launch.command_line));
        }
        if let Some(s) = &p.service {
            out += &format!("service={}\n", escape(s));
        }
        for d in &p.dependents {
            out += &format!("dependent={}\n", escape(d));
        }
    }
    out
}

/// Reads the records; a block without a key, a path or a mode is left out.
pub fn parse(text: &str) -> Vec<Paused> {
    let mut out = Vec::new();
    let mut cur: Option<Paused> = None;
    let blank = || Paused {
        key: String::new(),
        name: String::new(),
        path: PathBuf::new(),
        category: Category::Other,
        mode: Mode::Closed,
        when: 0,
        pids: Vec::new(),
        again: Vec::new(),
        service: None,
        dependents: Vec::new(),
    };
    let mut mode_seen = false;
    let mut finish = |cur: &mut Option<Paused>, mode_seen: bool| {
        if let Some(p) = cur.take().filter(|p| mode_seen && !p.key.is_empty() && !p.path.as_os_str().is_empty()) {
            out.push(p);
        }
    };
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line == "[paused]" {
            finish(&mut cur, mode_seen);
            cur = Some(blank());
            mode_seen = false;
            continue;
        }
        let (Some(p), Some((k, v))) = (cur.as_mut(), line.split_once('=')) else { continue };
        match k {
            "key" => p.key = unescape(v),
            "name" => p.name = unescape(v),
            "path" => p.path = PathBuf::from(unescape(v)),
            "category" => p.category = Category::from_id(v).unwrap_or(Category::Other),
            "mode" => {
                mode_seen = true;
                p.mode = match v {
                    "suspended" => Mode::Suspended,
                    "closed" => Mode::Closed,
                    _ => {
                        mode_seen = false;
                        Mode::Closed
                    }
                }
            }
            "when" => p.when = v.parse().unwrap_or(0),
            "pid" => {
                let mut it = v.split(' ');
                if let Some(id) = it.next().and_then(|i| i.parse().ok()) {
                    p.pids.push((id, it.next().and_then(|s| s.parse().ok())));
                }
            }
            "again" | "again-admin" | "again-other" => {
                let parts: Vec<&str> = v.splitn(4, '\t').collect();
                if let [parent, by, dir, line] = parts[..] {
                    p.again.push(Again {
                        launch: Launch { command_line: unescape(line), dir: (dir != "-").then(|| PathBuf::from(unescape(dir))) },
                        parent: parent.parse().unwrap_or(0),
                        by: (by != "-").then(|| unescape(by)),
                        rights: match k {
                            "again-admin" => Rights::Admin,
                            "again-other" => Rights::Other,
                            _ => Rights::User,
                        },
                    });
                }
            }
            "service" => p.service = Some(unescape(v)).filter(|s| !s.is_empty()),
            "dependent" => p.dependents.push(unescape(v)),
            _ => {}
        }
    }
    finish(&mut cur, mode_seen);
    out
}

/// Reads the file in `dir`; nothing when there is none.
pub fn load(dir: &Path) -> Vec<Paused> {
    std::fs::read_to_string(dir.join(FILE)).map(|t| parse(&t)).unwrap_or_default()
}

/// Writes the file in `dir` (through a temporary file, so a cut leaves the
/// old one); with nothing paused the file goes.
pub fn save(dir: &Path, all: &[Paused]) -> Result<(), String> {
    let file = dir.join(FILE);
    if all.is_empty() {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, to_text(all)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &file).map_err(|e| e.to_string())
}

/// Seconds since 1970, now.
pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn sample() -> Vec<Paused> {
        vec![
            Paused {
                key: r"c:\program files\google\chrome\application\chrome.exe".into(),
                name: "Google Chrome".into(),
                path: PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
                category: Category::Browsers,
                mode: Mode::Closed,
                when: 1_765_400_000,
                pids: vec![(10, Some(133_780_000_000_000_000)), (11, None)],
                again: vec![Again {
                    launch: Launch {
                        command_line: "\"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe\" --x=\"a\tb\\\" \nend".into(),
                        dir: Some(PathBuf::from(r"C:\Users\me")),
                    },
                    parent: 2,
                    by: None,
                    rights: Rights::User,
                }],
                service: None,
                dependents: Vec::new(),
            },
            Paused {
                key: "/usr/bin/pwsh".into(),
                name: "pwsh".into(),
                path: PathBuf::from("/usr/bin/pwsh"),
                category: Category::Consoles,
                mode: Mode::Suspended,
                when: 5,
                pids: vec![(21, Some(7))],
                again: vec![Again {
                    launch: Launch { command_line: "pwsh -NoLogo".into(), dir: None },
                    parent: 20,
                    by: Some(r"c:\wt\windowsterminal.exe".into()),
                    rights: Rights::Admin,
                }],
                service: None,
                dependents: Vec::new(),
            },
            Paused {
                key: "service:acmeupdate".into(),
                name: "Acme Update".into(),
                path: PathBuf::from(r"C:\Acme\update.exe"),
                category: Category::Services,
                mode: Mode::Closed,
                when: 9,
                pids: vec![(40, Some(3))],
                again: vec![Again {
                    launch: Launch { command_line: "helper".into(), dir: None },
                    parent: 4,
                    by: None,
                    rights: Rights::Other,
                }],
                service: Some("AcmeUpdate".into()),
                dependents: vec!["AcmeAgent".into(), "Acme\tOdd".into()],
            },
        ]
    }

    #[test]
    fn written_and_read_back() {
        let all = sample();
        let text = to_text(&all);
        assert_eq!(parse(&text), all);
        // Every record is one block of lines, whatever the command lines hold.
        assert_eq!(text.lines().filter(|l| *l == "[paused]").count(), 3);
        assert!(text.lines().all(|l| !l.starts_with("end")));
    }

    #[test]
    fn broken_blocks_are_left_out() {
        let text = "[paused]\nkey=a\npath=b\nmode=closed\nagain=x\n[paused]\nkey=c\nmode=closed\n[paused]\nkey=d\npath=e\nmode=odd\nzzz\n";
        let read = parse(text);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].key, "a");
        assert!(read[0].again.is_empty());
        assert!(parse("").is_empty());
    }

    /// Saved in a folder of the project, read back, and the file goes with
    /// the last record.
    #[test]
    fn saved_and_removed() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("rpause-tests").join("state");
        let _ = std::fs::remove_dir_all(&dir);
        save(&dir, &sample()).unwrap();
        assert_eq!(load(&dir), sample());
        save(&dir, &[]).unwrap();
        assert!(!dir.join(FILE).exists());
        assert!(load(&dir).is_empty());
        save(&dir, &[]).unwrap();
    }
}
