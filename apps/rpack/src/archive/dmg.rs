//! Disk images of macOS (`.dmg`), and plain images of the same discs: a list of compressed chunks with
//! a disc in them, and in it volumes of HFS+ or APFS, read by the crates `hfsplus` and `apfs`. Several
//! volumes are shown as a folder each.

use super::{input, read_up_to, Container, Contents, Entry, Error, Format, Kind, Listing, Meter, Metered};
use apfs::{ApfsError, ApfsVolume};
use hfsplus::catalog::{CatalogRecord, DirRecord};
use hfsplus::{HfsPlusError, HfsVolume};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{self, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;
use std::rc::Rc;

/// Decoded chunks kept for later, in bytes, and the largest there may be.
const KEPT: usize = 32 << 20;
const LARGEST: u64 = 64 << 20;
/// The largest file compressed by the file system, which is read whole.
const WHOLE: u64 = 2 << 30;
/// Where HFS+ keeps the contents of files with several names.
const HARD_LINKS: &str = "\0\0\0\0HFS+ Private Data";

fn corrupt(why: &str) -> Error {
    Error::Corrupt(why.into())
}

fn bad(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.into())
}

/// The big-endian number of `n` bytes at `at`; 0 past the end.
fn be(b: &[u8], at: usize, n: usize) -> u64 {
    b.get(at..at + n).unwrap_or_default().iter().fold(0, |v, &x| v << 8 | x as u64)
}

fn le(b: &[u8], at: usize, n: usize) -> u64 {
    b.get(at..at + n).unwrap_or_default().iter().rev().fold(0, |v, &x| v << 8 | x as u64)
}

// -------------------------------------------------------------- the image

#[derive(Clone, Copy, PartialEq)]
enum How {
    Zeros,
    Stored,
    Adc,
    Zlib,
    Bzip2,
    Lzfse,
    Xz,
}

/// A piece of the disc: where it goes there, and where it is in the file.
struct Chunk {
    start: u64,
    size: u64,
    how: How,
    at: u64,
    packed: u64,
}

struct Image<'m> {
    file: Metered<'m, BufReader<File>>,
    chunks: Vec<Chunk>,
    /// The pieces the image says it has: volumes, or tables and empty space.
    parts: Vec<(u64, u64)>,
    size: u64,
    /// The compressed data as a whole: where it is, and its checksum.
    sum: Option<(u64, u64, u32)>,
    kept: VecDeque<(usize, Vec<u8>)>,
}

/// The end of a `.dmg`: 512 bytes that say where everything is.
fn trailer(f: &mut (impl Read + Seek)) -> io::Result<Option<[u8; 512]>> {
    let mut b = [0; 512];
    if f.seek(SeekFrom::End(0))? < 512 {
        return Ok(None);
    }
    f.seek(SeekFrom::End(-512))?;
    f.read_exact(&mut b)?;
    Ok(b.starts_with(b"koly").then_some(b))
}

fn base64(text: &[u8]) -> Vec<u8> {
    let (mut out, mut bits, mut n) = (Vec::with_capacity(text.len() / 4 * 3), 0u32, 0);
    for c in text {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => continue,
        };
        bits = bits << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
        }
    }
    out
}

/// What is between `open` and `close`, and what comes after.
fn between<'a>(b: &'a [u8], open: &[u8], close: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let find = |b: &[u8], what: &[u8]| (0..b.len()).find(|&i| b[i..].starts_with(what));
    let b = &b[find(b, open)? + open.len()..];
    let end = find(b, close)?;
    Some((&b[..end], &b[end + close.len()..]))
}

