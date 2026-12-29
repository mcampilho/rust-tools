//! Disc images: ISO 9660 with its long names (Joliet, Rock Ridge) and UDF, which the images of
//! Windows and of films use. Nothing is compressed: a file is a list of places in the image.

use super::{input, read_up_to, Container, Contents, Entry, Error, Format, Kind, Listing, Meter};
use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

const SECTOR: u64 = 2048;
/// Folders inside folders, and entries: more than these is damage.
const DEEPEST: usize = 128;
const MOST_ENTRIES: usize = 4_000_000;
/// The largest folder read into memory.
const LARGEST_FOLDER: u64 = 256 << 20;

fn corrupt(why: &str) -> Error {
    Error::Corrupt(why.into())
}

/// A piece of a file: where it is in the image (None: zeros, not kept) and its size.
type Extent = (Option<u64>, u64);

/// Reads the pieces of a file one after the other.
pub(super) struct Pieces<'a, R> {
    r: &'a mut R,
    pieces: std::slice::Iter<'a, Extent>,
    now: Extent,
    moved: bool,
}

impl<'a, R: Read + Seek> Pieces<'a, R> {
    fn new(r: &'a mut R, pieces: &'a [Extent]) -> Self {
        Pieces { r, pieces: pieces.iter(), now: (None, 0), moved: false }
    }
}

impl<R: Read + Seek> Read for Pieces<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.now.1 == 0 {
            let Some(next) = self.pieces.next() else { return Ok(0) };
            self.now = *next;
            self.moved = false;
        }
        let n = buf.len().min(usize::try_from(self.now.1).unwrap_or(usize::MAX));
        let got = match self.now.0 {
            None => {
                buf[..n].fill(0);
                n
            }
            Some(at) => {
                if !self.moved {
                    self.r.seek(SeekFrom::Start(at))?;
                    self.moved = true;
                }
                self.r.read(&mut buf[..n])?
            }
        };
        if got == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.now.1 -= got as u64;
        Ok(got)
    }
}

struct Item {
    entry: Entry,
    pieces: Vec<Extent>,
}

struct Disc {
    container: Container,
    items: Vec<Item>,
    label: String,
}

fn at(r: &mut (impl Read + Seek), pos: u64, n: usize) -> Result<Vec<u8>, Error> {
    let mut b = vec![0; n];
    r.seek(SeekFrom::Start(pos))?;
    r.read_exact(&mut b)?;
    Ok(b)
}

fn whole(r: &mut (impl Read + Seek), pieces: &[Extent]) -> Result<Vec<u8>, Error> {
    let size = pieces.iter().fold(0u64, |n, p| n.saturating_add(p.1));
    if size > LARGEST_FOLDER {
        return Err(corrupt("a folder too large"));
    }
    let mut b = Vec::new();
    Pieces::new(r, pieces).read_to_end(&mut b)?;
    Ok(b)
}

fn le16(b: &[u8], i: usize) -> u64 {
    b.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u64)
}

fn le32(b: &[u8], i: usize) -> u64 {
    le16(b, i) | le16(b, i + 2) << 16
}

fn le64(b: &[u8], i: usize) -> u64 {
    le32(b, i) | le32(b, i + 4) << 32
}

fn utf16_be(b: &[u8]) -> String {
    char::decode_utf16(b.as_chunks::<2>().0.iter().map(|p| u16::from_be_bytes(*p))).map(|c| c.unwrap_or('\u{FFFD}')).collect()
}

/// What the image has where the descriptions of its volumes go: (ISO 9660, UDF).
fn marks(r: &mut (impl Read + Seek)) -> io::Result<(bool, bool)> {
    let (mut iso, mut udf) = (false, false);
    r.seek(SeekFrom::Start(16 * SECTOR))?;
    for _ in 0..64 {
        let mut b = [0; SECTOR as usize];
        if read_up_to(r, &mut b)? < b.len() {
            break;
        }
        match &b[1..6] {
            b"CD001" => iso = true,
            b"NSR02" | b"NSR03" => udf = true,
            b"BEA01" | b"TEA01" | b"BOOT2" | b"CDW02" => {}
            _ => break,
        }
    }
    Ok((iso, udf))
}

/// Whether the file is the image of a disc.
pub fn is_disc(r: &mut (impl Read + Seek)) -> bool {
    marks(r).is_ok_and(|(iso, udf)| iso || udf)
}

