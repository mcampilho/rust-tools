//! The indentation of one document: what its `.editorconfig` says, or what its own text uses.

use crate::syntax::{self, lang::Family, Lang};
use regex::Regex;
use ropey::Rope;
use std::path::Path;

/// Lines looked at to find out how a file is indented.
const SAMPLE: usize = 5000;
/// Folders looked at, upwards, for `.editorconfig` files.
const MAX_LEVELS: usize = 40;
const MAX_CONFIG: u64 = 256 * 1024;

/// `None` follows the setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Indent {
    pub tabs: Option<bool>,
    pub width: Option<usize>,
}

impl Indent {
    pub fn is_own(&self) -> bool {
        self.tabs.is_some() || self.width.is_some()
    }
}

/// The indentation for a document: `.editorconfig` first, then the text, then what the kind of file requires.
pub fn find(path: Option<&Path>, text: &Rope, lang: Lang) -> Indent {
    let config = path.map(editorconfig).unwrap_or_default();
    if config.tabs.is_some() && config.width.is_some() {
        return config;
    }
    let mut own = detect(text, lang);
    if own.tabs.is_none() && (lang == Lang::Go || path.is_some_and(is_makefile)) {
        own.tabs = Some(true);
    }
    // A width found for spaces says nothing about tabs.
    let same_style = config.tabs.is_none() || config.tabs == own.tabs;
    Indent { tabs: config.tabs.or(own.tabs), width: config.width.or(if same_style { own.width } else { None }) }
}

/// Recipes in a makefile must begin with a tab.
fn is_makefile(p: &Path) -> bool {
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(name.as_str(), "makefile" | "gnumakefile" | "bsdmakefile") || name.ends_with(".mk") || name.ends_with(".mak")
}

/// What the text uses: tabs, or how many spaces a line is indented more than the one before it.
pub fn detect(text: &Rope, lang: Lang) -> Indent {
    // Prose may have a few indented lines without being indented: it needs more of them.
    let prose = matches!(lang, Lang::Plain | Lang::Markdown) || syntax::def(lang).family == Family::Doc;
    let sure = if prose { 3 } else { 1 };
    let (mut tabs, mut spaces) = (0usize, 0usize);
    let mut steps = [0usize; 9];
    let mut before = Some(0usize);
    for line in text.lines().take(SAMPLE) {
        let mut n = 0;
        let mut first = None;
        for c in line.chars() {
            if c == ' ' {
                n += 1;
            } else {
                first = Some(c);
                break;
            }
        }
        match first {
            None | Some('\n' | '\r') => continue,
            // The middle of a block comment is one space further in.
            Some('*') => continue,
            Some('\t') => {
                if n == 0 {
                    tabs += 1;
                }
                before = None;
                continue;
            }
            Some(_) => {}
        }
        if n > 0 {
            spaces += 1;
        }
        if let Some(b) = before.filter(|&b| n > b) {
            if !matches!(n - b, 2 | 3 | 4 | 8) {
                // Aligned with something in the line above, not one level in.
                continue;
            }
            steps[n - b] += 1;
        }
        before = Some(n);
    }
    if tabs >= sure && tabs > spaces {
        return Indent { tabs: Some(true), width: None };
    }
    let best = [2, 3, 4, 8].into_iter().rev().max_by_key(|&w| steps[w]).filter(|&w| steps[w] >= sure);
    Indent { tabs: best.map(|_| false), width: best }
}

// ---------------------------------------------------------------- .editorconfig

/// The indentation the `.editorconfig` files above `path` give it (the nearest one wins).
pub fn editorconfig(path: &Path) -> Indent {
    let mut found = Vec::new();
    for dir in path.ancestors().skip(1).take(MAX_LEVELS) {
        let file = dir.join(".editorconfig");
        if !std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= MAX_CONFIG) {
            continue;
        }
        let Ok(bytes) = std::fs::read(&file) else { continue };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let rel = path.strip_prefix(dir).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let root = is_root(&text);
        found.push((text, rel));
        if root {
            break;
        }
    }
    let mut c = Config::default();
    for (text, rel) in found.iter().rev() {
        c.read(text, rel);
    }
    c.indent()
}

fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.trim_start_matches('\u{FEFF}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(['#', ';']))
}

fn pair(line: &str) -> Option<(String, String)> {
    let (k, v) = line.split_once('=')?;
    // A comment may follow the value.
    let v = v.split(" #").next().unwrap_or(v).split(" ;").next().unwrap_or(v);
    Some((k.trim().to_lowercase(), v.trim().to_lowercase()))
}

fn is_root(text: &str) -> bool {
    lines(text).take_while(|l| !l.starts_with('[')).filter_map(pair).any(|(k, v)| k == "root" && v == "true")
}

#[derive(Default)]
struct Config {
    style: Option<String>,
    size: Option<String>,
    tab: Option<String>,
}

impl Config {
    fn read(&mut self, text: &str, rel: &str) {
        let mut on = false;
        for l in lines(text) {
            if let Some(glob) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                on = matches(glob, rel);
            } else if let Some((k, v)) = pair(l).filter(|_| on) {
                let v = (v != "unset").then_some(v);
                match k.as_str() {
                    "indent_style" => self.style = v,
                    "indent_size" => self.size = v,
                    "tab_width" => self.tab = v,
                    _ => {}
                }
            }
        }
    }

    fn indent(&self) -> Indent {
        let num = |v: &Option<String>| v.as_ref().and_then(|s| s.parse::<usize>().ok()).filter(|n| (1..=16).contains(n));
        let tabs = match self.style.as_deref() {
            Some("tab") => Some(true),
            Some("space") => Some(false),
            _ => None,
        };
        let (size, tab) = (num(&self.size), num(&self.tab));
        Indent { tabs, width: if tabs == Some(true) { tab.or(size) } else { size.or(tab) } }
    }
}

/// Whether the section name `glob` covers the file `rel` (relative to the folder of the `.editorconfig`).
fn matches(glob: &str, rel: &str) -> bool {
    let pattern = match glob.strip_prefix('/') {
        Some(g) => to_regex(g),
        None if glob.contains('/') => to_regex(glob),
        None => format!("(?:.*/)?{}", to_regex(glob)),
    };
    Regex::new(&format!("^(?:{pattern})$")).is_ok_and(|r| r.is_match(rel))
}

fn to_regex(glob: &str) -> String {
    let c: Vec<char> = glob.chars().collect();
    let mut out = String::new();
    let mut open = 0;
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '*' if c.get(i + 1) == Some(&'*') => {
                i += 1;
                if c.get(i + 1) == Some(&'/') {
                    i += 1;
                    out.push_str("(?:.*/)?");
                } else {
                    out.push_str(".*");
                }
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            '[' => match c[i + 1..].iter().position(|&x| x == ']').filter(|&n| n > 0) {
                Some(n) => {
                    let inner = &c[i + 1..i + 1 + n];
                    let (not, inner) = if inner[0] == '!' { ("^", &inner[1..]) } else { ("", inner) };
                    out.push_str(&format!("[{not}"));
                    for &x in inner {
                        if x != '-' && !x.is_alphanumeric() {
                            out.push('\\');
                        }
                        out.push(x);
                    }
                    out.push(']');
                    i += n + 1;
                }
                None => out.push_str("\\["),
            },
            '{' => {
                let close = closing(&c, i);
                let inner: String = close.map(|e| c[i + 1..e].iter().collect()).unwrap_or_default();
                let range = inner.split_once("..").and_then(|(a, b)| Some((a.parse::<i64>().ok()?, b.parse::<i64>().ok()?)));
                match (close, range) {
                    (Some(e), Some((a, b))) if (b - a).unsigned_abs() <= 1000 => {
                        let all: Vec<String> = (a.min(b)..=a.max(b)).map(|n| n.to_string()).collect();
                        out.push_str(&format!("(?:{})", all.join("|")));
                        i = e;
                    }
                    (Some(_), _) if inner.contains(',') => {
                        out.push_str("(?:");
                        open += 1;
                    }
                    _ => out.push_str("\\{"),
                }
            }
            ',' if open > 0 => out.push('|'),
            '}' if open > 0 => {
                out.push(')');
                open -= 1;
            }
            '\\' if i + 1 < c.len() => {
                i += 1;
                out.push_str(&regex::escape(&c[i].to_string()));
            }
            x => out.push_str(&regex::escape(&x.to_string())),
        }
        i += 1;
    }
    out
}

