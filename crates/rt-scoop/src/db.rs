//! Scoop's SQLite cache, `<root>\scoop.db` (`lib\database.ps1`), kept as
//! Scoop keeps it when `use_sqlite_cache` is on: one row per manifest version
//! of each bucket (`Set-ScoopDB`), removed with the manifest or the bucket
//! (`Remove-ScoopDBItem`), searched by `scoop search` (`Find-ScoopDBItem`)
//! and asked for an older version (`Get-ScoopDBItem`).
//!
//! The columns are the texts Scoop's PowerShell writes, so that Scoop and
//! this crate can share the file.

use crate::install::Scoop;
use crate::json::{self, Json};
use crate::manifest::{truthy, Arch};
use crate::version;
use rusqlite::{params, Connection};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// One row of the `app` table.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Row {
    pub name: String,
    pub description: String,
    pub version: String,
    pub bucket: String,
    /// The text of the manifest file.
    pub manifest: String,
    /// The programs (`bin`), without folder nor extension, joined by ` | `.
    pub binary: String,
    /// The names of the shortcuts, joined by ` | `.
    pub shortcut: String,
    pub dependency: String,
    pub suggest: String,
}

/// Where the cache is.
pub fn path(scoop: &Scoop) -> PathBuf {
    scoop.root.join("scoop.db")
}

/// `Open-ScoopDB`: the database, with its table made when missing.
fn open(scoop: &Scoop) -> rusqlite::Result<Connection> {
    let c = Connection::open(path(scoop))?;
    c.busy_timeout(std::time::Duration::from_secs(10))?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS 'app' (
        name TEXT NOT NULL COLLATE NOCASE,
        description TEXT NOT NULL,
        version TEXT NOT NULL,
        bucket VARCHAR NOT NULL,
        manifest JSON NOT NULL,
        binary TEXT,
        shortcut TEXT,
        dependency TEXT,
        suggest TEXT,
        PRIMARY KEY (name, version, bucket)
    )",
    )?;
    Ok(c)
}

/// The database only to read (a search writes nothing); a database without
/// the table reads as empty, as `Open-ScoopDB` would make it.
fn open_read(scoop: &Scoop) -> rusqlite::Result<Connection> {
    let c =
        Connection::open_with_flags(path(scoop), rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX)?;
    c.busy_timeout(std::time::Duration::from_secs(10))?;
    Ok(c)
}

fn no_table(e: &rusqlite::Error) -> bool {
    e.to_string().contains("no such table")
}

/// `arch_specific`: the property of the architecture when it has one, else
/// the general one.
fn arch_specific<'a>(manifest: &'a Json, prop: &str, arch: Arch) -> &'a Json {
    let own = manifest.get("architecture").get(arch.name()).get(prop);
    if truthy(own) {
        own
    } else {
        manifest.get(prop)
    }
}

/// `@(value)`: the items of an array, or the value alone.
fn listed(value: &Json) -> Vec<&Json> {
    match value {
        Json::Arr(items) => items.iter().collect(),
        other => vec![other],
    }
}

/// A number as PowerShell writes a double: `1`, `1.5`.
fn number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// A value as PowerShell writes it in a string (`"$value"`).
fn text(value: &Json) -> String {
    match value {
        Json::Null => String::new(),
        Json::Str(s) => s.clone(),
        Json::Bool(b) => if *b { "True" } else { "False" }.into(),
        Json::Num(n) => number(*n),
        Json::Arr(items) => items.iter().map(text).collect::<Vec<_>>().join(" "),
        Json::Obj(_) => String::new(),
    }
}

/// `-replace '.*?([^\\/]+)?(\.(exe|bat|cmd|ps1|jar|py))$', '$1'`: the name
/// of a program without folder nor extension; other names stay whole.
fn program(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let Some(stem) = [".exe", ".bat", ".cmd", ".ps1", ".jar", ".py"]
        .iter()
        .find_map(|ext| lower.ends_with(ext).then(|| &name[..name.len() - ext.len()]))
    else {
        return name.to_string();
    };
    stem.rsplit(['\\', '/']).next().unwrap_or(stem).to_string()
}

/// `-replace '.*?([^\\/]+$)', '$1'`: after the last folder.
fn leaf(name: &str) -> String {
    match name.rsplit(['\\', '/']).next() {
        Some(last) if !last.is_empty() => last.to_string(),
        _ => name.to_string(),
    }
}

