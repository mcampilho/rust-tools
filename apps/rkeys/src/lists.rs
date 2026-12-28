//! The lists that sequences name as `<phrases 1>` (the next line) or
//! `<?phrases 1>` (a line at random): one text file each, `phrases 1.txt`, a
//! line per item, in the `lists` folder next to the macros, for every
//! program. The files are read when a macro starts, so a change shows at
//! once; the line each list used last is kept in `lists.txt`, so the next one
//! follows after rkeys starts again.

use crate::sequence::Step;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The folder of the lists, in the data folder.
pub const FOLDER: &str = "lists";
/// The line each list used last, in the data folder.
const POSITIONS: &str = "lists.txt";

pub fn folder(dir: &Path) -> PathBuf {
    dir.join(FOLDER)
}

/// The file of list `name`.
pub fn file(dir: &Path, name: &str) -> PathBuf {
    folder(dir).join(format!("{name}.txt"))
}

/// The text of a file: UTF-8 or UTF-16 (with their marks), else UTF-8, else
/// Windows-1252 (what older editors wrote).
pub fn decode(bytes: &[u8]) -> String {
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(b).into_owned();
    }
    let utf16 = |b: &[u8], le: bool| {
        let units: Vec<u16> =
            b.as_chunks::<2>().0.iter().map(|&c| if le { u16::from_le_bytes(c) } else { u16::from_be_bytes(c) }).collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(b) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(b, true);
    }
    if let Some(b) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(b, false);
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| windows_1252(b)).collect(),
    }
}

/// A byte of Windows-1252.
fn windows_1252(b: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}', '\u{90}', '‘', '’', '“', '”', '•',
        '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9F => HIGH[(b - 0x80) as usize],
        _ => b as char,
    }
}

/// The items of a list: its lines, without the blank ones.
pub fn items(text: &str) -> Vec<String> {
    text.lines().map(|l| l.trim_end_matches('\r')).filter(|l| !l.trim().is_empty()).map(str::to_string).collect()
}

/// The items of list `name` (none when there is no such file).
pub fn read(dir: &Path, name: &str) -> Vec<String> {
    std::fs::read(file(dir, name)).map(|b| items(&decode(&b))).unwrap_or_default()
}

/// The lists in the folder, with how many items each has, by name.
pub fn all(dir: &Path) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = std::fs::read_dir(folder(dir))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let txt = p.extension().is_some_and(|x| x.eq_ignore_ascii_case("txt"));
            let name = p.file_stem()?.to_string_lossy().into_owned();
            (txt && p.is_file()).then(|| (name.clone(), read(dir, &name).len()))
        })
        .collect();
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out
}

/// The names of the lists `steps` use that have no items.
pub fn missing(dir: &Path, steps: &[Step]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for s in steps {
        if let Step::List { name, .. } = s {
            if !out.iter().any(|n| n.eq_ignore_ascii_case(name)) && read(dir, name).is_empty() {
                out.push(name.clone());
            }
        }
    }
    out
}

/// Which item of `len` comes: the one after `last`, or (`random`) any but
/// `last`, chosen by `seed`.
pub fn pick(len: usize, last: Option<usize>, random: bool, seed: u64) -> usize {
    if len <= 1 {
        return 0;
    }
    match (random, last.filter(|&l| l < len)) {
        (false, Some(l)) => (l + 1) % len,
        (false, None) => 0,
        (true, Some(l)) => {
            let r = (seed % (len as u64 - 1)) as usize;
            if r >= l {
                r + 1
            } else {
                r
            }
        }
        (true, None) => (seed % len as u64) as usize,
    }
}

/// The lists as the sender uses them: the line each used last.
pub struct Lists {
    dir: PathBuf,
    last: HashMap<String, usize>,
}

impl Lists {
    pub fn load(dir: &Path) -> Lists {
        let text = std::fs::read(dir.join(POSITIONS)).map(|b| decode(&b)).unwrap_or_default();
        let last = text
            .lines()
            .filter_map(|l| {
                let (name, n) = l.rsplit_once('=')?;
                Some((name.trim().to_lowercase(), n.trim().parse().ok()?))
            })
            .collect();
        Lists { dir: dir.to_path_buf(), last }
    }

    /// `steps` with each list replaced by one of its items. Err with the name
    /// of a list that is missing or empty: then nothing moves on.
    pub fn fill(&mut self, steps: &[Step], seed: &mut dyn FnMut() -> u64) -> Result<Vec<Step>, String> {
        if !steps.iter().any(|s| matches!(s, Step::List { .. })) {
            return Ok(steps.to_vec());
        }
        let mut read_ones: HashMap<String, Vec<String>> = HashMap::new();
        for s in steps {
            if let Step::List { name, .. } = s {
                if let std::collections::hash_map::Entry::Vacant(e) = read_ones.entry(name.to_lowercase()) {
                    let items = read(&self.dir, name);
                    if items.is_empty() {
                        return Err(name.clone());
                    }
                    e.insert(items);
                }
            }
        }
        let mut out: Vec<Step> = Vec::new();
        for s in steps {
            let text = match s {
                Step::List { name, random } => {
                    let key = name.to_lowercase();
                    let items = &read_ones[&key];
                    let i = pick(items.len(), self.last.get(&key).copied(), *random, seed());
                    self.last.insert(key, i);
                    items[i].clone()
                }
                Step::Text(t) => t.clone(),
                _ => {
                    out.push(s.clone());
                    continue;
                }
            };
            // Text after text is one step, as `parse` makes them.
            match out.last_mut() {
                Some(Step::Text(t)) => t.push_str(&text),
                _ => out.push(Step::Text(text)),
            }
        }
        self.save();
        Ok(out)
    }

