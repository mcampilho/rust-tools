//! zpaq archives (`.zpaq`). Those of the zpaq program keep versions: each update adds an index to the
//! end, and files are lists of fragments, stored once each in blocks of their own; the last version is
//! the one shown. Others are plain streams, a file after another. Both may be encrypted whole.

use super::zpaql::{bad, Block, Input};
use super::{input, Container, Contents, Entry, Error, Format, Kind, Listing, Meter, Metered};
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use aes::Aes256;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// The mark before a block (which the first may lack) and the start of a block.
const MARK: &[u8] = b"7kSt";
const BLOCK: &[u8] = b"zPQ";

/// What decoded blocks are kept for later, in bytes, and how much decoding may take at once.
const KEPT: usize = 256 << 20;
const AT_ONCE: u64 = 1 << 30;

pub fn is_zpaq(head: &[u8]) -> bool {
    head.starts_with(MARK) || head.starts_with(BLOCK) && matches!(head.get(3), Some(1 | 2))
}

fn corrupt(why: &str) -> Error {
    Error::Corrupt(why.into())
}

fn le(b: &[u8]) -> u64 {
    b.iter().rev().fold(0, |v, &x| v << 8 | x as u64)
}

// -------------------------------------------------------------- encryption

/// PBKDF2 with HMAC-SHA256, once over.
fn pbkdf2(password: &[u8], salt: &[u8], out: &mut [u8]) {
    let pad = |with: u8| {
        let mut b = [with; 64];
        b.iter_mut().zip(password).for_each(|(b, p)| *b ^= p);
        b
    };
    for (i, part) in out.chunks_mut(32).enumerate() {
        let inner = Sha256::new().chain_update(pad(0x36)).chain_update(salt).chain_update((i as u32 + 1).to_be_bytes());
        let sum = Sha256::new().chain_update(pad(0x5C)).chain_update(inner.finalize()).finalize();
        part.copy_from_slice(&sum[..part.len()]);
    }
}

fn salsa8(b: &mut [u32; 16]) {
    let mut x = *b;
    for _ in 0..4 {
        for by_row in [false, true] {
            for i in 0..4 {
                // The four of a column, or of a row, from the diagonal on.
                let at = |j: usize| if by_row { i * 4 + (i + j) % 4 } else { ((i + j) % 4) * 4 + i };
                for (to, a, c, n) in [(1, 0, 3, 7), (2, 1, 0, 9), (3, 2, 1, 13), (0, 3, 2, 18)] {
                    x[at(to)] ^= x[at(a)].wrapping_add(x[at(c)]).rotate_left(n);
                }
            }
        }
    }
    b.iter_mut().zip(x).for_each(|(b, x)| *b = b.wrapping_add(x));
}

/// scrypt with N = 16384, r = 8 and p = 1.
fn scrypt(password: &[u8], salt: &[u8]) -> [u8; 32] {
    const N: usize = 1 << 14;
    const WORDS: usize = 32 * 8;
    let mut bytes = [0; WORDS * 4];
    pbkdf2(password, salt, &mut bytes);
    let mut x: Vec<u32> = bytes.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    let mix = |x: &mut [u32]| {
        let mut last: [u32; 16] = std::array::from_fn(|i| x[WORDS - 16 + i]);
        let from = x.to_vec();
        for (i, part) in from.as_chunks::<16>().0.iter().enumerate() {
            last.iter_mut().zip(part).for_each(|(l, p)| *l ^= p);
            salsa8(&mut last);
            let to = (i / 2 + (i % 2) * 8) * 16;
            x[to..to + 16].copy_from_slice(&last);
        }
    };
    let mut seen = Vec::with_capacity(N * WORDS);
    for _ in 0..N {
        seen.extend_from_slice(&x);
        mix(&mut x);
    }
    for _ in 0..N {
        let j = x[WORDS - 16] as usize & (N - 1);
        x.iter_mut().zip(&seen[j * WORDS..]).for_each(|(x, s)| *x ^= s);
        mix(&mut x);
    }
    bytes.as_chunks_mut::<4>().0.iter_mut().zip(x).for_each(|(b, x)| *b = x.to_le_bytes());
    let mut key = [0; 32];
    pbkdf2(password, &bytes, &mut key);
    key
}

