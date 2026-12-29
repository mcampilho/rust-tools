//! Windows images (`.wim`, `.swm` with one part): files kept once each, stored or compressed in
//! chunks with XPRESS or LZX. LZMS, which `.esd` files use, is not read.

use super::{input, sevenz::windows_attributes, xpress, Container, Contents, Entry, Error, Format, Kind, Listing, Meter};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

pub const MAGIC: &[u8] = b"MSWIM\0\0\0";

/// The largest table of files, or description of an image, read into memory.
const LARGEST: u64 = 1 << 30;
const DEEPEST: usize = 256;

fn corrupt(why: &str) -> Error {
    Error::Corrupt(why.into())
}

fn le(b: &[u8], i: usize, n: usize) -> u64 {
    b.get(i..i + n).map_or(0, |b| b.iter().rev().fold(0, |v, &x| v << 8 | x as u64))
}

#[derive(Clone, Copy, PartialEq)]
enum Method {
    Xpress,
    Lzx,
    Other(&'static str),
}

/// Something kept in the file: where, how large there and in full.
#[derive(Clone, Copy)]
struct Resource {
    at: u64,
    packed: u64,
    size: u64,
    flags: u8,
}

const METADATA: u8 = 2;
const COMPRESSED: u8 = 4;
const SPANNED: u8 = 8;
const SOLID: u8 = 0x10;

impl Resource {
    fn new(b: &[u8]) -> Resource {
        Resource { packed: le(b, 0, 7), flags: b[7], at: le(b, 8, 8), size: le(b, 16, 8) }
    }
}

struct Wim {
    method: Method,
    chunk: usize,
    /// The description of each image.
    images: Vec<Resource>,
    /// The contents, by their SHA-1.
    files: HashMap<[u8; 20], Resource>,
}

/// Reads a resource, chunk by chunk, and checks it at the end.
struct Reader<'a, R> {
    r: &'a mut R,
    method: Method,
    chunk: usize,
    /// Where each chunk starts and ends in the file.
    chunks: std::vec::IntoIter<(u64, u64)>,
    left: u64,
    plain: bool,
    data: Vec<u8>,
    out: Vec<u8>,
    at: usize,
    sum: Option<(Sha1, [u8; 20])>,
}

impl<'a, R: Read + Seek> Reader<'a, R> {
    fn new(r: &'a mut R, wim: &Wim, res: Resource, sum: Option<[u8; 20]>) -> Result<Self, Error> {
        if res.flags & (SPANNED | SOLID) != 0 {
            return Err(Error::Unsupported(if res.flags & SOLID != 0 { "LZMS" } else { "several parts" }.into()));
        }
        let plain = res.flags & COMPRESSED == 0;
        let mut chunks = Vec::new();
        if plain {
            r.seek(SeekFrom::Start(res.at))?;
        } else if res.size > 0 {
            if let Method::Other(m) = wim.method {
                return Err(Error::Unsupported(m.into()));
            }
            // A table with where each chunk starts, but for the first.
            let n = res.size.div_ceil(wim.chunk as u64);
            let width = if res.size > u32::MAX as u64 { 8 } else { 4 };
            let table = (n - 1) * width;
            if table > res.packed || table > LARGEST {
                return Err(corrupt("a damaged table of chunks"));
            }
            r.seek(SeekFrom::Start(res.at))?;
            let mut b = vec![0; table as usize];
            r.read_exact(&mut b)?;
            let (base, end) = (res.at + table, res.at + res.packed);
            let mut from = base;
            for i in 0..n - 1 {
                let next = base + le(&b, (i * width) as usize, width as usize);
                chunks.push((from, next));
                from = next;
            }
            chunks.push((from, end));
        }
        let sum = sum.map(|s| (Sha1::new(), s));
        Ok(Reader {
            r,
            method: wim.method,
            chunk: wim.chunk,
            chunks: chunks.into_iter(),
            left: res.size,
            plain,
            data: Vec::new(),
            out: Vec::new(),
            at: 0,
            sum,
        })
    }