/// `.*buckets[\\/]([^\\/]+)(?:[\\/].*)`: the folder after the last
/// `buckets\` that is followed by another folder.
fn bucket_of(path: &str) -> String {
    let is_sep = |c: char| c == '\\' || c == '/';
    let mut found = String::new();
    for (i, _) in path.match_indices("buckets") {
        let rest = &path[i + "buckets".len()..];
        let Some(rest) = rest.strip_prefix(is_sep) else { continue };
        if let Some(end) = rest.find(is_sep).filter(|&e| e > 0) {
            found = rest[..end].to_string();
        }
    }
    found
}

/// The row `Set-ScoopDB` makes of the manifest at `file` with the text
/// `raw`, or None when it has no version (or is not JSON).
pub fn row(file: &Path, raw: &str, arch: Arch) -> Option<Row> {
    let manifest = json::parse(raw)?;
    let version = manifest.get("version");
    if matches!(version, Json::Null) {
        return None;
    }
    let path = file.to_string_lossy();
    let name = path.rsplit(['\\', '/']).next().and_then(|f| f.strip_suffix(".json")).map_or(path.to_string(), str::to_string);
    let description = manifest.get("description");
    let binary: Vec<String> = listed(arch_specific(&manifest, "bin", arch))
        .into_iter()
        .map(|item| match item {
            Json::Arr(parts) => {
                let ext = text(parts.first().unwrap_or(&Json::Null)).rsplit('.').next().unwrap_or("").to_string();
                format!("{}.{ext}", text(parts.get(1).unwrap_or(&Json::Null)))
            }
            other => text(other),
        })
        .map(|b| program(&b))
        .collect();
    let shortcut: Vec<String> = listed(arch_specific(&manifest, "shortcuts", arch))
        .into_iter()
        .filter(|s| !matches!(s, Json::Null))
        .map(|s| leaf(&text(s.items().get(1).unwrap_or(&Json::Null))))
        .collect();
    let dependency = match manifest.get("depends") {
        Json::Arr(items) => items.iter().map(text).collect::<Vec<_>>().join(" | "),
        other => text(other),
    };
    let suggest = match manifest.get("suggest") {
        Json::Obj(members) => members
            .iter()
            .map(|(_, v)| match v {
                Json::Arr(items) => items.iter().map(text).collect::<Vec<_>>().join(" | "),
                other => text(other),
            })
            .collect::<Vec<_>>()
            .join(" | "),
        _ => String::new(),
    };
    Some(Row {
        name,
        description: if truthy(description) { text(description) } else { String::new() },
        version: text(version),
        bucket: bucket_of(&path),
        manifest: raw.to_string(),
        binary: binary.join(" | "),
        shortcut: shortcut.join(" | "),
        dependency,
        suggest,
    })
}

/// `Set-ScoopDB -Path`: the manifests at `files` into the cache (those
/// without a version are left out). The number of rows written.
pub fn set(scoop: &Scoop, files: &[PathBuf], arch: Arch) -> Result<usize, String> {
    let rows: Vec<Row> = files.iter().filter_map(|f| row(f, json::read_text(f)?.trim_start_matches('\u{feff}'), arch)).collect();
    if rows.is_empty() {
        return Ok(0);
    }
    let run = || -> rusqlite::Result<()> {
        let mut c = open(scoop)?;
        let tx = c.transaction()?;
        {
            let mut put = tx.prepare(
                "INSERT OR REPLACE INTO app (binary, bucket, dependency, description, manifest, name, shortcut, suggest, version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            for r in &rows {
                put.execute(params![
                    r.binary,
                    r.bucket,
                    r.dependency,
                    r.description,
                    r.manifest,
                    r.name,
                    r.shortcut,
                    r.suggest,
                    r.version
                ])?;
            }
        }
        tx.commit()
    };
    run().map(|_| rows.len()).map_err(|e| e.to_string())
}

/// `Set-ScoopDB` without paths: every manifest of every bucket.
pub fn set_all(scoop: &Scoop, arch: Arch) -> Result<usize, String> {
    let files: Vec<PathBuf> = crate::buckets::local(scoop)
        .iter()
        .flat_map(|b| crate::buckets::manifests_under(&crate::buckets::manifest_dir(scoop, b)))
        .map(|(_, path)| path)
        .collect();
    set(scoop, &files, arch)
}

