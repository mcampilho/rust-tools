//! The programs and their macros, kept in `macros.txt` in the data folder:
//!
//! ```text
//! [program]
//! path=C:\Users\me\scoop\apps\rpad\current\rpad.exe
//! name=rpad
//! key=f10 any CTRL+H amanha TAB amanhã ENTER
//! ```
//!
//! Each `key=` line is a key (see [`crate::keys`]), the state the window
//! must be in, and the sequence as written. A program is known by the path
//! of its executable; when nothing is at that path any more (an update put it
//! in another folder), by the executable's name.

use crate::keys::{self, Trigger};
use crate::sequence::{self, Step};
use std::path::{Path, PathBuf};

/// The state the window must be in for a macro to start.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Rule {
    /// Maximized or not (never minimized: a minimized window is not in front).
    #[default]
    Any,
    Maximized,
    Normal,
}

impl Rule {
    pub const ALL: [Rule; 3] = [Rule::Any, Rule::Maximized, Rule::Normal];

    pub fn id(self) -> &'static str {
        match self {
            Rule::Any => "any",
            Rule::Maximized => "max",
            Rule::Normal => "normal",
        }
    }

    pub fn of_id(id: &str) -> Option<Rule> {
        Rule::ALL.into_iter().find(|r| r.id() == id)
    }

    /// Its name as shown (a translation key).
    pub fn label_key(self) -> &'static str {
        match self {
            Rule::Any => "Maximized or not",
            Rule::Maximized => "Maximized only",
            Rule::Normal => "Not maximized only",
        }
    }

    /// Whether a window maximized (or not) fits.
    pub fn fits(self, maximized: bool) -> bool {
        match self {
            Rule::Any => true,
            Rule::Maximized => maximized,
            Rule::Normal => !maximized,
        }
    }
}

/// A key and what it types.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Macro {
    pub trigger: Trigger,
    pub rule: Rule,
    /// The sequence as written (see [`crate::sequence`]).
    pub text: String,
}

impl Macro {
    pub fn steps(&self) -> Result<Vec<Step>, sequence::Error> {
        sequence::parse(&self.text)
    }
}

/// A program and its macros.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub path: PathBuf,
    /// Its name as shown.
    pub name: String,
    pub macros: Vec<Macro>,
}

impl Program {
    /// The executable's name, in lower case.
    pub fn file_name(&self) -> String {
        file_name(&self.path)
    }

    /// The keys used by its macros.
    pub fn used(&self) -> Vec<Trigger> {
        self.macros.iter().map(|m| m.trigger).collect()
    }
}

/// The last part of a path. The paths are always Windows's, so they are split
/// here: `Path` splits them the way of the system the tests run on.
fn last_part(path: &Path) -> String {
    let s = path.to_string_lossy();
    s.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or("").to_string()
}

/// A path's file name, in lower case.
pub fn file_name(path: &Path) -> String {
    last_part(path).to_lowercase()
}

/// A path's file name without the extension.
pub fn file_stem(path: &Path) -> String {
    let name = last_part(path);
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => name,
    }
}

/// Two paths of Windows are the same (no matter the case).
pub fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str().to_string_lossy().to_lowercase() == b.as_os_str().to_string_lossy().to_lowercase()
}

/// Every program and its macros.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub programs: Vec<Program>,
}

impl Table {
    /// Reads `macros.txt`; lines it does not know are left out.
    pub fn parse(text: &str) -> Table {
        let mut programs: Vec<Program> = Vec::new();
        for line in text.lines() {
            let line = line.trim_start_matches('\u{feff}');
            if line.trim() == "[program]" {
                programs.push(Program { path: PathBuf::new(), name: String::new(), macros: Vec::new() });
                continue;
            }
            let (Some(p), Some((k, v))) = (programs.last_mut(), line.split_once('=')) else { continue };
            match k.trim() {
                "path" => p.path = PathBuf::from(v.trim()),
                "name" => p.name = v.trim().to_string(),
                "key" => {
                    let mut parts = v.trim_start().splitn(3, ' ');
                    let trigger = parts.next().and_then(keys::of_id);
                    let rule = parts.next().and_then(Rule::of_id);
                    if let (Some(trigger), Some(rule)) = (trigger, rule) {
                        if !p.macros.iter().any(|m| m.trigger == trigger) {
                            p.macros.push(Macro { trigger, rule, text: parts.next().unwrap_or("").to_string() });
                        }
                    }
                }
                _ => {}
            }
        }
        programs.retain(|p| !p.path.as_os_str().is_empty());
        for p in &mut programs {
            if p.name.is_empty() {
                p.name = file_stem(&p.path);
            }
        }
        Table { programs }
    }

    pub fn to_text(&self) -> String {
        let mut out = String::from("# rkeys: the key macros of each program (see rkeys --help).\n");
        for p in &self.programs {
            out += &format!("\n[program]\npath={}\nname={}\n", p.path.display(), p.name);
            for m in &p.macros {
                let id = keys::TRIGGERS.get(m.trigger as usize).map_or("", |k| k.id);
                out += &format!("key={id} {} {}\n", m.rule.id(), m.text.replace(['\r', '\n'], " "));
            }
        }
        out
    }

