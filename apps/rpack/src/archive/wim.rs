//! Windows images (`.wim`, `.esd`, `.swm` with one part): files kept once each, stored or compressed
//! in chunks with XPRESS, LZX or LZMS, each on its own or many together (solid, as in `.esd`).

use super::{input, lzms, sevenz::windows_attributes, xpress, Container, Contents, Entry, Error, Format, Kind, Listing, Meter};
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
    Lzms,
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

/// The size of an entry of the table that describes a solid block, and not a file.
const BLOCK: u64 = 1 << 32;

/// Files compressed together.
struct Solid {
    method: Method,
    chunk: usize,
    size: u64,
    chunks: Vec<(u64, u64)>,
}

/// Where the contents of a file are.
#[derive(Clone, Copy)]
enum Place {
    Own(Resource),
    /// In this solid block, from here, this many bytes.
    Solid(usize, u64, u64),
}

impl Place {
    fn size(&self) -> u64 {
        match self {
            Place::Own(r) => r.size,
            Place::Solid(_, _, size) => *size,
        }
    }
}

struct Wim {
    method: Method,
    chunk: usize,
    /// The description of each image.
    images: Vec<Resource>,
    /// The contents, by their SHA-1.
    files: HashMap<[u8; 20], Place>,
    solid: Vec<Solid>,
}

/// Decodes a chunk of `size` bytes into `out`.
fn unpack(method: Method, data: &[u8], size: usize, chunk: usize, out: &mut Vec<u8>) -> Option<()> {
    out.clear();
    if data.len() == size {
        out.extend_from_slice(data);
        return Some(());
    }
    match method {
        Method::Xpress => xpress::xpress(data, size, out),
        Method::Lzx => xpress::lzx(data, size, chunk.max(1 << 15).next_power_of_two().ilog2(), out),
        Method::Lzms => lzms::lzms(data, size, out),
        Method::Other(_) => None,
    }
}

/// The chunk of a solid block decoded last: they are large, and hold many files.
#[derive(Default)]
struct Last {
    of: Option<(usize, u64)>,
    data: Vec<u8>,
}

/// Reads a file out of a solid block, and checks it at the end.
struct FromSolid<'a, R> {
    r: &'a mut R,
    block: &'a Solid,
    number: usize,
    last: &'a mut Last,
    at: u64,
    left: u64,
    sum: Option<(Sha1, [u8; 20])>,
}

impl<R: Read + Seek> Read for FromSolid<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let bad = |why| io::Error::new(io::ErrorKind::InvalidData, why);
        if self.left == 0 {
            let right = self.sum.take().is_none_or(|(h, want)| h.finalize()[..] == want);
            return if right { Ok(0) } else { Err(bad("wrong SHA-1")) };
        }
        let b = self.block;
        let i = self.at / b.chunk as u64;
        if self.last.of != Some((self.number, i)) {
            self.last.of = None;
            let size = (b.size - i * b.chunk as u64).min(b.chunk as u64) as usize;
            let &(from, to) = b.chunks.get(i as usize).ok_or_else(|| bad("damaged chunk"))?;
            let packed = to.checked_sub(from).filter(|n| *n <= size as u64).ok_or_else(|| bad("damaged chunk"))?;
            let mut data = vec![0; packed as usize];
            self.r.seek(SeekFrom::Start(from))?;
            self.r.read_exact(&mut data)?;
            unpack(b.method, &data, size, b.chunk, &mut self.last.data).ok_or_else(|| bad("damaged chunk"))?;
            self.last.of = Some((self.number, i));
        }
        let here = self.last.data.get((self.at % b.chunk as u64) as usize..).unwrap_or_default();
        let n = buf.len().min(here.len()).min(usize::try_from(self.left).unwrap_or(usize::MAX));
        buf[..n].copy_from_slice(&here[..n]);
        if let Some((h, _)) = &mut self.sum {
            h.update(&here[..n]);
        }
        self.at += n as u64;
        self.left -= n as u64;
        Ok(n)
    }
}