/// `Remove-ScoopDBItem`: the rows of `bucket`, only those of `name` when given.
pub fn remove(scoop: &Scoop, items: &[(Option<String>, String)]) -> Result<(), String> {
    if items.is_empty() {
        return Ok(());
    }
    let run = || -> rusqlite::Result<()> {
        let mut c = open(scoop)?;
        let tx = c.transaction()?;
        for (name, bucket) in items {
            match name {
                Some(name) => tx.execute("DELETE FROM app WHERE bucket = ?1 AND name = ?2", params![bucket, name])?,
                None => tx.execute("DELETE FROM app WHERE bucket = ?1", params![bucket])?,
            };
        }
        tx.commit()
    };
    run().map_err(|e| e.to_string())
}

fn read_rows(c: &Connection, sql: &str, args: &[&dyn rusqlite::ToSql]) -> rusqlite::Result<Vec<Row>> {
    let mut st = c.prepare(sql)?;
    let rows = st.query_map(args, |r| {
        let s = |i: usize| -> rusqlite::Result<String> {
            Ok(match r.get_ref(i)? {
                rusqlite::types::ValueRef::Null => String::new(),
                rusqlite::types::ValueRef::Integer(n) => n.to_string(),
                rusqlite::types::ValueRef::Real(n) => number(n),
                rusqlite::types::ValueRef::Text(t) | rusqlite::types::ValueRef::Blob(t) => String::from_utf8_lossy(t).into_owned(),
            })
        };
        Ok(Row {
            name: s(0)?,
            description: s(1)?,
            version: s(2)?,
            bucket: s(3)?,
            manifest: s(4)?,
            binary: s(5)?,
            shortcut: s(6)?,
            dependency: s(7)?,
            suggest: s(8)?,
        })
    })?;
    rows.collect()
}

const COLUMNS: &str = "name, description, version, bucket, manifest, binary, shortcut, dependency, suggest";

/// `Get-LatestScoopDBRow`: the row with the newest version.
fn latest(rows: Vec<Row>) -> Option<Row> {
    let mut rows = rows.into_iter();
    let mut best = rows.next()?;
    for row in rows {
        if version::compare(&best.version, &row.version, None) == Ordering::Greater {
            best = row;
        }
    }
    Some(best)
}

/// `Find-ScoopDBItem $pattern -From name, binary, shortcut`: the newest row
/// of each app and bucket whose name, programs or shortcuts contain
/// `pattern` (SQLite's `LIKE`, so `%` and `_` are wildcards), ordered as
/// `Group-Object` orders them. None when there is no cache.
pub fn find(scoop: &Scoop, pattern: &str) -> Option<Result<Vec<Row>, String>> {
    if !path(scoop).is_file() {
        return None;
    }
    let like = if pattern.is_empty() { "%".to_string() } else { format!("%{pattern}%") };
    let run = || -> rusqlite::Result<Vec<Row>> {
        let c = open_read(scoop)?;
        match read_rows(&c, &format!("SELECT {COLUMNS} FROM app WHERE name LIKE ?1 OR binary LIKE ?1 OR shortcut LIKE ?1"), &[&like]) {
            Err(e) if no_table(&e) => Ok(Vec::new()),
            other => other,
        }
    };
    Some(run().map_err(|e| e.to_string()).map(|rows| {
        let mut groups: Vec<((String, String), Vec<Row>)> = Vec::new();
        for row in rows {
            let key = (row.name.to_lowercase(), row.bucket.to_lowercase());
            match groups.iter_mut().find(|(k, _)| *k == key) {
                Some((_, group)) => group.push(row),
                None => groups.push((key, vec![row])),
            }
        }
        groups.sort_by(|a, b| a.0.cmp(&b.0));
        groups.into_iter().filter_map(|(_, group)| latest(group)).collect()
    }))
}

/// `Get-ScoopDBItem $name $bucket $version`: the text of that manifest.
pub fn manifest_text(scoop: &Scoop, name: &str, bucket: &str, version: &str) -> Option<String> {
    if !path(scoop).is_file() {
        return None;
    }
    let c = open_read(scoop).ok()?;
    let rows =
        read_rows(&c, &format!("SELECT {COLUMNS} FROM app WHERE name = ?1 AND bucket = ?2 AND version = ?3"), &[&name, &bucket, &version])
            .ok()?;
    rows.into_iter().next().map(|r| r.manifest).filter(|m| !m.trim().is_empty())
}