fn read_disc(r: &mut (impl Read + Seek), meter: &Meter) -> Result<Disc, Error> {
    let (iso, udf) = marks(r)?;
    if udf {
        // An image with both has everything in the UDF part; some have files only there.
        match read_udf(r, meter) {
            Ok(d) => return Ok(d),
            Err(e) if !iso || meter.stopped() => return Err(e),
            Err(_) => {}
        }
    }
    if iso {
        return read_iso(r, meter);
    }
    Err(Error::Unknown)
}

pub fn list(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let d = read_disc(&mut input(path, meter)?, meter)?;
    let entries = d.items.into_iter().map(|i| i.entry).collect();
    Ok(Listing { format: Format { container: d.container, codec: None }, entries, file_size: 0, comment: d.label })
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut r = input(path, meter)?;
    let d = read_disc(&mut r, meter)?;
    for (i, item) in d.items.iter().enumerate().take(listing.entries.len()) {
        meter.check()?;
        if wanted(i) {
            f(i, Ok(&mut Pieces::new(&mut r, &item.pieces)))?;
        }
    }
    Ok(())
}

// ------------------------------------------------------------------ ISO 9660

#[derive(Clone, Copy, PartialEq)]
enum Names {
    Plain,
    Joliet,
    /// Rock Ridge, with the bytes to skip in each record.
    Rock(usize),
}

/// Seconds since 1970 from a date in parts, with the zone's distance from UTC in minutes.
fn date(y: i64, m: u32, d: u32, h: i64, min: i64, s: i64, zone: i64) -> i64 {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1900..3000).contains(&y) {
        return 0;
    }
    rt_scan::format::days_from_civil(y as i32, m, d) * 86_400 + h * 3600 + (min - zone) * 60 + s
}

/// The 7 bytes of a date in a folder's record.
fn iso_date(b: &[u8]) -> i64 {
    match b {
        [y, m, d, h, min, s, z, ..] => {
            date(1900 + *y as i64, *m as u32, *d as u32, *h as i64, *min as i64, *s as i64, *z as i8 as i64 * 15)
        }
        _ => 0,
    }
}

/// What Rock Ridge says of a file.
#[derive(Default)]
struct Rock {
    name: Vec<u8>,
    named: bool,
    link: Option<String>,
    link_open: bool,
    mode: Option<u32>,
    uid: Option<u64>,
    gid: Option<u64>,
    /// The folder was moved: its real place, or a mark that it is listed elsewhere.
    child: Option<u64>,
    moved: bool,
    mtime: Option<i64>,
}

fn rock(r: &mut (impl Read + Seek), area: &[u8], block: u64) -> Result<Rock, Error> {
    let mut out = Rock::default();
    let mut area = area.to_vec();
    // The areas that continue elsewhere: a few at most.
    for _ in 0..32 {
        let mut next = None;
        let mut rest = &area[..];
        while rest.len() >= 4 {
            let n = rest[2] as usize;
            if n < 4 || n > rest.len() {
                break;
            }
            let (f, after) = rest.split_at(n);
            rest = after;
            match &f[..2] {
                b"NM" if n >= 5 && f[4] & 6 == 0 => {
                    out.name.extend_from_slice(&f[5..]);
                    out.named = true;
                }
                b"PX" if n >= 36 => {
                    out.mode = Some(le32(f, 4) as u32);
                    out.uid = Some(le32(f, 20));
                    out.gid = Some(le32(f, 28));
                }
                b"SL" if n >= 5 => {
                    let mut link = out.link.take().unwrap_or_default();
                    let mut parts = &f[5..];
                    while let [flags, len, tail @ ..] = parts {
                        let len = (*len as usize).min(tail.len());
                        if !out.link_open && !link.is_empty() && !link.ends_with('/') {
                            link.push('/');
                        }
                        match flags & 0x0E {
                            2 => link.push('.'),
                            4 => link.push_str(".."),
                            8 => link.push('/'),
                            _ => link.push_str(&String::from_utf8_lossy(&tail[..len])),
                        }
                        out.link_open = flags & 1 != 0;
                        parts = &tail[len..];
                    }
                    out.link = Some(link);
                }
                b"TF" if n >= 5 => {
                    // Creation, modification...: the second, in the short form or the long one.
                    let flags = f[4];
                    let size = if flags & 0x80 != 0 { 17 } else { 7 };
                    let from = 5 + if flags & 1 != 0 { size } else { 0 };
                    if flags & 2 != 0 && size == 7 && n >= from + 7 {
                        out.mtime = Some(iso_date(&f[from..]));
                    }
                }
                b"CL" if n >= 12 => out.child = Some(le32(f, 4)),
                b"RE" => out.moved = true,
                b"CE" if n >= 28 => next = Some((le32(f, 4), le32(f, 12), le32(f, 20))),
                b"ST" => break,
                _ => {}
            }
        }
        match next {
            Some((lba, offset, len)) if len <= 64 << 10 => area = at(r, lba * block + offset, len as usize)?,
            _ => break,
        }
    }
    Ok(out)
}

