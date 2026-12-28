//! The files Everything finds for what is typed, and which of them to show.

use crate::app::rank;
use std::path::{Path, PathBuf};

/// How many are asked for, the last changed, and how many of them are shown.
pub const ASKED: u32 = 500;
pub const SHOWN: usize = 20;
/// Of those with the same name (copies of a project), how many.
const SAME_NAME: usize = 3;

/// A file or folder found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub path: PathBuf,
}

/// What to ask for: nothing until there are two letters, which would only
/// bring files at random.
pub fn question(query: &str) -> Option<String> {
    let q = query.trim();
    (q.chars().count() >= 2).then(|| q.to_string())
}

/// Folders of programs, of the system and of what tools keep for themselves,
/// whose files are seldom looked for: parts of a path, in lower case.
const ASIDE: [&str; 12] = [
    "\\windows\\",
    "\\programdata\\",
    "\\program files\\",
    "\\program files (x86)\\",
    "\\appdata\\",
    "\\$recycle.bin\\",
    "\\scoop\\",
    "\\node_modules\\",
    "\\site-packages\\",
    "\\__pycache__\\",
    "\\target\\",
    "\\.",
];

fn aside(folder: &str) -> bool {
    let folder = format!("{}\\", folder.to_lowercase());
    ASIDE.iter().any(|a| folder.contains(a))
}

/// The search for `text` outside those folders: they hold so many files that
/// the last changed would be mostly theirs.
pub fn elsewhere(text: &str) -> String {
    ASIDE.iter().fold(format!("<{text}>"), |s, a| format!("{s} !\"{a}\""))
}

/// Asks with `search`: first outside the folders set aside, and everywhere
/// only when that finds too few to show.
pub fn find(text: &str, search: &dyn Fn(&str) -> Vec<(String, String)>) -> Vec<(String, String)> {
    let mut found = search(&elsewhere(text));
    if found.len() < SHOWN {
        let there: std::collections::HashSet<_> = found.iter().cloned().collect();
        found.extend(search(text).into_iter().filter(|x| !there.contains(x)));
    }
    found
}
/// The best of what was found, `(name, folder)` with the last changed first:
/// by how the name matches, as programs are, with [`aside`] ones last and the
/// programs already in the menu left out.
pub fn choose(found: Vec<(String, String)>, query: &str, in_menu: &dyn Fn(&Path) -> bool) -> Vec<Found> {
    let mut all: Vec<((bool, u8), Found)> = found
        .into_iter()
        .filter_map(|(name, folder)| {
            let path = PathBuf::from(format!("{}\\{name}", folder.trim_end_matches('\\')));
            // What only Everything's syntax finds (`ext:pdf`) goes last.
            let key = (aside(&folder), rank(&name, query).unwrap_or(u8::MAX));
            (!in_menu(&path)).then_some((key, Found { name, path }))
        })
        .collect();
    all.sort_by_key(|x| x.0);
    let mut names = std::collections::HashMap::<String, usize>::new();
    all.into_iter()
        .map(|x| x.1)
        .filter(|f| {
            let n = names.entry(f.name.to_lowercase()).or_default();
            *n += 1;
            *n <= SAME_NAME
        })
        .take(SHOWN)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_likely_files_come_first() {
        let found = [
            ("notas da fatura.txt", "C:\\Windows\\Temp"),
            ("Pré-fatura.pdf", "E:\\Docs"),
            ("minhafatura.pdf", "E:\\Docs"),
            ("Fatura maio.pdf", "E:\\"),
            ("fatura.lnk", "E:\\Menu"),
            ("x.pdf", "E:\\Docs"),
        ];
        let found = found.map(|(n, f)| (n.to_string(), f.to_string())).to_vec();
        let names: Vec<String> =
            choose(found.clone(), "fatura", &|p| p == Path::new("E:\\Menu\\fatura.lnk")).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["Fatura maio.pdf", "Pré-fatura.pdf", "minhafatura.pdf", "x.pdf", "notas da fatura.txt"]);
        // The root of a drive keeps one backslash.
        assert_eq!(choose(found, "fatura", &|_| false)[0].path, PathBuf::from("E:\\Fatura maio.pdf"));
        let copies = (0..9).map(|i| ("a.txt".to_string(), format!("E:\\{i}"))).collect();
        assert_eq!(choose(copies, "a", &|_| false).len(), SAME_NAME);
        let many = (0..50).map(|i| (format!("a{i}"), "E:".to_string())).collect();
        assert_eq!(choose(many, "a", &|_| false).len(), SHOWN);
    }

    #[test]
    fn everywhere_is_asked_only_when_there_is_little_elsewhere() {
        let file = |i: usize| (format!("a{i}"), "E:".to_string());
        let few = |q: &str| if q.starts_with('<') { vec![file(1)] } else { vec![file(2), file(1)] };
        assert_eq!(find("a", &few), [file(1), file(2)]);
        let many = |q: &str| {
            assert!(q.starts_with("<a> !\"\\windows\\\""), "{q}");
            (0..SHOWN).map(file).collect()
        };
        assert_eq!(find("a", &many).len(), SHOWN);
        assert!(aside("C:\\Users\\a\\AppData") && aside("E:\\x\\.git") && !aside("E:\\Windows tools"));
    }

    #[test]
    fn one_letter_asks_nothing() {
        assert_eq!(question(" a "), None);
        assert_eq!(question(" ab "), Some("ab".into()));
    }
}
