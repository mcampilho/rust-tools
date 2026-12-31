//! What is worth a look in a reading: large things that are usually safe to
//! let go of, each with the reason. Only suggestions, from names, places,
//! sizes and dates: nothing is opened, and nothing is marked or deleted here.
//!
//! Folders are told by what is beside or inside them, not by the name alone:
//! a `target` counts when Cargo or Maven made it, `node_modules` when there
//! is a `package.json` beside it.

use crate::model::{Id, Kind, Tree};
use std::path::Path;

/// Why something is suggested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// What a build made, and makes again.
    Build,
    /// Packages that are downloaded again when needed.
    Packages,
    /// A cache, or temporary files.
    Cache,
    /// A log or a memory dump.
    Log,
    /// An installer, a disk image or an archive left in Downloads.
    Download,
    /// A very large file not changed for a long time.
    Old,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub id: Id,
    pub why: Why,
}

/// The least size to be suggested, and that of a file only because it is old.
const LEAST: u64 = 50 << 20;
const LEAST_OLD: u64 = 500 << 20;
const DAY: i64 = 86_400;
/// How long since the last change, for a download and for an old file.
const DOWNLOAD_AGE: i64 = 30 * DAY;
const OLD_AGE: i64 = 365 * DAY;
/// The most suggestions, the largest ones.
const MOST: usize = 200;

/// At the top of a drive: the system's, not looked into.
const SYSTEM: &[&str] = if cfg!(windows) {
    &["Windows", "Windows.old", "ProgramData", "$Recycle.Bin", "System Volume Information", "Recovery"]
} else {
    &["usr", "etc", "var", "boot", "lib", "lib64", "opt", "snap", "nix", "proc", "sys", "dev", "run", "root"]
};

/// Where programs are installed: what is in them is part of a program,
/// whatever its name (a `node_modules`, a `cache` with its tools).
const INSTALLED: &[&str] = &["Program Files", "Program Files (x86)", "WindowsApps", "steamapps", "Epic Games", "scoop", "node_modules"];

/// Caches, by name, where programs keep their data.
const CACHES: &[&str] = &["Cache", "Caches", "Code Cache", "GPUCache", "CachedData", "CacheStorage", "INetCache", "CrashDumps"];

/// Caches wherever they are.
const CACHES_ANYWHERE: &[&str] = &["__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache"];

/// The stores of package managers: the folder above, and the store.
const STORES: &[(&str, &str)] = &[
    (".cargo", "registry"),
    (".npm", "_cacache"),
    ("npm-cache", "_cacache"),
    (".gradle", "caches"),
    (".nuget", "packages"),
    (".m2", "repository"),
    ("scoop", "cache"),
];

/// What a build leaves: the folder, and a file beside it that tells.
const BUILDS: &[(&str, &str)] = &[
    ("target", "Cargo.toml"),
    ("target", "pom.xml"),
    ("build", "build.gradle"),
    ("build", "build.gradle.kts"),
    (".next", "package.json"),
    (".nuxt", "package.json"),
    (".turbo", "package.json"),
    (".parcel-cache", "package.json"),
    (".dart_tool", "pubspec.yaml"),
    (".godot", "project.godot"),
];

const LOGS: &[&str] = &["log", "dmp", "mdmp", "etl"];
const DOWNLOADS: &[&str] = &["exe", "msi", "msix", "iso", "img", "zip", "7z", "rar", "gz", "xz", "zst", "dmg", "deb", "rpm", "appimage"];

fn is(name: &str, other: &str) -> bool {
    name.eq_ignore_ascii_case(other)
}

fn among(name: &str, list: &[&str]) -> bool {
    list.iter().any(|n| is(name, n))
}

/// Where the walk is.
#[derive(Clone, Copy, Default)]
struct Place {
    /// Where programs keep their data (`AppData`, `.name`): a large old file
    /// there says nothing.
    data: bool,
    /// Where programs are installed.
    installed: bool,
    /// In a Downloads folder.
    downloads: bool,
}

