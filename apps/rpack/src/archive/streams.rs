//! Compressed streams without a library that reads them whole: compress's `.Z`, lzop's `.lzo`,
//! and the frames that zstdmt puts around Brotli, whose size the other programs skip.

use super::read_up_to;
use std::io::{self, BufRead, Read};

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// Gives what `buf` still has after `at`.
fn serve(buf: &[u8], at: &mut usize, to: &mut [u8]) -> usize {
    let n = to.len().min(buf.len() - *at);
    to[..n].copy_from_slice(&buf[*at..*at + n]);
    *at += n;
    n
}

/// The LZW of Unix's compress. The codes come in groups of eight of the same width; what is left
/// of a group when the width changes is thrown away.
pub struct Unlzw<R> {
    r: R,
    max_bits: u32,
    /// The code 256 empties the table.
    blocks: bool,
    bits: u32,
    group: [u8; 20],
    group_bits: usize,
    group_at: usize,
    prefix: Vec<u16>,
    suffix: Vec<u8>,
    /// The first code not in the table yet.
    free: usize,
    old: Option<usize>,
    first: u8,
    out: Vec<u8>,
    at: usize,
}

impl<R: Read> Unlzw<R> {
    pub fn new(mut r: R) -> io::Result<Self> {
        let mut h = [0; 3];
        r.read_exact(&mut h)?;
        let max_bits = h[2] as u32 & 31;
        if h[..2] != [0x1F, 0x9D] || !(9..=16).contains(&max_bits) {
            return Err(bad("not a .Z file"));
        }
        let blocks = h[2] & 0x80 != 0;
        Ok(Unlzw {
            r,
            max_bits,
            blocks,
            bits: 9,
            group: [0; 20],
            group_bits: 0,
            group_at: 0,
            prefix: vec![0; 1 << max_bits],
            suffix: (0..1usize << max_bits).map(|i| i as u8).collect(),
            free: if blocks { 257 } else { 256 },
            old: None,
            first: 0,
            out: Vec::new(),
            at: 0,
        })
    }

    fn code(&mut self) -> io::Result<Option<usize>> {
        // The table outgrew the width: wider codes, in a new group.
        if self.free > (1 << self.bits) - 1 && self.bits < self.max_bits {
            self.bits += 1;
            self.group_at = self.group_bits;
        }
        let n = self.bits as usize;
        if self.group_at + n > self.group_bits {
            self.group_bits = read_up_to(&mut self.r, &mut self.group[..n])? * 8;
            self.group_at = 0;
            if self.group_bits < n {
                return Ok(None);
            }
        }
        let i = self.group_at / 8;
        let word = u32::from_le_bytes([self.group[i], self.group[i + 1], self.group[i + 2], 0]);
        let code = (word >> (self.group_at % 8)) as usize & ((1 << n) - 1);
        self.group_at += n;
        Ok(Some(code))
    }

    /// Decodes the next code; false at the end.
    fn fill(&mut self) -> io::Result<bool> {
        self.out.clear();
        self.at = 0;
        let Some(code) = self.code()? else { return Ok(false) };
        if code == 256 && self.blocks {
            self.free = 257;
            self.bits = 9;
            self.group_at = self.group_bits;
            self.old = None;
            return Ok(true);
        }
        let Some(old) = self.old else {
            if code > 255 {
                return Err(bad("damaged data"));
            }
            self.first = code as u8;
            self.out.push(self.first);
            self.old = Some(code);
            return Ok(true);
        };
        let mut c = code;
        if code >= self.free {
            // The entry being made: the last one and its own first byte.
            if code > self.free {
                return Err(bad("damaged data"));
            }
            self.out.push(self.first);
            c = old;
        }
        while c > 255 {
            self.out.push(self.suffix[c]);
            c = self.prefix[c] as usize;
        }
        self.first = c as u8;
        self.out.push(self.first);
        self.out.reverse();
        if self.free < 1 << self.max_bits {
            self.prefix[self.free] = old as u16;
            self.suffix[self.free] = self.first;
            self.free += 1;
        }
        self.old = Some(code);
        Ok(true)
    }
}