/// The archive as it was before it was encrypted (with AES in counter mode), if it was.
struct Source<'m> {
    r: Metered<'m, BufReader<File>>,
    key: Option<(Aes256, [u8; 8])>,
    at: u64,
}

impl<'m> Source<'m> {
    fn open(path: &Path, meter: &'m Meter) -> Result<Source<'m>, Error> {
        let mut s = Source { r: input(path, meter)?, key: None, at: 0 };
        let mut head = [0; 32];
        let n = super::read_up_to(&mut s.r, &mut head)?;
        if !is_zpaq(&head[..n]) {
            if n < 32 {
                return Err(Error::Unknown);
            }
            let password = meter.password().ok_or(Error::Password)?;
            let key = scrypt(&Sha256::digest(password.as_bytes()), &head);
            let start = std::array::from_fn(|i| head[i]);
            s.key = Some((Aes256::new(&key.into()), start));
            s.at = 32;
            let mut first = [0; 4];
            super::read_up_to(&mut s, &mut first)?;
            if !is_zpaq(&first) {
                return Err(Error::WrongPassword);
            }
        }
        s.seek(SeekFrom::Start(if s.key.is_some() { 32 } else { 0 }))?;
        Ok(s)
    }
}

impl Read for Source<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.r.read(buf)?;
        if let Some((key, start)) = &self.key {
            let mut at = 0;
            while at < n {
                let pos = self.at + at as u64;
                let mut pad = [0; 16];
                pad[..8].copy_from_slice(start);
                pad[8..].copy_from_slice(&(pos / 16).to_be_bytes());
                let mut pad = pad.into();
                key.encrypt_block(&mut pad);
                let skip = (pos % 16) as usize;
                let part = (n - at).min(16 - skip);
                buf[at..at + part].iter_mut().zip(&pad[skip..]).for_each(|(b, p)| *b ^= p);
                at += part;
            }
        }
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Source<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.at = self.r.seek(pos)?;
        Ok(self.at)
    }
}

// ------------------------------------------------------------------- index

struct Fragment {
    sum: [u8; 20],
    size: u32,
    /// The block it is in, and where it starts there.
    block: usize,
    at: usize,
}

/// A block of fragments.
struct Data {
    at: u64,
    packed: u32,
    /// Decoded, with the list of sizes at its end.
    size: usize,
    fragments: std::ops::Range<usize>,
}

/// What a file is made of.
enum Pieces {
    /// Fragments, by number.
    Fragments(Vec<u32>),
    /// Segments: the block each is in, and its number there.
    Segments(Vec<(u64, usize)>),
}

#[derive(Default)]
struct Index {
    entries: Vec<(Entry, Pieces)>,
    fragments: Vec<Fragment>,
    blocks: Vec<Data>,
}

/// A date as zpaq writes it: YYYYMMDDHHMMSS, in universal time.
fn secs(date: u64) -> i64 {
    let part = |div: u64, of: u64| (date / div % of) as i64;
    let (y, m, d) = (part(10_000_000_000, 10_000), part(100_000_000, 100), part(1_000_000, 100));
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return 0;
    }
    // Days since 1970, counting the years from March.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 719_469;
    days * 86400 + part(10_000, 100) * 3600 + part(100, 100) * 60 + part(1, 100)
}

/// A file of an index: its name, date and attributes.
fn entry(name: &[u8], date: u64, attributes: &[u8]) -> Entry {
    let name = String::from_utf8_lossy(name).replace('\\', "/");
    let kind = if name.ends_with('/') { Kind::Dir } else { Kind::File };
    let mut e = Entry { path: name.trim_end_matches('/').to_string(), kind, mtime: secs(date), ..Entry::default() };
    match attributes {
        [b'w', a @ ..] => e.attrs = super::sevenz::windows_attributes(le(&a[..a.len().min(4)]) as u32),
        [b'u', a @ ..] => e.mode = Some(le(&a[..a.len().min(2)]) as u32),
        _ => {}
    }
    e
}

/// Takes `n` bytes off the start.
fn take<'a>(b: &mut &'a [u8], n: usize) -> Result<&'a [u8], Error> {
    let (a, rest) = b.split_at_checked(n).ok_or_else(|| corrupt("a damaged index"))?;
    *b = rest;
    Ok(a)
}

/// The blocks of an update being read: where its next block of data is.
struct Reading {
    index: Index,
    /// The last of each name, among the entries; those deleted are none.
    names: HashMap<Vec<u8>, usize>,
    files: Vec<Option<(Entry, Pieces)>>,
    data: u64,
}