    /// The program for an executable: the one with that path, or else one
    /// with the same file name whose own path holds nothing now (`exists`).
    pub fn find(&self, path: &Path, exists: &dyn Fn(&Path) -> bool) -> Option<usize> {
        if let Some(i) = self.programs.iter().position(|p| same_path(&p.path, path)) {
            return Some(i);
        }
        let name = file_name(path);
        self.programs.iter().position(|p| p.file_name() == name && !exists(&p.path))
    }

    pub fn macro_count(&self) -> usize {
        self.programs.iter().map(|p| p.macros.len()).sum()
    }
}

/// `macros.txt` in the data folder.
pub fn file(dir: &Path) -> PathBuf {
    dir.join("macros.txt")
}

pub fn load(dir: &Path) -> Table {
    std::fs::read_to_string(file(dir)).map(|t| Table::parse(&t)).unwrap_or_default()
}

/// Writes the table (a new file, then put in place of the old one).
pub fn save(dir: &Path, table: &Table) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join("macros.txt.tmp");
    std::fs::write(&tmp, table.to_text())?;
    std::fs::rename(&tmp, file(dir))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Two programs: rpad (with the example) and rview.
    pub fn sample() -> Table {
        let f10 = keys::of_id("f10").unwrap();
        Table {
            programs: vec![
                Program {
                    path: PathBuf::from(r"C:\Tools\rpad\rpad.exe"),
                    name: "rpad".into(),
                    macros: vec![
                        Macro { trigger: f10, rule: Rule::Any, text: "CTRL+H amanha TAB amanhã ENTER".into() },
                        Macro { trigger: keys::of_id("lshift").unwrap(), rule: Rule::Maximized, text: "\"— \" WAIT 100 END".into() },
                        Macro { trigger: keys::of_id("f2").unwrap(), rule: Rule::Normal, text: "CTRL+XYZ".into() },
                    ],
                },
                Program {
                    path: PathBuf::from(r"C:\Tools\rview\rview.exe"),
                    name: "rview".into(),
                    macros: vec![Macro { trigger: f10, rule: Rule::Any, text: "CTRL+F capítulo ENTER".into() }],
                },
            ],
        }
    }

    #[test]
    fn the_file_reads_back() {
        let t = sample();
        let text = t.to_text();
        assert!(text.contains("key=f10 any CTRL+H amanha TAB amanhã ENTER\n"), "{text}");
        assert_eq!(Table::parse(&text), t);
        // Unknown keys and rules, and a second macro for one key, are left out.
        let odd =
            Table::parse("[program]\npath=C:\\a\\b.exe\nkey=zz any X\nkey=f1 sometimes X\nkey=f1 max A\nkey=f1 any B\nkey=f2 normal\n");
        assert_eq!(odd.programs[0].name, "b");
        assert_eq!(odd.programs[0].macros.len(), 2);
        assert_eq!(odd.programs[0].macros[0].text, "A");
        assert_eq!(odd.programs[0].macros[1].text, "");
        assert_eq!(Table::parse("key=f1 any X\n[program]\nname=x\n"), Table::default());
    }

    #[test]
    fn names_come_from_windows_paths() {
        for (path, name, stem) in [
            (r"C:\Tools\RPad.exe", "rpad.exe", "RPad"),
            (r"C:\a b\my.app.exe", "my.app.exe", "my.app"),
            ("C:/a/b.exe", "b.exe", "b"),
            (r"C:\a\.exe", ".exe", ".exe"),
            ("b", "b", "b"),
            ("", "", ""),
        ] {
            assert_eq!((file_name(Path::new(path)).as_str(), file_stem(Path::new(path)).as_str()), (name, stem), "{path}");
        }
    }

    #[test]
    fn programs_are_found_by_path_then_by_name() {
        let t = sample();
        let none = |_: &Path| false;
        let all = |_: &Path| true;
        assert_eq!(t.find(Path::new(r"c:\tools\RPAD\rpad.exe"), &all), Some(0));
        // Updated into another folder: the old path holds nothing.
        assert_eq!(t.find(Path::new(r"D:\new\rview.exe"), &none), Some(1));
        assert_eq!(t.find(Path::new(r"D:\new\rview.exe"), &all), None);
        assert_eq!(t.find(Path::new(r"D:\new\other.exe"), &none), None);
    }

    #[test]
    fn saved_and_loaded() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("test-macros");
        let _ = std::fs::remove_dir_all(&dir);
        save(&dir, &sample()).unwrap();
        assert_eq!(load(&dir), sample());
        assert!(!dir.join("macros.txt.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir), Table::default());
    }

    #[test]
    fn rules() {
        assert!(Rule::Any.fits(true) && Rule::Any.fits(false));
        assert!(Rule::Maximized.fits(true) && !Rule::Maximized.fits(false));
        assert!(!Rule::Normal.fits(true) && Rule::Normal.fits(false));
        for r in Rule::ALL {
            assert_eq!(Rule::of_id(r.id()), Some(r));
        }
    }
}