fn read_iso(r: &mut (impl Read + Seek), meter: &Meter) -> Result<Disc, Error> {
    let mut plain = None;
    let mut joliet = None;
    for i in 16..16 + 64 {
        let b = at(r, i * SECTOR, SECTOR as usize)?;
        if &b[1..6] != b"CD001" || b[0] == 255 {
            break;
        }
        if b[0] == 1 && plain.is_none() {
            plain = Some(b);
        } else if b[0] == 2 && matches!(&b[88..91], b"%/@" | b"%/C" | b"%/E") {
            joliet = Some(b);
        }
    }
    let plain = plain.or_else(|| joliet.clone()).ok_or_else(|| corrupt("no volume"))?;
    let root = |v: &[u8]| (le32(v, 158), le32(v, 166));
    let block = |v: &[u8]| Some(le16(v, 128)).filter(|b| b.is_power_of_two() && *b >= 512).unwrap_or(SECTOR);
    // Rock Ridge says so in the first record of the root.
    let (lba, _) = root(&plain);
    let first = at(r, lba * block(&plain), 255)?;
    let own = (first[0] as usize).min(first.len());
    let area = first.get(34..own).unwrap_or_default();
    let mut names = Names::Plain;
    if area.starts_with(b"SP\x07\x01\xBE\xEF") {
        names = Names::Rock(area[6] as usize);
    }
    let volume = match joliet {
        Some(j) if names == Names::Plain => {
            names = Names::Joliet;
            j
        }
        _ => plain,
    };
    let block = block(&volume);
    let label = &volume[40..72];
    let label = if names == Names::Joliet { utf16_be(label) } else { String::from_utf8_lossy(label).into_owned() };
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let (lba, size) = root(&volume);
    let mut folders = vec![(String::new(), lba, size, 0)];
    while let Some((path, lba, size, depth)) = folders.pop() {
        meter.check()?;
        // A folder inside itself, in a damaged image.
        if !seen.insert(lba) || depth > DEEPEST {
            continue;
        }
        let data = whole(r, &[(Some(lba * block), size)])?;
        let mut inside = Vec::new();
        let mut i = 0;
        let mut open: Option<usize> = None;
        while i < data.len() {
            let n = data[i] as usize;
            if n == 0 {
                // Records do not cross sectors.
                i = (i / SECTOR as usize + 1) * SECTOR as usize;
                continue;
            }
            let rec = data.get(i..i + n).filter(|r| r.len() >= 34).ok_or_else(|| corrupt("a damaged folder"))?;
            i += n;
            let len = rec[32] as usize;
            let id = rec.get(33..33 + len).ok_or_else(|| corrupt("a damaged folder"))?;
            if id == [0] || id == [1] {
                continue;
            }
            let (mut lba, size, flags) = (le32(rec, 2) + rec[1] as u64, le32(rec, 10), rec[25]);
            if let Some(k) = open {
                // Another piece of the file before (4 GB and more).
                let item: &mut Item = &mut items[k];
                item.pieces.push((Some(lba * block), size));
                item.entry.size = Some(item.entry.size.unwrap_or(0) + size);
                item.entry.packed = item.entry.size;
                if flags & 0x80 == 0 {
                    open = None;
                }
                continue;
            }
            let mut dir = flags & 2 != 0;
            let mut e = Entry { mtime: iso_date(&rec[18..25]), method: "Store".into(), ..Entry::default() };
            let mut name = if names == Names::Joliet { utf16_be(id) } else { String::from_utf8_lossy(id).into_owned() };
            if let Some((n, version)) = name.rsplit_once(';') {
                if version.bytes().all(|b| b.is_ascii_digit()) {
                    name = n.to_string();
                }
            }
            if name.len() > 1 && names == Names::Plain {
                name = name.trim_end_matches('.').to_string();
            }
            if let Names::Rock(skip) = names {
                let from = 33 + len + usize::from(len.is_multiple_of(2)) + skip;
                let k = rock(r, rec.get(from..).unwrap_or_default(), block)?;
                if k.moved {
                    continue;
                }
                if k.named {
                    name = String::from_utf8_lossy(&k.name).into_owned();
                }
                if let Some(child) = k.child {
                    (lba, dir) = (child, true);
                }
                e.kind = match k.mode.unwrap_or(0) & 0o170_000 {
                    0o120_000 => Kind::Link,
                    0o020_000 | 0o060_000 | 0o010_000 | 0o140_000 => Kind::Other,
                    _ => Kind::File,
                };
                e.link = k.link;
                e.mode = k.mode.map(|m| m & 0o7777);
                (e.uid, e.gid) = (k.uid, k.gid);
                e.mtime = k.mtime.unwrap_or(e.mtime);
            }
            // The name is one name, whatever it holds.
            let name = name.replace(['/', '\\'], "_");
            e.path = if path.is_empty() { name } else { format!("{path}/{name}") };
            let mut pieces = Vec::new();
            if dir {
                e.kind = Kind::Dir;
                e.method.clear();
                let mut size = size;
                if lba != le32(rec, 2) + rec[1] as u64 {
                    // A moved folder: its own first record says how large it is.
                    size = le32(&at(r, lba * block, 34)?, 10);
                }
                inside.push((e.path.clone(), lba, size, depth + 1));
            } else {
                e.size = Some(size);
                e.packed = Some(size);
                pieces.push((Some(lba * block), size));
                if flags & 0x80 != 0 {
                    open = Some(items.len());
                }
            }
            items.push(Item { entry: e, pieces });
            if items.len() > MOST_ENTRIES {
                return Err(corrupt("too many entries"));
            }
        }
        folders.extend(inside.into_iter().rev());
    }
    Ok(Disc { container: Container::Iso, items, label: label.trim_matches([' ', '\0']).to_string() })
}