impl Reading {
    fn add(&mut self, name: Vec<u8>, file: Option<(Entry, Pieces)>) {
        let i = *self.names.entry(name).or_insert(self.files.len());
        if i == self.files.len() {
            self.files.push(file);
        } else {
            self.files[i] = file;
        }
    }

    /// The table of the fragments of a block: its packed size, then the checksum and the size of each.
    fn table(&mut self, first: usize, mut b: &[u8]) -> Result<(), Error> {
        let packed = le(take(&mut b, 4)?) as u32;
        let all = &mut self.index.fragments;
        if first == 0 || first > all.len() + (1 << 20) || !b.len().is_multiple_of(24) {
            return Err(corrupt("a damaged index"));
        }
        let block = self.index.blocks.len();
        let none = || Fragment { sum: [0; 20], size: 0, block: usize::MAX, at: 0 };
        let mut at = 0;
        for (i, f) in b.as_chunks::<24>().0.iter().enumerate() {
            while all.len() <= first + i {
                all.push(none());
            }
            let f = Fragment { sum: std::array::from_fn(|i| f[i]), size: le(&f[20..]) as u32, block, at };
            at += f.size as usize;
            all[first + i] = f;
        }
        let n = b.len() / 24;
        self.index.blocks.push(Data { at: self.data, packed, size: at + 4 * n + 8, fragments: first..first + n });
        self.data += packed as u64;
        Ok(())
    }

    /// The files added, changed and deleted.
    fn files(&mut self, mut b: &[u8]) -> Result<(), Error> {
        while b.len() >= 9 {
            let date = le(take(&mut b, 8)?);
            let n = b.iter().position(|b| *b == 0).ok_or_else(|| corrupt("a damaged index"))?;
            let name = take(&mut b, n)?;
            take(&mut b, 1)?;
            let mut file = None;
            if date != 0 {
                let n = le(take(&mut b, 4)?) as usize;
                let attributes = take(&mut b, n)?;
                let n = le(take(&mut b, 4)?) as usize;
                let list = take(&mut b, n.saturating_mul(4))?;
                let list = list.as_chunks::<4>().0.iter().map(|n| u32::from_le_bytes(*n)).collect();
                file = Some((entry(name, date, attributes), Pieces::Fragments(list)));
            }
            self.add(name.to_vec(), file);
        }
        Ok(())
    }
}

/// The number at the start of a comment: the size of the contents.
fn number(b: &[u8]) -> Option<u64> {
    let n = b.iter().take_while(|b| b.is_ascii_digit()).count();
    std::str::from_utf8(&b[..n]).ok()?.parse().ok()
}

