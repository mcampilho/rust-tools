//! LZMS, the strongest compression of Windows images (`.esd`): LZ77 and delta matches chosen by an
//! adaptive range coder, which reads the data from its start, and lengths, distances and literals in
//! adaptive Huffman codes, which read it from its end. Written after the description of the format in
//! wimlib's documentation.

use std::sync::LazyLock;

/// The range coder's side: 16-bit words, forwards.
struct Range<'a> {
    data: &'a [u8],
    at: usize,
    range: u32,
    code: u32,
}

impl Range<'_> {
    fn word(&mut self) -> u32 {
        let w = self.data.get(self.at..self.at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        self.at += 2;
        w as u32
    }
}

/// How likely a 0 is, from the last 64 bits seen.
#[derive(Clone, Copy)]
struct Odds {
    zeros: u32,
    seen: u64,
}

/// A decision of one kind; the ones before it choose its odds.
struct Choice<const N: usize> {
    state: usize,
    odds: [Odds; N],
}

impl<const N: usize> Choice<N> {
    fn new() -> Self {
        Choice { state: 0, odds: [Odds { zeros: 48, seen: 0x5555_5555 }; N] }
    }

    fn next(&mut self, r: &mut Range) -> bool {
        if r.range <= 0xFFFF {
            r.range <<= 16;
            r.code = r.code << 16 | r.word();
        }
        let o = &mut self.odds[self.state];
        let bound = (r.range >> 6) * o.zeros.clamp(1, 63);
        let bit = r.code >= bound;
        if bit {
            r.range -= bound;
            r.code -= bound;
        } else {
            r.range = bound;
        }
        // The bit that leaves the 64 counts no more.
        o.zeros = o.zeros + (o.seen >> 63) as u32 - bit as u32;
        o.seen = o.seen << 1 | bit as u64;
        self.state = (self.state << 1 | bit as usize) & (N - 1);
        bit
    }
}

/// The other side: bits from the last byte backwards, the highest of each first.
struct Bits<'a> {
    data: &'a [u8],
    /// Bits taken.
    at: usize,
}

impl Bits<'_> {
    /// The next 32 bits (zeros past the start).
    fn peek(&self) -> u32 {
        let end = self.data.len().saturating_sub(self.at / 8);
        let v = if end >= 8 {
            u64::from_le_bytes(self.data[end - 8..end].try_into().unwrap_or_default())
        } else {
            self.data[..end].iter().fold(0, |v, &b| v >> 8 | (b as u64) << 56)
        };
        (v << (self.at % 8) >> 32) as u32
    }

    fn take(&mut self, n: u32) -> u32 {
        let v = (self.peek() as u64 >> (32 - n)) as u32;
        self.at += n as usize;
        v
    }
}

/// The longest code, and how many bits are looked up at once.
const LONGEST: usize = 15;
const LOOK: u32 = 10;

/// A Huffman code made again, from how often each symbol came, every so many symbols.
struct Code {
    often: Vec<u32>,
    every: u32,
    left: u32,
    /// By the first bits: the symbol and its length; 0 for a longer code.
    table: Vec<u16>,
    /// For the longer codes: how many of each length, and the symbols in order.
    count: [u32; LONGEST + 1],
    order: Vec<u16>,
}

impl Code {
    fn new(symbols: usize, every: u32) -> Code {
        let mut c =
            Code { often: vec![1; symbols], every, left: every, table: vec![0; 1 << LOOK], count: [0; LONGEST + 1], order: Vec::new() };
        c.make();
        c
    }