// ----------------------------------------------------------------------- UDF

/// A partition of the volume, as the addresses name it.
enum Part {
    /// Where it starts, in blocks of the image.
    Plain(u64),
    /// Kept inside a file of another partition: the pieces of that file.
    Metadata(Vec<Extent>),
}

struct Udf<'a, R> {
    r: &'a mut R,
    block: u64,
    parts: Vec<Part>,
}

/// What a file entry says.
struct Node {
    kind: u8,
    pieces: Vec<Extent>,
    /// The contents, when they are kept in the entry itself.
    entry: Entry,
}

/// A descriptor whose tag is `id`.
fn tagged(b: &[u8], id: u64) -> bool {
    let sum = b.iter().take(16).enumerate().filter(|(i, _)| *i != 4).fold(0u8, |s, (_, x)| s.wrapping_add(*x));
    b.len() >= 16 && le16(b, 0) == id && b[4] == sum
}

fn udf_date(b: &[u8]) -> i64 {
    if b.len() < 12 {
        return 0;
    }
    let zone = le16(b, 0) & 0xFFF;
    // 12 bits with a sign; the lowest number means not known.
    let zone = if zone & 0x800 != 0 { zone as i64 - 0x1000 } else { zone as i64 };
    let zone = if zone == -2047 { 0 } else { zone };
    date(le16(b, 2) as i16 as i64, b[4] as u32, b[5] as u32, b[6] as i64, b[7] as i64, b[8] as i64, zone)
}

/// A name of UDF: its first byte says whether the rest has one byte or two per letter.
fn udf_name(b: &[u8]) -> String {
    match b {
        [16 | 255, rest @ ..] => utf16_be(rest),
        [_, rest @ ..] => rest.iter().map(|&c| c as char).collect(),
        [] => String::new(),
    }
}