impl Place {
    fn enter(self, name: &str) -> Place {
        let hidden = name.len() > 1 && name.starts_with('.');
        // Scoop keeps the programs' data beside the programs.
        let kept = self.installed && is(name, "persist");
        Place {
            data: self.data || hidden || kept || is(name, "AppData"),
            // `AppData\Local\Programs`: programs installed for one user.
            installed: !kept && (self.installed || among(name, INSTALLED) || (self.data && is(name, "Programs"))),
            downloads: self.downloads || is(name, "Downloads"),
        }
    }
}

fn has(t: &Tree, dir: Id, name: &str) -> bool {
    t.children(dir).iter().any(|&c| is(t.name(c), name))
}

/// Whether `id`, in `parent`, is what a build left.
fn is_built(t: &Tree, parent: Id, id: Id) -> bool {
    let name = t.name(id);
    let csharp = |c: Id| matches!(t.ext_name(t.node(c).ext), "csproj" | "vbproj" | "fsproj");
    BUILDS.iter().any(|(n, beside)| is(name, n) && has(t, parent, beside))
        || (is(name, "target") && has(t, id, "CACHEDIR.TAG"))
        || (is(name, "obj") && t.children(parent).iter().any(|&c| csharp(c)))
}

/// Whether the folder `id`, in `parent`, is suggested as a whole.
fn folder(t: &Tree, parent: Id, id: Id, place: Place) -> Option<Why> {
    let name = t.name(id);
    // A program's own parts are not somebody's project.
    let project = !place.data && !place.installed;
    if project && is_built(t, parent, id) {
        return Some(Why::Build);
    }
    // The scanned folder's name is its whole path.
    let above = Path::new(t.name(parent)).file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
    if STORES.iter().any(|(a, n)| is(name, n) && is(&above, a))
        || (project && is(name, "node_modules") && has(t, parent, "package.json"))
        || (project && (is(name, ".venv") || is(name, "venv")) && has(t, id, "pyvenv.cfg"))
    {
        return Some(Why::Packages);
    }
    let temp = is(name, "Temp") && is(&above, "Local");
    // `.cache` holds one for each program: they are told apart.
    let program = is(&above, ".cache");
    (!place.installed && (program || among(name, CACHES_ANYWHERE) || (place.data && (temp || among(name, CACHES))))).then_some(Why::Cache)
}

fn file(t: &Tree, id: Id, now: i64, place: Place) -> Option<Why> {
    let n = t.node(id);
    let ext = t.ext_name(n.ext);
    let age = if n.mtime > 0 { now - n.mtime } else { 0 };
    if among(ext, LOGS) {
        Some(Why::Log)
    } else if place.downloads && age > DOWNLOAD_AGE && among(ext, DOWNLOADS) {
        Some(Why::Download)
    } else {
        (!place.data && !place.installed && age > OLD_AGE && t.size(id) >= LEAST_OLD).then_some(Why::Old)
    }
}

/// What is worth a look in the tree, largest first; `now` in seconds since 1970.
pub fn find(t: &Tree, now: i64) -> Vec<Found> {
    let root = Path::new(t.name(t.root()));
    let drive = root.parent().is_none();
    let start = root.components().fold(Place::default(), |p, c| p.enter(&c.as_os_str().to_string_lossy()));
    let mut out = Vec::new();
    let mut stack = vec![(t.root(), start)];
    while let Some((dir, place)) = stack.pop() {
        for &c in t.children(dir) {
            // Nothing in a small folder is large.
            if t.size(c) < LEAST {
                continue;
            }
            let name = t.name(c);
            let why = match t.node(c).kind {
                Kind::Dir if drive && dir == t.root() && among(name, SYSTEM) => continue,
                Kind::Dir => folder(t, dir, c, place),
                Kind::File => file(t, c, now, place),
                Kind::Link => None,
            };
            match why {
                Some(why) => out.push(Found { id: c, why }),
                None if t.node(c).is_dir() => stack.push((c, place.enter(name))),
                None => {}
            }
        }
    }
    out.sort_by(|a, b| t.size(b.id).cmp(&t.size(a.id)).then(a.id.cmp(&b.id)));
    out
}