    fn make(&mut self) {
        let n = self.often.len();
        let mut rare: Vec<(u32, u16)> = self.often.iter().enumerate().map(|(i, &f)| (f, i as u16)).collect();
        rare.sort_unstable();
        // The tree: the two rarest nodes are joined, again and again; a symbol goes before a joined node
        // as rare as it.
        let mut joined: Vec<u32> = Vec::with_capacity(n);
        let mut parent = vec![0; n];
        let (mut leaf, mut node) = (0, 0);
        while joined.len() + 1 < n {
            let mut sum = 0;
            for _ in 0..2 {
                if leaf < n && (node == joined.len() || rare[leaf].0 <= joined[node]) {
                    sum += rare[leaf].0;
                    leaf += 1;
                } else {
                    sum += joined[node];
                    parent[node] = joined.len();
                    node += 1;
                }
            }
            joined.push(sum);
        }
        // How many codes of each length, none longer than the longest.
        self.count = [0; LONGEST + 1];
        self.count[1] = 2;
        let mut depth = vec![0; joined.len()];
        for i in (0..joined.len() - 1).rev() {
            depth[i] = depth[parent[i]] + 1;
            let mut len = depth[i];
            if len >= LONGEST {
                len = LONGEST - 1;
                while self.count[len] == 0 {
                    len -= 1;
                }
            }
            self.count[len] -= 1;
            self.count[len + 1] += 2;
        }
        // The rarest symbols get the longest codes; the codes go by length and then by symbol.
        let mut from = n;
        self.order.clear();
        self.table.fill(0);
        let mut code = 0usize;
        for len in 1..=LONGEST {
            let some = self.count[len] as usize;
            let first = self.order.len();
            self.order.extend(rare[from - some..from].iter().map(|r| r.1));
            from -= some;
            self.order[first..].sort_unstable();
            if len as u32 <= LOOK {
                let wide = 1 << (LOOK as usize - len);
                for &s in &self.order[first..] {
                    self.table[code..code + wide].fill(s << 4 | len as u16);
                    code += wide;
                }
            }
        }
    }

    fn next(&mut self, b: &mut Bits) -> usize {
        let bits = b.peek();
        let quick = self.table[(bits >> (32 - LOOK)) as usize];
        let symbol = if quick != 0 {
            b.at += (quick & 15) as usize;
            (quick >> 4) as usize
        } else {
            let (mut first, mut before, mut found) = (0u32, 0u32, 0);
            for len in 1..=LONGEST {
                let code = bits >> (32 - len);
                if code < first + self.count[len] {
                    b.at += len;
                    found = self.order[(before + code - first) as usize] as usize;
                    break;
                }
                before += self.count[len];
                first = (first + self.count[len]) << 1;
            }
            found
        };
        self.often[symbol] += 1;
        self.left -= 1;
        if self.left == 0 {
            self.make();
            self.left = self.every;
            for f in &mut self.often {
                *f = (*f >> 1) + 1;
            }
        }
        symbol
    }
}

/// The first value of each slot, and the bits that say the rest.
type Slots = Vec<(u32, u32)>;

fn slots(bits: impl Iterator<Item = u32>) -> Slots {
    let mut base = 1u32;
    bits.map(|n| {
        let from = base;
        base = base.wrapping_add(1 << n);
        (from, n)
    })
    .collect()
}