/// The brace that closes the one at `at`.
fn closing(c: &[char], at: usize) -> Option<usize> {
    let mut depth = 0;
    for (i, &x) in c.iter().enumerate().skip(at) {
        match x {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str, lang: Lang) -> (Option<bool>, Option<usize>) {
        let i = detect(&Rope::from_str(text), lang);
        (i.tabs, i.width)
    }

    #[test]
    fn the_text_tells_its_indentation() {
        assert_eq!(of("fn a() {\n    b();\n}\n", Lang::Rust), (Some(false), Some(4)));
        assert_eq!(of("{\n  \"a\": {\n    \"b\": 1\n  }\n}\n", Lang::Json), (Some(false), Some(2)));
        assert_eq!(of("fn a() {\n\tb();\n}\n", Lang::Rust), (Some(true), None));
        assert_eq!(of("fn a() {}\n", Lang::Rust), (None, None));
        // Aligned arguments and block comments do not count.
        assert_eq!(of("/*\n * x\n */\nint a(int b,\n      int c) {\n  d();\n}\n", Lang::C), (Some(false), Some(2)));
        // One indented line does not make prose indented.
        assert_eq!(of("Dear all,\n    hello\nbye\n", Lang::Plain), (None, None));
    }

    #[test]
    fn section_names() {
        for (glob, file, yes) in [
            ("*", "a/b.rs", true),
            ("*.rs", "src/b.rs", true),
            ("*.rs", "b.rsx", false),
            ("/*.rs", "src/b.rs", false),
            ("src/*.rs", "src/b.rs", true),
            ("src/*.rs", "src/x/b.rs", false),
            ("src/**.rs", "src/x/b.rs", true),
            ("**/x/*.rs", "x/b.rs", true),
            ("*.{js,ts}", "a.ts", true),
            ("*.{js,ts}", "a.tsx", false),
            ("{Makefile,*.mk}", "lib/Makefile", true),
            ("v{1..3}.txt", "v2.txt", true),
            ("v{1..3}.txt", "v4.txt", false),
            ("[ab].txt", "b.txt", true),
            ("[!ab].txt", "b.txt", false),
            ("a{b}.txt", "a{b}.txt", true),
            ("file?.txt", "file1.txt", true),
            ("[", "x", false),
        ] {
            assert_eq!(matches(glob, file), yes, "{glob} {file}");
        }
    }

    #[test]
    fn editorconfig_files_are_read_up_to_the_root() {
        let dir = std::env::temp_dir().join(format!("rpad-editorconfig-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(
            dir.join(".editorconfig"),
            "root = true\n\n[*]\nindent_style = space\nindent_size = 8 ; wide\n[*.go]\nindent_style=tab\ntab_width=3\n",
        )
        .unwrap();
        std::fs::write(sub.join(".editorconfig"), "[*.rs]\nindent_size = 2\n").unwrap();
        let t = |p: &Path, text: &str| {
            let i = find(Some(p), &Rope::from_str(text), Lang::Plain);
            (i.tabs, i.width)
        };
        assert_eq!(t(&dir.join("a.rs"), ""), (Some(false), Some(8)));
        assert_eq!(t(&sub.join("a.rs"), "\ta\n\ta\n\ta\n"), (Some(false), Some(2)), "it wins over the text");
        assert_eq!(t(&sub.join("a.go"), ""), (Some(true), Some(3)));
        std::fs::write(dir.join(".editorconfig"), "root = true\n").unwrap();
        assert_eq!(t(&dir.join("Makefile"), ""), (Some(true), None));
        let _ = std::fs::remove_dir_all(dir);
    }
}