impl<R: Read + Seek> Udf<'_, R> {
    /// Where `len` bytes from a block of a partition are in the image.
    fn place(&self, part: usize, lb: u64, len: u64, out: &mut Vec<Extent>) -> Result<(), Error> {
        match self.parts.get(part) {
            Some(Part::Plain(start)) => out.push((Some((start + lb) * self.block), len)),
            Some(Part::Metadata(pieces)) => {
                let (mut skip, mut left) = (lb * self.block, len);
                for &(at, n) in pieces {
                    if skip >= n {
                        skip -= n;
                        continue;
                    }
                    let take = left.min(n - skip);
                    out.push((at.map(|a| a + skip), take));
                    (skip, left) = (0, left - take);
                    if left == 0 {
                        break;
                    }
                }
                if left > 0 {
                    return Err(corrupt("an address out of its partition"));
                }
            }
            None => return Err(corrupt("an unknown partition")),
        }
        Ok(())
    }

    fn read(&mut self, part: usize, lb: u64) -> Result<Vec<u8>, Error> {
        let mut p = Vec::new();
        self.place(part, lb, self.block, &mut p)?;
        whole(self.r, &p)
    }

    /// The file entry at an address.
    fn node(&mut self, part: usize, lb: u64) -> Result<Node, Error> {
        let b = self.read(part, lb)?;
        // The entry, or the extended one, which has more dates.
        let (times, areas) = if tagged(&b, 261) {
            (72, 168)
        } else if tagged(&b, 266) {
            (80, 208)
        } else {
            return Err(corrupt("not a file entry"));
        };
        let size = le64(&b, 56);
        // The permissions, five bits each for others, the group and the owner.
        let p = le32(&b, 44) as u32;
        let id = |i| Some(le32(&b, i)).filter(|n| *n != 0xFFFF_FFFF);
        let entry = Entry {
            size: Some(size),
            packed: Some(size),
            atime: udf_date(&b[times..]),
            mtime: udf_date(&b[times + 12..]),
            ctime: if areas == 208 { udf_date(&b[times + 24..]) } else { 0 },
            uid: id(36),
            gid: id(40),
            mode: Some((p & 7) | (p >> 5 & 7) << 3 | (p >> 10 & 7) << 6).filter(|m| *m != 0),
            method: "Store".into(),
            ..Entry::default()
        };
        let from = areas as usize + 8 + le32(&b, areas as usize) as usize;
        let mut ads = b.get(from..from + le32(&b, areas as usize + 4) as usize).ok_or_else(|| corrupt("a damaged file entry"))?.to_vec();
        let mut pieces = Vec::new();
        let form = b[34] & 7;
        if form == 3 {
            self.place(part, lb, self.block, &mut pieces)?;
            let (at, _) = pieces[0];
            if size > ads.len() as u64 {
                return Err(corrupt("a damaged file entry"));
            }
            pieces = vec![(at.map(|a| a + from as u64), size)];
        } else if form <= 1 {
            let step = if form == 0 { 8 } else { 16 };
            let (mut left, mut i, mut jumps) = (size, 0, 0);
            while left > 0 && i + step <= ads.len() {
                let word = le32(&ads, i);
                let (kind, len) = (word >> 30, word & 0x3FFF_FFFF);
                let lb = le32(&ads, i + 4);
                let part = if form == 0 { part } else { le16(&ads, i + 8) as usize };
                i += step;
                if len == 0 {
                    break;
                }
                if kind == 3 {
                    // The addresses go on in another block.
                    jumps += 1;
                    let b = self.read(part, lb)?;
                    if !tagged(&b, 258) || jumps > 1 << 16 {
                        return Err(corrupt("a damaged list of addresses"));
                    }
                    let end = (24 + le32(&b, 20) as usize).min(b.len());
                    ads = b[24..end].to_vec();
                    i = 0;
                    continue;
                }
                let len = len.min(left);
                left -= len;
                if kind == 0 {
                    self.place(part, lb, len, &mut pieces)?;
                } else {
                    pieces.push((None, len));
                }
            }
            if left > 0 {
                pieces.push((None, left));
            }
        } else {
            return Err(Error::Unsupported("UDF extended addresses".into()));
        }
        Ok(Node { kind: b[27], pieces, entry })
    }
}