/// Every row, as stored (for tests and comparisons).
pub fn all(scoop: &Scoop) -> Result<Vec<Row>, String> {
    let c = open_read(scoop).map_err(|e| e.to_string())?;
    read_rows(&c, &format!("SELECT {COLUMNS} FROM app"), &[]).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_as_scoops_powershell_writes_them() {
        let raw = r#"{"version":"1.2","description":"A tool","bin":["sub\\a.exe",["b.cmd","bee"],"run.sh"],
            "architecture":{"64bit":{"shortcuts":[["a.exe","Tools\\Tool A"]]}},"shortcuts":[["x.exe","X"]],
            "depends":["one","two"],"suggest":{"Java":["java/temurin","openjdk"],"Other":"x"}}"#;
        let r = row(Path::new(r"C:\scoop\buckets\main\bucket\tool.json"), raw, Arch::X64).unwrap();
        assert_eq!((r.name.as_str(), r.bucket.as_str(), r.version.as_str()), ("tool", "main", "1.2"));
        assert_eq!(r.binary, "a | bee | run.sh");
        assert_eq!(r.shortcut, "Tool A");
        assert_eq!(r.dependency, "one | two");
        assert_eq!(r.suggest, "java/temurin | openjdk | x");
        let r =
            row(Path::new(r"C:\s\buckets\x\y.json"), r#"{"version":"1","bin":[["a.exe","alias"]],"depends":"git"}"#, Arch::X86).unwrap();
        assert_eq!((r.binary.as_str(), r.shortcut.as_str(), r.dependency.as_str(), r.description.as_str()), ("alias", "", "git", ""));
        assert!(row(Path::new("a.json"), r#"{"description":"no version"}"#, Arch::X64).is_none());
        assert_eq!(bucket_of(r"C:\scoop\buckets\extras\bucket\a.json"), "extras");
        assert_eq!(bucket_of(r"C:\scoop\buckets\extras\a.json"), "extras");
    }

    /// The rows of a real installation against a copy of the `scoop.db`
    /// Scoop made of it: `RT_SCOOP_ROOT` and `RT_SCOOP_DB` (the copy).
    #[test]
    #[ignore]
    fn the_rows_scoop_makes() {
        let (Ok(root), Ok(db)) = (std::env::var("RT_SCOOP_ROOT"), std::env::var("RT_SCOOP_DB")) else { return };
        let c = Connection::open(db).unwrap();
        let stored = read_rows(&c, &format!("SELECT {COLUMNS} FROM app"), &[]).unwrap();
        let key = |r: &Row| (r.name.to_lowercase(), r.version.clone(), r.bucket.clone());
        let stored: std::collections::HashMap<_, _> = stored.into_iter().map(|r| (key(&r), r)).collect();
        let (mut same, mut missing, mut different) = (0, Vec::new(), Vec::new());
        for bucket in std::fs::read_dir(Path::new(&root).join("buckets")).unwrap().flatten() {
            let inner = bucket.path().join("bucket");
            let dir = if inner.is_dir() { inner } else { bucket.path() };
            for (_, file) in crate::buckets::manifests_under(&dir) {
                let Some(mine) = json::read_text(&file).and_then(|t| row(&file, t.trim_start_matches('\u{feff}'), Arch::X64)) else {
                    continue;
                };
                match stored.get(&key(&mine)) {
                    None => missing.push(file.display().to_string()),
                    Some(theirs) => {
                        let mut theirs = theirs.clone();
                        // Scoop reads the text with ReadAllText, which also drops a BOM.
                        theirs.manifest = theirs.manifest.trim_start_matches('\u{feff}').to_string();
                        if theirs == mine {
                            same += 1;
                        } else {
                            different.push(format!("{mine:?}\n  vs {theirs:?}"));
                        }
                    }
                }
            }
        }
        eprintln!("same {same}, missing {}, different {}", missing.len(), different.len());
        for m in missing.iter().take(10) {
            eprintln!("missing: {m}");
        }
        for d in different.iter().take(10) {
            let short: String = d.chars().take(1500).collect();
            eprintln!("different: {short}");
        }
        assert!(missing.is_empty() && different.is_empty());
    }
}