fn read_index(path: &Path, meter: &Meter) -> Result<(Index, bool), Error> {
    let source = Source::open(path, meter)?;
    let encrypted = source.key.is_some();
    let mut r = Input::new(source, if encrypted { 32 } else { 0 });
    let mut all = Reading { index: Index::default(), names: HashMap::new(), files: Vec::new(), data: 0 };
    let unnamed = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // Names of streams may repeat: each is a file.
    let mut found = false;
    'blocks: loop {
        meter.check()?;
        // Between blocks nothing is known to start: from here on, the next mark is looked for.
        let from = r.pos();
        let Some(mut block) = Block::find(&mut r)? else { break };
        found = true;
        let mut n = 0;
        while let Some((name, comment)) = block.segment(&mut r)? {
            if comment.ends_with(b"jDC\x01") {
                let what =
                    *name.get(17).filter(|_| name.len() == 28 && name.starts_with(b"jDC")).ok_or_else(|| corrupt("a damaged index"))?;
                let num = number(&name[18..]).ok_or_else(|| corrupt("a damaged index"))?;
                if what == b'd' {
                    block.pass(&mut r)?;
                    n += 1;
                    continue;
                }
                let size = number(&comment).filter(|n| *n <= u32::MAX as u64).ok_or_else(|| corrupt("a damaged index"))?;
                let mut b = Vec::new();
                Segment { block: &mut block, r: &mut r }.take(size + 1).read_to_end(&mut b)?;
                if b.len() as u64 != size {
                    return Err(corrupt("a damaged index"));
                }
                block.check(&mut r)?;
                match what {
                    b'c' => {
                        // The end of the block, one byte, is still to come.
                        all.data = r.pos() + 1;
                        let jump = le(take(&mut &b[..], 8)?);
                        if jump > i64::MAX as u64 {
                            // An update that never ended.
                            break 'blocks;
                        }
                        if jump > 0 {
                            let to = all.data.checked_add(jump).ok_or_else(|| corrupt("a damaged index"))?;
                            let mut source = r.r;
                            source.seek(SeekFrom::Start(to))?;
                            r = Input::new(source, to);
                            continue 'blocks;
                        }
                    }
                    b'h' => all.table(num as usize, &b)?,
                    b'i' => all.files(&b)?,
                    _ => return Err(corrupt("a damaged index")),
                }
            } else {
                block.pass(&mut r)?;
                let size = number(&comment);
                match all.files.last_mut() {
                    // The file before goes on.
                    Some(Some((e, Pieces::Segments(s)))) if name.is_empty() => {
                        s.push((from, n));
                        e.size = e.size.zip(size).and_then(|(a, b)| a.checked_add(b));
                    }
                    _ => {
                        let name = if name.is_empty() { unnamed.clone().into_bytes() } else { name };
                        let e = Entry { size, ..entry(&name, 0, &[]) };
                        all.files.push(Some((e, Pieces::Segments(vec![(from, n)]))));
                    }
                }
            }
            n += 1;
        }
    }
    if !found {
        return Err(Error::Unknown);
    }
    let mut index = all.index;
    for (mut e, pieces) in all.files.into_iter().flatten() {
        if let Pieces::Fragments(list) = &pieces {
            let size = |n: &u32| index.fragments.get(*n as usize).filter(|f| f.block != usize::MAX).map(|f| f.size as u64);
            if e.kind == Kind::File {
                e.size = list.iter().map(size).sum();
            }
        }
        if e.kind == Kind::File {
            e.method = "ZPAQ".into();
            e.encrypted = encrypted;
        }
        index.entries.push((e, pieces));
    }
    Ok((index, encrypted))
}

pub fn list(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let (index, _) = read_index(path, meter)?;
    let entries = index.entries.into_iter().map(|e| e.0).collect();
    Ok(Listing { format: Format { container: Container::Zpaq, codec: None }, entries, file_size: 0, comment: String::new() })
}

// ---------------------------------------------------------------- contents

/// The contents of the segment a block is at.
struct Segment<'a, R> {
    block: &'a mut Block,
    r: &'a mut Input<R>,
}

impl<R: Read> Read for Segment<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.block.read(self.r, buf)
    }
}

/// The blocks of fragments, decoded several at a time, in the order the files need them.
struct Blocks<'a, 'm> {
    source: Source<'m>,
    index: &'a Index,
    meter: &'m Meter,
    needed: Vec<usize>,
    at: usize,
    kept: VecDeque<(usize, Vec<u8>)>,
}

/// Decodes a block, and checks each of its fragments.
fn decode(packed: &[u8], data: &Data, index: &Index, meter: &Meter) -> io::Result<Vec<u8>> {
    let mut r = Input::new(packed, 0);
    let mut block = Block::find(&mut r)?.ok_or_else(|| bad("a missing block"))?;
    block.segment(&mut r)?.ok_or_else(|| bad("an empty block"))?;
    let mut out = Vec::new();
    let mut from = Segment { block: &mut block, r: &mut r };
    // A bit at a time, to stop when asked.
    while (&mut from).take(1 << 20).read_to_end(&mut out)? > 0 {
        meter.check()?;
        if out.len() > data.size {
            break;
        }
    }
    // The list of sizes at the end is left out in some.
    for f in &index.fragments[data.fragments.clone()] {
        let b = out.get(f.at..f.at + f.size as usize).ok_or_else(|| bad("a block too short"))?;
        if f.sum != [0; 20] && Sha1::digest(b)[..] != f.sum {
            return Err(bad("a wrong checksum"));
        }
    }
    Ok(out)
}