impl<R: Read> Read for Unlzw<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        while n < buf.len() {
            if self.at == self.out.len() && !self.fill()? {
                break;
            }
            n += serve(&self.out, &mut self.at, &mut buf[n..]);
        }
        Ok(n)
    }
}

pub const LZOP: [u8; 9] = [0x89, b'L', b'Z', b'O', 0, 0x0D, 0x0A, 0x1A, 0x0A];

/// The largest block lzop writes.
const LZOP_BLOCK: usize = 64 << 20;

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for part in data.chunks(5000) {
        for &x in part {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

/// The blocks of an lzop file.
pub struct Lzop<R> {
    r: R,
    flags: u32,
    out: Vec<u8>,
    at: usize,
    over: bool,
}

impl<R: Read> Lzop<R> {
    pub fn new(r: R) -> io::Result<Self> {
        let mut l = Lzop { r, flags: 0, out: Vec::new(), at: 0, over: false };
        let mut magic = [0; 9];
        l.r.read_exact(&mut magic)?;
        if magic != LZOP {
            return Err(bad("not an lzop file"));
        }
        let version = l.be(2)?;
        l.be(2)?;
        let new = version >= 0x0940;
        if new {
            l.be(2)?;
        }
        let method = l.be(1)?;
        if !(1..=3).contains(&method) {
            return Err(bad("unknown LZO method"));
        }
        if new {
            l.be(1)?;
        }
        l.flags = l.be(4)?;
        // A filter: none was ever used.
        if l.flags & 0x800 != 0 {
            return Err(bad("unknown LZO filter"));
        }
        // Mode and time, then the name.
        l.be(4)?;
        l.be(4)?;
        if new {
            l.be(4)?;
        }
        let name = l.be(1)? as u64;
        l.skip(name)?;
        l.be(4)?;
        if l.flags & 0x40 != 0 {
            let extra = l.be(4)? as u64;
            l.skip(extra + 4)?;
        }
        Ok(l)
    }

    fn be(&mut self, n: usize) -> io::Result<u32> {
        let mut b = [0; 4];
        self.r.read_exact(&mut b[4 - n..])?;
        Ok(u32::from_be_bytes(b))
    }

    fn skip(&mut self, n: u64) -> io::Result<()> {
        if io::copy(&mut (&mut self.r).take(n), &mut io::sink())? != n {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }

    fn fill(&mut self) -> io::Result<bool> {
        self.at = 0;
        self.out.clear();
        let size = self.be(4)? as usize;
        if size == 0 {
            return Ok(false);
        }
        let packed = self.be(4)? as usize;
        if size > LZOP_BLOCK || packed > size {
            return Err(bad("damaged block"));
        }
        let adler = if self.flags & 1 != 0 { Some(self.be(4)?) } else { None };
        let crc = if self.flags & 0x100 != 0 { Some(self.be(4)?) } else { None };
        if packed < size {
            // The checksums of the compressed data: those of the contents say more.
            for flag in [2, 0x200] {
                if self.flags & flag != 0 {
                    self.be(4)?;
                }
            }
        }
        let mut data = Vec::new();
        if (&mut self.r).take(packed as u64).read_to_end(&mut data)? != packed {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.out =
            if packed == size { data } else { lzokay_native::decompress_all_bounded(&data, size).map_err(|_| bad("damaged block"))? };
        if self.out.len() != size || adler.is_some_and(|a| a != adler32(&self.out)) || crc.is_some_and(|c| c != crc32fast::hash(&self.out))
        {
            return Err(bad("wrong checksum"));
        }
        Ok(true)
    }
}

impl<R: Read> Read for Lzop<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at == self.out.len() {
            if self.over || buf.is_empty() {
                return Ok(0);
            }
            self.over = !self.fill()?;
        }
        Ok(serve(&self.out, &mut self.at, buf))
    }
}

/// Bytes given back, and then the rest.
struct Again<R> {
    head: [u8; 4],
    at: usize,
    len: usize,
    r: R,
}

impl<R: Read> Read for Again<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at < self.len {
            return Ok(serve(&self.head[..self.len], &mut self.at, buf));
        }
        self.r.read(buf)
    }
}