impl<'m> Image<'m> {
    fn open(path: &Path, meter: &'m Meter) -> Result<Image<'m>, Error> {
        let mut file = input(path, meter)?;
        let size = file.seek(SeekFrom::End(0))?;
        let mut image = Image { file, chunks: Vec::new(), parts: Vec::new(), size, sum: None, kept: VecDeque::new() };
        let mut head = [0; 8];
        image.file.seek(SeekFrom::Start(0))?;
        read_up_to(&mut image.file, &mut head)?;
        if &head == b"encrcdsa" {
            return Err(Error::Unsupported("encrypted dmg".into()));
        }
        match trailer(&mut image.file)? {
            Some(k) => image.read_map(&k)?,
            None => image.chunks.push(Chunk { start: 0, size, how: How::Stored, at: 0, packed: size }),
        }
        Ok(image)
    }

    /// The chunks, from the XML that the trailer points to.
    fn read_map(&mut self, k: &[u8]) -> Result<(), Error> {
        if be(k, 60, 4) > 1 {
            return Err(Error::Unsupported("dmg in several files".into()));
        }
        let (data, length) = (be(k, 24, 8), be(k, 32, 8));
        if be(k, 80, 4) == 2 {
            self.sum = Some((data, length, be(k, 88, 4) as u32));
        }
        let (at, n) = (be(k, 216, 8), be(k, 224, 8));
        if n == 0 {
            return Err(Error::Unsupported("dmg without an XML map".into()));
        }
        if n > 64 << 20 {
            return Err(corrupt("a map too long"));
        }
        let mut xml = Vec::new();
        self.file.seek(SeekFrom::Start(at))?;
        (&mut self.file).take(n).read_to_end(&mut xml)?;
        let none = || corrupt("an image with no map");
        let (_, rest) = between(&xml, b"<key>blkx</key>", b"<array>").ok_or_else(none)?;
        let (mut rest, _) = between(rest, b"", b"</array>").ok_or_else(none)?;
        self.size = be(k, 492, 8).saturating_mul(512);
        while let Some((text, after)) = between(rest, b"<data>", b"</data>") {
            rest = after;
            self.add_part(&base64(text), data)?;
        }
        self.chunks.sort_by_key(|c| c.start);
        if self.chunks.windows(2).any(|w| w[0].start + w[0].size > w[1].start) {
            return Err(corrupt("chunks over one another"));
        }
        let end = self.chunks.last().map_or(0, |c| c.start + c.size);
        self.size = self.size.max(end);
        Ok(())
    }

    fn add_part(&mut self, b: &[u8], data: u64) -> Result<(), Error> {
        if !b.starts_with(b"mish") {
            return Err(corrupt("a damaged map"));
        }
        let wrong = || corrupt("a damaged map");
        let bytes = |sectors: u64| sectors.checked_mul(512).filter(|n| *n < 1 << 62).ok_or_else(wrong);
        let first = bytes(be(b, 8, 8))?;
        self.parts.push((first, bytes(be(b, 16, 8))?));
        let data = data.checked_add(be(b, 24, 8)).ok_or_else(wrong)?;
        for r in b.get(204..).unwrap_or_default().as_chunks::<40>().0 {
            let how = match be(r, 0, 4) {
                0 | 2 => How::Zeros,
                1 => How::Stored,
                0x8000_0004 => How::Adc,
                0x8000_0005 => How::Zlib,
                0x8000_0006 => How::Bzip2,
                0x8000_0007 => How::Lzfse,
                0x8000_0008 => How::Xz,
                0x7FFF_FFFE => continue,
                0xFFFF_FFFF => break,
                n => return Err(Error::Unsupported(format!("dmg method {n:08X}"))),
            };
            let size = bytes(be(r, 16, 8))?;
            if size > LARGEST && !matches!(how, How::Zeros | How::Stored) {
                return Err(wrong());
            }
            if size > 0 {
                let at = data.checked_add(be(r, 24, 8)).ok_or_else(wrong)?;
                self.chunks.push(Chunk { start: first + bytes(be(r, 8, 8))?, size, how, at, packed: be(r, 32, 8) });
            }
        }
        Ok(())
    }

    fn decode(&mut self, i: usize) -> io::Result<Vec<u8>> {
        let c = &self.chunks[i];
        if c.packed > 2 * LARGEST {
            return Err(bad("a chunk too large"));
        }
        let mut packed = Vec::new();
        self.file.seek(SeekFrom::Start(c.at))?;
        (&mut self.file).take(c.packed).read_to_end(&mut packed)?;
        if packed.len() as u64 != c.packed {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut out = Vec::with_capacity(c.size as usize);
        // One byte more than it should give, to see that it does not.
        match c.how {
            How::Zlib => flate2::read::ZlibDecoder::new(&packed[..]).take(c.size + 1).read_to_end(&mut out)?,
            How::Bzip2 => bzip2::read::BzDecoder::new(&packed[..]).take(c.size + 1).read_to_end(&mut out)?,
            How::Xz => lzma_rust2::XzReader::new(&packed[..], false).take(c.size + 1).read_to_end(&mut out)?,
            How::Lzfse => {
                let mut decoder = lzfse_rust::LzfseRingDecoder::default();
                decoder.reader(&packed[..]).take(c.size + 1).read_to_end(&mut out)?
            }
            How::Adc => adc(&packed, c.size as usize, &mut out).map_or(0, |()| out.len()),
            How::Zeros | How::Stored => 0,
        };
        if out.len() as u64 != c.size {
            return Err(bad("a chunk of the wrong size"));
        }
        Ok(out)
    }

    fn read_at(&mut self, pos: u64, buf: &mut [u8]) -> io::Result<usize> {
        let n = (buf.len() as u64).min(self.size.saturating_sub(pos)) as usize;
        let buf = &mut buf[..n];
        let next = self.chunks.partition_point(|c| c.start <= pos);
        let until = |end: u64| n.min((end - pos).min(usize::MAX as u64) as usize);
        let Some((i, c)) = next.checked_sub(1).map(|i| (i, &self.chunks[i])).filter(|(_, c)| pos < c.start + c.size) else {
            // What no chunk covers is empty.
            let n = self.chunks.get(next).map_or(n, |c| until(c.start));
            buf[..n].fill(0);
            return Ok(n);
        };
        let (n, inside) = (until(c.start + c.size), pos - c.start);
        let buf = &mut buf[..n];
        match c.how {
            How::Zeros => buf.fill(0),
            How::Stored if inside >= c.packed => buf.fill(0),
            How::Stored => {
                let n = n.min((c.packed - inside).min(usize::MAX as u64) as usize);
                self.file.seek(SeekFrom::Start(c.at.saturating_add(inside)))?;
                return match self.file.read(&mut buf[..n])? {
                    0 if n > 0 => Err(io::ErrorKind::UnexpectedEof.into()),
                    n => Ok(n),
                };
            }
            _ => {
                let place = match self.kept.iter().position(|k| k.0 == i) {
                    Some(p) => p,
                    None => {
                        let out = self.decode(i)?;
                        while self.kept.iter().map(|k| k.1.len()).sum::<usize>() + out.len() > KEPT && self.kept.pop_front().is_some() {}
                        self.kept.push_back((i, out));
                        self.kept.len() - 1
                    }
                };
                buf.copy_from_slice(&self.kept[place].1[inside as usize..][..n]);
            }
        }
        Ok(n)
    }
}

/// Apple Data Compression: runs of bytes, and copies of what came before.
fn adc(b: &[u8], size: usize, out: &mut Vec<u8>) -> Option<()> {
    let mut at = 0;
    while at < b.len() && out.len() < size {
        let c = b[at] as usize;
        let (n, back) = match c {
            0x80.. => {
                let n = (c & 0x7F) + 1;
                out.extend_from_slice(b.get(at + 1..at + 1 + n)?);
                at += 1 + n;
                continue;
            }
            0x40.. => (c - 0x40 + 4, be(b.get(at..at + 3)?, 1, 2) as usize),
            _ => ((c >> 2) + 3, (c & 3) << 8 | *b.get(at + 1)? as usize),
        };
        at += if c >= 0x40 { 3 } else { 2 };
        let from = out.len().checked_sub(back + 1)?;
        for i in from..from + n {
            out.push(out[i]);
        }
    }
    Some(())
}

/// A part of the image, read as a disc of its own. Copies share what was decoded.
#[derive(Clone)]
struct Window<'m> {
    image: Rc<RefCell<Image<'m>>>,
    start: u64,
    pos: u64,
}

impl Read for Window<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let Some(at) = self.start.checked_add(self.pos) else { return Ok(0) };
        let n = self.image.borrow_mut().read_at(at, buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Window<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let to = match pos {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => self.image.borrow().size.saturating_sub(self.start).checked_add_signed(n),
        };
        self.pos = to.ok_or_else(|| bad("a place before the start"))?;
        Ok(self.pos)
    }
}