impl Blocks<'_, '_> {
    fn get(&mut self, n: usize) -> io::Result<&[u8]> {
        if let Some(i) = self.kept.iter().position(|k| k.0 == n) {
            return Ok(&self.kept[i].1);
        }
        while self.needed.get(self.at).is_some_and(|b| *b != n) {
            self.at += 1;
        }
        // This one and the next ones needed, as many as there are threads and memory for.
        let mut batch: Vec<(usize, Vec<u8>)> = Vec::new();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let mut memory = 0;
        let ahead = std::iter::once(n).chain(self.needed.iter().skip(self.at + 1).take(64).copied());
        for b in ahead {
            if batch.iter().any(|x| x.0 == b) || self.kept.iter().any(|k| k.0 == b) {
                continue;
            }
            let data = &self.index.blocks[b];
            let mut packed = Vec::new();
            self.source.seek(SeekFrom::Start(data.at))?;
            (&mut self.source).take(data.packed as u64).read_to_end(&mut packed)?;
            let need = match Block::find(&mut Input::new(&packed[..], 0)) {
                Ok(Some(b)) => b.memory(),
                _ => 0,
            };
            memory += need + data.size as u64;
            if !batch.is_empty() && memory > AT_ONCE {
                break;
            }
            batch.push((b, packed));
            if batch.len() == threads {
                break;
            }
        }
        let (index, meter) = (self.index, self.meter);
        let done: Vec<(usize, io::Result<Vec<u8>>)> = std::thread::scope(|s| {
            let work: Vec<_> =
                batch.iter().map(|(b, packed)| (*b, s.spawn(move || decode(packed, &index.blocks[*b], index, meter)))).collect();
            work.into_iter().map(|(b, w)| (b, w.join().unwrap_or_else(|_| Err(bad("damaged data"))))).collect()
        });
        let new: usize = done.iter().map(|d| d.1.as_ref().map_or(0, Vec::len)).sum();
        while self.kept.iter().map(|k| k.1.len()).sum::<usize>() + new > KEPT && self.kept.pop_front().is_some() {}
        let mut why = None;
        for (b, out) in done {
            match out {
                Ok(out) => self.kept.push_back((b, out)),
                // The others are tried again when their turn comes.
                Err(e) if b == n => why = Some(e),
                Err(_) => {}
            }
        }
        match (why, self.kept.iter().find(|k| k.0 == n)) {
            (None, Some(k)) => Ok(&k.1),
            (e, _) => Err(e.unwrap_or_else(|| bad("a missing block"))),
        }
    }
}

/// A file made of fragments.
struct FromFragments<'a, 'b, 'm> {
    blocks: &'a mut Blocks<'b, 'm>,
    list: &'a [u32],
    /// Where in the first of the list.
    at: usize,
}

impl Read for FromFragments<'_, '_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while let Some((first, rest)) = self.list.split_first() {
            let index = self.blocks.index;
            let f = index.fragments.get(*first as usize).filter(|f| f.block != usize::MAX);
            let f = f.ok_or_else(|| bad("a missing fragment"))?;
            if self.at == f.size as usize {
                (self.list, self.at) = (rest, 0);
                continue;
            }
            let b = self.blocks.get(f.block)?;
            let n = buf.len().min(f.size as usize - self.at);
            buf[..n].copy_from_slice(&b[f.at + self.at..][..n]);
            self.at += n;
            return Ok(n);
        }
        Ok(0)
    }
}

/// Reads segments; those of the same block after one another are decoded in one go.
struct Streams<'m> {
    r: Option<Input<Source<'m>>>,
    /// The block open, where it starts, and the segment it is at; whether that one was read whole.
    open: Option<(Block, u64, usize, bool)>,
}

impl Streams<'_> {
    /// Goes to the start of a segment.
    fn go(&mut self, at: u64, n: usize) -> io::Result<()> {
        let gone = || bad("a missing block");
        if self.open.as_ref().is_none_or(|o| o.1 != at || o.2 > n) {
            let mut source = self.r.take().ok_or_else(gone)?.r;
            let sought = source.seek(SeekFrom::Start(at));
            let r = self.r.insert(Input::new(source, at));
            sought?;
            let mut block = Block::find(r)?.ok_or_else(gone)?;
            block.segment(r)?.ok_or_else(gone)?;
            self.open = Some((block, at, 0, false));
        }
        let (Some((block, _, now, done)), Some(r)) = (&mut self.open, &mut self.r) else { return Err(gone()) };
        while *now < n {
            if !*done {
                io::copy(&mut Segment { block, r }, &mut io::sink())?;
                block.check(r)?;
            }
            block.segment(r)?.ok_or_else(gone)?;
            (*now, *done) = (*now + 1, false);
        }
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let (Some((block, _, _, done)), Some(r)) = (&mut self.open, &mut self.r) else { return Ok(0) };
        if *done {
            return Ok(0);
        }
        let n = block.read(r, buf)?;
        if n == 0 {
            block.check(r)?;
            *done = true;
        }
        Ok(n)
    }
}

