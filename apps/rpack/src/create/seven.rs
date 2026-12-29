//! A 7z written here, for the methods of 7-Zip ZS that `sevenz-rust2` does not write (LZ5, Lizard) or
//! writes with properties those programs refuse (LZ4). Each block has one method, and AES after it
//! when there is a password; the header is then encrypted too, so that not even the names show.

use super::{Counted, Finish};
use crate::archive::Error;
use aes::cipher::{Block, BlockModeEncrypt, KeyIvInit};
use sevenz_rust2::ArchiveEntry;
use sha2::{Digest, Sha256};
use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, SeekFrom, Write};
use std::rc::Rc;

/// How the contents are packed: the method as the archive names it, and what compresses.
pub struct Method {
    pub id: [u8; 4],
    pub properties: Vec<u8>,
    #[allow(clippy::type_complexity)]
    pub encoder: Box<dyn Fn(Box<dyn Write>) -> Box<dyn Finish>>,
}

/// Counts what goes into the file, and keeps its checksum.
#[derive(Clone, Default)]
struct Count {
    n: Rc<Cell<u64>>,
}

struct Counting<W> {
    w: W,
    count: Count,
}

impl<W: Write> Write for Counting<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        let n = self.w.write(b)?;
        self.count.n.set(self.count.n.get() + n as u64);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }
}

/// The key of a password, made once: it takes half a million rounds of SHA-256.
struct Key {
    key: [u8; 32],
    salt: [u8; 16],
}

const ROUNDS: u8 = 19;

impl Key {
    fn new(password: &str) -> Result<Key, Error> {
        let mut salt = [0; 16];
        random(&mut salt)?;
        let mut data = salt.to_vec();
        data.extend(password.encode_utf16().flat_map(u16::to_le_bytes));
        let at = data.len();
        data.extend([0; 8]);
        let mut h = Sha256::new();
        for i in 0..1u64 << ROUNDS {
            data[at..].copy_from_slice(&i.to_le_bytes());
            h.update(&data);
        }
        Ok(Key { key: h.finalize().into(), salt })
    }
}

fn random(b: &mut [u8]) -> Result<(), Error> {
    getrandom::fill(b).map_err(|e| Error::Io(e.to_string()))
}

/// AES-256 in CBC, as 7-Zip has it: the last 16 bytes filled up with zeros.
struct Aes<W> {
    w: W,
    c: cbc::Encryptor<aes::Aes256>,
    rest: Vec<u8>,
}

impl<W: Write> Aes<W> {
    /// The cipher over `w`, and its properties.
    fn new(w: W, key: &Key) -> Result<(Self, Vec<u8>), Error> {
        let mut iv = [0; 16];
        random(&mut iv)?;
        // The rounds, with both a salt and a start vector, each of 16 bytes (15 + 1).
        let mut properties = vec![ROUNDS | 0xC0, 0xFF];
        properties.extend(key.salt);
        properties.extend(iv);
        Ok((Aes { w, c: cbc::Encryptor::new(&key.key.into(), &iv.into()), rest: Vec::new() }, properties))
    }

    fn blocks(&mut self) -> io::Result<()> {
        let whole = self.rest.len() / 16 * 16;
        for b in self.rest[..whole].as_chunks_mut::<16>().0 {
            let mut one = Block::<aes::Aes256>::default();
            one.copy_from_slice(b);
            self.c.encrypt_block(&mut one);
            b.copy_from_slice(&one);
        }
        self.w.write_all(&self.rest[..whole])?;
        self.rest.drain(..whole);
        Ok(())
    }

    fn end(&mut self) -> io::Result<()> {
        self.rest.resize(self.rest.len().next_multiple_of(16), 0);
        self.blocks()
    }
}

impl<W: Write> Write for Aes<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.rest.extend_from_slice(b);
        self.blocks()?;
        Ok(b.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }
}

/// The last writer of a block, which its encoder owns while the block is open.
enum Sink {
    Plain(File),
    Aes(Box<Aes<BufWriter<File>>>),
}

struct Shared(Rc<std::cell::RefCell<BufWriter<Sink>>>);

impl Write for Sink {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        match self {
            Sink::Plain(f) => f.write(b),
            Sink::Aes(a) => a.write(b),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Sink::Plain(f) => f.flush(),
            Sink::Aes(a) => a.flush(),
        }
    }
}

impl Write for Shared {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.borrow_mut().flush()
    }
}

/// A block being written.
struct Open {
    enc: Box<dyn Finish>,
    sink: Rc<std::cell::RefCell<BufWriter<Sink>>>,
    /// What came out of the compressor.
    packed: Count,
    aes: Option<Vec<u8>>,
    files: Vec<(u64, u32)>,
}

/// A block written.
struct Done {
    /// In the file, with the filling of AES.
    stored: u64,
    packed: u64,
    aes: Option<Vec<u8>>,
    files: Vec<(u64, u32)>,
}