fn read_udf(r: &mut (impl Read + Seek), meter: &Meter) -> Result<Disc, Error> {
    let size = r.seek(SeekFrom::End(0))?;
    // The anchor is in one of three places.
    let last = size / SECTOR;
    let mut anchor = None;
    for s in [256, last.saturating_sub(257), last.saturating_sub(1)] {
        if (s + 1) * SECTOR <= size {
            let b = at(r, s * SECTOR, 512)?;
            if tagged(&b, 2) {
                anchor = Some(b);
                break;
            }
        }
    }
    let anchor = anchor.ok_or_else(|| corrupt("no UDF anchor"))?;
    let mut starts: Vec<(u64, u64)> = Vec::new();
    let mut volume = None;
    let (len, from) = (le32(&anchor, 16), le32(&anchor, 20));
    for s in from..from + (len / SECTOR).min(256) {
        let b = at(r, s * SECTOR, SECTOR as usize)?;
        if tagged(&b, 5) {
            starts.push((le16(&b, 22), le32(&b, 188)));
        } else if tagged(&b, 6) {
            volume = Some(b);
        } else if tagged(&b, 8) {
            break;
        }
    }
    let volume = volume.ok_or_else(|| corrupt("no UDF volume"))?;
    let block = le32(&volume, 212);
    if !(512..=32768).contains(&block) || !block.is_power_of_two() {
        return Err(corrupt("a wrong block size"));
    }
    let start_of = |n: u64| starts.iter().find(|p| p.0 == n).map(|p| p.1).ok_or_else(|| corrupt("an unknown partition"));
    let mut u = Udf { r, block, parts: Vec::new() };
    let mut i = 440;
    for _ in 0..le32(&volume, 268).min(16) {
        let map = volume.get(i..).filter(|m| m.len() > 2 && m[1] >= 6).ok_or_else(|| corrupt("a damaged volume"))?;
        i += map[1] as usize;
        if map[0] == 1 {
            u.parts.push(Part::Plain(start_of(le16(map, 4))?));
            continue;
        }
        let kind = map.get(5..28).unwrap_or_default();
        let start = start_of(le16(map, 38))?;
        if kind.starts_with(b"*UDF Metadata Partition") {
            // The file with the metadata, and its copy.
            let here = u.parts.len();
            u.parts.push(Part::Plain(start));
            let file = u.node(here, le32(map, 40)).or_else(|_| u.node(here, le32(map, 44)))?;
            u.parts[here] = Part::Metadata(file.pieces);
        } else if kind.starts_with(b"*UDF Sparable Partition") {
            u.parts.push(Part::Plain(start));
        } else {
            return Err(Error::Unsupported("UDF virtual partition".into()));
        }
    }
    let set = u.read(le16(&volume, 256) as usize, le32(&volume, 252))?;
    if !tagged(&set, 256) {
        return Err(corrupt("no UDF file set"));
    }
    let mut items: Vec<Item> = Vec::new();
    let mut seen = HashSet::new();
    let mut folders = vec![(String::new(), le16(&set, 408) as usize, le32(&set, 404), 0)];
    while let Some((path, part, lb, depth)) = folders.pop() {
        if !seen.insert((part, lb)) || depth > DEEPEST {
            continue;
        }
        let node = u.node(part, lb)?;
        let data = whole(u.r, &node.pieces)?;
        let mut inside = Vec::new();
        let mut i = 0;
        while let Some(b) = data.get(i..).filter(|b| b.len() >= 38) {
            meter.check()?;
            if !tagged(b, 257) {
                return Err(corrupt("a damaged folder"));
            }
            let from = 38 + le16(b, 36) as usize;
            let end = from + b[19] as usize;
            let name = udf_name(b.get(from..end).ok_or_else(|| corrupt("a damaged folder"))?);
            i += end.next_multiple_of(4);
            // Deleted, or the folder above.
            if b[18] & 0x0C != 0 {
                continue;
            }
            let (part, lb) = (le16(b, 28) as usize, le32(b, 24));
            let Node { kind, pieces, mut entry } = u.node(part, lb)?;
            let name = name.replace(['/', '\\'], "_");
            entry.path = if path.is_empty() { name } else { format!("{path}/{name}") };
            entry.kind = match kind {
                4 => Kind::Dir,
                12 => Kind::Link,
                0 | 5 | 249..=251 => Kind::File,
                _ => Kind::Other,
            };
            if entry.is_dir() {
                (entry.size, entry.packed) = (None, None);
                entry.method.clear();
                inside.push((entry.path.clone(), part, lb, depth + 1));
            }
            items.push(Item { entry, pieces });
            if items.len() > MOST_ENTRIES {
                return Err(corrupt("too many entries"));
            }
        }
        folders.extend(inside.into_iter().rev());
    }
    // The name of the volume: its last byte is how long it is.
    let id = &volume[84..212];
    let label = udf_name(&id[..(id[127] as usize).min(127)]);
    Ok(Disc { container: Container::Udf, items, label })
}
