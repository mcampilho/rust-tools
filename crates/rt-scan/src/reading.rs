//! The last reading of a folder, kept in a file, so that the next one reads
//! again only the folders that changed (see `journal`).
//!
//! It holds every folder read, by its number (file reference): its entries
//! with their sizes, dates and numbers. The next
//! reading starts at the root and takes each folder from here, or from the
//! disk when the journal says it changed, when it is not here (new, or it
//! could not be read) or when anything looks wrong. A folder that moved keeps
//! its number, and so do the ones inside it.
//!
//! The file is only a cache: with a wrong checksum, too old, of another
//! journal or missing, everything is read. Few small files are kept (`prune`).

use crate::journal::Position;
use crate::model::{Entry, Kind, F_CLOUD};
use crate::Raw;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"RTREAD02";
/// Magic, serial, root, journal, next, time taken, number of folders.
const HEADER: usize = 8 + 4 + 8 + 8 + 8 + 8 + 4;
/// A larger reading is not kept.
const MOST_BYTES: usize = 192 << 20;
/// All the readings kept together.
const MOST_KEPT: u64 = 400 << 20;
/// Older ones are not trusted: a change made by another system (a dual boot)
/// is not in the journal, so everything is read now and then.
const OLDEST: i64 = 7 * 86_400;
const EXTENSION: &str = "reading";

/// Which folder of which volume, and where the journal was before reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Head {
    pub serial: u32,
    pub root: u64,
    pub at: Position,
    /// Seconds since 1970.
    pub taken: i64,
}

/// A folder as it was read.
pub(crate) struct Listing {
    pub raws: Vec<Raw>,
    /// Its own date (0: not known).
    pub mtime: i64,
}

/// Collects the folders of a reading under way.
#[derive(Default)]
pub(crate) struct Writer {
    buf: Vec<u8>,
    dirs: u32,
    pub entries: usize,
    full: bool,
}

impl Writer {
    /// Adds the folder with this number. One without a number cannot be kept.
    pub fn add(&mut self, id: u64, l: &Listing) {
        if id == 0 || self.no_room() {
            return;
        }
        let b = &mut self.buf;
        b.extend(id.to_le_bytes());
        b.extend(l.mtime.to_le_bytes());
        b.extend((l.raws.len() as u32).to_le_bytes());
        for r in &l.raws {
            let e = &r.entry;
            b.push(match e.kind {
                Kind::Dir if e.flags & F_CLOUD != 0 => 3,
                Kind::Dir => 0,
                Kind::File => 1,
                Kind::Link => 2,
            });
            // Names are at most 255 UTF-16 units: under 64 KB.
            b.extend((e.name.len() as u16).to_le_bytes());
            b.extend(e.name.as_bytes());
            b.extend(e.mtime.to_le_bytes());
            b.extend(r.id.to_le_bytes());
            if e.kind != Kind::Dir {
                b.extend(e.size.to_le_bytes());
                b.extend(e.alloc.to_le_bytes());
            }
        }
        self.dirs += 1;
        self.entries += l.raws.len();
    }

    /// Adds a folder as it is in the last reading.
    fn copy(&mut self, bytes: &[u8], entries: usize) {
        if !self.no_room() {
            self.buf.extend_from_slice(bytes);
            self.dirs += 1;
            self.entries += entries;
        }
    }

    fn no_room(&mut self) -> bool {
        if self.buf.len() > MOST_BYTES {
            self.full = true;
            self.buf = Vec::new();
        }
        self.full
    }

    /// Writes the reading to `file` (a temporary file, then its name).
    pub fn save(&self, h: &Head, file: &Path) -> std::io::Result<()> {
        if self.full {
            return Err(std::io::Error::other("too large to keep"));
        }
        let mut head = Vec::with_capacity(HEADER);
        head.extend(MAGIC);
        head.extend(h.serial.to_le_bytes());
        head.extend(h.root.to_le_bytes());
        head.extend(h.at.journal.to_le_bytes());
        head.extend(h.at.next.to_le_bytes());
        head.extend(h.taken.to_le_bytes());
        head.extend(self.dirs.to_le_bytes());
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = file.with_extension(format!("tmp{}", std::process::id()));
        let write = || -> std::io::Result<()> {
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(&head)?;
            f.write_all(&self.buf)?;
            f.write_all(&(checksum(&head) ^ checksum(&self.buf).rotate_left(1)).to_le_bytes())?;
            drop(f);
            std::fs::rename(&tmp, file)
        };
        let r = write();
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        r
    }
}