    fn fill(&mut self) -> io::Result<()> {
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "damaged chunk");
        let size = self.left.min(self.chunk as u64) as usize;
        self.at = 0;
        self.out.clear();
        if self.plain {
            self.out.resize(size, 0);
            self.r.read_exact(&mut self.out)?;
        } else {
            let (from, to) = self.chunks.next().ok_or_else(bad)?;
            let packed = to.checked_sub(from).filter(|n| *n <= size as u64).ok_or_else(bad)? as usize;
            self.r.seek(SeekFrom::Start(from))?;
            self.data.resize(packed, 0);
            self.r.read_exact(&mut self.data)?;
            if packed == size {
                self.out.extend_from_slice(&self.data);
            } else {
                let window = self.chunk.max(1 << 15).next_power_of_two().ilog2();
                match self.method {
                    Method::Xpress => xpress::xpress(&self.data, size, &mut self.out),
                    _ => xpress::lzx(&self.data, size, window, &mut self.out),
                }
                .ok_or_else(bad)?;
            }
        }
        self.left -= size as u64;
        if let Some((h, _)) = &mut self.sum {
            h.update(&self.out);
        }
        Ok(())
    }
}

impl<R: Read + Seek> Read for Reader<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at == self.out.len() && !buf.is_empty() {
            if self.left == 0 {
                if let Some((h, want)) = self.sum.take() {
                    if h.finalize()[..] != want {
                        return Err(io::Error::new(io::ErrorKind::InvalidData, "wrong SHA-1"));
                    }
                }
                return Ok(0);
            }
            self.fill()?;
        }
        let n = buf.len().min(self.out.len() - self.at);
        buf[..n].copy_from_slice(&self.out[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

fn whole(r: &mut (impl Read + Seek), wim: &Wim, res: Resource) -> Result<Vec<u8>, Error> {
    if res.size > LARGEST {
        return Err(corrupt("a table too large"));
    }
    let mut b = Vec::new();
    Reader::new(r, wim, res, None)?.read_to_end(&mut b)?;
    Ok(b)
}

fn read_wim(r: &mut (impl Read + Seek)) -> Result<Wim, Error> {
    let mut h = [0; 208];
    r.read_exact(&mut h)?;
    let flags = le(&h, 16, 4);
    let method = match flags {
        f if f & 0x2_0000 != 0 => Method::Xpress,
        f if f & 0x4_0000 != 0 => Method::Lzx,
        f if f & 0x8_0000 != 0 => Method::Other("LZMS"),
        f if f & 0x20_0000 != 0 => Method::Xpress,
        _ => Method::Other("unknown compression"),
    };
    let chunk = match le(&h, 20, 4) as usize {
        0 => 32 << 10,
        n if n.is_power_of_two() && (4096..=64 << 20).contains(&n) => n,
        _ => return Err(corrupt("a wrong chunk size")),
    };
    if le(&h, 42, 2) > 1 {
        return Err(Error::Unsupported("several parts".into()));
    }
    let mut wim = Wim { method, chunk, images: Vec::new(), files: HashMap::new() };
    let table = whole(r, &wim, Resource::new(&h[48..72]))?;
    for e in table.as_chunks::<50>().0 {
        let res = Resource::new(e);
        let mut hash = [0; 20];
        hash.copy_from_slice(&e[30..]);
        if res.flags & METADATA != 0 {
            wim.images.push(res);
        } else {
            wim.files.insert(hash, res);
        }
    }
    Ok(wim)
}

/// A Windows file time in seconds since 1970; 0 for none.
fn secs(b: &[u8], i: usize) -> i64 {
    match le(b, i, 8) {
        0 => 0,
        t => (t / 10_000_000) as i64 - 11_644_473_600,
    }
}

fn utf16(b: &[u8]) -> String {
    char::decode_utf16(b.as_chunks::<2>().0.iter().map(|p| u16::from_le_bytes(*p))).map(|c| c.unwrap_or('\u{FFFD}')).collect()
}

/// The files of one image, below `top`; `hashes` gets where the contents of each are.
fn image(b: &[u8], top: &str, wim: &Wim, meter: &Meter, entries: &mut Vec<Entry>, hashes: &mut Vec<[u8; 20]>) -> Result<(), Error> {
    let method = |res: &Resource| match (res.flags & COMPRESSED != 0, wim.method) {
        (false, _) => "Store",
        (_, Method::Xpress) => "XPRESS",
        (_, Method::Lzx) => "LZX",
        (_, Method::Other(m)) => m,
    };
    // The rights come first, then the root.
    let root = (le(b, 0, 4).max(8) as usize).next_multiple_of(8);
    let mut seen = std::collections::HashSet::new();
    let mut folders = vec![(top.to_string(), le(b, root + 16, 8) as usize, 0)];
    while let Some((path, mut i, depth)) = folders.pop() {
        if i == 0 || !seen.insert(i) || depth > DEEPEST {
            continue;
        }
        let mut inside = Vec::new();
        loop {
            meter.check()?;
            let len = le(b, i, 8) as usize;
            if len <= 8 {
                break;
            }
            let d = i.checked_add(len).and_then(|end| b.get(i..end)).filter(|d| len >= 102 && d.len() >= 102);
            let d = d.ok_or_else(|| corrupt("a damaged folder"))?;
            i += len.next_multiple_of(8);
            let attributes = le(d, 8, 4) as u32;
            let mut hash = [0; 20];
            hash.copy_from_slice(&d[64..84]);
            let name = utf16(d.get(102..102 + le(d, 100, 2) as usize).ok_or_else(|| corrupt("a damaged folder"))?);
            // The other streams of the file; the one with no name may be among them.
            for _ in 0..le(d, 96, 2) {
                let n = le(b, i, 8) as usize;
                let s = i.checked_add(n).and_then(|end| b.get(i..end)).filter(|s| s.len() >= 38);
                let s = s.ok_or_else(|| corrupt("a damaged folder"))?;
                if le(s, 36, 2) == 0 && hash == [0; 20] {
                    hash.copy_from_slice(&s[16..36]);
                }
                i += n.next_multiple_of(8);
            }
            let name = name.replace(['/', '\\'], "_");
            let mut e = Entry {
                path: if path.is_empty() { name } else { format!("{path}/{name}") },
                ctime: secs(d, 40),
                atime: secs(d, 48),
                mtime: secs(d, 56),
                attrs: windows_attributes(attributes),
                ..Entry::default()
            };
            if attributes & 0x400 != 0 {
                e.kind = Kind::Link;
            } else if attributes & 0x10 != 0 {
                e.kind = Kind::Dir;
                inside.push((e.path.clone(), le(d, 16, 8) as usize, depth + 1));
            } else {
                let res = wim.files.get(&hash);
                e.size = res.map(|r| r.size).or((hash == [0; 20]).then_some(0));
                e.packed = res.map(|r| r.packed).or(e.size);
                e.method = res.map_or("", method).to_string();
            }
            entries.push(e);
            hashes.push(hash);
        }
        folders.extend(inside.into_iter().rev());
    }
    Ok(())
}

/// The archive, its entries, and where the contents of each are.
type Contained = (Wim, Vec<Entry>, Vec<[u8; 20]>);

fn read_all(r: &mut (impl Read + Seek), meter: &Meter) -> Result<Contained, Error> {
    let wim = read_wim(r)?;
    let (mut entries, mut hashes) = (Vec::new(), Vec::new());
    for (n, res) in wim.images.iter().enumerate() {
        let b = whole(r, &wim, *res)?;
        // Several images: each in a folder with its number, as 7-Zip shows them.
        let top = if wim.images.len() > 1 { (n + 1).to_string() } else { String::new() };
        if !top.is_empty() {
            entries.push(Entry { path: top.clone(), kind: Kind::Dir, ..Entry::default() });
            hashes.push([0; 20]);
        }
        image(&b, &top, &wim, meter, &mut entries, &mut hashes)?;
    }
    Ok((wim, entries, hashes))
}

pub fn list(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let (_, entries, _) = read_all(&mut input(path, meter)?, meter)?;
    Ok(Listing { format: Format { container: Container::Wim, codec: None }, entries, file_size: 0, comment: String::new() })
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut r = input(path, meter)?;
    let (wim, _, hashes) = read_all(&mut r, meter)?;
    for (i, hash) in hashes.iter().enumerate().take(listing.entries.len()) {
        meter.check()?;
        if !wanted(i) {
            continue;
        }
        match wim.files.get(hash) {
            // An empty file has no contents to point to.
            None if *hash == [0; 20] => f(i, Ok(&mut io::empty()))?,
            None => f(i, Err(corrupt("its contents are missing")))?,
            Some(res) => match Reader::new(&mut r, &wim, *res, Some(*hash)) {
                Ok(mut data) => f(i, Ok(&mut data))?,
                Err(e) => f(i, Err(e))?,
            },
        }
    }
    Ok(())
}
