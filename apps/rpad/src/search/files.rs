//! Find in files: walks a folder on a background thread and reports
//! matching lines. Binary files, very large files and common build/VCS
//! folders are skipped. Cancellable at any time.

use super::{plan_replace_all, Planned};
use crate::i18n::tr;
use crate::io::encoding::{decode, system_legacy};
use crate::io::file;
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// 0-based line number.
    pub line: usize,
    /// Line text (truncated for display).
    pub text: String,
    /// Match position within `text` (char columns).
    pub col: (usize, usize),
}

pub const MAX_FILE: u64 = 32 * 1024 * 1024;
pub const MAX_HITS: usize = 20_000;
const SKIP_DIRS: &[&str] = &[".git", ".hg", ".svn", "node_modules", "target", ".vs", "bin", "obj", "__pycache__", ".idea"];

/// `*.rs;*.toml` style filter (empty = all files).
pub fn matches_filter(name: &str, filter: &str) -> bool {
    let pats: Vec<&str> = filter.split([';', ',']).map(str::trim).filter(|p| !p.is_empty()).collect();
    if pats.is_empty() {
        return true;
    }
    let lower = name.to_lowercase();
    pats.iter().any(|p| glob(&p.to_lowercase(), &lower))
}

fn glob(p: &str, s: &str) -> bool {
    let (pb, sb) = (p.as_bytes(), s.as_bytes());
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < sb.len() {
        if pi < pb.len() && (pb[pi] == b'?' || pb[pi] == sb[si]) {
            pi += 1;
            si += 1;
        } else if pi < pb.len() && pb[pi] == b'*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(sp) = star {
            pi = sp + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < pb.len() && pb[pi] == b'*' {
        pi += 1;
    }
    pi == pb.len()
}

pub struct Progress {
    pub files_searched: usize,
    pub done: bool,
}

/// Searches `root` recursively. `on_hits` receives batches of results and
/// progress; return value of the callback is ignored. Stops when `cancel`
/// is set or `MAX_HITS` is reached.
pub fn search(root: &Path, filter: &str, re: &Regex, cancel: &Arc<AtomicBool>, mut on_hits: impl FnMut(Vec<Hit>, Progress)) {
    let mut stack = vec![root.to_path_buf()];
    let mut total = 0usize;
    let mut files = 0usize;
    let mut batch = Vec::new();
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || total >= MAX_HITS {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut entries: Vec<_> = rd.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries.into_iter().rev() {
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if ft.is_dir() {
                if !SKIP_DIRS.contains(&name.as_str()) {
                    stack.push(e.path());
                }
                continue;
            }
            if !ft.is_file() || !matches_filter(&name, filter) {
                continue;
            }
            if e.metadata().map_or(true, |m| m.len() > MAX_FILE) {
                continue;
            }
            let Ok(bytes) = std::fs::read(e.path()) else { continue };
            if bytes[..bytes.len().min(8000)].contains(&0) && !(bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF])) {
                continue; // binary
            }
            files += 1;
            let d = decode(&bytes, None, system_legacy());
            if d.binary {
                continue;
            }
            for (i, line) in d.text.lines().enumerate() {
                if let Some(m) = re.find(line) {
                    let (text, col) = display_line(line, m.start(), m.end());
                    batch.push(Hit { path: e.path(), line: i, text, col });
                    total += 1;
                    if total >= MAX_HITS {
                        break;
                    }
                }
            }
            if batch.len() >= 200 {
                on_hits(std::mem::take(&mut batch), Progress { files_searched: files, done: false });
            }
            if cancel.load(Ordering::Relaxed) {
                break;
            }
        }
    }
    on_hits(batch, Progress { files_searched: files, done: true });
}

/// Every replacement in `text`, looked for line by line as [`search`] does (an expression never spans lines).
pub fn plan_lines(text: &str, re: &Regex, replacement: &str, regex_mode: bool) -> Vec<Planned> {
    let mut out = Vec::new();
    let mut at = 0;
    for l in text.split_inclusive('\n') {
        let line = l.strip_suffix('\n').unwrap_or(l);
        out.extend(plan_replace_all(line, re, replacement, regex_mode, (0, line.len())).into_iter().map(|p| Planned {
            start: at + p.start,
            end: at + p.end,
            text: p.text,
        }));
        at += l.len();
    }
    out
}

