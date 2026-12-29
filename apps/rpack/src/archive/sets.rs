//! Archives in several files read with `unarc-rs`: which files make a set (arj, ace, cab), the
//! volumes handed to the library, and several files read as one.

use super::{input, Error, Meter, Metered};
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

fn corrupt(why: &str) -> Error {
    Error::Corrupt(why.into())
}

fn le(b: &[u8], i: usize, n: usize) -> usize {
    b.get(i..i + n).map_or(0, |b| b.iter().rev().fold(0, |v, &x| v << 8 | x as usize))
}

/// The files of the set that `path` is in, in order; `path` alone when it is in none.
pub fn volumes(path: &Path) -> Vec<PathBuf> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let numbered = |c: char| ext.len() == 3 && ext.starts_with(c) && ext[1..].bytes().all(|b| b.is_ascii_digit());
    let set = match ext.as_str() {
        "arj" => named(path, "arj", 'a', 1),
        "ace" => named(path, "ace", 'c', 0),
        "cab" => cabinets(path),
        _ if numbered('a') => named(path, "arj", 'a', 1),
        _ if numbered('c') => named(path, "ace", 'c', 0),
        _ => Vec::new(),
    };
    if set.iter().any(|p| p == path) {
        set
    } else {
        vec![path.to_path_buf()]
    }
}

/// The files beside `path`, by their names in small letters.
fn beside(path: &Path) -> Vec<(String, PathBuf)> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let Ok(all) = std::fs::read_dir(dir) else { return Vec::new() };
    all.flatten().map(|e| (e.file_name().to_string_lossy().to_lowercase(), path.with_file_name(e.file_name()))).collect()
}

/// A set told by the names (`x.arj`, `x.a01`, `x.a02`...), as far as each volume says there is another.
fn named(path: &Path, first: &str, letter: char, from: usize) -> Vec<PathBuf> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    let beside = beside(path);
    let find = |ext: &str| beside.iter().find(|f| f.0 == format!("{stem}.{ext}")).map(|f| f.1.clone());
    let mut set = Vec::new();
    let mut next = find(first);
    while let Some(p) = next.filter(|p| belongs(p, first, set.len())) {
        let more = first == "ace" || start(&p, 9).is_some_and(|b| b[8] & 4 != 0);
        set.push(p);
        let n = set.len() - 1 + from;
        next = (more && n < 100).then(|| find(&format!("{letter}{n:02}"))).flatten();
    }
    set
}

fn start(path: &Path, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0; n];
    File::open(path).ok()?.read_exact(&mut b).ok()?;
    Some(b)
}

/// Whether a file is the volume `n` of a set.
fn belongs(path: &Path, kind: &str, n: usize) -> bool {
    match (kind, start(path, 18)) {
        ("arj", Some(b)) => b.starts_with(&[0x60, 0xEA]),
        ("ace", Some(b)) => &b[7..14] == b"**ACE**" && b[6] & 8 != 0 && b[17] as usize == n,
        _ => false,
    }
}

/// The volumes after the one being read, for the library, which asks for them one after the other.
/// (It numbers them by what it has read, which is wrong when files were skipped.)
pub struct Rest {
    paths: Vec<PathBuf>,
    pub next: AtomicUsize,
    read: Arc<AtomicU64>,
    missing: AtomicBool,
}

impl Rest {
    pub fn new(paths: &[PathBuf]) -> Arc<Rest> {
        Arc::new(Rest { paths: paths.to_vec(), next: AtomicUsize::new(1), read: Arc::default(), missing: AtomicBool::new(false) })
    }

    /// After a file: counts what was read of the other volumes, and says when one was not there.
    pub fn done(&self, meter: &Meter, e: Option<Error>) -> Option<Error> {
        meter.read.fetch_add(self.read.swap(0, Ordering::Relaxed), Ordering::Relaxed);
        let missing = self.missing.swap(false, Ordering::Relaxed);
        e.map(|e| if missing { corrupt("a volume is missing") } else { e })
    }
}

struct Counted(BufReader<File>, Arc<AtomicU64>);

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.0.read(buf)?;
        self.1.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl unarc_rs::VolumeProvider for Rest {
    fn open_volume(&self, _: u32) -> Option<Box<dyn Read + Send>> {
        let n = self.next.fetch_add(1, Ordering::Relaxed);
        let file = self.paths.get(n).and_then(|p| File::open(p).ok());
        if file.is_none() {
            self.missing.store(true, Ordering::Relaxed);
        }
        Some(Box::new(Counted(BufReader::new(file?), self.read.clone())))
    }
}

