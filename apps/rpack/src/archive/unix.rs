//! The archives of Unix packages: cpio (alone or compressed whole), rpm (a cpio after its
//! headers) and ar (static libraries, and the `.deb` packages, which hold two tars).

use super::{codec, detect, input, Codec, Container, Contents, Entry, Error, Format, Kind, Listing, Meter};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

fn corrupt(why: &str) -> Error {
    Error::Corrupt(why.into())
}

/// A name longer than this is damage.
const LONGEST_NAME: u64 = 64 << 10;

fn clean_path(bytes: &[u8]) -> String {
    let bytes = bytes.split(|&b| b == 0).next().unwrap_or_default();
    String::from_utf8_lossy(bytes).trim_start_matches("./").trim_matches('/').to_string()
}

fn skip(r: &mut dyn Read, n: u64) -> Result<(), Error> {
    if io::copy(&mut r.take(n), &mut io::sink())? != n {
        return Err(corrupt("the archive ends too soon"));
    }
    Ok(())
}

fn bytes(r: &mut dyn Read, n: u64) -> Result<Vec<u8>, Error> {
    let mut b = Vec::new();
    if r.take(n).read_to_end(&mut b)? as u64 != n {
        return Err(corrupt("the archive ends too soon"));
    }
    Ok(b)
}

/// A number written in digits, padded with spaces.
fn number(b: &[u8], radix: u32) -> Option<u64> {
    let s = std::str::from_utf8(b).ok()?.trim_matches([' ', '\0']);
    if s.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(s, radix).ok()
}

/// What to do after an entry.
type Step<'a> = dyn FnMut(usize, Entry, &mut dyn Read) -> Result<bool, Error> + 'a;

fn kind_of(mode: u32) -> Kind {
    match mode & 0o170_000 {
        0o040_000 => Kind::Dir,
        0o120_000 => Kind::Link,
        0o100_000 | 0 => Kind::File,
        _ => Kind::Other,
    }
}

// ---------------------------------------------------------------------- cpio

/// Whether a file starts as a cpio does (any of its four headers).
pub fn is_cpio(head: &[u8]) -> bool {
    [&b"070701"[..], b"070702", b"070707"].iter().any(|m| head.starts_with(m))
        || (head.len() >= 26 && (head.starts_with(&[0xC7, 0x71]) || head.starts_with(&[0x71, 0xC7])) && old_header(head).is_some())
}

/// The numbers of a header.
struct Header {
    dev: u64,
    ino: u64,
    mode: u32,
    uid: u64,
    gid: u64,
    links: u64,
    mtime: i64,
    name: u64,
    size: u64,
    /// Names and contents are padded to a multiple of this.
    pad: u64,
    /// The size of the header itself.
    head: u64,
}

/// The binary header, in either byte order.
fn old_header(b: &[u8]) -> Option<Header> {
    let big = b[0] == 0x71;
    let w = |i: usize| {
        let p = [b[2 * i], b[2 * i + 1]];
        (if big { u16::from_be_bytes(p) } else { u16::from_le_bytes(p) }) as u64
    };
    let long = |i: usize| w(i) << 16 | w(i + 1);
    let h = Header {
        dev: w(1),
        ino: w(2),
        mode: w(3) as u32,
        uid: w(4),
        gid: w(5),
        links: w(6),
        mtime: long(8) as i64,
        name: w(10),
        size: long(11),
        pad: 2,
        head: 26,
    };
    (h.name > 0 && h.name < 4096).then_some(h)
}

fn header(r: &mut dyn Read) -> Result<Header, Error> {
    let bad = || corrupt("not a cpio header");
    let mut b = bytes(r, 26)?;
    if b.starts_with(&[0xC7, 0x71]) || b.starts_with(&[0x71, 0xC7]) {
        return old_header(&b).ok_or_else(bad);
    }
    let odc = b.starts_with(b"070707");
    if !odc && !b.starts_with(b"070701") && !b.starts_with(b"070702") {
        return Err(bad());
    }
    b.extend(bytes(r, if odc { 76 } else { 110 } - 26)?);
    let field = |from: usize, len: usize, radix: u32| b.get(from..from + len).and_then(|f| number(f, radix)).ok_or_else(bad);
    if odc {
        return Ok(Header {
            dev: field(6, 6, 8)?,
            ino: field(12, 6, 8)?,
            mode: field(18, 6, 8)? as u32,
            uid: field(24, 6, 8)?,
            gid: field(30, 6, 8)?,
            links: field(36, 6, 8)?,
            mtime: field(48, 11, 8)? as i64,
            name: field(59, 6, 8)?,
            size: field(65, 11, 8)?,
            pad: 1,
            head: 76,
        });
    }
    let hex = |i: usize| field(6 + 8 * i, 8, 16);
    Ok(Header {
        ino: hex(0)?,
        mode: hex(1)? as u32,
        uid: hex(2)?,
        gid: hex(3)?,
        links: hex(4)?,
        mtime: hex(5)? as i64,
        size: hex(6)?,
        dev: hex(7)? << 32 | hex(8)?,
        name: hex(11)?,
        pad: 4,
        head: 110,
    })
}

