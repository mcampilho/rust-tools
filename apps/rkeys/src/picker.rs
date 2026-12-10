//! Choosing a program: those running with a window, one row per executable.
//! Those that run as administrator (when rkeys does not) are shown but cannot
//! be chosen: Windows keeps their keys from rkeys.

use std::path::PathBuf;

/// A program that can be chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub path: PathBuf,
    /// Runs as administrator, and rkeys does not: it cannot be chosen.
    pub locked: bool,
}

/// What is known of a running process, for [`candidates`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub id: u32,
    pub path: PathBuf,
    pub window: bool,
    pub mine: bool,
    pub elevated: bool,
}

/// Windows's hosts of other windows (of apps, of the touch keyboard, of the
/// Start menu): never the program the user sees.
const HOSTS: &[&str] = &[
    "applicationframehost.exe",
    "textinputhost.exe",
    "shellexperiencehost.exe",
    "startmenuexperiencehost.exe",
    "searchhost.exe",
    "lockapp.exe",
];

/// The programs to offer: with a window, the user's own, one per path (not
/// rkeys itself), by name. `name` gives a program's name as shown.
pub fn candidates(seen: &[Seen], admin: bool, me: &std::path::Path, name: &mut dyn FnMut(&std::path::Path) -> String) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::new();
    for s in seen.iter().filter(|s| s.window && s.mine) {
        if crate::macros::same_path(&s.path, me) || HOSTS.contains(&crate::macros::file_name(&s.path).as_str()) {
            continue;
        }
        let locked = s.elevated && !admin;
        match out.iter_mut().find(|c| crate::macros::same_path(&c.path, &s.path)) {
            // One process of it can be reached: so can the program.
            Some(c) => c.locked &= locked,
            None => out.push(Candidate { name: name(&s.path), path: s.path.clone(), locked }),
        }
    }
    out.sort_by_key(|c| (c.name.to_lowercase(), c.path.clone()));
    out
}

/// A program's name: its description (Windows), else its file name without
/// the extension.
pub fn name_of(path: &std::path::Path) -> String {
    let stem = path.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    match rt_sys::procs::description(path) {
        Some(d) if !d.trim().is_empty() && d.chars().count() <= 60 => d.trim().to_string(),
        _ => stem,
    }
}

/// The processes running now (slow: run it on a thread).
pub fn look() -> Vec<Seen> {
    let windows = rt_sys::procs::with_windows();
    rt_sys::procs::processes()
        .into_iter()
        .map(|p| {
            let d = rt_sys::procs::details(p.id);
            Seen {
                id: p.id,
                path: p.path,
                window: windows.contains(&p.id),
                mine: d.mine.unwrap_or(false) && d.this_session,
                elevated: d.elevated.unwrap_or(false),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(id: u32, path: &str, window: bool, mine: bool, elevated: bool) -> Seen {
        Seen { id, path: PathBuf::from(path), window, mine, elevated }
    }

    #[test]
    fn one_row_per_program_with_a_window() {
        let list = [
            seen(1, r"C:\a\rpad.exe", true, true, false),
            seen(2, r"C:\a\RPAD.exe", true, true, true),
            seen(3, r"C:\b\zed.exe", true, true, true),
            seen(4, r"C:\b\helper.exe", false, true, false),
            seen(5, r"C:\b\other.exe", true, false, false),
            seen(6, r"C:\me\rkeys.exe", true, true, false),
            seen(7, r"C:\b\Alpha.exe", true, true, false),
            seen(8, r"C:\Windows\System32\ApplicationFrameHost.exe", true, true, false),
        ];
        let mut name = |p: &std::path::Path| p.file_stem().unwrap().to_string_lossy().into_owned();
        let c = candidates(&list, false, std::path::Path::new(r"C:\me\rkeys.exe"), &mut name);
        let names: Vec<(&str, bool)> = c.iter().map(|c| (c.name.as_str(), c.locked)).collect();
        assert_eq!(names, [("Alpha", false), ("rpad", false), ("zed", true)]);
        let c = candidates(&list, true, std::path::Path::new(r"C:\me\rkeys.exe"), &mut name);
        assert!(c.iter().all(|c| !c.locked));
    }
}