/// A piece of what several files make together.
enum Part {
    Bytes(Vec<u8>),
    /// Of this file, from here, this many bytes.
    File(usize, u64, u64),
}

impl Part {
    fn len(&self) -> u64 {
        match self {
            Part::Bytes(b) => b.len() as u64,
            Part::File(.., n) => *n,
        }
    }
}

/// Several files read as one.
pub struct Joined<'m> {
    files: Vec<(Metered<'m, BufReader<File>>, u64)>,
    /// Where each part starts.
    parts: Vec<(u64, Part)>,
    size: u64,
    at: u64,
}

impl<'m> Joined<'m> {
    fn new(paths: &[PathBuf], meter: &'m Meter, parts: Vec<Part>) -> Result<Joined<'m>, Error> {
        let files = paths.iter().map(|p| Ok((input(p, meter)?, 0))).collect::<io::Result<_>>()?;
        let mut joined = Joined { files, parts: Vec::new(), size: 0, at: 0 };
        for p in parts.into_iter().filter(|p| p.len() > 0) {
            let at = joined.size;
            joined.size += p.len();
            joined.parts.push((at, p));
        }
        Ok(joined)
    }
}

impl Read for Joined<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let i = self.parts.partition_point(|p| p.0 <= self.at);
        let Some((from, part)) = i.checked_sub(1).map(|i| &self.parts[i]) else { return Ok(0) };
        let inside = self.at - from;
        let left = part.len().saturating_sub(inside);
        let n = buf.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        if n == 0 {
            return Ok(0);
        }
        let n = match part {
            Part::Bytes(b) => {
                buf[..n].copy_from_slice(&b[inside as usize..][..n]);
                n
            }
            Part::File(f, from, _) => {
                let (file, at) = &mut self.files[*f];
                if *at != from + inside {
                    file.seek(SeekFrom::Start(from + inside))?;
                    *at = from + inside;
                }
                let n = file.read(&mut buf[..n])?;
                *at += n as u64;
                n
            }
        };
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Joined<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let at = match pos {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
            SeekFrom::End(n) => self.size.checked_add_signed(n),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// The volumes of an ace as one archive: each without its header, but the first. Also where each starts.
pub fn ace<'m>(paths: &[PathBuf], meter: &'m Meter) -> Result<(Joined<'m>, Vec<u64>), Error> {
    let (mut parts, mut starts, mut at) = (Vec::new(), Vec::new(), 0);
    for (n, p) in paths.iter().enumerate() {
        let len = std::fs::metadata(p)?.len();
        let header = start(p, 4).map_or(0, |b| 4 + le(&b, 2, 2) as u64);
        let from = if n == 0 { 0 } else { header.min(len) };
        parts.push(Part::File(n, from, len - from));
        starts.push(at);
        at += len - from;
    }
    Ok((Joined::new(paths, meter, parts)?, starts))
}

// ---------------------------------------------------------------- cabinets

/// What a file of a cabinet says instead of its folder, when that goes on in another cabinet.
const FROM_BEFORE: usize = 0xFFFD;
const TO_NEXT: usize = 0xFFFE;
const BOTH: usize = 0xFFFF;

/// The tables of a cabinet.
struct Cabinet {
    set: usize,
    number: usize,
    before: Option<String>,
    next: Option<String>,
    /// Bytes kept for others in each block.
    reserve: usize,
    /// Where the data of each folder starts, its blocks and its compression.
    folders: Vec<(u64, usize, usize)>,
    /// Each file as stored: 16 bytes, its folder at 8, then its name and a zero.
    files: Vec<Vec<u8>>,
}

impl Cabinet {
    /// Reads the header, and the tables if they are wanted.
    fn read(path: &Path, tables: bool) -> Result<Cabinet, Error> {
        let mut r = BufReader::new(File::open(path)?);
        let mut h = [0; 36];
        r.read_exact(&mut h)?;
        if !h.starts_with(b"MSCF") {
            return Err(corrupt("not a cabinet"));
        }
        let flags = le(&h, 30, 2);
        let mut kept = [0; 4];
        if flags & 4 != 0 {
            r.read_exact(&mut kept)?;
            r.seek_relative(le(&kept, 0, 2) as i64)?;
        }
        let mut names = [None, None];
        for (i, name) in names.iter_mut().enumerate() {
            if flags & (1 << i) != 0 {
                *name = Some(text(&mut r)?).map(|t| String::from_utf8_lossy(&t).to_lowercase());
                text(&mut r)?;
            }
        }
        let [before, next] = names;
        let (set, number) = (le(&h, 32, 2), le(&h, 34, 2));
        let mut c = Cabinet { set, number, before, next, reserve: kept[3] as usize, folders: Vec::new(), files: Vec::new() };
        if tables {
            for _ in 0..le(&h, 26, 2) {
                let mut b = [0; 8];
                r.read_exact(&mut b)?;
                r.seek_relative(kept[2] as i64)?;
                c.folders.push((le(&b, 0, 4) as u64, le(&b, 4, 2), le(&b, 6, 2)));
            }
            r.seek(SeekFrom::Start(le(&h, 16, 4) as u64))?;
            for _ in 0..le(&h, 28, 2) {
                let mut b = vec![0; 16];
                r.read_exact(&mut b)?;
                b.extend(text(&mut r)?);
                b.push(0);
                c.files.push(b);
            }
        }
        Ok(c)
    }