fn padding(n: u64, to: u64) -> u64 {
    (to - n % to) % to
}

/// Reads a cpio from start to end; `step` returns false to stop.
fn cpio(r: &mut dyn Read, meter: &Meter, step: &mut Step) -> Result<(), Error> {
    for i in 0.. {
        meter.check()?;
        let h = header(r)?;
        if h.name > LONGEST_NAME {
            return Err(corrupt("a name too long"));
        }
        let name = bytes(r, h.name)?;
        skip(r, padding(h.head + h.name, h.pad))?;
        if name.starts_with(b"TRAILER!!!") {
            break;
        }
        let mut e = Entry {
            path: clean_path(&name),
            kind: kind_of(h.mode),
            size: Some(h.size),
            mtime: h.mtime,
            mode: Some(h.mode & 0o7777),
            uid: Some(h.uid),
            gid: Some(h.gid),
            ..Entry::default()
        };
        if e.path.is_empty() || e.path == "." {
            e.path.clear();
            e.kind = Kind::Other;
        }
        // The copies of a file with several names keep only one of them full: which is
        // known to `list`, from the inode kept here.
        if e.kind == Kind::File && h.links > 1 {
            e.link = Some(format!("{}:{}", h.dev, h.ino));
        }
        if e.kind == Kind::Link {
            if h.size > LONGEST_NAME {
                return Err(corrupt("a link too long"));
            }
            e.link = Some(String::from_utf8_lossy(&bytes(r, h.size)?).into_owned());
            e.size = Some(0);
            if !step(i, e, &mut io::empty())? {
                return Ok(());
            }
        } else {
            let mut data = (&mut *r).take(h.size);
            let more = step(i, e, &mut data)?;
            if !more {
                return Ok(());
            }
            io::copy(&mut data, &mut io::sink())?;
            if data.limit() > 0 {
                return Err(corrupt("the archive ends too soon"));
            }
        }
        skip(r, padding(h.size, h.pad))?;
    }
    Ok(())
}

/// Where the cpio of an rpm starts: after the lead, the signature and the header.
fn rpm_payload(f: &mut (impl Read + Seek)) -> Result<(), Error> {
    f.seek(SeekFrom::Start(96))?;
    for signature in [true, false] {
        let h = bytes(f, 16)?;
        if !h.starts_with(&[0x8E, 0xAD, 0xE8]) {
            return Err(corrupt("not an rpm header"));
        }
        let be = |i: usize| u32::from_be_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]) as u64;
        let size = be(8) * 16 + be(12);
        // The signature ends on a multiple of 8.
        f.seek(SeekFrom::Current((size + if signature { padding(size, 8) } else { 0 }) as i64))?;
    }
    Ok(())
}

/// The cpio of an archive, decompressed, and what it was compressed with.
fn cpio_reader<'m>(path: &Path, rpm: bool, c: Option<Codec>, meter: &'m Meter) -> Result<(Box<dyn Read + 'm>, Option<Codec>), Error> {
    let mut f = input(path, meter)?;
    let c = if rpm {
        rpm_payload(&mut f)?;
        let head = f.fill_buf()?;
        match detect::sniff(head, "") {
            Some(detect::Found::Codec(c)) => Some(c),
            _ if is_cpio(head) => None,
            // Old packages keep lzma, which has no mark.
            _ if head.starts_with(&[0x5D, 0, 0]) => Some(Codec::Lzma),
            _ => return Err(Error::Unsupported("rpm payload".into())),
        }
    } else {
        c
    };
    Ok(match c {
        Some(c) => (codec::decoder(c, f)?, Some(c)),
        None => (Box::new(f), None),
    })
}

