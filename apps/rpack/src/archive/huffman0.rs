//! The Huffman blocks of Zstandard's `huff0`, as Lizard keeps its streams: a table of weights
//! (itself compressed with FSE), then four streams of codes read from their end.

/// Bits read from the end of a slice, where a 1 marks the start.
struct Backwards<'a> {
    data: &'a [u8],
    /// Bits left; below zero once more were read than there are (those read as 0).
    left: i64,
}

impl<'a> Backwards<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        let last = *data.last()?;
        if last == 0 {
            return None;
        }
        Some(Backwards { data, left: data.len() as i64 * 8 - 1 - last.leading_zeros() as i64 })
    }

    /// The next `n` bits (up to 16), without taking them.
    fn peek(&self, n: u32) -> usize {
        if self.left <= 0 {
            return 0;
        }
        let low = self.left - n as i64;
        let from = low.max(0);
        let at = (from / 8) as usize;
        let word = self.data[at..].iter().take(4).rev().fold(0u64, |v, &b| v << 8 | b as u64);
        let have = (self.left - from) as u32;
        let v = (word >> (from % 8)) & ((1 << have) - 1);
        (v << (n - have)) as usize
    }

    fn read(&mut self, n: u32) -> usize {
        let v = self.peek(n);
        self.left -= n as i64;
        v
    }
}

/// `n` bits at bit `at`, from the lowest; past the end they are 0.
fn bits(data: &[u8], at: usize, n: u32) -> i32 {
    let word = data.iter().skip(at / 8).take(4).rev().fold(0u32, |v, &b| v << 8 | b as u32);
    (word >> (at % 8) & ((1 << n) - 1)) as i32
}

/// The counts of an FSE table (-1: less than one), its size in bits, and the bytes it took.
fn counts(data: &[u8]) -> Option<(Vec<i32>, u32, usize)> {
    let log = bits(data, 0, 4) as u32 + 5;
    // The tables of weights never use more.
    if log > 6 {
        return None;
    }
    let (mut at, mut left, mut threshold, mut n) = (4, (1 << log) + 1, 1 << log, log + 1);
    let mut out: Vec<i32> = Vec::new();
    while left > 1 {
        if out.len() > 255 || at > data.len() * 8 {
            return None;
        }
        let max = 2 * threshold - 1 - left;
        let v = bits(data, at, n);
        let mut count = v & (threshold - 1);
        if count < max {
            at += n as usize - 1;
        } else {
            count = v;
            if count >= threshold {
                count -= max;
            }
            at += n as usize;
        }
        count -= 1;
        left -= count.abs();
        out.push(count);
        if left < 1 {
            return None;
        }
        while left < threshold {
            n -= 1;
            threshold >>= 1;
        }
        // After a zero, how many more follow.
        let mut more = if count == 0 { 3 } else { 0 };
        while more == 3 {
            if out.len() > 255 {
                return None;
            }
            more = bits(data, at, 2);
            at += 2;
            out.extend(std::iter::repeat_n(0, more as usize));
        }
    }
    let used = at.div_ceil(8);
    (used <= data.len()).then_some((out, log, used))
}