    /// Whether its first folder starts in the cabinet before.
    fn goes_on(&self) -> bool {
        self.files.iter().any(|f| matches!(le(f, 8, 2), FROM_BEFORE | BOTH))
    }
}

/// A name that ends in a zero (never longer than 256 bytes).
fn text(r: &mut impl BufRead) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    r.take(257).read_until(0, &mut out)?;
    match out.pop() {
        Some(0) => Ok(out),
        _ => Err(corrupt("a damaged name")),
    }
}

/// The cabinets of a set: each says the name of the next one, and of one before it (the one where its
/// first file starts, which may not be the last before it).
fn cabinets(path: &Path) -> Vec<PathBuf> {
    let Ok(here) = Cabinet::read(path, false) else { return Vec::new() };
    if here.before.is_none() && here.next.is_none() {
        return Vec::new();
    }
    let beside = beside(path);
    let find = |name: &Option<String>, right: &dyn Fn(usize) -> bool| {
        let p = &beside.iter().find(|f| Some(&f.0) == name.as_ref())?.1;
        let c = Cabinet::read(p, false).ok()?;
        (c.set == here.set && right(c.number)).then(|| (p.clone(), c))
    };
    let from = |path: PathBuf, name: Option<String>, number: usize| {
        let (mut set, mut name, mut number) = (vec![path], name, number);
        while let Some((p, c)) = find(&name, &|n| n == number + 1) {
            set.push(p);
            (name, number) = (c.next, c.number);
        }
        set
    };
    let (mut first, mut name, mut number) = (None, here.before.clone(), here.number);
    while let Some((p, c)) = find(&name, &|n| n < number) {
        first = Some((p, c.next, c.number));
        (name, number) = (c.before, c.number);
    }
    if let Some((p, next, number)) = first {
        let set = from(p, next, number);
        if set.iter().any(|p| p == path) {
            return set;
        }
    }
    // One between them is missing.
    from(path.to_path_buf(), here.next.clone(), here.number)
}
/// A folder of the whole set.
struct Folder {
    method: usize,
    blocks: usize,
    data: Vec<Part>,
    /// The parts so far of a block that goes on in the next cabinet, and their size.
    open: (Vec<Part>, usize),
}

impl Folder {
    /// Adds the blocks of one cabinet, one by one, joining the one that is in two.
    fn add(&mut self, n: usize, path: &Path, mut at: u64, blocks: usize, reserve: usize) -> Result<(), Error> {
        let mut r = BufReader::new(File::open(path)?);
        r.seek(SeekFrom::Start(at))?;
        for _ in 0..blocks {
            let mut h = [0; 8];
            r.read_exact(&mut h)?;
            let (packed, size) = (le(&h, 4, 2), le(&h, 6, 2));
            let whole = 8 + (reserve + packed) as u64;
            if size == 0 || self.open.1 > 0 {
                self.open.0.push(Part::File(n, at + 8 + reserve as u64, packed as u64));
                self.open.1 += packed;
                if size != 0 {
                    self.close(size, reserve)?;
                }
            } else {
                self.blocks += 1;
                match self.data.last_mut() {
                    Some(Part::File(f, from, len)) if *f == n && *from + *len == at => *len += whole,
                    _ => self.data.push(Part::File(n, at, whole)),
                }
            }
            r.seek_relative((reserve + packed) as i64)?;
            at += whole;
        }
        Ok(())
    }