pub struct Writer {
    file: File,
    method: Method,
    key: Option<Key>,
    open: Option<Open>,
    blocks: Vec<Done>,
    /// Each entry, and whether it has contents.
    files: Vec<(ArchiveEntry, bool)>,
}

const HEADER: u64 = 32;
const AES_ID: [u8; 4] = [6, 0xF1, 7, 1];

impl Writer {
    pub fn new(mut file: File, method: Method, password: Option<&str>) -> Result<Writer, Error> {
        file.write_all(&[0; HEADER as usize])?;
        let key = password.map(Key::new).transpose()?;
        Ok(Writer { file, method, key, open: None, blocks: Vec::new(), files: Vec::new() })
    }

    /// A folder.
    pub fn folder(&mut self, entry: ArchiveEntry) {
        self.files.push((entry, false));
    }

    /// A file, at the end of the open block; how many bytes it had.
    pub fn file(&mut self, entry: ArchiveEntry, r: &mut Counted<'_, File>) -> Result<u64, Error> {
        let mut buf = vec![0; 256 << 10];
        let (mut size, mut crc) = (0, crc32fast::Hasher::new());
        loop {
            let n = r.read(&mut buf).map_err(super::write_err)?;
            if n == 0 {
                break;
            }
            crc.update(&buf[..n]);
            size += n as u64;
            if self.open.is_none() {
                self.open = Some(self.begin()?);
            }
            if let Some(o) = &mut self.open {
                o.enc.write_all(&buf[..n]).map_err(super::write_err)?;
            }
        }
        // An empty file is only a name.
        if let Some(o) = self.open.as_mut().filter(|_| size > 0) {
            o.files.push((size, crc.finalize()));
        }
        self.files.push((entry, size > 0));
        Ok(size)
    }

    fn begin(&mut self) -> Result<Open, Error> {
        let file = self.file.try_clone()?;
        let (sink, aes) = match &self.key {
            Some(k) => {
                let (a, properties) = Aes::new(BufWriter::with_capacity(1 << 20, file), k)?;
                (Sink::Aes(Box::new(a)), Some(properties))
            }
            None => (Sink::Plain(file), None),
        };
        let sink = Rc::new(std::cell::RefCell::new(BufWriter::with_capacity(1 << 20, sink)));
        let packed = Count::default();
        let enc = (self.method.encoder)(Box::new(Counting { w: Shared(sink.clone()), count: packed.clone() }));
        Ok(Open { enc, sink, packed, aes, files: Vec::new() })
    }

    /// Ends the block: the next file starts another.
    pub fn end_block(&mut self) -> Result<(), Error> {
        let Some(o) = self.open.take() else { return Ok(()) };
        o.enc.finish().map_err(super::write_err)?;
        let mut w = o.sink.borrow_mut();
        w.flush()?;
        if let Sink::Aes(a) = w.get_mut() {
            a.end()?;
            a.flush()?;
        }
        let packed = o.packed.n.get();
        let stored = if o.aes.is_some() { packed.next_multiple_of(16) } else { packed };
        self.blocks.push(Done { stored, packed, aes: o.aes, files: o.files });
        Ok(())
    }

    /// Writes the header.
    pub fn finish(mut self) -> Result<(), Error> {
        self.end_block()?;
        let mut header = self.header();
        let mut at = self.blocks.iter().map(|b| b.stored).sum::<u64>();
        self.file.seek(SeekFrom::Start(HEADER + at))?;
        if let Some(k) = &self.key {
            let mut out = Vec::new();
            let (mut a, properties) = Aes::new(&mut out, k)?;
            a.write_all(&header)?;
            a.end()?;
            self.file.write_all(&out)?;
            // The header of the header: one stream, one block of AES alone.
            let mut h = vec![0x17, 6];
            number(&mut h, at);
            h.extend([1, 9]);
            number(&mut h, out.len() as u64);
            h.extend([0, 7, 0x0B, 1, 0, 1]);
            coder(&mut h, &AES_ID, &properties);
            h.push(0x0C);
            number(&mut h, header.len() as u64);
            h.extend([0x0A, 1]);
            h.extend(crc32fast::hash(&header).to_le_bytes());
            h.extend([0, 0]);
            header = h;
            at += out.len() as u64;
        }
        self.file.write_all(&header)?;
        let mut next = at.to_le_bytes().to_vec();
        next.extend((header.len() as u64).to_le_bytes());
        next.extend(crc32fast::hash(&header).to_le_bytes());
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(b"7z\xBC\xAF\x27\x1C\x00\x04")?;
        self.file.write_all(&crc32fast::hash(&next).to_le_bytes())?;
        self.file.write_all(&next)?;
        self.file.flush()?;
        Ok(())
    }

    fn header(&self) -> Vec<u8> {
        let mut h = vec![1];
        if !self.blocks.is_empty() {
            h.push(4);
            self.streams(&mut h);
        }
        self.names(&mut h);
        h.push(0);
        h
    }