// ------------------------------------------------------------ the volumes

#[derive(Clone, Copy, PartialEq)]
enum System {
    Hfs,
    Apfs,
}

/// The volumes of a disc: those of its partition table, those the image names, or the disc itself.
fn volumes(image: &mut Image) -> io::Result<Vec<(u64, System)>> {
    let mut read = |at: u64, n: usize| -> io::Result<Vec<u8>> {
        let mut b = vec![0; n];
        let mut done = 0;
        while done < n {
            match image.read_at(at.saturating_add(done as u64), &mut b[done..])? {
                0 => break,
                k => done += k,
            }
        }
        Ok(b)
    };
    let mut places = vec![0];
    let head = read(0, 1024)?;
    if head[512..].starts_with(b"EFI PART") {
        let (at, n, size) = (le(&head, 512 + 72, 8), le(&head, 512 + 80, 4).min(1024) as usize, le(&head, 512 + 84, 4) as usize);
        if (128..=4096).contains(&size) {
            let table = read(at.saturating_mul(512), n * size)?;
            places.extend(table.chunks(size).filter(|e| e[..16] != [0; 16]).map(|e| le(e, 32, 8).saturating_mul(512)));
        }
    }
    // Apple's own table; its sectors may be larger.
    let sector = if head.starts_with(b"ER") { be(&head, 2, 2).max(512) } else { 512 };
    let mut n = 1;
    let mut i = 1;
    while i <= n {
        let e = read(i * sector, 16)?;
        if !e.starts_with(b"PM") {
            break;
        }
        n = be(&e, 4, 4).min(1024);
        places.push(be(&e, 8, 4) * sector);
        i += 1;
    }
    let parts = image.parts.iter().map(|p| p.0);
    places.extend(parts);
    places.sort_unstable();
    places.dedup();
    let mut found = Vec::new();
    for at in places {
        let mut b = [0; 1536];
        let mut done = 0;
        while done < b.len() {
            match image.read_at(at.saturating_add(done as u64), &mut b[done..])? {
                0 => break,
                k => done += k,
            }
        }
        let v = &b[1024..];
        if b[32..].starts_with(b"NXSB") {
            found.push((at, System::Apfs));
        } else if v.starts_with(b"H+") || v.starts_with(b"HX") {
            found.push((at, System::Hfs));
        } else if v.starts_with(b"BD") && v[124..].starts_with(b"H+") {
            // HFS+ inside an HFS volume, for the systems of long ago.
            let inside = be(v, 28, 2) * 512 + be(v, 126, 2) * be(v, 20, 4);
            found.push((at.saturating_add(inside), System::Hfs));
        }
    }
    found.dedup();
    Ok(found)
}