/// Replaces in one file, and returns how many. A file that could not be written back exactly as it was, but for the
/// replacements, is left alone, and the reason is the error. `keep` makes a copy of the file first.
pub fn replace_in(
    path: &Path,
    re: &Regex,
    replacement: &str,
    regex_mode: bool,
    keep: impl Fn(&Path) -> std::io::Result<()>,
) -> Result<usize, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let d = decode(&bytes, None, system_legacy());
    let plan = if d.binary { Vec::new() } else { plan_lines(&d.text, re, replacement, regex_mode) };
    if plan.is_empty() {
        return Ok(0);
    }
    if d.mixed_eol() {
        return Err(tr("It has mixed line endings. Open it and replace there."));
    }
    let encode = |t: &str| file::encode_rope(&ropey::Rope::from_str(t), d.enc, d.eol);
    if d.lossy || encode(&d.text).ok().as_deref() != Some(&bytes[..]) {
        return Err(tr("Its encoding is not certain. Open it and replace there."));
    }
    let mut new = String::with_capacity(d.text.len());
    let mut at = 0;
    for p in &plan {
        new.push_str(&d.text[at..p.start]);
        new.push_str(&p.text);
        at = p.end;
    }
    new.push_str(&d.text[at..]);
    let out = encode(&new).map_err(|e| file::SaveError::Encode(e).to_string())?;
    if std::fs::metadata(path).is_ok_and(|m| m.permissions().readonly()) {
        return Err(file::SaveError::ReadOnly.to_string());
    }
    keep(path).map_err(|e| e.to_string())?;
    file::write_bytes(path, &out).map_err(|e| e.to_string())?;
    Ok(plan.len())
}

/// Trims a long line around the match; returns text and char columns.
fn display_line(line: &str, start: usize, end: usize) -> (String, (usize, usize)) {
    let pre: String = line[..start].chars().rev().take(60).collect::<Vec<_>>().into_iter().rev().collect();
    let cut = line[..start].chars().count() > 60;
    let m: String = line[start..end].chars().take(200).collect();
    let post: String = line[end..].chars().take(200).collect();
    let prefix = if cut { "…" } else { "" };
    let pre = format!("{prefix}{}", pre.trim_start());
    let c0 = pre.chars().count();
    let c1 = c0 + m.chars().count();
    (format!("{pre}{m}{post}").replace('\t', " "), (c0, c1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters() {
        assert!(matches_filter("main.rs", "*.rs;*.toml"));
        assert!(matches_filter("Cargo.TOML", "*.rs, *.toml"));
        assert!(!matches_filter("a.txt", "*.rs"));
        assert!(matches_filter("anything", ""));
        assert!(matches_filter("data1.csv", "data?.csv"));
    }

    #[test]
    fn replaces_and_keeps_the_rest_of_the_file() {
        let root = std::env::temp_dir().join(format!("rpad-rif-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let p = root.join("a.txt");
        let kept = std::cell::Cell::new(0);
        let run = |body: &[u8], find: &str, with: &str| {
            std::fs::write(&p, body).unwrap();
            let r = replace_in(&p, &Regex::new(find).unwrap(), with, true, |_| {
                kept.set(kept.get() + 1);
                Ok(())
            });
            (r, std::fs::read(&p).unwrap())
        };
        let (r, b) = run(b"\xEF\xBB\xBFfoo 1\r\nbar\r\nfoo 2 foo 3", r"foo (\d)", "x$1");
        assert_eq!((r, b), (Ok(3), b"\xEF\xBB\xBFx1\r\nbar\r\nx2 x3".to_vec()));
        // A new line takes the ending of the file; spaces at the end of a line do not take the line break.
        assert_eq!(run(b"a;b\r\n", ";", "\\n").1, b"a\r\nb\r\n");
        assert_eq!(run(b"a  \n\nb \n", r"\s+$", "").1, b"a\n\nb\n");
        assert_eq!(kept.get(), 3);
        // Left alone.
        for body in [&b"foo\r\nfoo\n"[..], b"foo\0foo", b"nothing"] {
            let (r, b) = run(body, "foo", "x");
            assert!(r != Ok(1) && b == body, "{r:?}");
        }
        assert_eq!(kept.get(), 3);
        // No copy, no change.
        std::fs::write(&p, "foo").unwrap();
        assert!(replace_in(&p, &Regex::new("foo").unwrap(), "x", false, |_| Err(std::io::Error::other("full"))).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"foo");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn searches_a_tree() {
        let root = std::env::temp_dir().join(format!("rpad-fif-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::write(root.join("a.txt"), "hello\nworld hello\n").unwrap();
        std::fs::write(root.join("sub").join("b.rs"), "fn hello() {}\n").unwrap();
        std::fs::write(root.join(".git").join("c.txt"), "hello").unwrap();
        std::fs::write(root.join("bin.dat"), b"hello\0\0\0").unwrap();
        let re = Regex::new("hello").unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut hits = Vec::new();
        let mut done = false;
        search(&root, "", &re, &cancel, |h, p| {
            hits.extend(h);
            done |= p.done;
        });
        assert!(done);
        assert_eq!(hits.len(), 3);
        assert!(hits.iter().any(|h| h.path.ends_with("b.rs") && h.line == 0 && h.col == (3, 8)));
        let mut only_rs = Vec::new();
        search(&root, "*.rs", &re, &cancel, |h, _| only_rs.extend(h));
        assert_eq!(only_rs.len(), 1);
        let _ = std::fs::remove_dir_all(root);
    }
}