pub fn list_cpio(path: &Path, rpm: bool, c: Option<Codec>, meter: &Meter) -> Result<Listing, Error> {
    let (mut r, c) = cpio_reader(path, rpm, c, meter)?;
    let mut entries: Vec<Entry> = Vec::new();
    cpio(&mut r, meter, &mut |_, mut e, _| {
        e.method = c.map_or("Store", |c| c.label()).to_string();
        if c.is_none() && e.kind == Kind::File {
            e.packed = e.size;
        }
        entries.push(e);
        Ok(true)
    })?;
    // The names of one file: those without contents are links to the one that has them.
    let full: std::collections::HashMap<String, String> = entries
        .iter()
        .filter(|e| e.kind == Kind::File && e.size != Some(0))
        .filter_map(|e| Some((e.link.clone()?, e.path.clone())))
        .collect();
    for e in entries.iter_mut().filter(|e| e.kind == Kind::File) {
        let Some(inode) = e.link.take() else { continue };
        if let Some(target) = full.get(&inode).filter(|_| e.size == Some(0)) {
            e.kind = Kind::Link;
            e.hard_link = true;
            e.link = Some(target.clone());
        }
    }
    let container = if rpm { Container::Rpm } else { Container::Cpio };
    Ok(Listing { format: Format { container, codec: c }, entries, file_size: 0, comment: String::new() })
}

pub fn each_cpio(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let Some(last) = (0..listing.entries.len()).rev().find(|&i| wanted(i)) else { return Ok(()) };
    let rpm = listing.format.container == Container::Rpm;
    let (mut r, _) = cpio_reader(path, rpm, listing.format.codec, meter)?;
    cpio(&mut r, meter, &mut |i, _, data| {
        if wanted(i) {
            f(i, Ok(data))?;
        }
        Ok(i < last)
    })
}

// ------------------------------------------------------------------------ ar

pub const AR: &[u8] = b"!<arch>\n";

fn ar(path: &Path, meter: &Meter, step: &mut Step) -> Result<(), Error> {
    let mut r = BufReader::new(input(path, meter)?);
    skip(&mut r, AR.len() as u64)?;
    let mut long_names: Vec<u8> = Vec::new();
    let mut i = 0;
    loop {
        meter.check()?;
        let mut h = [0; 60];
        match super::read_up_to(&mut r, &mut h)? {
            60 if h[58..] == *b"`\n" => {}
            // Nothing, or the byte that made the size even.
            0 | 1 => return Ok(()),
            _ => return Err(corrupt("not an ar header")),
        }
        let num = |from: usize, to: usize, radix: u32| number(&h[from..to], radix).ok_or_else(|| corrupt("not an ar header"));
        let size = num(48, 58, 10)?;
        let raw = String::from_utf8_lossy(&h[..16]).trim_end().to_string();
        let (mut left, mut name) = (size, raw.trim_end_matches('/').to_string());
        // The table of long names, and the tables of symbols: not files.
        let table = raw == "//";
        let symbols = raw == "/" || raw == "/SYM64/";
        if table {
            if size > 64 << 20 {
                return Err(corrupt("a table of names too long"));
            }
            long_names = bytes(&mut r, size)?;
            left = 0;
        } else if let Some(n) = raw.strip_prefix("#1/").and_then(|n| n.parse::<u64>().ok()) {
            // BSD: the name is at the start of the contents.
            if n > LONGEST_NAME.min(size) {
                return Err(corrupt("a name too long"));
            }
            name = clean_path(&bytes(&mut r, n)?);
            left = size - n;
        } else if let Some(at) = raw.strip_prefix('/').and_then(|n| n.parse::<usize>().ok()) {
            let rest = long_names.get(at..).ok_or_else(|| corrupt("a name out of its table"))?;
            name = String::from_utf8_lossy(rest.split(|&b| b == b'\n').next().unwrap_or_default()).trim_end_matches('/').to_string();
        }
        let mut data = (&mut r).take(left);
        if !table && !symbols && !name.starts_with("__.SYMDEF") {
            let e = Entry {
                path: name,
                size: Some(left),
                packed: Some(left),
                mtime: num(16, 28, 10)? as i64,
                uid: Some(num(28, 34, 10)?),
                gid: Some(num(34, 40, 10)?),
                mode: Some(num(40, 48, 8)? as u32 & 0o7777),
                method: "Store".into(),
                ..Entry::default()
            };
            if !step(i, e, &mut data)? {
                return Ok(());
            }
            i += 1;
        }
        io::copy(&mut data, &mut io::sink())?;
        if data.limit() > 0 {
            return Err(corrupt("the archive ends too soon"));
        }
        if size % 2 == 1 {
            super::read_up_to(&mut r, &mut [0])?;
        }
    }
}

pub fn list_ar(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let mut entries = Vec::new();
    ar(path, meter, &mut |_, e, _| {
        entries.push(e);
        Ok(true)
    })?;
    Ok(Listing { format: Format { container: Container::Ar, codec: None }, entries, file_size: 0, comment: String::new() })
}

pub fn each_ar(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let Some(last) = (0..listing.entries.len()).rev().find(|&i| wanted(i)) else { return Ok(()) };
    ar(path, meter, &mut |i, _, data| {
        if wanted(i) {
            f(i, Ok(data))?;
        }
        Ok(i < last)
    })
}
