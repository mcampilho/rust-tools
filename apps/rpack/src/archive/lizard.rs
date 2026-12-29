//! LZ5 and Lizard (what LZ5 became), only read: the frames of `.lz5` and `.liz` files, which 7-Zip
//! ZS also puts inside 7z archives. Both are frames of LZ4's shape around blocks of their own.
//!
//! Written from the format, as implemented by the BSD licensed `lz5` and `lizard` libraries, with
//! every read and copy checked: a damaged block ends in an error.

use super::huffman0;
use std::hash::Hasher;
use std::io::{self, Read};
use twox_hash::XxHash32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Lz5,
    Lizard,
}

impl Variant {
    pub fn magic(self) -> u32 {
        match self {
            Variant::Lz5 => 0x184D_2205,
            Variant::Lizard => 0x184D_2206,
        }
    }

    /// How far back a match may reach.
    fn window(self) -> usize {
        match self {
            Variant::Lz5 => 1 << 22,
            Variant::Lizard => 1 << 24,
        }
    }

    fn block_size(self, id: u8) -> Option<usize> {
        let first = match self {
            Variant::Lz5 => 64 << 10,
            Variant::Lizard => 128 << 10,
        };
        match id {
            1 => Some(first),
            2..=7 => Some((256 << 10) << (2 * (id as usize - 2))),
            _ => None,
        }
    }
}

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

fn damaged() -> io::Error {
    bad("damaged block")
}

/// The frame being read.
struct Frame {
    block: usize,
    block_checksum: bool,
    content_checksum: bool,
    hash: XxHash32,
}

/// Reads the contents of one or more frames, one after the other.
pub struct Decoder<R> {
    r: R,
    variant: Variant,
    frame: Option<Frame>,
    /// What was decoded: the window, and after it what is still to be read.
    out: Vec<u8>,
    at: usize,
    over: bool,
    started: bool,
    input: Vec<u8>,
}

impl<R: Read> Decoder<R> {
    pub fn new(r: R, variant: Variant) -> Self {
        Decoder { r, variant, frame: None, out: Vec::new(), at: 0, over: false, started: false, input: Vec::new() }
    }

    fn le32(&mut self) -> io::Result<u32> {
        let mut b = [0; 4];
        self.r.read_exact(&mut b)?;
        Ok(u32::from_le_bytes(b))
    }