/// [`find`] without what may not be deleted, up to [`MOST`]. By the paths
/// alone: hundreds of questions to a slow disk would hold the window (marking
/// something asks again, of the disk too).
pub fn suggest(t: &Tree, now: i64) -> Vec<Found> {
    let root = Path::new(t.name(t.root()));
    // A folder of the system itself: nothing there is for the user to clean.
    if root.parent().is_some() && rt_ops::guard::protected(root) == Some(rt_ops::guard::Why::System) {
        return Vec::new();
    }
    find(t, now).into_iter().filter(|f| rt_ops::guard::protected_as_written(&t.path(f.id)).is_none()).take(MOST).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Entry;

    const MB: u64 = 1 << 20;
    const NOW: i64 = 2_000_000_000;

    /// A tree from paths with sizes in MB and ages in days (folders are made as needed).
    fn tree(root: &str, files: &[(&str, u64, i64)]) -> Tree {
        let mut t = Tree::new(root, 0);
        let mut level = vec![(t.root(), String::new())];
        while !level.is_empty() {
            let mut next = Vec::new();
            for (dir, at) in level {
                let mut entries: Vec<Entry> = Vec::new();
                for (path, mb, days) in files {
                    let Some(rest) = path.strip_prefix(at.as_str()) else { continue };
                    let (name, dir) = rest.split_once('/').map_or((rest, false), |(d, _)| (d, true));
                    if entries.iter().any(|e| e.name == name) {
                        continue;
                    }
                    let size = if dir { 0 } else { mb * MB };
                    let kind = if dir { Kind::Dir } else { Kind::File };
                    entries.push(Entry { name: name.into(), kind, size, alloc: size, mtime: NOW - days * DAY, flags: 0 });
                }
                let first = t.add_children(dir, &entries);
                for (i, e) in entries.iter().enumerate().filter(|(_, e)| e.kind == Kind::Dir) {
                    next.push((first + i as Id, format!("{at}{}/", e.name)));
                }
            }
            level = next;
        }
        t.finish();
        t
    }

    fn found(t: &Tree) -> Vec<(String, Why)> {
        find(t, NOW).into_iter().map(|f| (t.name(f.id).to_string(), f.why)).collect()
    }

    #[test]
    fn folders_are_told_by_what_is_around_them() {
        let t = tree(
            "/r",
            &[
                ("rust/Cargo.toml", 0, 0),
                ("rust/target/debug/a.bin", 900, 0),
                ("web/package.json", 0, 0),
                ("web/node_modules/x/y.bin", 800, 0),
                ("py/venv/pyvenv.cfg", 0, 0),
                ("py/venv/lib.bin", 700, 0),
                ("net/app.csproj", 0, 0),
                ("net/obj/a.bin", 600, 0),
                (".cargo/registry/a.bin", 500, 0),
                // The same names with nothing that tells.
                ("photos/target/a.bin", 400, 0),
                ("other/node_modules/a.bin", 400, 0),
                ("other/obj/a.bin", 400, 0),
                ("other/venv/a.bin", 400, 0),
                ("other/Cache/a.bin", 400, 0),
                ("other/registry/a.bin", 400, 0),
            ],
        );
        let want = [
            ("target", Why::Build),
            ("node_modules", Why::Packages),
            ("venv", Why::Packages),
            ("obj", Why::Build),
            ("registry", Why::Packages),
        ];
        assert_eq!(found(&t), want.map(|(n, w)| (n.to_string(), w)));
    }

    /// What is found in `RSIZE_BENCH_DIR`, and how long it takes, to judge the rules.
    #[test]
    #[ignore]
    fn bench_look() {
        let Some(dir) = std::env::var_os("RSIZE_BENCH_DIR") else { return };
        let scan = crate::scan::scan(Path::new(&dir), &std::sync::atomic::AtomicBool::new(false), &|_| {}).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
        let start = std::time::Instant::now();
        let found = suggest(&scan.tree, now);
        println!("{} of {} nodes in {:?}", found.len(), scan.tree.len(), start.elapsed());
        for f in &found {
            println!("{:>9}  {:?}  {}", crate::format::size(scan.tree.size(f.id)), f.why, scan.tree.path(f.id).display());
        }
    }

    #[test]
    fn files_are_told_by_kind_place_and_age() {
        let t = tree(
            "/r",
            &[
                ("video.mkv", 2000, 400),
                ("new.mkv", 2000, 10),
                ("small-old.mkv", 300, 4000),
                ("Downloads/setup.exe", 200, 60),
                ("Downloads/fresh.iso", 200, 5),
                ("tools/setup.exe", 200, 60),
                ("app/service.log", 100, 0),
                ("app/tiny.log", 10, 0),
                ("AppData/data.vhdx", 3000, 900),
                (".git/pack.bin", 3000, 900),
            ],
        );
        let want = [("video.mkv", Why::Old), ("setup.exe", Why::Download), ("service.log", Why::Log)];
        assert_eq!(found(&t), want.map(|(n, w)| (n.to_string(), w)));
    }

    #[test]
    fn caches_of_programs_whole_and_once() {
        let t = tree(
            "/r",
            &[
                ("AppData/Local/Temp/a.tmp", 300, 0),
                ("AppData/Local/App/Cache/sub/big.log", 200, 0),
                (".cache/pip/a.bin", 100, 0),
                ("Local/Temp/a.tmp", 400, 0),
            ],
        );
        let want = [("Temp", Why::Cache), ("Cache", Why::Cache), ("pip", Why::Cache)];
        assert_eq!(found(&t), want.map(|(n, w)| (n.to_string(), w)), "the log inside a cache is not listed again");
        // Read from inside AppData, the place is still known.
        let t = tree("/home/x/AppData", &[("App/Cache/a.bin", 100, 0), ("old.vhdx", 900, 900)]);
        assert_eq!(found(&t), [("Cache".to_string(), Why::Cache)]);
    }

    /// Parts of an installed program have the names of a project's leftovers.
    #[test]
    fn installed_programs_are_left_whole() {
        let t = tree(
            "/r",
            &[
                ("scoop/apps/editor/1.0/app/package.json", 0, 0),
                ("scoop/apps/editor/1.0/app/node_modules/a.bin", 900, 0),
                ("scoop/apps/flutter/bin/cache/dart.bin", 900, 0),
                ("node/node_modules/tool/package.json", 0, 0),
                ("node/node_modules/tool/node_modules/a.bin", 900, 0),
                ("AppData/Local/Programs/Editor/package.json", 0, 0),
                ("AppData/Local/Programs/Editor/node_modules/a.bin", 900, 0),
                ("AppData/Local/Programs/Editor/Cache/a.bin", 900, 0),
                ("AppData/Roaming/Ext/.venv/pyvenv.cfg", 0, 0),
                ("AppData/Roaming/Ext/.venv/a.bin", 900, 0),
                ("scoop/persist/browser/Cache/a.bin", 300, 0),
                ("scoop/cache/a.zip", 200, 0),
            ],
        );
        let want = [("Cache", Why::Cache), ("cache", Why::Packages)];
        assert_eq!(found(&t), want.map(|(n, w)| (n.to_string(), w)), "only the browser's data and what Scoop downloaded");
    }

    #[test]
    fn the_folders_of_the_system_are_not_looked_into() {
        let (drive, system) = if cfg!(windows) { ("C:\\", "Windows") } else { ("/", "var") };
        let (dump, own) = (format!("{system}/x/big.dmp"), "data/big.dmp".to_string());
        let files = [(dump.as_str(), 900, 0), (own.as_str(), 800, 0)];
        assert_eq!(found(&tree(drive, &files)).len(), 1, "only the one in data");
        assert_eq!(found(&tree("/r", &files)).len(), 2, "elsewhere it is a name as any other");
        let inside = format!("{drive}{system}");
        assert!(suggest(&tree(&inside, &[("x/big.dmp", 900, 0)]), NOW).is_empty());
    }
}
