//! The cascading "rpack" menu of Explorer (Windows, current user, no DLL): open, extract and test
//! on archives; add to an archive, send by email and hashes on any file or folder. Each entry
//! runs `rpack --do <action> "%1"`; Explorer starts one process per selected item, and the
//! running rpack gathers them (see `Batch` in `main.rs`).

use crate::hash::Algo;
#[cfg(windows)]
use crate::i18n::tr;
#[cfg(windows)]
use rt_sys::win::assoc::{self, Keys, MenuItem, Status};

#[cfg(windows)]
const NAME: &str = "rpack";
#[cfg(windows)]
const ARCHIVE_MENU: &str = "rpack.menu.archive";
#[cfg(windows)]
const ANY_MENU: &str = "rpack.menu.any";
#[cfg(windows)]
const HASH_MENU: &str = "rpack.menu.hash";

/// What an entry does with the files it was started for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Open,
    Extract,
    ExtractHere,
    ExtractNamed,
    Test,
    Add,
    Add7z,
    AddZip,
    Email,
    /// One hash (index into `Algo::ALL`), or all of them.
    Hash(Option<usize>),
    /// SHA-256 written to a `.sha256` file beside the file.
    HashToFile,
    /// SHA-256 compared with the `.sha256` file beside the file.
    HashCheck,
}

impl Action {
    pub fn key(self) -> String {
        match self {
            Action::Open => "open".into(),
            Action::Extract => "extract".into(),
            Action::ExtractHere => "extract-here".into(),
            Action::ExtractNamed => "extract-named".into(),
            Action::Test => "test".into(),
            Action::Add => "add".into(),
            Action::Add7z => "add-7z".into(),
            Action::AddZip => "add-zip".into(),
            Action::Email => "email".into(),
            Action::Hash(Some(i)) => format!("hash-{i}"),
            Action::Hash(None) => "hash-all".into(),
            Action::HashToFile => "hash-file".into(),
            Action::HashCheck => "hash-check".into(),
        }
    }

    pub fn from_key(k: &str) -> Option<Action> {
        Some(match k {
            "open" => Action::Open,
            "extract" => Action::Extract,
            "extract-here" => Action::ExtractHere,
            "extract-named" => Action::ExtractNamed,
            "test" => Action::Test,
            "add" => Action::Add,
            "add-7z" => Action::Add7z,
            "add-zip" => Action::AddZip,
            "email" => Action::Email,
            "hash-all" => Action::Hash(None),
            "hash-file" => Action::HashToFile,
            "hash-check" => Action::HashCheck,
            _ => {
                let i: usize = k.strip_prefix("hash-")?.parse().ok()?;
                (i < Algo::ALL.len()).then_some(Action::Hash(Some(i)))?
            }
        })
    }
}

#[cfg(windows)]
/// The command line of an action's entry.
fn args(a: Action) -> String {
    format!("--do {}", a.key())
}

#[cfg(windows)]
fn item(n: u32, label: &str, a: Action, separator: bool) -> MenuItem {
    MenuItem { id: format!("{n:02}"), label: label.to_string(), args: Some(args(a)), sub: None, separator }
}

#[cfg(windows)]
fn menus(archive: bool) -> Vec<(String, Vec<MenuItem>)> {
    let mut top = Vec::new();
    if archive {
        top.push(item(1, &tr("Open archive"), Action::Open, false));
        top.push(item(2, &tr("Extract files..."), Action::Extract, false));
        top.push(item(3, &tr("Extract here"), Action::ExtractHere, false));
        top.push(item(4, &tr("Extract to a folder of the same name"), Action::ExtractNamed, false));
        top.push(item(5, &tr("Test archive"), Action::Test, false));
    }
    top.push(item(10, &tr("Add to archive..."), Action::Add, archive));
    top.push(item(11, &tr("Add to a .7z archive"), Action::Add7z, false));
    top.push(item(12, &tr("Add to a .zip archive"), Action::AddZip, false));
    top.push(item(13, &tr("Compress and send by email..."), Action::Email, false));
    top.push(MenuItem { id: "20".into(), label: tr("CRC SHA"), args: None, sub: Some(HASH_MENU.into()), separator: true });
    let mut hash: Vec<MenuItem> =
        Algo::ALL.iter().enumerate().map(|(i, a)| item(i as u32, a.name(), Action::Hash(Some(i)), false)).collect();
    hash.push(item(20, "*", Action::Hash(None), true));
    hash.push(item(30, &tr("SHA-256 to a .sha256 file"), Action::HashToFile, true));
    hash.push(item(31, &tr("Check against the .sha256 file"), Action::HashCheck, false));
    vec![(if archive { ARCHIVE_MENU } else { ANY_MENU }.to_string(), top), (HASH_MENU.to_string(), hash)]
}

#[cfg(windows)]
fn archive_targets() -> Vec<String> {
    crate::assoc::extensions().iter().map(|e| format!("SystemFileAssociations\\{e}")).collect()
}

#[cfg(windows)]
fn any_targets() -> Vec<String> {
    vec!["*".into(), "Directory".into()]
}

#[cfg(windows)]
pub fn status(exe: &str) -> Status {
    assoc::menu_status(&Keys::user(NAME), NAME, "*", exe)
}

#[cfg(windows)]
pub fn register(exe: &str) -> Result<(), assoc::Error> {
    let keys = Keys::user(NAME);
    let label = "rpack";
    assoc::register_menu(&keys, NAME, exe, label, &archive_targets(), &menus(true))?;
    assoc::register_menu(&keys, NAME, exe, label, &any_targets(), &menus(false))
}

#[cfg(windows)]
pub fn unregister() -> Result<(), assoc::Error> {
    let keys = Keys::user(NAME);
    let mut targets = archive_targets();
    targets.extend(any_targets());
    assoc::unregister_menu(&keys, NAME, &targets, &[ARCHIVE_MENU.into(), ANY_MENU.into(), HASH_MENU.into()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_round_trip_through_their_keys() {
        let all = [Action::Open, Action::Extract, Action::ExtractHere, Action::ExtractNamed, Action::Test, Action::Add, Action::Add7z]
            .into_iter()
            .chain([Action::AddZip, Action::Email, Action::Hash(None), Action::Hash(Some(5)), Action::HashToFile, Action::HashCheck]);
        for a in all {
            assert_eq!(Action::from_key(&a.key()), Some(a));
        }
        assert_eq!(Action::from_key("hash-99"), None);
        assert_eq!(Action::from_key("nonsense"), None);
    }

    #[cfg(windows)]
    #[test]
    fn every_entry_runs_an_action_the_program_knows() {
        for archive in [true, false] {
            for (_, items) in menus(archive) {
                for it in items {
                    if let Some(a) = it.args {
                        assert!(Action::from_key(a.strip_prefix("--do ").unwrap()).is_some(), "{a}");
                    }
                }
            }
        }
    }
}