/// To notice a damaged file, not an intended change: word by word, for speed.
fn checksum(b: &[u8]) -> u64 {
    let mut h = 0xCBF2_9CE4_8422_2325u64 ^ b.len() as u64;
    let (words, rest) = b.as_chunks::<8>();
    for w in words {
        h = (h ^ u64::from_le_bytes(*w)).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    }
    for &x in rest {
        h = (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01B3);
    }
    h
}

/// Reads numbers and names, never past the end.
struct Cursor<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }

    fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    fn i64(&mut self) -> Option<i64> {
        self.array().map(i64::from_le_bytes)
    }

    /// One entry.
    fn entry(&mut self) -> Option<Item<'a>> {
        let (kind, flags) = match self.array::<1>()?[0] {
            0 => (Kind::Dir, 0),
            1 => (Kind::File, 0),
            2 => (Kind::Link, 0),
            3 => (Kind::Dir, F_CLOUD),
            _ => return None,
        };
        let len = u16::from_le_bytes(self.array()?) as usize;
        let name = self.take(len)?;
        let mtime = self.i64()?;
        let id = self.u64()?;
        let (size, alloc) = if kind == Kind::Dir { (0, 0) } else { (self.u64()?, self.u64()?) };
        Some(Item { kind, flags, name, mtime, id, size, alloc })
    }
}

/// An entry as it is in the file.
struct Item<'a> {
    kind: Kind,
    flags: u8,
    name: &'a [u8],
    mtime: i64,
    id: u64,
    size: u64,
    alloc: u64,
}

/// The last reading, loaded.
pub(crate) struct Reading {
    pub head: Head,
    data: Vec<u8>,
    /// Each folder's bytes in `data` (start, end), by its number.
    dirs: HashMap<u64, (u32, u32)>,
}

impl Reading {
    /// Loads and checks a file; None when anything is wrong with it, or it is too old at `now`.
    pub fn load(file: &Path, now: i64) -> Option<Reading> {
        if std::fs::metadata(file).ok()?.len() > (MOST_BYTES * 2) as u64 {
            return None;
        }
        Reading::parse(std::fs::read(file).ok()?, now)
    }

    fn parse(data: Vec<u8>, now: i64) -> Option<Reading> {
        let end = data.len().checked_sub(8).filter(|&e| e >= HEADER)?;
        let sum = u64::from_le_bytes(data[end..].try_into().ok()?);
        if checksum(&data[..HEADER]) ^ checksum(&data[HEADER..end]).rotate_left(1) != sum {
            return None;
        }
        let mut c = Cursor { b: &data[..end], at: 0 };
        if c.take(8)? != MAGIC {
            return None;
        }
        let head = Head { serial: c.u32()?, root: c.u64()?, at: Position { journal: c.u64()?, next: c.i64()? }, taken: c.i64()? };
        if head.taken > now || now - head.taken > OLDEST {
            return None;
        }
        let n = c.u32()?;
        let mut dirs = HashMap::new();
        for _ in 0..n {
            let start = c.at;
            let id = c.u64()?;
            c.i64()?;
            for _ in 0..c.u32()? {
                c.entry()?;
            }
            dirs.insert(id, (start as u32, c.at as u32));
        }
        (c.at == end).then_some(Reading { head, data, dirs })
    }

    /// The folder with this number as it was, its subfolders below `path`; it goes to `keep` too.
    pub fn listing(&self, id: u64, path: &Path, keep: &mut Writer) -> Option<Listing> {
        let &(a, b) = self.dirs.get(&id)?;
        let bytes = self.data.get(a as usize..b as usize)?;
        let mut c = Cursor { b: bytes, at: 8 };
        let own = c.i64()?;
        let n = c.u32()? as usize;
        let mut raws = Vec::with_capacity(n.min(bytes.len() / 19));
        for _ in 0..n {
            let Item { kind, flags, name, mtime, id, size, alloc } = c.entry()?;
            let name = std::str::from_utf8(name).ok()?.to_string();
            let descend = (kind == Kind::Dir && flags & F_CLOUD == 0).then(|| path.join(&name));
            raws.push(Raw { entry: Entry { name, kind, size, alloc, mtime, flags }, descend, link_key: None, id });
        }
        keep.copy(bytes, n);
        Some(Listing { raws, mtime: own })
    }
}

/// The file of a folder's reading in `dir`. An administrator reads folders
/// that the same user otherwise cannot: that reading is apart.
pub(crate) fn file_in(dir: &Path, serial: u32, root: u64, admin: bool) -> PathBuf {
    dir.join(format!("{serial:08x}-{root:016x}{}.{EXTENSION}", if admin { "-admin" } else { "" }))
}