    /// Writes the positions (a temporary file, then renamed).
    fn save(&self) {
        let mut names: Vec<_> = self.last.iter().collect();
        names.sort();
        let text: String = names.iter().map(|(n, i)| format!("{n}={i}\n")).collect();
        let path = self.dir.join(POSITIONS);
        let tmp = path.with_extension("tmp");
        if std::fs::create_dir_all(&self.dir).is_ok() && std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sequence::parse;

    fn folder_with(test: &str, lists: &[(&str, &[u8])]) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("test-lists").join(test);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(folder(&dir)).unwrap();
        for (name, bytes) in lists {
            std::fs::write(file(&dir, name), bytes).unwrap();
        }
        dir
    }

    fn texts(steps: &[Step]) -> Vec<String> {
        steps.iter().filter_map(|s| if let Step::Text(t) = s { Some(t.clone()) } else { None }).collect()
    }

    #[test]
    fn files_are_read_in_any_encoding() {
        assert_eq!(items(&decode(b"\xEF\xBB\xBFum\r\n\r\n  \ndois tr\xC3\xAAs\n")), ["um", "dois três"]);
        assert_eq!(items(&decode(b"ol\xE1 \x80\n")), ["olá €"]);
        assert_eq!(items(&decode(&[0xFF, 0xFE, b'a', 0, b'\n', 0, 0xE7, 0])), ["a", "ç"]);
        assert_eq!(items(&decode(&[0xFE, 0xFF, 0, b'b'])), ["b"]);
    }

    #[test]
    fn a_list_between_keys_is_typed() {
        let dir = folder_with("between", &[("frases1", b"frase numero 1\r\npalavra 2\r\nfrase num 3\r\n")]);
        let mut lists = Lists::load(&dir);
        let steps = lists.fill(&parse("ENTER <frases1> ENTER").unwrap(), &mut || 0).unwrap();
        assert_eq!(texts(&steps), ["frase numero 1"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picks_go_round_or_never_repeat() {
        assert_eq!(pick(3, None, false, 9), 0);
        assert_eq!(pick(3, Some(0), false, 9), 1);
        assert_eq!(pick(3, Some(2), false, 9), 0);
        assert_eq!(pick(3, Some(7), false, 9), 0, "a list that got shorter starts again");
        assert_eq!(pick(1, Some(0), true, 5), 0);
        for seed in 0..50 {
            assert_ne!(pick(4, Some(2), true, seed), 2);
            assert!(pick(4, None, true, seed) < 4);
        }
    }

    #[test]
    fn lists_are_filled_in_and_remember_where_they_were() {
        let dir = folder_with("fill", &[("frases 1", "um\ndois\ntrês\n".as_bytes()), ("vazia", b"\n \n")]);
        // In any case on Windows, where file names have none.
        let steps = parse(if cfg!(windows) { "CTRL+F <Frases 1> ENTER" } else { "CTRL+F <frases 1> ENTER" }).unwrap();
        let mut lists = Lists::load(&dir);
        let mut zero = || 0;
        assert_eq!(texts(&lists.fill(&steps, &mut zero).unwrap()), ["um"]);
        assert_eq!(texts(&lists.fill(&steps, &mut zero).unwrap()), ["dois"]);
        // Kept after rkeys starts again.
        let mut again = Lists::load(&dir);
        assert_eq!(texts(&again.fill(&steps, &mut zero).unwrap()), ["três"]);
        assert_eq!(texts(&again.fill(&steps, &mut zero).unwrap()), ["um"]);
        // Text around joins the item; at random never the same twice in a row.
        let steps = parse("a <?frases 1> b").unwrap();
        assert_eq!(texts(&again.fill(&steps, &mut zero).unwrap()), ["a dois b"]);
        assert_eq!(texts(&again.fill(&steps, &mut zero).unwrap()), ["a um b"]);
        // A list missing or empty: nothing moves on.
        assert_eq!(again.fill(&parse("<frases 1> <vazia>").unwrap(), &mut zero), Err("vazia".into()));
        assert_eq!(again.fill(&parse("<outra>").unwrap(), &mut zero), Err("outra".into()));
        assert_eq!(texts(&again.fill(&parse("<frases 1>").unwrap(), &mut zero).unwrap()), ["dois"]);
        assert_eq!(missing(&dir, &parse("<frases 1> <vazia> <outra> <VAZIA>").unwrap()), ["vazia", "outra"]);
        assert_eq!(all(&dir), [("frases 1".to_string(), 3), ("vazia".to_string(), 0)]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