impl<R: Read> Again<R> {
    /// Passes over the frames to skip; false when nothing comes after them.
    fn next_frame(&mut self) -> io::Result<bool> {
        loop {
            (self.at, self.len) = (0, 0);
            self.len = read_up_to(&mut self.r, &mut self.head)?;
            if self.len < 4 || self.head[0] & 0xF0 != 0x50 || self.head[1..] != SKIPPABLE[1..] {
                return Ok(self.len > 0);
            }
            let mut b = [0; 4];
            self.r.read_exact(&mut b)?;
            let n = u32::from_le_bytes(b) as u64;
            if io::copy(&mut (&mut self.r).take(n), &mut io::sink())? != n {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }
}

/// LZ4 frames, one after the other, with frames to skip among them (the programs with threads put
/// the size of each frame in one).
pub struct Lz4<R: Read> {
    inner: lz4_flex::frame::FrameDecoder<Again<R>>,
    over: bool,
}

impl<R: Read> Lz4<R> {
    pub fn new(r: R) -> io::Result<Self> {
        let mut r = Again { head: [0; 4], at: 0, len: 0, r };
        let over = !r.next_frame()?;
        Ok(Lz4 { inner: lz4_flex::frame::FrameDecoder::new(r), over })
    }
}

impl<R: Read> Read for Lz4<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while !self.over && !buf.is_empty() {
            let n = self.inner.read(buf)?;
            if n > 0 {
                return Ok(n);
            }
            self.over = !self.inner.get_mut().next_frame()?;
        }
        Ok(0)
    }
}

/// The mark of a skippable frame, which carries the size of the frame after it.
pub const SKIPPABLE: [u8; 4] = [0x50, 0x2A, 0x4D, 0x18];

/// Brotli, plain or in the frames of zstdmt (as 7-Zip ZS writes `.br` files with threads).
pub struct Brotli<R: BufRead> {
    inner: Option<Box<brotli::Decompressor<io::Take<R>>>>,
    framed: bool,
}

impl<R: BufRead> Brotli<R> {
    pub fn new(mut r: R) -> io::Result<Self> {
        let framed = r.fill_buf()?.starts_with(&SKIPPABLE);
        let mut b = Brotli { inner: None, framed };
        b.open(r)?;
        Ok(b)
    }

    /// Starts the next frame, if there is one.
    fn open(&mut self, mut r: R) -> io::Result<()> {
        let mut size = u64::MAX;
        if self.framed {
            let mut h = [0; 16];
            match read_up_to(&mut r, &mut h)? {
                0 => return Ok(()),
                16 if h.starts_with(&SKIPPABLE) && h[4..8] == [8, 0, 0, 0] && &h[12..14] == b"BR" => {}
                _ => return Err(bad("damaged frame")),
            }
            size = u32::from_le_bytes([h[8], h[9], h[10], h[11]]) as u64;
        }
        self.inner = Some(Box::new(brotli::Decompressor::new(r.take(size), 64 << 10)));
        Ok(())
    }
}

impl<R: BufRead> Read for Brotli<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while let Some(d) = self.inner.as_mut() {
            let n = d.read(buf)?;
            if n > 0 || !self.framed || buf.is_empty() {
                return Ok(n);
            }
            if let Some(d) = self.inner.take() {
                let mut rest = d.into_inner();
                io::copy(&mut rest, &mut io::sink())?;
                self.open(rest.into_inner())?;
            }
        }
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_z() {
        // `printf 'aaaaaaaaaa' | compress`: a, the entry being made twice, then the rest.
        let codes: [u32; 4] = [97, 257, 258, 259];
        let mut bits: u64 = 0;
        for (i, c) in codes.iter().enumerate() {
            bits |= (*c as u64) << (9 * i);
        }
        let mut z = vec![0x1F, 0x9D, 0x90];
        z.extend_from_slice(&bits.to_le_bytes()[..5]);
        let mut out = Vec::new();
        Unlzw::new(&z[..]).unwrap().read_to_end(&mut out).unwrap();
        assert_eq!(out, b"aaaaaaaaaa");
        // A code that is not in the table yet.
        let mut out = Vec::new();
        assert!(Unlzw::new(&[0x1F, 0x9D, 0x90, 0x61, 0xFE, 0x03, 0, 0][..]).unwrap().read_to_end(&mut out).is_err());
    }

    #[test]
    fn adler() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
    }
}