    /// The header of the next frame; false at the end.
    fn next_frame(&mut self) -> io::Result<bool> {
        loop {
            let mut b = [0; 4];
            match super::read_up_to(&mut self.r, &mut b)? {
                0 if self.started => return Ok(false),
                4 => {}
                _ => return Err(io::ErrorKind::UnexpectedEof.into()),
            }
            let magic = u32::from_le_bytes(b);
            if magic & 0xFFFF_FFF0 == 0x184D_2A50 {
                // Skippable: the programs with threads put the size of the next frame there.
                let n = self.le32()? as u64;
                if io::copy(&mut (&mut self.r).take(n), &mut io::sink())? != n {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                self.started = true;
                continue;
            }
            if magic != self.variant.magic() {
                return Err(bad("not a frame"));
            }
            break;
        }
        let mut head = [0; 2];
        self.r.read_exact(&mut head)?;
        let [flags, sizes] = head;
        if flags >> 6 != 1 {
            return Err(bad("unknown version"));
        }
        let mut rest = vec![0; if flags & 8 != 0 { 9 } else { 1 }];
        self.r.read_exact(&mut rest)?;
        let check = rest.pop();
        let mut h = XxHash32::with_seed(0);
        h.write(&head);
        h.write(&rest);
        if check != Some((h.finish_32() >> 8) as u8) {
            return Err(bad("damaged header"));
        }
        let block = self.variant.block_size(sizes >> 4 & 7).ok_or_else(|| bad("unknown block size"))?;
        self.frame =
            Some(Frame { block, block_checksum: flags & 0x10 != 0, content_checksum: flags & 4 != 0, hash: XxHash32::with_seed(0) });
        // Matches never reach into another frame.
        self.out.clear();
        self.at = 0;
        self.started = true;
        Ok(true)
    }

    /// Decodes the next block; false at the end of the last frame.
    fn fill(&mut self) -> io::Result<bool> {
        if self.frame.is_none() && !self.next_frame()? {
            return Ok(false);
        }
        let head = self.le32()?;
        let Some(frame) = self.frame.as_mut() else { return Ok(false) };
        if head == 0 {
            let (check, sum) = (frame.content_checksum, frame.hash.finish_32());
            self.frame = None;
            if check && self.le32()? != sum {
                return Err(bad("wrong checksum"));
            }
            return Ok(true);
        }
        let size = (head & 0x7FFF_FFFF) as usize;
        if size > frame.block + 1024 {
            return Err(damaged());
        }
        self.input.clear();
        if (&mut self.r).take(size as u64).read_to_end(&mut self.input)? != size {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if frame.block_checksum {
            let mut b = [0; 4];
            self.r.read_exact(&mut b)?;
            if u32::from_le_bytes(b) != XxHash32::oneshot(0, &self.input) {
                return Err(bad("wrong checksum"));
            }
        }
        let window = self.variant.window();
        if self.out.len() > 2 * window {
            self.out.drain(..self.out.len() - window);
        }
        self.at = self.out.len();
        if head >> 31 != 0 {
            self.out.extend_from_slice(&self.input);
        } else {
            let limit = self.out.len() + frame.block;
            match self.variant {
                Variant::Lz5 => lz5_block(&self.input, &mut self.out, limit)?,
                Variant::Lizard => lizard_block(&self.input, &mut self.out, limit)?,
            }
        }
        frame.hash.write(&self.out[self.at..]);
        Ok(true)
    }
}

impl<R: Read> Read for Decoder<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at == self.out.len() {
            if self.over || buf.is_empty() {
                return Ok(0);
            }
            self.over = !self.fill()?;
        }
        let n = buf.len().min(self.out.len() - self.at);
        buf[..n].copy_from_slice(&self.out[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// Reads bytes and small numbers from a slice.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        if n > self.0.len() {
            return Err(damaged());
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }

    /// A little-endian number of `n` bytes.
    fn le(&mut self, n: usize) -> io::Result<usize> {
        Ok(self.take(n)?.iter().rev().fold(0, |v, &b| v << 8 | b as usize))
    }

    /// The rest of a length of LZ5: bytes added up until one is not 255.
    fn run(&mut self) -> io::Result<usize> {
        let mut n = 0;
        loop {
            let b = self.le(1)?;
            n += b;
            if b != 255 {
                return Ok(n);
            }
        }
    }

    /// The rest of a length of Lizard: a byte, or 2 or 3 after a mark.
    fn long(&mut self) -> io::Result<usize> {
        match self.le(1)? {
            254 => self.le(2),
            255 => self.le(3),
            n => Ok(n),
        }
    }
}

fn copy_literals(from: &mut Bytes, n: usize, out: &mut Vec<u8>, limit: usize) -> io::Result<()> {
    let data = from.take(n)?;
    if n > limit - out.len() {
        return Err(damaged());
    }
    out.extend_from_slice(data);
    Ok(())
}

/// Repeats `n` bytes from `offset` back; they may overlap what is being written.
pub(crate) fn copy_match(out: &mut Vec<u8>, offset: usize, n: usize, limit: usize) -> io::Result<()> {
    if n == 0 {
        return Ok(());
    }
    if offset == 0 || offset > out.len() || n > limit.saturating_sub(out.len()) {
        return Err(damaged());
    }
    let start = out.len() - offset;
    let mut left = n;
    while left > 0 {
        let have = (out.len() - start).min(left);
        out.extend_from_within(start..start + have);
        left -= have;
    }
    Ok(())
}

fn lz5_block(src: &[u8], out: &mut Vec<u8>, limit: usize) -> io::Result<()> {
    let mut s = Bytes(src);
    let mut offset = 1;
    loop {
        let token = s.le(1)?;
        // Short offsets leave 2 bits for the literals, the others 3.
        let mask = if token >> 6 != 0 { 3 } else { 7 };
        let mut n = token >> 3 & mask;
        if n == mask {
            n += s.run()?;
        }
        copy_literals(&mut s, n, out, limit)?;
        if s.0.is_empty() {
            return Ok(());
        }
        offset = match token >> 5 {
            0 | 1 => s.le(2)?,
            2 => s.le(3)?,
            3 => offset,
            high => s.le(1)? | (high & 3) << 8,
        };
        let mut n = token & 7;
        if n == 7 {
            n += s.run()?;
        }
        copy_match(out, offset, n + 3, limit)?;
    }
}

/// One of the streams of a Lizard block: plain, or compressed with Huffman codes.
fn stream<'r, 's: 'r>(s: &mut Bytes<'s>, packed: bool, room: &'r mut Vec<u8>) -> io::Result<Bytes<'r>> {
    let n = s.le(3)?;
    if !packed {
        return Ok(Bytes(s.take(n)?));
    }
    let size = s.le(3)?;
    let data = s.take(size)?;
    if n > 128 << 10 {
        return Err(damaged());
    }
    huffman0::decompress(data, n, room).ok_or_else(damaged)?;
    Ok(Bytes(room))
}

fn lizard_block(src: &[u8], out: &mut Vec<u8>, limit: usize) -> io::Result<()> {
    let mut s = Bytes(src);
    let level = s.le(1)?;
    // The levels 10 to 19 and 30 to 39 use the code words of LZ4, the others Lizard's own.
    let own = match level {
        10..=19 | 30..=39 => false,
        20..=29 | 40..=49 => true,
        _ => return Err(damaged()),
    };
    while !s.0.is_empty() {
        let kind = s.le(1)?;
        if kind == 0x80 {
            let n = s.le(3)?;
            copy_literals(&mut s, n, out, limit)?;
            continue;
        }
        if kind & 0xF0 != 0 {
            return Err(damaged());
        }
        // A stream of lengths, which no level uses.
        let n = s.le(3)?;
        s.take(n)?;
        let (mut a, mut b, mut c, mut d) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut near = stream(&mut s, kind & 4 != 0, &mut a)?;
        let mut far = stream(&mut s, kind & 8 != 0, &mut b)?;
        let flags = stream(&mut s, kind & 2 != 0, &mut c)?;
        let mut lits = stream(&mut s, kind & 1 != 0, &mut d)?;
        if own {
            own_words(flags.0, &mut lits, &mut near, &mut far, out, limit)?;
        } else {
            lz4_words(flags.0, &mut lits, out, limit)?;
        }
        let n = lits.0.len();
        copy_literals(&mut lits, n, out, limit)?;
    }
    Ok(())
}

fn lz4_words(flags: &[u8], lits: &mut Bytes, out: &mut Vec<u8>, limit: usize) -> io::Result<()> {
    for &token in flags {
        let mut n = token as usize & 15;
        if n == 15 {
            n += lits.long()?;
        }
        copy_literals(lits, n, out, limit)?;
        let offset = lits.le(2)?;
        let mut n = token as usize >> 4;
        if n == 15 {
            n += lits.long()?;
        }
        copy_match(out, offset, n + 4, limit)?;
    }
    Ok(())
}

fn own_words(flags: &[u8], lits: &mut Bytes, near: &mut Bytes, far: &mut Bytes, out: &mut Vec<u8>, limit: usize) -> io::Result<()> {
    let mut offset = 0;
    for &token in flags {
        let token = token as usize;
        let n = if token >= 32 {
            let mut n = token & 7;
            if n == 7 {
                n += lits.long()?;
            }
            copy_literals(lits, n, out, limit)?;
            if token >> 7 == 0 && near.0.len() >= 2 {
                offset = near.le(2)?;
            }
            let n = token >> 3 & 15;
            if n == 15 {
                n + lits.long()?
            } else {
                n
            }
        } else {
            let n = if token == 31 { 31 + lits.long()? } else { token };
            offset = far.le(3)?;
            n + 16
        };
        copy_match(out, offset, n, limit)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lz5_words() {
        let mut out = Vec::new();
        // 3 literals, then 3 + 2 bytes from 3 back (16 bits); then a last literal.
        lz5_block(&[0b0001_1010, b'a', b'b', b'c', 3, 0, 0b0000_1000, b'!'], &mut out, 100).unwrap();
        assert_eq!(out, b"abcabcab!");
        // From before the start, and past the size of the block.
        assert!(lz5_block(&[0b0000_1000, b'a', 9, 0, 0], &mut Vec::new(), 100).is_err());
        assert!(lz5_block(&[0b0001_1010, b'a', b'b', b'c', 3, 0, 0b0000_1000, b'!'], &mut Vec::new(), 6).is_err());
        assert!(lz5_block(&[], &mut Vec::new(), 100).is_err());
    }

    /// Whatever is changed in a frame, reading it ends (with an error or without), and never panics.
    #[test]
    fn damage_ends_in_an_error() {
        for (name, variant) in [("text.lz5", Variant::Lz5), ("text.liz", Variant::Lizard)] {
            let good = std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            for i in 0..good.len().min(3000) {
                let mut b = good.clone();
                b[i] ^= 1 << (i % 8);
                let _ = Decoder::new(&b[..], variant).read_to_end(&mut Vec::new());
                // The frame to skip at the start, alone, is a whole file with nothing in it.
                let nothing = i == 12 && good.starts_with(&super::super::streams::SKIPPABLE);
                assert!(nothing || Decoder::new(&good[..i], variant).read_to_end(&mut Vec::new()).is_err(), "{name} cut at {i}");
            }
        }
    }
}