/// The description of a solid block, at its start: its size, that of its chunks, the method, and how
/// long each chunk is.
fn read_solid(r: &mut (impl Read + Seek), res: Resource) -> Result<Solid, Error> {
    let mut h = [0; 16];
    r.seek(SeekFrom::Start(res.at))?;
    r.read_exact(&mut h)?;
    let (size, chunk) = (le(&h, 0, 8), le(&h, 8, 4) as usize);
    let method = match le(&h, 12, 4) {
        0 => Method::Other("stored"),
        1 => Method::Xpress,
        2 => Method::Lzx,
        3 => Method::Lzms,
        _ => Method::Other("unknown compression"),
    };
    if !chunk.is_power_of_two() || !(4096..=1 << 28).contains(&chunk) {
        return Err(corrupt("a wrong chunk size"));
    }
    let table = size.div_ceil(chunk as u64).checked_mul(4).filter(|n| n + 16 <= res.packed && *n <= LARGEST);
    let mut b = vec![0; table.ok_or_else(|| corrupt("a damaged table of chunks"))? as usize];
    r.read_exact(&mut b)?;
    let mut at = res.at + 16 + b.len() as u64;
    let chunks = b.as_chunks::<4>().0.iter().map(|n| {
        let from = at;
        at += u32::from_le_bytes(*n) as u64;
        (from, at)
    });
    Ok(Solid { method, chunk, size, chunks: chunks.collect() })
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
        if res.flags & SPANNED != 0 {
            return Err(Error::Unsupported("several parts".into()));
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
            unpack(self.method, &self.data, size, self.chunk, &mut self.out).ok_or_else(bad)?;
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
        f if f & 0x8_0000 != 0 => Method::Lzms,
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
    let mut wim = Wim { method, chunk, images: Vec::new(), files: HashMap::new(), solid: Vec::new() };
    let table = whole(r, &wim, Resource::new(&h[48..72]))?;
    // The solid blocks that the files after them are in, one after the other.
    let mut run = (0, 0);
    let mut described = false;
    for e in table.as_chunks::<50>().0 {
        let res = Resource::new(e);
        if res.flags & SOLID != 0 && res.size == BLOCK {
            if !described {
                run.0 = wim.solid.len();
            }
            wim.solid.push(read_solid(r, res)?);
            run.1 = wim.solid.len();
            described = true;
            continue;
        }
        described = false;
        let mut hash = [0; 20];
        hash.copy_from_slice(&e[30..]);
        if res.flags & METADATA != 0 {
            wim.images.push(res);
        } else if res.flags & SOLID != 0 {
            let mut at = res.at;
            for (n, s) in wim.solid.iter().enumerate().take(run.1).skip(run.0) {
                if at < s.size {
                    // Its packed size is that of its contents.
                    if res.packed <= s.size - at {
                        wim.files.insert(hash, Place::Solid(n, at, res.packed));
                    }
                    break;
                }
                at -= s.size;
            }
        } else {
            wim.files.insert(hash, Place::Own(res));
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
    let method = |p: &Place| {
        let used = match p {
            Place::Own(r) if r.flags & COMPRESSED == 0 => return "Store",
            Place::Own(_) => wim.method,
            Place::Solid(n, ..) => wim.solid[*n].method,
        };
        match used {
            Method::Xpress => "XPRESS",
            Method::Lzx => "LZX",
            Method::Lzms => "LZMS",
            Method::Other(m) => m,
        }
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
                e.size = res.map(Place::size).or((hash == [0; 20]).then_some(0));
                // In a solid block no file has a packed size of its own.
                e.packed = match res {
                    Some(Place::Own(r)) => Some(r.packed),
                    Some(Place::Solid(..)) => None,
                    None => e.size,
                };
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
    let mut order: Vec<usize> = (0..hashes.len().min(listing.entries.len())).filter(|&i| wanted(i)).collect();
    // The files of solid blocks in the order they are there, so that each chunk is decoded once.
    order.sort_by_key(|&i| match wim.files.get(&hashes[i]) {
        Some(Place::Solid(n, at, _)) => Some((*n, *at)),
        _ => None,
    });
    let mut last = Last::default();
    for i in order {
        meter.check()?;
        let hash = &hashes[i];
        match wim.files.get(hash) {
            // An empty file has no contents to point to.
            None if *hash == [0; 20] => f(i, Ok(&mut io::empty()))?,
            None => f(i, Err(corrupt("its contents are missing")))?,
            Some(&Place::Solid(number, at, size)) => {
                let sum = Some((Sha1::new(), *hash));
                f(i, Ok(&mut FromSolid { r: &mut r, block: &wim.solid[number], number, last: &mut last, at, left: size, sum }))?;
            }
            Some(Place::Own(res)) => match Reader::new(&mut r, &wim, *res, Some(*hash)) {
                Ok(mut data) => f(i, Ok(&mut data))?,
                Err(e) => f(i, Err(e))?,
            },
        }
    }
    Ok(())
}