    /// Writes the block kept open as one, with no checksum (each of its parts had its own).
    fn close(&mut self, size: usize, reserve: usize) -> Result<(), Error> {
        let (parts, packed) = std::mem::take(&mut self.open);
        let packed = u16::try_from(packed).map_err(|_| corrupt("a damaged block"))?;
        let mut h = vec![0; 8 + reserve];
        h[4..6].copy_from_slice(&packed.to_le_bytes());
        h[6..8].copy_from_slice(&(size as u16).to_le_bytes());
        self.data.push(Part::Bytes(h));
        self.data.extend(parts);
        self.blocks += 1;
        Ok(())
    }
}

/// The cabinets of a set as one cabinet.
pub fn cab<'m>(paths: &[PathBuf], meter: &'m Meter) -> Result<Joined<'m>, Error> {
    let cabs = paths.iter().map(|p| Cabinet::read(p, true)).collect::<Result<Vec<_>, _>>()?;
    let reserve = cabs[0].reserve;
    let (mut folders, mut files): (Vec<Folder>, Vec<Vec<u8>>) = (Vec::new(), Vec::new());
    for (n, c) in cabs.iter().enumerate() {
        if c.reserve != reserve {
            return Err(Error::Unsupported("several volumes".into()));
        }
        let len = std::fs::metadata(&paths[n])?.len();
        let joins = n > 0 && c.goes_on() && !folders.is_empty();
        let goes_on = cabs.get(n + 1).is_some_and(Cabinet::goes_on);
        let first = folders.len() - joins as usize;
        for (i, &(at, blocks, method)) in c.folders.iter().enumerate() {
            meter.check()?;
            if i > 0 || !joins {
                folders.push(Folder { method, blocks: 0, data: Vec::new(), open: (Vec::new(), 0) });
            }
            let Some(f) = folders.last_mut() else { continue };
            if (i == 0 && joins) || (i + 1 == c.folders.len() && goes_on) {
                f.add(n, &paths[n], at, blocks, reserve)?;
            } else {
                // Whole here: up to the next one, whatever is in it.
                let end = c.folders.get(i + 1).map(|f| f.0).filter(|e| *e >= at).unwrap_or(len);
                f.data.push(Part::File(n, at, end.saturating_sub(at)));
                f.blocks = blocks;
            }
        }
        for file in &c.files {
            let folder = match le(file, 8, 2) {
                // Listed in the cabinet before too.
                FROM_BEFORE | BOTH if joins => continue,
                TO_NEXT if goes_on => folders.len().saturating_sub(1),
                f @ (FROM_BEFORE | TO_NEXT | BOTH) => f,
                f => first + f,
            };
            let mut file = file.clone();
            file[8..10].copy_from_slice(&u16::try_from(folder).map_err(|_| corrupt("too many folders"))?.to_le_bytes());
            files.push(file);
        }
    }
    let few = |n: usize| u16::try_from(n).map(u16::to_le_bytes).map_err(|_| Error::Unsupported("several volumes".into()));
    let tables = 36 + 4 * (reserve > 0) as usize + 8 * folders.len();
    let mut at = (tables + files.iter().map(Vec::len).sum::<usize>()) as u64;
    let mut h = vec![0; 36];
    h[..4].copy_from_slice(b"MSCF");
    h[16..20].copy_from_slice(&(tables as u32).to_le_bytes());
    h[24..26].copy_from_slice(&[3, 1]);
    h[26..28].copy_from_slice(&few(folders.len())?);
    h[28..30].copy_from_slice(&few(files.len())?);
    if reserve > 0 {
        h[30] = 4;
        h.extend([0, 0, 0, reserve as u8]);
    }
    let mut data = Vec::new();
    for f in folders {
        let from = u32::try_from(at).map_err(|_| Error::Unsupported("larger than 4 GB".into()))?;
        h.extend(from.to_le_bytes());
        h.extend(few(f.blocks)?);
        h.extend((f.method as u16).to_le_bytes());
        at += f.data.iter().map(Part::len).sum::<u64>();
        data.extend(f.data);
    }
    h.extend(files.concat());
    data.insert(0, Part::Bytes(h));
    Joined::new(paths, meter, data)
}

/// The sizes of the files of a set, together.
pub fn size(paths: &[PathBuf]) -> u64 {
    paths.iter().filter_map(|p| std::fs::metadata(p).ok()).map(|m| m.len()).sum()
}
