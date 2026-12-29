//! The two compressions of Windows images: XPRESS (with Huffman codes) and LZX. Each chunk is
//! decoded on its own, from memory; None means that it is damaged.

use super::lizard::copy_match;

/// Bits from words of 16, the highest first; past the end they are 0.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    word: u32,
    have: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Bits { data, at: 0, word: 0, have: 0 }
    }

    /// Makes sure that at least `n` bits (up to 16) are at hand.
    fn need(&mut self, n: u32) {
        while self.have < n {
            let w = match self.data.get(self.at..self.at + 2) {
                Some(b) => u16::from_le_bytes([b[0], b[1]]),
                None => 0,
            };
            self.at += 2;
            self.word |= (w as u32) << (16 - self.have);
            self.have += 16;
        }
    }

    fn take(&mut self, n: u32) -> usize {
        if n == 0 {
            return 0;
        }
        self.need(n);
        let v = self.word >> (32 - n);
        self.word <<= n;
        self.have -= n;
        v as usize
    }

    /// Up to 17 bits.
    fn long(&mut self, n: u32) -> usize {
        if n > 16 {
            let high = self.take(n - 16);
            return high << 16 | self.take(16);
        }
        self.take(n)
    }

    /// The next whole byte, after the words already at hand.
    fn byte(&mut self) -> Option<usize> {
        let b = *self.data.get(self.at)?;
        self.at += 1;
        Some(b as usize)
    }
}

/// Codes of up to 16 bits, found by the bits that come next.
struct Codes {
    bits: u32,
    /// The symbol, and the length of its code (0: no such code).
    cells: Vec<(u16, u8)>,
}

impl Codes {
    fn new(lens: &[u8]) -> Option<Codes> {
        let bits = *lens.iter().max()? as u32;
        if bits > 16 {
            return None;
        }
        let mut cells = Vec::with_capacity(1 << bits);
        for len in 1..=bits as u8 {
            for (s, _) in lens.iter().enumerate().filter(|(_, l)| **l == len) {
                cells.extend(std::iter::repeat_n((s as u16, len), 1 << (bits - len as u32)));
                if cells.len() > 1 << bits {
                    return None;
                }
            }
        }
        cells.resize(1 << bits, (0, 0));
        Some(Codes { bits, cells })
    }

    fn read(&self, b: &mut Bits) -> Option<usize> {
        if self.bits == 0 {
            return None;
        }
        b.need(self.bits);
        let (symbol, len) = self.cells[(b.word >> (32 - self.bits)) as usize];
        if len == 0 {
            return None;
        }
        b.take(len as u32);
        Some(symbol as usize)
    }
}

pub fn xpress(data: &[u8], size: usize, out: &mut Vec<u8>) -> Option<()> {
    let lens: Vec<u8> = data.get(..256)?.iter().flat_map(|b| [b & 15, b >> 4]).collect();
    let codes = Codes::new(&lens)?;
    let mut b = Bits::new(&data[256..]);
    while out.len() < size {
        let s = codes.read(&mut b)?;
        if s < 256 {
            out.push(s as u8);
            continue;
        }
        // The words are read ahead: the bytes of a length come after them.
        b.need(16);
        let mut n = s & 15;
        if n == 15 {
            n = b.byte()?;
            if n < 255 {
                n += 15;
            } else {
                n = b.byte()? | b.byte()? << 8;
                if n == 0 {
                    n = b.byte()? | b.byte()? << 8 | b.byte()? << 16 | b.byte()? << 24;
                }
            }
        }
        let log = (s >> 4 & 15) as u32;
        let offset = 1 << log | b.take(log);
        copy_match(out, offset, n + 3, size).ok()?;
    }
    Some(())
}

const LENGTHS: usize = 249;

/// Changes the lengths of codes by what is written of them, with a code of its own.
fn lengths(b: &mut Bits, lens: &mut [u8]) -> Option<()> {
    let pre: Vec<u8> = (0..20).map(|_| b.take(4) as u8).collect();
    let pre = Codes::new(&pre)?;
    let less = |old: u8, by: usize| ((old as usize + 17 - by) % 17) as u8;
    let mut i = 0;
    while i < lens.len() {
        let (n, v) = match pre.read(b)? {
            17 => (4 + b.take(4), 0),
            18 => (20 + b.take(5), 0),
            19 => {
                let n = 4 + b.take(1);
                let s = pre.read(b)?;
                if s > 16 {
                    return None;
                }
                (n, less(lens[i], s))
            }
            s => (1, less(lens[i], s)),
        };
        lens.get_mut(i..i + n)?.fill(v);
        i += n;
    }
    Some(())
}

