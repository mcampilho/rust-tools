//! LZ5 and Lizard compression: frames written here, over the original C block compressors.
//!
//! Every block stands alone, so that several are compressed at the same time.

use std::ffi::{c_char, c_int};
use std::hash::Hasher;
use std::io::{self, Write};
use twox_hash::XxHash32;

extern "C" {
    fn LZ5_compressBound(size: c_int) -> c_int;
    fn LZ5_compress_HC(src: *const c_char, dst: *mut c_char, src_size: c_int, max: c_int, level: c_int) -> c_int;
    fn Lizard_compressBound(size: c_int) -> c_int;
    fn Lizard_compress(src: *const c_char, dst: *mut c_char, src_size: c_int, max: c_int, level: c_int) -> c_int;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Lz5,
    Lizard,
}

impl Format {
    /// The levels of the C library: 1 to 15 for LZ5, 10 to 49 for Lizard.
    pub fn levels(self) -> std::ops::RangeInclusive<u8> {
        match self {
            Format::Lz5 => 1..=15,
            Format::Lizard => 10..=49,
        }
    }

    fn magic(self) -> u32 {
        match self {
            Format::Lz5 => 0x184D_2205,
            Format::Lizard => 0x184D_2206,
        }
    }
}

/// One block compressed; nothing if it does not get smaller.
fn block(format: Format, level: u8, data: &[u8]) -> Option<Vec<u8>> {
    let size = c_int::try_from(data.len()).ok()?;
    // SAFETY: the bound is only computed from the size.
    let bound = unsafe {
        match format {
            Format::Lz5 => LZ5_compressBound(size),
            Format::Lizard => Lizard_compressBound(size),
        }
    };
    let mut out = vec![0u8; usize::try_from(bound).ok().filter(|&n| n > 0)?];
    let (src, dst, level) = (data.as_ptr().cast(), out.as_mut_ptr().cast(), c_int::from(level));
    // SAFETY: both buffers are as long as said, and live through the call.
    let n = unsafe {
        match format {
            Format::Lz5 => LZ5_compress_HC(src, dst, size, bound, level),
            Format::Lizard => Lizard_compress(src, dst, size, bound, level),
        }
    };
    out.truncate(usize::try_from(n).ok().filter(|&n| n > 0 && n < data.len())?);
    Some(out)
}

const BLOCK: usize = 4 << 20;

/// Compresses what is written to it into one frame.
pub struct Encoder<W: Write> {
    out: W,
    format: Format,
    level: u8,
    threads: usize,
    data: Vec<u8>,
    hash: XxHash32,
    started: bool,
}

impl<W: Write> Encoder<W> {
    /// `level` is brought into [`Format::levels`]. Each thread takes a block of 4 MB and the tables of the
    /// compressor, which in the last levels are large.
    pub fn new(out: W, format: Format, level: u8, threads: usize) -> Self {
        let level = level.clamp(*format.levels().start(), *format.levels().end());
        Encoder { out, format, level, threads: threads.max(1), data: Vec::new(), hash: XxHash32::with_seed(0), started: false }
    }

    fn start(&mut self) -> io::Result<()> {
        if self.started {
            return Ok(());
        }
        self.started = true;
        // Version 1, blocks that stand alone, a checksum of the contents; blocks of 4 MB.
        let head = [0x64, 4 << 4];
        self.out.write_all(&self.format.magic().to_le_bytes())?;
        self.out.write_all(&head)?;
        self.out.write_all(&[(XxHash32::oneshot(0, &head) >> 8) as u8])
    }

    /// Writes the blocks that are waiting.
    fn blocks(&mut self) -> io::Result<()> {
        self.start()?;
        let (format, level) = (self.format, self.level);
        let packed: Vec<Option<Vec<u8>>> = std::thread::scope(|s| {
            let jobs: Vec<_> = self.data.chunks(BLOCK).map(|b| s.spawn(move || block(format, level, b))).collect();
            jobs.into_iter().map(|j| j.join().unwrap_or(None)).collect()
        });
        for (data, packed) in self.data.chunks(BLOCK).zip(packed) {
            // The high bit: stored as it is.
            let (bytes, flag) = packed.as_deref().map_or((data, 1u32 << 31), |p| (p, 0));
            self.out.write_all(&(bytes.len() as u32 | flag).to_le_bytes())?;
            self.out.write_all(bytes)?;
        }
        self.data.clear();
        Ok(())
    }

    /// Ends the frame and gives the writer back.
    pub fn finish(mut self) -> io::Result<W> {
        self.blocks()?;
        self.out.write_all(&[0; 4])?;
        self.out.write_all(&self.hash.finish_32().to_le_bytes())?;
        self.out.flush()?;
        Ok(self.out)
    }
}

impl<W: Write> Write for Encoder<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let full = BLOCK * self.threads;
        let n = buf.len().min(full - self.data.len());
        self.data.extend_from_slice(&buf[..n]);
        self.hash.write(&buf[..n]);
        if self.data.len() == full {
            self.blocks()?;
        }
        Ok(n)
    }

    /// Nothing goes out before the blocks are full: cutting one short would only take more space.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