/// Whether a file says that it is a `.dmg`.
pub fn is_marked(f: &mut File) -> bool {
    let mut head = [0; 8];
    let start = f.seek(SeekFrom::Start(0)).and_then(|_| read_up_to(f, &mut head));
    start.is_ok() && (&head == b"encrcdsa" || matches!(trailer(f), Ok(Some(_))))
}

/// Whether a file with no mark is a disc with volumes read here.
pub fn is_disc(path: &Path) -> bool {
    let look = || Ok::<_, Error>(!volumes(&mut Image::open(path, &Meter::default())?)?.is_empty());
    look().unwrap_or(false)
}

fn hfs_error(e: HfsPlusError) -> Error {
    match e {
        HfsPlusError::Io(e) => e.into(),
        HfsPlusError::UnsupportedVersion(n) => Error::Unsupported(format!("HFS+ {n}")),
        e => Error::Corrupt(e.to_string()),
    }
}

fn apfs_error(e: ApfsError) -> Error {
    match e {
        ApfsError::Io(e) => e.into(),
        ApfsError::Unsupported(s) => Error::Unsupported(s),
        e => Error::Corrupt(e.to_string()),
    }
}

/// How a file is reached in its volume.
struct Place {
    volume: usize,
    path: String,
    id: u64,
    /// Compressed by the file system: read whole.
    whole: bool,
}

enum Volume<'m> {
    Hfs(Box<HfsVolume<Window<'m>>>),
    Apfs(Box<ApfsVolume<Window<'m>>>),
}

struct Contained<'m> {
    volumes: Vec<Volume<'m>>,
    entries: Vec<(Entry, Place)>,
    image: Rc<RefCell<Image<'m>>>,
}