/// A file made of segments.
struct FromSegments<'a, 'm> {
    streams: &'a mut Streams<'m>,
    left: &'a [(u64, usize)],
    reading: bool,
}

impl Read for FromSegments<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while !buf.is_empty() {
            if self.reading {
                match self.streams.read(buf)? {
                    0 => self.reading = false,
                    n => return Ok(n),
                }
            }
            let Some((&(at, n), rest)) = self.left.split_first() else { break };
            self.streams.go(at, n).inspect_err(|_| self.streams.open = None)?;
            (self.left, self.reading) = (rest, true);
        }
        Ok(0)
    }
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let (index, _) = read_index(path, meter)?;
    let mut order: Vec<usize> = (0..index.entries.len().min(listing.entries.len())).filter(|&i| wanted(i)).collect();
    // By where their contents start, so that blocks are decoded once.
    order.sort_by_key(|&i| match &index.entries[i].1 {
        Pieces::Fragments(l) => l.first().map(|n| *n as u64),
        Pieces::Segments(_) => None,
    });
    let mut needed: Vec<usize> = Vec::new();
    for &i in &order {
        if let Pieces::Fragments(list) = &index.entries[i].1 {
            for b in list.iter().filter_map(|n| index.fragments.get(*n as usize)).map(|f| f.block).filter(|b| *b != usize::MAX) {
                if needed.last() != Some(&b) {
                    needed.push(b);
                }
            }
        }
    }
    let mut blocks = Blocks { source: Source::open(path, meter)?, index: &index, meter, needed, at: 0, kept: VecDeque::new() };
    let mut streams = Streams { r: Some(Input::new(Source::open(path, meter)?, 0)), open: None };
    for i in order {
        meter.check()?;
        match &index.entries[i].1 {
            Pieces::Fragments(list) => f(i, Ok(&mut FromFragments { blocks: &mut blocks, list, at: 0 }))?,
            Pieces::Segments(list) => f(i, Ok(&mut FromSegments { streams: &mut streams, left: list, reading: false }))?,
        }
        // One left in the middle, or damaged: start again from its block.
        if streams.open.as_ref().is_some_and(|o| !o.3) {
            streams.open = None;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates() {
        assert_eq!(secs(20_240_506_070_810), 1_714_979_290);
        assert_eq!(secs(19_700_101_000_000), 0);
        assert_eq!(secs(20_000_229_235_959), 951_868_799);
    }

    /// The second example of RFC 7914 has other sizes; this one checks PBKDF2 and Salsa20/8 by theirs.
    #[test]
    fn parts_of_scrypt() {
        let mut out = [0; 64];
        pbkdf2(b"passwd", b"salt", &mut out);
        assert_eq!(out[..8], [0x55, 0xAC, 0x04, 0x6E, 0x56, 0xE3, 0x08, 0x9F]);
        let bytes: [u8; 64] = [
            0x7E, 0x87, 0x9A, 0x21, 0x4F, 0x3E, 0xC9, 0x86, 0x7C, 0xA9, 0x40, 0xE6, 0x41, 0x71, 0x8F, 0x26, 0xBA, 0xEE, 0x55, 0x5B, 0x8C,
            0x61, 0xC1, 0xB5, 0x0D, 0xF8, 0x46, 0x11, 0x6D, 0xCD, 0x3B, 0x1D, 0xEE, 0x24, 0xF3, 0x19, 0xDF, 0x9B, 0x3D, 0x85, 0x14, 0x12,
            0x1E, 0x4B, 0x5A, 0xC5, 0xAA, 0x32, 0x76, 0x02, 0x1D, 0x29, 0x09, 0xC7, 0x48, 0x29, 0xED, 0xEB, 0xC6, 0x8D, 0xB8, 0xB8, 0xC2,
            0x5E,
        ];
        let mut b: [u32; 16] = std::array::from_fn(|i| u32::from_le_bytes(std::array::from_fn(|j| bytes[i * 4 + j])));
        salsa8(&mut b);
        assert_eq!(b[0].to_le_bytes(), [0xA4, 0x1F, 0x85, 0x9C]);
    }
}