/// The weights compressed with FSE.
fn fse_weights(data: &[u8]) -> Option<Vec<u8>> {
    #[derive(Clone, Copy, Default)]
    struct Cell {
        symbol: u8,
        bits: u32,
        base: usize,
    }
    let (counts, log, used) = counts(data)?;
    let size = 1usize << log;
    let mut table = vec![Cell::default(); size];
    let mut high = size - 1;
    let mut next: Vec<usize> = Vec::with_capacity(counts.len());
    for (s, &c) in counts.iter().enumerate() {
        if c == -1 {
            table[high].symbol = s as u8;
            high = high.checked_sub(1)?;
            next.push(1);
        } else {
            next.push(c as usize);
        }
    }
    let (step, mut at) = ((size >> 1) + (size >> 3) + 3, 0);
    for (s, &c) in counts.iter().enumerate() {
        for _ in 0..c.max(0) {
            table[at].symbol = s as u8;
            loop {
                at = (at + step) & (size - 1);
                if at <= high {
                    break;
                }
            }
        }
    }
    if at != 0 {
        return None;
    }
    for cell in &mut table {
        let n = &mut next[cell.symbol as usize];
        cell.bits = log - n.checked_ilog2()?;
        cell.base = (*n << cell.bits) - size;
        *n += 1;
    }
    let mut r = Backwards::new(&data[used..])?;
    // Two states take turns, until the bits end.
    let mut states = [r.read(log), r.read(log)];
    let mut out = Vec::new();
    let mut turn = 0;
    loop {
        if out.len() > 254 {
            return None;
        }
        let cell = table[states[turn]];
        out.push(cell.symbol);
        states[turn] = cell.base + r.read(cell.bits);
        turn ^= 1;
        if r.left < 0 {
            out.push(table[states[turn]].symbol);
            return Some(out);
        }
    }
}

/// The table of codes: for each run of `log` bits the symbol and the length of its code.
struct Table {
    log: u32,
    cells: Vec<(u8, u8)>,
}

/// Reads the table; the second value is the bytes it took.
fn table(data: &[u8]) -> Option<(Table, usize)> {
    let n = *data.first()? as usize;
    let (mut weights, used) = if n >= 128 {
        let count = n - 127;
        let bytes = data.get(1..1 + count.div_ceil(2))?;
        let mut w: Vec<u8> = bytes.iter().flat_map(|b| [b >> 4, b & 15]).collect();
        w.truncate(count);
        (w, 1 + bytes.len())
    } else {
        (fse_weights(data.get(1..1 + n)?)?, 1 + n)
    };
    if weights.iter().any(|&w| w > 12) || weights.len() > 255 {
        return None;
    }
    // The last weight is the one that completes a power of two.
    let total: u32 = weights.iter().map(|&w| (1 << w) >> 1).sum();
    let log = total.checked_ilog2()? + 1;
    let rest = (1u32 << log) - total;
    if log > 12 || !rest.is_power_of_two() {
        return None;
    }
    weights.push(rest.ilog2() as u8 + 1);
    let mut cells = Vec::with_capacity(1 << log);
    for w in 1..=log as u8 {
        for (s, _) in weights.iter().enumerate().filter(|(_, x)| **x == w) {
            cells.extend(std::iter::repeat_n((s as u8, log as u8 + 1 - w), 1 << (w - 1)));
        }
    }
    (cells.len() == 1 << log).then_some((Table { log, cells }, used))
}

/// Decodes `n` bytes into `out`; None when the data is damaged.
pub fn decompress(data: &[u8], n: usize, out: &mut Vec<u8>) -> Option<()> {
    out.clear();
    if n == 0 || data.len() > n {
        return None;
    }
    if data.len() == n {
        out.extend_from_slice(data);
        return Some(());
    }
    if let [b] = data {
        out.resize(n, *b);
        return Some(());
    }
    let (table, used) = table(data)?;
    let data = &data[used..];
    if data.len() < 10 {
        return None;
    }
    let (sizes, mut rest) = data.split_at(6);
    let part = n.div_ceil(4);
    out.reserve(n);
    for i in 0..4 {
        let stream = if i < 3 {
            let size = u16::from_le_bytes([sizes[2 * i], sizes[2 * i + 1]]) as usize;
            let (a, b) = rest.split_at_checked(size)?;
            rest = b;
            a
        } else {
            rest
        };
        let mut r = Backwards::new(stream)?;
        let end = if i < 3 { part * (i + 1) } else { n };
        while out.len() < end {
            let (symbol, len) = table.cells[r.peek(table.log)];
            r.left -= len as i64;
            out.push(symbol);
        }
        if r.left != 0 || out.len() > n {
            return None;
        }
    }
    Some(())
}