    /// Where the blocks are, how they are packed, and the files of each.
    fn streams(&self, h: &mut Vec<u8>) {
        h.extend([6, 0]);
        number(h, self.blocks.len() as u64);
        h.push(9);
        for b in &self.blocks {
            number(h, b.stored);
        }
        h.extend([0, 7, 0x0B]);
        number(h, self.blocks.len() as u64);
        h.push(0);
        for b in &self.blocks {
            h.push(if b.aes.is_some() { 2 } else { 1 });
            coder(h, &self.method.id, &self.method.properties);
            if let Some(a) = &b.aes {
                coder(h, &AES_ID, a);
                // What the first takes in is what the second gives out.
                h.extend([0, 1]);
            }
        }
        h.push(0x0C);
        for b in &self.blocks {
            number(h, b.files.iter().map(|f| f.0).sum());
            if b.aes.is_some() {
                number(h, b.packed);
            }
        }
        h.extend([0, 8, 0x0D]);
        for b in &self.blocks {
            number(h, b.files.len() as u64);
        }
        h.push(9);
        for b in &self.blocks {
            // The last is what is left of the block.
            for f in &b.files[..b.files.len() - 1] {
                number(h, f.0);
            }
        }
        h.extend([0x0A, 1]);
        for f in self.blocks.iter().flat_map(|b| &b.files) {
            h.extend(f.1.to_le_bytes());
        }
        h.extend([0, 0]);
    }

    /// The names, dates and attributes.
    fn names(&self, h: &mut Vec<u8>) {
        h.push(5);
        number(h, self.files.len() as u64);
        let empty: Vec<&ArchiveEntry> = self.files.iter().filter(|f| !f.1).map(|f| &f.0).collect();
        if !empty.is_empty() {
            property(h, 0x0E, &bits(self.files.iter().map(|f| !f.1)));
            // Of those, the files: the others are folders.
            if empty.iter().any(|e| !e.is_directory()) {
                property(h, 0x0F, &bits(empty.iter().map(|e| !e.is_directory())));
            }
        }
        let mut names = vec![0];
        for (e, _) in &self.files {
            names.extend(e.name().encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        property(h, 0x11, &names);
        let mut each = |id: u8, value: &dyn Fn(&ArchiveEntry) -> Option<Vec<u8>>| {
            let values: Vec<Option<Vec<u8>>> = self.files.iter().map(|(e, _)| value(e)).collect();
            if values.iter().all(Option::is_none) {
                return;
            }
            let mut p = Vec::new();
            if values.iter().all(Option::is_some) {
                p.push(1);
            } else {
                p.push(0);
                p.extend(bits(values.iter().map(Option::is_some)));
            }
            p.push(0);
            p.extend(values.into_iter().flatten().flatten());
            property(h, id, &p);
        };
        let time = |has: bool, t: sevenz_rust2::NtTime| has.then(|| u64::from(t).to_le_bytes().to_vec());
        each(0x12, &|e| time(e.has_creation_date, e.creation_date()));
        each(0x13, &|e| time(e.has_access_date, e.access_date()));
        each(0x14, &|e| time(e.has_last_modified_date, e.last_modified_date()));
        each(0x15, &|e| e.has_windows_attributes.then(|| e.windows_attributes().to_le_bytes().to_vec()));
        h.push(0);
    }
}

/// A number as 7z writes it: the high bits of the first byte say how many follow.
fn number(h: &mut Vec<u8>, n: u64) {
    let extra = (0..8).find(|&i| n < 1 << (7 * (i + 1))).unwrap_or(8);
    let mask = !(0xFFu16 >> extra) as u8;
    h.push(if extra == 8 { 0xFF } else { mask | (n >> (8 * extra)) as u8 });
    h.extend(&n.to_le_bytes()[..extra as usize]);
}

fn coder(h: &mut Vec<u8>, id: &[u8], properties: &[u8]) {
    h.push(id.len() as u8 | if properties.is_empty() { 0 } else { 0x20 });
    h.extend(id);
    if !properties.is_empty() {
        number(h, properties.len() as u64);
        h.extend(properties);
    }
}

fn property(h: &mut Vec<u8>, id: u8, data: &[u8]) {
    h.push(id);
    number(h, data.len() as u64);
    h.extend(data);
}

fn bits(b: impl Iterator<Item = bool>) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, set) in b.enumerate() {
        if i % 8 == 0 {
            out.push(0);
        }
        if let Some(last) = out.last_mut().filter(|_| set) {
            *last |= 0x80 >> (i % 8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn numbers_and_bits() {
        let n = |v| {
            let mut h = Vec::new();
            super::number(&mut h, v);
            h
        };
        assert_eq!(n(0x7F), [0x7F]);
        assert_eq!(n(0x80), [0x80, 0x80]);
        assert_eq!(n(0x1234), [0x92, 0x34]);
        assert_eq!(n(0x12_3456), [0xD2, 0x56, 0x34]);
        assert_eq!(n(1 << 56), [0xFF, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(super::bits([true, false, false, false, false, false, false, false, true].into_iter()), [0x80, 0x80]);
    }
}