/// The number of low bits written for each range of offsets, and where it starts.
fn slot(n: usize) -> (u32, usize) {
    match n {
        0..4 => (0, n),
        4..36 => {
            let extra = n as u32 / 2 - 1;
            (extra, (2 + n % 2) << extra)
        }
        _ => (17, (n - 34) << 17),
    }
}

pub fn lzx(data: &[u8], size: usize, window: u32, out: &mut Vec<u8>) -> Option<()> {
    let slots = match window {
        15..=19 => window as usize * 2,
        20 => 42,
        21 => 50,
        _ => return None,
    };
    let mut b = Bits::new(data);
    let mut main = vec![0u8; 256 + 8 * slots];
    let mut long = [0u8; LENGTHS];
    let mut last = [1usize; 3];
    while out.len() < size {
        let kind = b.take(3);
        let n = if b.take(1) == 1 {
            32 << 10
        } else if window >= 16 {
            b.take(16) << 8 | b.take(8)
        } else {
            b.take(16)
        };
        let end = out.len().checked_add(n).filter(|e| n > 0 && *e <= size)?;
        if kind == 3 {
            // Stored: from the next word, which is skipped when nothing is left of this one.
            b.need(1);
            if b.have > 16 {
                b.at -= 2;
            }
            (b.word, b.have) = (0, 0);
            for r in &mut last {
                *r = (0..4).try_fold(0, |v, i| Some(v | b.byte()? << (8 * i)))?;
            }
            out.extend_from_slice(data.get(b.at..b.at + n)?);
            b.at += n + n % 2;
            continue;
        }
        let aligned = match kind {
            1 => None,
            2 => {
                let lens: Vec<u8> = (0..8).map(|_| b.take(3) as u8).collect();
                Some(Codes::new(&lens)?)
            }
            _ => return None,
        };
        let (bytes, matches) = main.split_at_mut(256);
        lengths(&mut b, bytes)?;
        lengths(&mut b, matches)?;
        lengths(&mut b, &mut long)?;
        let (codes, long) = (Codes::new(&main)?, Codes::new(&long)?);
        while out.len() < end {
            let s = codes.read(&mut b)?;
            if s < 256 {
                out.push(s as u8);
                continue;
            }
            let mut n = 2 + (s & 7);
            if n == 9 {
                n += long.read(&mut b)?;
            }
            match (s - 256) >> 3 {
                k @ 0..3 => last.swap(0, k),
                k => {
                    let (extra, base) = slot(k);
                    let low = match &aligned {
                        Some(a) if extra >= 3 => b.long(extra - 3) << 3 | a.read(&mut b)?,
                        _ => b.long(extra),
                    };
                    last = [base + low - 2, last[0], last[1]];
                }
            }
            copy_match(out, last[0], n, end).ok()?;
        }
    }
    calls(out);
    Some(())
}

/// Puts back the addresses of the calls of programs, written as places in the chunk.
fn calls(out: &mut [u8]) {
    const SIZE: i32 = 12_000_000;
    let mut i = 0;
    while i + 10 < out.len() {
        if out[i] != 0xE8 {
            i += 1;
            continue;
        }
        let v = i32::from_le_bytes([out[i + 1], out[i + 2], out[i + 3], out[i + 4]]);
        let here = i as i32;
        if v >= -here && v < SIZE {
            let v = if v >= 0 { v - here } else { v + SIZE };
            out[i + 1..i + 5].copy_from_slice(&v.to_le_bytes());
        }
        i += 5;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_of_offsets() {
        assert_eq!([3, 4, 5, 6, 7, 8].map(slot), [(0, 3), (1, 4), (1, 6), (2, 8), (2, 12), (3, 16)]);
        assert_eq!(slot(35), (16, 3 << 16));
        assert_eq!([36, 37].map(slot), [(17, 2 << 17), (17, 3 << 17)]);
    }

    #[test]
    fn damage_is_not_a_panic() {
        for seed in 0..200u32 {
            let data: Vec<u8> = (0..2000u32).map(|i| ((i + seed * 7919).wrapping_mul(2_654_435_761) >> (seed % 20)) as u8).collect();
            let _ = xpress(&data, 32768, &mut Vec::new());
            for window in [15, 16, 21] {
                let _ = lzx(&data, 32768, window, &mut Vec::new());
            }
        }
    }
}