/// What a mode says of an entry that is neither a folder nor a link.
fn special(mode: u32) -> bool {
    !matches!(mode & 0o170_000, 0 | 0o100_000)
}

fn read_hfs(r: Window, volume: &mut HfsVolume<Window>, n: usize, meter: &Meter, out: &mut Vec<(Entry, Place)>) -> Result<(), Error> {
    let mut r = r;
    let header = volume.volume_header().clone();
    let tree = hfsplus::btree::read_btree_header(&mut r, &header.catalog_file, header.block_size).map_err(hfs_error)?;
    let mut list = |id: u32| -> Result<Vec<DirRecord>, Error> {
        meter.check()?;
        hfsplus::catalog::list_directory_records(&mut r, &header, &tree, id).map_err(hfs_error)
    };
    let secs = |date: u32| if date == 0 { 0 } else { date as i64 - 2_082_844_800 };
    let name = |r: &DirRecord| String::from_utf16_lossy(&r.name).replace('/', ":");
    // The contents of the files with several names: a file of its own each, by number.
    let mut shared: HashMap<u32, (String, u64, u32)> = HashMap::new();
    let mut folders = vec![(2u32, String::new())];
    let top = list(2)?;
    if let Some(CatalogRecord::Folder(f)) = top.iter().find(|r| name(r) == HARD_LINKS).map(|r| &r.record) {
        for r in list(f.folder_id)? {
            let name = name(&r);
            if let (Some(k), CatalogRecord::File(f)) = (name.strip_prefix("iNode").and_then(|n| n.parse().ok()), &r.record) {
                shared.insert(k, (format!("{HARD_LINKS}/{name}"), f.data_fork.logical_size, f.file_id));
            }
        }
    }
    let mut seen = HashSet::from([2]);
    while let Some((id, parent)) = folders.pop() {
        for r in list(id)? {
            let name = name(&r);
            // The file system's own.
            if id == 2 && (name == HARD_LINKS || name.starts_with(".HFS+ Private Directory Data")) {
                continue;
            }
            let path = if parent.is_empty() { name } else { format!("{parent}/{name}") };
            let place = |path: &str, id: u32| Place { volume: n, path: path.into(), id: id as u64, whole: false };
            match &r.record {
                CatalogRecord::Folder(f) => {
                    if !seen.insert(f.folder_id) {
                        return Err(corrupt("a folder inside itself"));
                    }
                    let mode = f.permissions.file_mode as u32 & 0o7777;
                    let e = Entry { kind: Kind::Dir, mtime: secs(f.content_mod_date), ctime: secs(f.create_date), ..Entry::default() };
                    out.push((Entry { path: path.clone(), mode: Some(mode).filter(|m| *m != 0), ..e }, place(&path, f.folder_id)));
                    folders.push((f.folder_id, path));
                }
                CatalogRecord::File(f) => {
                    let mode = f.permissions.file_mode as u32;
                    let mut e = Entry { path: path.clone(), size: Some(f.data_fork.logical_size), ..Entry::default() };
                    (e.mtime, e.ctime, e.atime) = (secs(f.content_mod_date), secs(f.create_date), secs(f.access_date));
                    e.mode = (mode != 0).then_some(mode & 0o7777);
                    let mut p = place(&path, f.file_id);
                    if mode & 0o170_000 == 0o120_000 {
                        e.kind = Kind::Link;
                        let to = volume.read_file_by_id(f.file_id).map_err(hfs_error)?;
                        e.link = Some(String::from_utf8_lossy(&to).into_owned());
                    } else if special(mode) {
                        e.kind = Kind::Other;
                    } else if f.data_fork.logical_size == 0 {
                        if let Some((path, size, id)) = shared.get(&f.permissions.special) {
                            (p.path, p.id, e.size) = (path.clone(), *id as u64, Some(*size));
                        }
                        if e.size == Some(0) {
                            let s = volume.stat_by_id(p.id as u32).map_err(hfs_error)?;
                            (e.size, p.whole) = (Some(s.size), s.compression.is_some());
                        }
                    }
                    out.push((e, p));
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn read_apfs(volume: &mut ApfsVolume<Window>, n: usize, meter: &Meter, out: &mut Vec<(Entry, Place)>) -> Result<(), Error> {
    for w in volume.walk().map_err(apfs_error)? {
        meter.check()?;
        let names: Vec<_> = w.components.iter().map(|c| String::from_utf8_lossy(c)).collect();
        let id = w.entry.oid;
        let mut e = Entry { path: names.join("/"), ..Entry::default() };
        let s = volume.stat_by_oid(id).map_err(apfs_error)?;
        (e.mtime, e.ctime) = (s.modify_time.div_euclid(1_000_000_000), s.create_time.div_euclid(1_000_000_000));
        e.mode = Some(s.mode as u32 & 0o7777);
        match s.kind {
            apfs::EntryKind::Directory => e.kind = Kind::Dir,
            apfs::EntryKind::Symlink => {
                e.kind = Kind::Link;
                let to = volume.get_xattr_by_oid(id, "com.apple.fs.symlink").map_err(apfs_error)?.unwrap_or_default();
                e.link = Some(String::from_utf8_lossy(&to).trim_end_matches('\0').to_string());
            }
            _ if special(s.mode as u32) => e.kind = Kind::Other,
            _ => e.size = Some(s.size),
        }
        let place = Place { volume: n, path: e.path.clone(), id, whole: s.compression.is_some() };
        out.push((e, place));
    }
    Ok(())
}

fn read<'m>(path: &Path, meter: &'m Meter) -> Result<Contained<'m>, Error> {
    let mut image = Image::open(path, meter)?;
    let places = volumes(&mut image)?;
    let image = Rc::new(RefCell::new(image));
    let mut all = Contained { volumes: Vec::new(), entries: Vec::new(), image: image.clone() };
    // Each volume: its name, and where its entries start.
    let mut names: Vec<(String, usize)> = Vec::new();
    for (start, system) in places {
        let mut w = Window { image: image.clone(), start, pos: 0 };
        let n = all.volumes.len();
        if system == System::Hfs {
            let mut v = HfsVolume::open(w.clone()).map_err(hfs_error)?;
            v.set_max_in_memory(Some(WHOLE));
            names.push((v.volume_name().unwrap_or_default(), all.entries.len()));
            read_hfs(w, &mut v, n, meter, &mut all.entries)?;
            all.volumes.push(Volume::Hfs(Box::new(v)));
            continue;
        }
        for v in ApfsVolume::volumes(&mut w).map_err(apfs_error)? {
            let details = v.details.map_err(apfs_error)?;
            let n = all.volumes.len();
            names.push((details.name, all.entries.len()));
            let mut volume = match ApfsVolume::open_volume(w.clone(), v.index) {
                Ok(v) if !details.encrypted => v,
                Err(e) if !details.encrypted => return Err(apfs_error(e)),
                _ => {
                    // Shown, so that it is not missed, but never read.
                    let e = Entry { kind: Kind::Other, encrypted: true, ..Entry::default() };
                    all.entries.push((e, Place { volume: n, path: String::new(), id: 0, whole: false }));
                    continue;
                }
            };
            volume.set_max_in_memory(Some(WHOLE));
            read_apfs(&mut volume, n, meter, &mut all.entries)?;
            all.volumes.push(Volume::Apfs(Box::new(volume)));
        }
    }
    if names.is_empty() {
        return Err(Error::Unsupported("dmg without HFS+ or APFS".into()));
    }
    if all.entries.iter().all(|e| e.0.path.is_empty()) && !all.entries.is_empty() {
        return Err(Error::Unsupported("encrypted APFS".into()));
    }
    for (e, p) in all.entries.iter_mut().filter(|e| e.0.kind == Kind::File) {
        e.method = if matches!(all.volumes[p.volume], Volume::Hfs(_)) { "HFS+" } else { "APFS" }.into();
    }
    if names.len() > 1 {
        let mut used = HashSet::new();
        let mut from = std::mem::take(&mut all.entries).into_iter();
        for (i, (name, _)) in names.iter().enumerate() {
            let name = if name.is_empty() { "Volume".to_string() } else { name.replace('/', ":") };
            let mut top = name.clone();
            let mut k = 2;
            while !used.insert(top.clone()) {
                top = format!("{name} {k}");
                k += 1;
            }
            let end = names.get(i + 1).map_or(usize::MAX, |n| n.1);
            let place = Place { volume: 0, path: String::new(), id: 0, whole: false };
            all.entries.push((Entry { path: top.clone(), kind: Kind::Dir, ..Entry::default() }, place));
            for (mut e, p) in from.by_ref().take(end.saturating_sub(names[i].1)) {
                if e.path.is_empty() {
                    // The one volume that cannot be read takes the place of its folder.
                    all.entries.pop();
                    e.path = top.clone();
                } else {
                    e.path = format!("{top}/{}", e.path);
                }
                all.entries.push((e, p));
            }
        }
    }
    Ok(all)
}

pub fn list(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let entries = read(path, meter)?.entries.into_iter().map(|e| e.0).collect();
    Ok(Listing { format: Format { container: Container::Dmg, codec: None }, entries, file_size: 0, comment: String::new() })
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut all = read(path, meter)?;
    let count = all.entries.len().min(listing.entries.len());
    let mut everything = true;
    for (i, (e, p)) in all.entries.iter().enumerate().take(count) {
        if !wanted(i) {
            everything &= e.kind != Kind::File;
            continue;
        }
        meter.check()?;
        if e.kind != Kind::File {
            f(i, Ok(&mut io::empty()))?;
            continue;
        }
        match &mut all.volumes[p.volume] {
            Volume::Hfs(v) if p.whole => match v.read_file_by_id(p.id as u32) {
                Ok(b) => f(i, Ok(&mut Cursor::new(b)))?,
                Err(e) => f(i, Err(hfs_error(e)))?,
            },
            Volume::Hfs(v) => match v.open_file(&format!("/{}", p.path)) {
                Ok(mut r) => f(i, Ok(&mut r))?,
                Err(e) => f(i, Err(hfs_error(e)))?,
            },
            Volume::Apfs(v) if p.whole => match v.read_file_by_oid(p.id) {
                Ok(b) => f(i, Ok(&mut Cursor::new(b)))?,
                Err(e) => f(i, Err(apfs_error(e)))?,
            },
            Volume::Apfs(v) => match v.open_file(&format!("/{}", p.path)) {
                Ok(mut r) => f(i, Ok(&mut r))?,
                Err(e) => f(i, Err(apfs_error(e)))?,
            },
        }
    }
    // Neither the chunks nor HFS+ have checksums of their contents; the image has one of it all.
    let sum = all.image.borrow().sum;
    if let Some((at, n, sum)) = sum.filter(|_| everything) {
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start(at))?;
        let (mut left, mut crc, mut buf) = (n, crc32fast::Hasher::new(), vec![0; 1 << 20]);
        while left > 0 {
            meter.check()?;
            let k = buf.len().min(left as usize);
            file.read_exact(&mut buf[..k])?;
            crc.update(&buf[..k]);
            left -= k as u64;
        }
        if crc.finalize() != sum {
            return Err(corrupt("a wrong checksum"));
        }
    }
    Ok(())
}

/// The disc of an image, as it is.
#[cfg(test)]
pub fn plain(path: &Path) -> Vec<u8> {
    let meter = Meter::default();
    let image = Rc::new(RefCell::new(Image::open(path, &meter).unwrap()));
    let size = image.borrow().size;
    let mut out = Vec::new();
    Window { image, start: 0, pos: 0 }.take(size).read_to_end(&mut out).unwrap();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apple_data_compression() {
        let mut out = Vec::new();
        // Three bytes, then five copied from the first, then four from the last.
        adc(&[0x82, b'a', b'b', b'c', 2 << 2, 2, 0x40, 0, 0], 12, &mut out).unwrap();
        assert_eq!(out, b"abcabcabbbbb");
        assert_eq!(adc(&[0x40, 0, 0], 4, &mut Vec::new()), None);
    }

    #[test]
    fn maps_are_base64() {
        assert_eq!(base64(b"bWlz\n\t aAA="), b"mish\0");
        assert_eq!(between(b"x<a>12</a>y", b"<a>", b"</a>"), Some((&b"12"[..], &b"y"[..])));
    }
}