/// Deletes the oldest readings, so that all take at most `MOST_KEPT`, and the ones too old to use.
pub(crate) fn prune(dir: &Path) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == EXTENSION))
        .filter_map(|e| e.metadata().ok().and_then(|m| Some((m.modified().ok()?, m.len(), e.path()))))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut sum = 0;
    for (when, len, path) in files {
        sum += len;
        let old = when.elapsed().is_ok_and(|d| d.as_secs() as i64 > OLDEST);
        if old || sum > MOST_KEPT {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(name: &str, kind: Kind, size: u64, id: u64) -> Raw {
        Raw { entry: Entry { name: name.into(), kind, size, alloc: size * 2, mtime: 9, flags: 0 }, descend: None, link_key: None, id }
    }

    fn sample() -> (Head, Writer) {
        let mut w = Writer::default();
        let mut cloud = raw("online", Kind::Dir, 0, 6);
        cloud.entry.flags = F_CLOUD;
        w.add(
            5,
            &Listing {
                raws: vec![raw("ação", Kind::Dir, 0, 7), raw("a.txt", Kind::File, 11, 8), raw("l", Kind::Link, 0, 0), cloud],
                mtime: 100,
            },
        );
        w.add(7, &Listing { raws: vec![], mtime: 50 });
        w.add(0, &Listing { raws: vec![], mtime: 50 });
        (Head { serial: 1, root: 5, at: Position { journal: 3, next: 4 }, taken: 1000 }, w)
    }

    fn file(tag: &str) -> (crate::testing::TempTree, PathBuf) {
        let tt = crate::testing::TempTree::new(tag);
        let f = file_in(&tt.0, 1, 5, false);
        (tt, f)
    }

    #[test]
    fn comes_back_as_it_was() {
        let (_tt, f) = file("reading");
        let (h, w) = sample();
        w.save(&h, &f).unwrap();
        let r = Reading::load(&f, 1000).unwrap();
        assert_eq!((r.head, r.dirs.len()), (h, 2));
        let mut again = Writer::default();
        let l = r.listing(5, Path::new("X"), &mut again).unwrap();
        assert_eq!(l.mtime, 100);
        let got: Vec<_> = l.raws.iter().map(|r| (r.entry.name.as_str(), r.entry.kind, r.entry.size, r.entry.alloc, r.id)).collect();
        assert_eq!(
            got,
            [("ação", Kind::Dir, 0, 0, 7), ("a.txt", Kind::File, 11, 22, 8), ("l", Kind::Link, 0, 0, 0), ("online", Kind::Dir, 0, 0, 6)]
        );
        assert_eq!((&l.raws[0].descend, l.raws[0].entry.flags), (&Some(Path::new("X").join("ação")), 0));
        assert_eq!((&l.raws[3].descend, l.raws[3].entry.flags), (&None, F_CLOUD), "still not entered");
        assert!(r.listing(7, Path::new("X"), &mut again).unwrap().raws.is_empty());
        assert!(r.listing(8, Path::new("X"), &mut again).is_none());
        assert_eq!(again.buf, w.buf, "what is taken from it is kept again");
        assert!(Reading::load(&f, 1000 + OLDEST + 1).is_none(), "too old");
        assert!(Reading::load(&f, 999).is_none(), "from the future");
    }

    #[test]
    fn a_damaged_file_is_refused() {
        let (_tt, f) = file("damaged");
        let (h, w) = sample();
        w.save(&h, &f).unwrap();
        let good = std::fs::read(&f).unwrap();
        for i in 0..good.len() {
            let mut b = good.clone();
            b[i] ^= 0x41;
            assert!(Reading::parse(b, 1000).is_none(), "byte {i}");
            assert!(Reading::parse(good[..i].to_vec(), 1000).is_none(), "cut at {i}");
        }
        // Even with a right checksum, lengths that lead outside are only refused.
        let end = good.len() - 8;
        for i in HEADER - 4..end {
            let mut b = good.clone();
            b[i] = 0xFF;
            let sum = checksum(&b[..HEADER]) ^ checksum(&b[HEADER..end]).rotate_left(1);
            b[end..].copy_from_slice(&sum.to_le_bytes());
            if let Some(r) = Reading::parse(b, 1000) {
                let _ = r.listing(5, Path::new("X"), &mut Writer::default());
            }
        }
    }

    #[test]
    fn old_readings_go() {
        let (tt, f) = file("prune");
        let (h, w) = sample();
        w.save(&h, &f).unwrap();
        tt.file("other.txt", 3);
        let old = file_in(&tt.0, 2, 5, true);
        w.save(&h, &old).unwrap();
        let ago = std::time::SystemTime::now() - std::time::Duration::from_secs(OLDEST as u64 + 60);
        std::fs::File::options().write(true).open(&old).unwrap().set_modified(ago).unwrap();
        prune(&tt.0);
        assert!(f.exists() && !old.exists() && tt.0.join("other.txt").exists());
    }
}