/// The distances: how many slots have 0 more bits, 1, 2...
static DISTANCES: LazyLock<Slots> = LazyLock::new(|| {
    let runs = [8, 0, 9, 7, 10, 15, 15, 20, 20, 30, 33, 40, 42, 45, 60, 73, 80, 85, 95, 105, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
    slots(runs.into_iter().enumerate().flat_map(|(bits, n)| std::iter::repeat_n(bits as u32, n)))
});

static LENGTHS: LazyLock<Slots> = LazyLock::new(|| {
    let more = [1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 4, 5, 5, 6, 7, 8, 9, 10, 16, 30];
    slots(std::iter::repeat_n(0, 26).chain(more))
});

/// The distances (or those of deltas) used last. One just used is not offered again at once.
struct Recent {
    last: [u64; 4],
    choices: [Choice<64>; 3],
}

impl Recent {
    fn new() -> Recent {
        Recent { last: [1, 2, 3, 4], choices: std::array::from_fn(|_| Choice::new()) }
    }

    /// Which of them comes next; none: a new one.
    fn which(&mut self, r: &mut Range) -> Option<usize> {
        if !self.choices[0].next(r) {
            None
        } else if !self.choices[1].next(r) {
            Some(0)
        } else {
            Some(1 + self.choices[2].next(r) as usize)
        }
    }

    /// Puts the one at `i` in front.
    fn again(&mut self, i: usize) -> u64 {
        self.last[..=i].rotate_right(1);
        self.last[0]
    }

    fn new_one(&mut self, d: u64) -> u64 {
        self.last.rotate_right(1);
        self.last[0] = d;
        d
    }
}

#[derive(PartialEq)]
enum Before {
    Literal,
    Match,
    Delta,
}

/// Decodes a chunk of `size` bytes, added to `out` (which must be empty).
pub fn lzms(data: &[u8], size: usize, out: &mut Vec<u8>) -> Option<()> {
    if data.len() < 8 || !data.len().is_multiple_of(2) {
        return None;
    }
    let mut r = Range { data, at: 0, range: u32::MAX, code: 0 };
    r.code = r.word() << 16 | r.word();
    let mut b = Bits { data, at: 0 };
    let used = size.checked_sub(1)? as u64;
    let distances = DISTANCES.iter().take_while(|s| s.0 as u64 <= used).count().max(2);
    let mut literals = Code::new(256, 1024);
    let mut lengths = Code::new(LENGTHS.len(), 512);
    let mut matches = Code::new(distances, 1024);
    let mut deltas = Code::new(distances, 1024);
    let mut powers = Code::new(8, 512);
    let mut is_match = Choice::<16>::new();
    let mut is_delta = Choice::<32>::new();
    let (mut near, mut near_deltas) = (Recent::new(), Recent::new());
    let mut before = Before::Literal;
    let slot = |of: &Slots, i: usize, b: &mut Bits| of[i].0.wrapping_add(b.take(of[i].1));
    while out.len() < size {
        // Both sides together never take more than there is.
        if r.at > data.len() + 2 || b.at > data.len() * 8 {
            return None;
        }
        if !is_match.next(&mut r) {
            out.push(literals.next(&mut b) as u8);
            before = Before::Literal;
            continue;
        }
        let delta = is_delta.next(&mut r);
        let kind = if delta { Before::Delta } else { Before::Match };
        let recent = if delta { &mut near_deltas } else { &mut near };
        let distance = match recent.which(&mut r) {
            Some(i) => recent.again(i + (before == kind) as usize),
            None if delta => {
                let power = powers.next(&mut b) as u64;
                let i = deltas.next(&mut b);
                recent.new_one(power << 32 | slot(&DISTANCES, i, &mut b) as u64)
            }
            None => {
                let i = matches.next(&mut b);
                recent.new_one(slot(&DISTANCES, i, &mut b) as u64)
            }
        };
        let i = lengths.next(&mut b);
        let len = slot(&LENGTHS, i, &mut b) as usize;
        if len > size - out.len() {
            return None;
        }
        if delta {
            // Bytes that change by as much as those a step before them did, `far` back.
            let power = (distance >> 32) as u32;
            let (step, far) = (1usize << power, ((distance as u32) << power) as usize);
            if far + step > out.len() {
                return None;
            }
            for _ in 0..len {
                let n = out.len();
                out.push(out[n - step].wrapping_add(out[n - far]).wrapping_sub(out[n - far - step]));
            }
        } else {
            let from = out.len().checked_sub(distance as usize)?;
            if distance as usize >= len {
                out.extend_from_within(from..from + len);
            } else {
                for i in from..from + len {
                    out.push(out[i]);
                }
            }
        }
        before = kind;
    }
    programs(out);
    Some(())
}

/// Undoes what was done to help compress x86 programs: the addresses in instructions, made absolute
/// where the same ones come often, are made relative again.
fn programs(data: &mut [u8]) {
    const NEAR: i64 = 1023;
    const WINDOW: i64 = 65535;
    if data.len() <= 17 {
        return;
    }
    let end = data.len() - 16;
    // Where each address (its low half) was last used, and the last place that looked like a program.
    let mut last = vec![-WINDOW - 1; 1 << 16];
    let mut program = -NEAR - 1;
    let mut i = 1;
    while i < end {
        let p = &data[i..i + 3];
        let (len, near) = match (p[0], p[1], p[2]) {
            (0x48, 0x8B, 0x05 | 0x0D) => (3, NEAR),
            (0x48 | 0x4C, 0x8D, m) if m & 7 == 5 => (3, NEAR),
            (0xE8, ..) => (1, NEAR / 2),
            (0xF0, 0x83, 0x05) => (3, NEAR),
            (0xFF, 0x15, _) => (2, NEAR),
            (0xE9, ..) => {
                i += 5;
                continue;
            }
            _ => {
                i += 1;
                continue;
            }
        };
        let place = &mut data[i + len..i + len + 4];
        let mut n = u32::from_le_bytes([place[0], place[1], place[2], place[3]]);
        if i as i64 - program <= near {
            n = n.wrapping_sub(i as u32);
            place.copy_from_slice(&n.to_le_bytes());
        }
        let target = (i as u32).wrapping_add(n) as usize & 0xFFFF;
        i += len + 3;
        if i as i64 - last[target] <= WINDOW {
            program = i as i64;
        }
        last[target] = i as i64;
        i += 1;
    }
}
