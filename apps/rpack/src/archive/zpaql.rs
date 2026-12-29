//! ZPAQ's decoder: each block carries the description of its models and the programs, in ZPAQL, that
//! choose their contexts and undo what was done to the data before. Written after libzpaq (Matt Mahoney
//! and others, public domain); its programs are interpreted here, never turned into machine code.

use std::io::{self, Read};
use std::sync::LazyLock;

use sha1::{Digest, Sha1};

/// The most memory a block may ask for.
const LARGEST: u64 = if cfg!(test) { 256 << 20 } else { 4 << 30 };

pub fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

/// The archive, a byte at a time.
pub struct Input<R> {
    pub r: R,
    buf: Vec<u8>,
    at: usize,
    /// Where the end of `buf` is in the archive.
    end: u64,
}

impl<R: Read> Input<R> {
    pub fn new(r: R, at: u64) -> Input<R> {
        Input { r, buf: Vec::new(), at: 0, end: at }
    }

    pub fn pos(&self) -> u64 {
        self.end - (self.buf.len() - self.at) as u64
    }

    fn fill(&mut self) -> io::Result<bool> {
        self.buf.resize(64 << 10, 0);
        self.at = 0;
        let n = self.r.read(&mut self.buf);
        self.buf.truncate(*n.as_ref().unwrap_or(&0));
        self.end += self.buf.len() as u64;
        n.map(|n| n > 0)
    }

    pub fn next(&mut self) -> io::Result<Option<u8>> {
        if self.at == self.buf.len() && !self.fill()? {
            return Ok(None);
        }
        self.at += 1;
        Ok(Some(self.buf[self.at - 1]))
    }

    fn get(&mut self) -> io::Result<u8> {
        self.next()?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
    }

    fn text(&mut self) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        loop {
            match self.get()? {
                0 => return Ok(out),
                _ if out.len() > 1 << 20 => return Err(bad("a name too long")),
                b => out.push(b),
            }
        }
    }
}

// ------------------------------------------------------------------ ZPAQL

/// A program and its machine.
struct Machine {
    code: Vec<u8>,
    h: Vec<u32>,
    m: Vec<u8>,
    r: [u32; 256],
    b: u32,
    c: u32,
    d: u32,
    f: bool,
}

impl Machine {
    /// `h` and `m`: the sizes of its memories, as powers of 2.
    fn new(mut code: Vec<u8>, h: u8, m: u8) -> Machine {
        // A jump may go to the last byte, and an instruction there take the two after it.
        code.extend([0; 3]);
        Machine { code, h: vec![0; 1 << h], m: vec![0; 1 << m], r: [0; 256], b: 0, c: 0, d: 0, f: false }
    }

    /// Runs it with `a`; what it writes goes to `out`.
    fn run(&mut self, mut a: u32, out: &mut Vec<u8>) -> io::Result<()> {
        let Machine { code, h, m, r, .. } = self;
        let (mut b, mut c, mut d, mut f) = (self.b, self.c, self.d, self.f);
        let (hm, mm) = (h.len() - 1, m.len() - 1);
        // A damaged program may never end: enough for the slowest thing done with all of its memory.
        let mut left = (4u64 << 20) + 256 * (m.len() + h.len()) as u64;
        let most = out.len() + (64 << 20) + 2 * m.len();
        let mut pc = 0usize;
        macro_rules! n {
            () => {{
                pc += 1;
                code[pc - 1]
            }};
        }
        macro_rules! jump {
            ($when:expr) => {{
                let n = code[pc] as i8;
                pc = if $when { pc.wrapping_add_signed(n as isize + 1) } else { pc + 1 };
            }};
        }
        // Swaps the low bytes only.
        macro_rules! swap {
            ($x:expr) => {{
                let x = $x;
                $x = a as u8;
                a = a & !255 | x as u32;
            }};
        }
        while pc < code.len() - 3 {
            left -= 1;
            if left == 0 || out.len() > most {
                return Err(bad("a program that does not end"));
            }
            let op = code[pc];
            pc += 1;
            if op >= 64 {
                if op == 255 {
                    pc = code[pc] as usize | (code[pc + 1] as usize) << 8;
                    continue;
                }
                let x = match op & 7 {
                    0 => a,
                    1 => b,
                    2 => c,
                    3 => d,
                    4 => m[b as usize & mm] as u32,
                    5 => m[c as usize & mm] as u32,
                    6 => h[d as usize & hm],
                    _ => n!() as u32,
                };
                match op >> 3 {
                    8 => a = x,
                    9 => b = x,
                    10 => c = x,
                    11 => d = x,
                    12 => m[b as usize & mm] = x as u8,
                    13 => m[c as usize & mm] = x as u8,
                    14 => h[d as usize & hm] = x,
                    16 => a = a.wrapping_add(x),
                    17 => a = a.wrapping_sub(x),
                    18 => a = a.wrapping_mul(x),
                    19 => a = a.checked_div(x).unwrap_or(0),
                    20 => a = a.checked_rem(x).unwrap_or(0),
                    21 => a &= x,
                    22 => a &= !x,
                    23 => a |= x,
                    24 => a ^= x,
                    25 => a <<= x & 31,
                    26 => a >>= x & 31,
                    27 => f = a == x,
                    28 => f = a < x,
                    29 => f = a > x,
                    _ => return Err(bad("a wrong instruction")),
                }
                continue;
            }
            match op {
                1 => a = a.wrapping_add(1),
                2 => a = a.wrapping_sub(1),
                3 => a = !a,
                4 => a = 0,
                7 => a = r[n!() as usize],
                8 => std::mem::swap(&mut a, &mut b),
                9 => b = b.wrapping_add(1),
                10 => b = b.wrapping_sub(1),
                11 => b = !b,
                12 => b = 0,
                15 => b = r[n!() as usize],
                16 => std::mem::swap(&mut a, &mut c),
                17 => c = c.wrapping_add(1),
                18 => c = c.wrapping_sub(1),
                19 => c = !c,
                20 => c = 0,
                23 => c = r[n!() as usize],
                24 => std::mem::swap(&mut a, &mut d),
                25 => d = d.wrapping_add(1),
                26 => d = d.wrapping_sub(1),
                27 => d = !d,
                28 => d = 0,
                31 => d = r[n!() as usize],
                32 => swap!(m[b as usize & mm]),
                33 => m[b as usize & mm] = m[b as usize & mm].wrapping_add(1),
                34 => m[b as usize & mm] = m[b as usize & mm].wrapping_sub(1),
                35 => m[b as usize & mm] = !m[b as usize & mm],
                36 => m[b as usize & mm] = 0,
                39 => jump!(f),
                40 => swap!(m[c as usize & mm]),
                41 => m[c as usize & mm] = m[c as usize & mm].wrapping_add(1),
                42 => m[c as usize & mm] = m[c as usize & mm].wrapping_sub(1),
                43 => m[c as usize & mm] = !m[c as usize & mm],
                44 => m[c as usize & mm] = 0,
                47 => jump!(!f),
                48 => std::mem::swap(&mut a, &mut h[d as usize & hm]),
                49 => h[d as usize & hm] = h[d as usize & hm].wrapping_add(1),
                50 => h[d as usize & hm] = h[d as usize & hm].wrapping_sub(1),
                51 => h[d as usize & hm] = !h[d as usize & hm],
                52 => h[d as usize & hm] = 0,
                55 => r[n!() as usize] = a,
                56 => {
                    (self.b, self.c, self.d, self.f) = (b, c, d, f);
                    return Ok(());
                }
                57 => out.push(a as u8),
                59 => a = a.wrapping_add(m[b as usize & mm] as u32).wrapping_add(512).wrapping_mul(773),
                60 => {
                    let x = &mut h[d as usize & hm];
                    *x = x.wrapping_add(a).wrapping_add(512).wrapping_mul(773);
                }
                63 => jump!(true),
                _ => return Err(bad("a wrong instruction")),
            }
        }
        Err(bad("a program that runs past its end"))
    }
}

// ----------------------------------------------------------------- models

/// The bit histories: the next one after a 0 and after a 1, and how many of each it stands for.
#[rustfmt::skip]
static STATES: [[u8; 4]; 256] = [
    [1, 2, 0, 0], [3, 5, 1, 0], [4, 6, 0, 1], [7, 9, 2, 0], [8, 11, 1, 1], [8, 11, 1, 1], [10, 12, 0, 2],
    [13, 15, 3, 0], [14, 17, 2, 1], [14, 17, 2, 1], [16, 19, 1, 2], [16, 19, 1, 2], [18, 20, 0, 3], [21, 23, 4, 0],
    [22, 25, 3, 1], [22, 25, 3, 1], [24, 27, 2, 2], [24, 27, 2, 2], [26, 29, 1, 3], [26, 29, 1, 3], [28, 30, 0, 4],
    [31, 33, 5, 0], [32, 35, 4, 1], [32, 35, 4, 1], [34, 37, 3, 2], [34, 37, 3, 2], [36, 39, 2, 3], [36, 39, 2, 3],
    [38, 41, 1, 4], [38, 41, 1, 4], [40, 42, 0, 5], [43, 33, 6, 0], [44, 47, 5, 1], [44, 47, 5, 1], [46, 49, 4, 2],
    [46, 49, 4, 2], [48, 51, 3, 3], [48, 51, 3, 3], [50, 53, 2, 4], [50, 53, 2, 4], [52, 55, 1, 5], [52, 55, 1, 5],
    [40, 56, 0, 6], [57, 45, 7, 0], [58, 47, 6, 1], [58, 47, 6, 1], [60, 63, 5, 2], [60, 63, 5, 2], [62, 65, 4, 3],
    [62, 65, 4, 3], [64, 67, 3, 4], [64, 67, 3, 4], [66, 69, 2, 5], [66, 69, 2, 5], [52, 71, 1, 6], [52, 71, 1, 6],
    [54, 72, 0, 7], [73, 59, 8, 0], [74, 61, 7, 1], [74, 61, 7, 1], [76, 63, 6, 2], [76, 63, 6, 2], [78, 81, 5, 3],
    [78, 81, 5, 3], [80, 83, 4, 4], [80, 83, 4, 4], [82, 85, 3, 5], [82, 85, 3, 5], [66, 87, 2, 6], [66, 87, 2, 6],
    [68, 89, 1, 7], [68, 89, 1, 7], [70, 90, 0, 8], [91, 59, 9, 0], [92, 77, 8, 1], [92, 77, 8, 1], [94, 79, 7, 2],
    [94, 79, 7, 2], [96, 81, 6, 3], [96, 81, 6, 3], [98, 101, 5, 4], [98, 101, 5, 4], [100, 103, 4, 5], [100, 103, 4, 5],
    [82, 105, 3, 6], [82, 105, 3, 6], [84, 107, 2, 7], [84, 107, 2, 7], [86, 109, 1, 8], [86, 109, 1, 8], [70, 110, 0, 9],
    [111, 59, 10, 0], [112, 77, 9, 1], [112, 77, 9, 1], [114, 97, 8, 2], [114, 97, 8, 2], [116, 99, 7, 3], [116, 99, 7, 3],
    [62, 101, 6, 4], [62, 101, 6, 4], [80, 83, 5, 5], [80, 83, 5, 5], [100, 67, 4, 6], [100, 67, 4, 6], [102, 119, 3, 7],
    [102, 119, 3, 7], [104, 121, 2, 8], [104, 121, 2, 8], [86, 123, 1, 9], [86, 123, 1, 9], [70, 124, 0, 10], [125, 59, 11, 0],
    [126, 77, 10, 1], [126, 77, 10, 1], [128, 97, 9, 2], [128, 97, 9, 2], [60, 63, 8, 3], [60, 63, 8, 3], [66, 69, 3, 8],
    [66, 69, 3, 8], [104, 131, 2, 9], [104, 131, 2, 9], [86, 133, 1, 10], [86, 133, 1, 10], [70, 134, 0, 11], [135, 59, 12, 0],
    [136, 77, 11, 1], [136, 77, 11, 1], [138, 97, 10, 2], [138, 97, 10, 2], [104, 141, 2, 10], [104, 141, 2, 10], [86, 143, 1, 11],
    [86, 143, 1, 11], [70, 144, 0, 12], [145, 59, 13, 0], [146, 77, 12, 1], [146, 77, 12, 1], [148, 97, 11, 2], [148, 97, 11, 2],
    [104, 151, 2, 11], [104, 151, 2, 11], [86, 153, 1, 12], [86, 153, 1, 12], [70, 154, 0, 13], [155, 59, 14, 0], [156, 77, 13, 1],
    [156, 77, 13, 1], [158, 97, 12, 2], [158, 97, 12, 2], [104, 161, 2, 12], [104, 161, 2, 12], [86, 163, 1, 13], [86, 163, 1, 13],
    [70, 164, 0, 14], [165, 59, 15, 0], [166, 77, 14, 1], [166, 77, 14, 1], [168, 97, 13, 2], [168, 97, 13, 2], [104, 171, 2, 13],
    [104, 171, 2, 13], [86, 173, 1, 14], [86, 173, 1, 14], [70, 174, 0, 15], [175, 59, 16, 0], [176, 77, 15, 1], [176, 77, 15, 1],
    [178, 97, 14, 2], [178, 97, 14, 2], [104, 181, 2, 14], [104, 181, 2, 14], [86, 183, 1, 15], [86, 183, 1, 15], [70, 184, 0, 16],
    [185, 59, 17, 0], [186, 77, 16, 1], [186, 77, 16, 1], [74, 97, 15, 2], [74, 97, 15, 2], [104, 89, 2, 15], [104, 89, 2, 15],
    [86, 187, 1, 16], [86, 187, 1, 16], [70, 188, 0, 17], [189, 59, 18, 0], [190, 77, 17, 1], [86, 191, 1, 17], [70, 192, 0, 18],
    [193, 59, 19, 0], [194, 77, 18, 1], [86, 195, 1, 18], [70, 196, 0, 19], [193, 59, 20, 0], [197, 77, 19, 1], [86, 198, 1, 19],
    [70, 196, 0, 20], [199, 77, 20, 1], [86, 200, 1, 20], [201, 77, 21, 1], [86, 202, 1, 21], [203, 77, 22, 1], [86, 204, 1, 22],
    [205, 77, 23, 1], [86, 206, 1, 23], [207, 77, 24, 1], [86, 208, 1, 24], [209, 77, 25, 1], [86, 210, 1, 25], [211, 77, 26, 1],
    [86, 212, 1, 26], [213, 77, 27, 1], [86, 214, 1, 27], [215, 77, 28, 1], [86, 216, 1, 28], [217, 77, 29, 1], [86, 218, 1, 29],
    [219, 77, 30, 1], [86, 220, 1, 30], [221, 77, 31, 1], [86, 222, 1, 31], [223, 77, 32, 1], [86, 224, 1, 32], [225, 77, 33, 1],
    [86, 226, 1, 33], [227, 77, 34, 1], [86, 228, 1, 34], [229, 77, 35, 1], [86, 230, 1, 35], [231, 77, 36, 1], [86, 232, 1, 36],
    [233, 77, 37, 1], [86, 234, 1, 37], [235, 77, 38, 1], [86, 236, 1, 38], [237, 77, 39, 1], [86, 238, 1, 39], [239, 77, 40, 1],
    [86, 240, 1, 40], [241, 77, 41, 1], [86, 242, 1, 41], [243, 77, 42, 1], [86, 244, 1, 42], [245, 77, 43, 1], [86, 246, 1, 43],
    [247, 77, 44, 1], [86, 248, 1, 44], [249, 77, 45, 1], [86, 250, 1, 45], [251, 77, 46, 1], [86, 252, 1, 46], [253, 77, 47, 1],
    [86, 254, 1, 47], [253, 77, 48, 1], [86, 254, 1, 48], [0, 0, 0, 0],
];

/// What the models share: probabilities of 12 bits as logarithms of odds, and back.
struct Tables {
    squash: [u16; 4096],
    stretch: Vec<i16>,
    /// How fast a counter learns, by how many times it did.
    learn: [i32; 1024],
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| Tables {
    squash: std::array::from_fn(|i| match i {
        0..1376 => 0,
        2720.. => 32767,
        _ => (32768.0 / (1.0 + ((i as f64 - 2048.0) * (-1.0 / 64.0)).exp())) as u16,
    }),
    stretch: (0..32768)
        .map(|i| {
            let i = i as f64;
            ((((i + 0.5) / (32767.5 - i)).ln() * 64.0 + 0.5 + 100_000.0) as i32 - 100_000) as i16
        })
        .collect(),
    learn: std::array::from_fn(|i| (1 << 17) / (i as i32 * 2 + 3) * 2),
});

impl Tables {
    fn squash(&self, x: i32) -> i32 {
        self.squash[(x + 2048).clamp(0, 4095) as usize] as i32
    }

    fn stretch(&self, x: u32) -> i32 {
        self.stretch[x as usize & 32767] as i32
    }
}

/// The chance of a 1 after a bit history, in 23 bits.
fn first_chance(state: usize) -> u32 {
    let [_, _, zeros, ones] = STATES[state].map(u32::from);
    ((ones * 2 + 1) << 22) / (zeros + ones + 1)
}

fn clamp2k(x: i32) -> i32 {
    x.clamp(-2048, 2047)
}

fn clamp512k(x: i32) -> i32 {
    x.clamp(-(1 << 19), (1 << 19) - 1)
}

/// Bytes of the description of each kind of model; 0 for none.
const SIZES: [usize; 10] = [0, 2, 3, 2, 3, 4, 6, 6, 3, 5];

#[derive(Default)]
struct Model {
    kind: u8,
    /// Its description, after the kind.
    p: [usize; 5],
    limit: usize,
    /// Where it is in its tables.
    at: usize,
    a: usize,
    b: usize,
    c: usize,
    cm: Vec<u32>,
    ht: Vec<u8>,
}

impl Model {
    fn new(p: &[u8], i: usize) -> io::Result<Model> {
        let mut m = Model { kind: p[0], ..Model::default() };
        for (to, from) in m.p.iter_mut().zip(&p[1..]) {
            *to = *from as usize;
        }
        let p = m.p;
        let before = |j: usize| if j < i { Ok(()) } else { Err(bad("a wrong model")) };
        match m.kind {
            2 => {
                m.cm = vec![0x8000_0000; 1 << p[0]];
                m.limit = p[1] * 4;
            }
            3 => {
                m.cm = (0..256).map(first_chance).collect();
                m.ht = vec![0; 64 << p[0]];
            }
            4 => {
                m.cm = vec![0; 1 << p[0]];
                m.ht = vec![0; 1 << p[1]];
                m.ht[0] = 1;
            }
            5 => {
                before(p[0])?;
                before(p[1])?;
            }
            6 => {
                before(p[1])?;
                before(p[2])?;
                m.c = 1 << p[0];
                m.cm = vec![32768; m.c];
            }
            7 => {
                before(p[1])?;
                if p[2] < 1 || p[2] > i - p[1] {
                    return Err(bad("a wrong model"));
                }
                m.c = 1 << p[0];
                m.cm = vec![65536 / p[2] as u32; p[2] << p[0]];
            }
            8 => {
                before(p[1])?;
                m.ht = vec![0; 64 << p[0]];
                let t = &*TABLES;
                m.cm = (0..256).flat_map(|j| [1 << 15, clamp512k(t.stretch(first_chance(j) >> 8) * 1024) as u32]).collect();
            }
            9 => {
                before(p[1])?;
                m.limit = p[3] * 4;
                let t = &*TABLES;
                let row: Vec<u32> = (0..32).map(|j| (t.squash(j * 64 - 992) as u32) << 17 | p[2] as u32).collect();
                m.cm = row.repeat(1 << p[0]);
            }
            _ => {}
        }
        Ok(m)
    }

    /// Its memory, by its description.
    fn memory(p: &[u8]) -> u64 {
        let size = 1u64 << p[1].min(40);
        match p[0] {
            2 => 4 * size,
            3 | 8 => 64 * size,
            4 => 4 * size + (1 << p[2].min(40)),
            6 => 4 * size,
            7 => 4 * size * p[3] as u64,
            9 => 128 * size,
            _ => 0,
        }
    }

    /// The row of a bit history: one of three places, the least used of them emptied if it is in none.
    fn find(&self, context: u32) -> (usize, Option<u8>) {
        let bits = self.p[0] + 2;
        let check = (context as u64 >> bits) as u8;
        let first = context.wrapping_mul(16) as usize & (self.ht.len() - 16);
        let places = [first, first ^ 16, first ^ 32];
        if let Some(&p) = places.iter().find(|&&p| self.ht[p] == check) {
            return (p, None);
        }
        let used = places.map(|p| self.ht[p + 1]);
        let i = if used[0] <= used[1] && used[0] <= used[2] {
            0
        } else if used[1] < used[2] {
            1
        } else {
            2
        };
        (places[i], Some(check))
    }

    fn row(&mut self, context: u32) {
        let (at, new) = self.find(context);
        if let Some(check) = new {
            self.ht[at..at + 16].fill(0);
            self.ht[at] = check;
        }
        self.c = at;
    }

    fn train(&mut self, t: &Tables, y: i32) {
        let mask = self.cm.len() - 1;
        let p = &mut self.cm[self.at & mask];
        let count = (*p & 1023) as usize;
        let error = y * 32767 - (*p >> 17) as i32;
        let change = error.wrapping_mul(t.learn[count]) & -1024;
        *p = p.wrapping_add(change as u32).wrapping_add((count < self.limit) as u32);
    }
}

/// The models of a block, and what each says of the next bit.
struct Predictor {
    models: Vec<Model>,
    contexts: Machine,
    /// The bits of this byte, after a 1.
    c8: u32,
    /// The same, as the place in the row of a bit history.
    nibble: usize,
    p: [i32; 256],
    h: [u32; 256],
}

impl Predictor {
    fn predict(&mut self, t: &Tables) -> i32 {
        let (p, c8) = (&mut self.p, self.c8);
        for (i, m) in self.models.iter_mut().enumerate() {
            let h = self.h[i];
            let q = m.p;
            p[i] = match m.kind {
                1 => (q[0] as i32 - 128) * 4,
                2 => {
                    m.at = h as usize ^ self.nibble;
                    t.stretch(m.cm[m.at & (m.cm.len() - 1)] >> 17)
                }
                3 | 8 => {
                    if c8 == 1 || c8 & 0xF0 == 16 {
                        m.row(h.wrapping_add(16 * c8));
                    }
                    m.at = m.ht[m.c + (self.nibble & 15)] as usize;
                    if m.kind == 3 {
                        t.stretch(m.cm[m.at] >> 8)
                    } else {
                        let w = [m.cm[m.at * 2] as i32, m.cm[m.at * 2 + 1] as i32];
                        clamp2k((w[0].wrapping_mul(p[q[1]]).wrapping_add(w[1].wrapping_mul(64))) >> 16)
                    }
                }
                4 if m.a == 0 => 0,
                4 => {
                    let mask = m.ht.len() - 1;
                    m.c = (m.ht[m.limit.wrapping_sub(m.b) & mask] >> (7 - m.at)) as usize & 1;
                    let sure = 2048 / m.a as i32;
                    t.stretch((if m.c == 1 { -sure } else { sure }) as u32 & 32767)
                }
                5 => (p[q[0]] * q[2] as i32 + p[q[1]] * (256 - q[2] as i32)) >> 8,
                6 => {
                    m.at = h.wrapping_add(c8 & q[4] as u32) as usize & (m.c - 1);
                    let w = m.cm[m.at] as i32;
                    (w * p[q[1]] + (65536 - w) * p[q[2]]) >> 16
                }
                7 => {
                    m.at = (h.wrapping_add(c8 & q[4] as u32) as usize & (m.c - 1)) * q[2];
                    let weights = &m.cm[m.at..m.at + q[2]];
                    let sum = weights.iter().zip(&p[q[1]..]).fold(0i32, |s, (&w, &p)| s.wrapping_add((w as i32 >> 8).wrapping_mul(p)));
                    clamp2k(sum >> 8)
                }
                _ => {
                    m.at = h.wrapping_add(c8) as usize * 32;
                    let x = (p[q[1]] + 992).clamp(0, 1983);
                    let (w, j) = (x as u32 & 63, x as usize >> 6);
                    m.at += j;
                    let mask = m.cm.len() - 1;
                    let v = (m.cm[m.at & mask] >> 10) * (64 - w) + (m.cm[(m.at + 1) & mask] >> 10) * w;
                    m.at += w as usize >> 5;
                    t.stretch(v >> 13)
                }
            };
        }
        t.squash(p[self.models.len() - 1])
    }

    fn update(&mut self, t: &Tables, y: u32) -> io::Result<()> {
        let bit = y as i32;
        let p = &self.p;
        for (i, m) in self.models.iter_mut().enumerate() {
            let q = m.p;
            match m.kind {
                2 | 9 => m.train(t, bit),
                3 => {
                    let state = &mut m.ht[m.c + (self.nibble & 15)];
                    *state = STATES[*state as usize][y as usize];
                    let p = &mut m.cm[m.at];
                    *p = p.wrapping_add(((bit * 32767 - (*p >> 8) as i32) >> 2) as u32);
                }
                4 => {
                    let mask = m.ht.len() - 1;
                    if m.c != y as usize {
                        m.a = 0;
                    }
                    let now = &mut m.ht[m.limit];
                    *now = *now << 1 | y as u8;
                    m.at += 1;
                    if m.at == 8 {
                        m.at = 0;
                        m.limit = (m.limit + 1) & mask;
                        let place = self.h[i] as usize & (m.cm.len() - 1);
                        if m.a == 0 {
                            m.b = m.limit.wrapping_sub(m.cm[place] as usize);
                            if m.b & mask != 0 {
                                let byte = |back: usize| m.ht[m.limit.wrapping_sub(back) & mask];
                                while m.a < 255 && byte(m.a + 1) == byte(m.a.wrapping_add(m.b).wrapping_add(1)) {
                                    m.a += 1;
                                }
                            }
                        } else {
                            m.a += (m.a < 255) as usize;
                        }
                        m.cm[place] = m.limit as u32;
                    }
                }
                6 => {
                    let err = ((bit * 32767 - t.squash(p[i])) * q[3] as i32) >> 5;
                    let w = m.cm[m.at] as i32 + ((err * (p[q[1]] - p[q[2]]) + (1 << 12)) >> 13);
                    m.cm[m.at] = w.clamp(0, 65535) as u32;
                }
                7 => {
                    let err = ((bit * 32767 - t.squash(p[i])) * q[3] as i32) >> 4;
                    for (w, p) in m.cm[m.at..m.at + q[2]].iter_mut().zip(&p[q[1]..]) {
                        *w = clamp512k((*w as i32).wrapping_add(err.wrapping_mul(*p).wrapping_add(1 << 12) >> 13)) as u32;
                    }
                }
                8 => {
                    let err = bit * 32767 - t.squash(p[i]);
                    let w = &mut m.cm[m.at * 2..m.at * 2 + 2];
                    w[0] = clamp512k((w[0] as i32).wrapping_add((err * p[q[1]] + (1 << 12)) >> 13)) as u32;
                    w[1] = clamp512k((w[1] as i32).wrapping_add((err + 16) >> 5)) as u32;
                    m.ht[m.c + (self.nibble & 15)] = STATES[m.at][y as usize];
                }
                _ => {}
            }
        }
        self.c8 = self.c8 << 1 | y;
        if self.c8 >= 256 {
            self.contexts.run(self.c8 - 256, &mut Vec::new())?;
            self.nibble = 1;
            self.c8 = 1;
            let h = &self.contexts.h;
            for (i, to) in self.h.iter_mut().enumerate().take(self.models.len()) {
                *to = h[i & (h.len() - 1)];
            }
        } else if (16..32).contains(&self.c8) {
            self.nibble = (self.nibble & 15) << 5 | (y as usize) << 4 | 1;
        } else {
            self.nibble = self.nibble & 0x1F0 | (self.nibble << 1 | y as usize) & 15;
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ blocks

/// What comes out of the models, on its way out.
enum After {
    /// Not known yet: the first bytes say it.
    Start(Vec<u8>),
    Pass,
    Program(Box<Machine>),
}

/// The machine of a block, made when the first of its data is read.
struct Running {
    models: Option<Box<Predictor>>,
    low: u32,
    high: u32,
    now: u32,
    after: After,
}

/// A block: files (or pieces of them) compressed together.
pub struct Block {
    /// Sizes of the memories of both programs: of the contexts, and of what comes after.
    bits: [u8; 4],
    models: Vec<Vec<u8>>,
    code: Vec<u8>,
    running: Option<Running>,
    /// Between one segment and the next.
    ended: bool,
    out: Vec<u8>,
    at: usize,
    sum: Sha1,
}

impl Block {
    /// The next block of an archive, wherever it starts.
    pub fn find<R: Read>(r: &mut Input<R>) -> io::Result<Option<Block>> {
        // Rolling hashes of the 16 bytes that mark one. They start as after the first 13, which the
        // first block may lack.
        let mut h = [0x3D49_B113u32, 0x29EB_7F93, 0x2614_BE13, 0x3828_EB13];
        while h != [0xB16B_88F1, 0xFF53_76F1, 0x72AC_5BF1, 0x2F90_9AF1] {
            let Some(b) = r.next()? else { return Ok(None) };
            for (h, by) in h.iter_mut().zip([12, 20, 28, 44]) {
                *h = h.wrapping_mul(by).wrapping_add(b as u32);
            }
        }
        if !matches!(r.get()?, 1 | 2) || r.get()? != 1 {
            return Err(bad("an unknown version of ZPAQ"));
        }
        let size = r.get()? as usize | (r.get()? as usize) << 8;
        let mut head = Vec::with_capacity(size);
        for _ in 0..size {
            head.push(r.get()?);
        }
        let short = || bad("a damaged block");
        let bits = *head.first_chunk::<4>().ok_or_else(short)?;
        let (mut at, mut models) = (5, Vec::new());
        for _ in 0..*head.get(4).ok_or_else(short)? {
            let kind = *head.get(at).ok_or_else(short)?;
            let n = SIZES.get(kind as usize).copied().filter(|n| *n > 0).ok_or_else(|| bad("a wrong model"))?;
            models.push(head.get(at..at + n).ok_or_else(short)?.to_vec());
            at += n;
        }
        if head.get(at) != Some(&0) || head.len() < at + 2 || head.last() != Some(&0) {
            return Err(short());
        }
        let code = head[at + 1..head.len() - 1].to_vec();
        let b = Block { bits, models, code, running: None, ended: true, out: Vec::new(), at: 0, sum: Sha1::new() };
        Ok(Some(b))
    }

    /// The memory it needs.
    pub fn memory(&self) -> u64 {
        let [hh, hm, ph, pm] = self.bits.map(|b| 1u64 << b.min(40));
        4 * hh + hm + 4 * ph + pm + self.models.iter().map(|m| Model::memory(m)).sum::<u64>()
    }

    /// The next segment: its name and its comment. None at the end of the block.
    pub fn segment<R: Read>(&mut self, r: &mut Input<R>) -> io::Result<Option<(Vec<u8>, Vec<u8>)>> {
        match r.get()? {
            1 => {}
            255 => return Ok(None),
            _ => return Err(bad("a damaged block")),
        }
        let (name, comment) = (r.text()?, r.text()?);
        if r.get()? != 0 {
            return Err(bad("a damaged block"));
        }
        self.ended = false;
        self.sum = Sha1::new();
        Ok(Some((name, comment)))
    }

    fn start(&mut self) -> io::Result<()> {
        if self.memory() > LARGEST {
            return Err(io::Error::new(io::ErrorKind::OutOfMemory, "a block that needs too much memory"));
        }
        let mut models = None;
        let mut high = 0;
        if !self.models.is_empty() {
            let made = self.models.iter().enumerate().map(|(i, p)| Model::new(p, i)).collect::<io::Result<_>>()?;
            let contexts = Machine::new(self.code.clone(), self.bits[0], self.bits[1]);
            models = Some(Box::new(Predictor { models: made, contexts, c8: 1, nibble: 1, p: [0; 256], h: [0; 256] }));
            high = u32::MAX;
        }
        self.running = Some(Running { low: models.is_some() as u32, high, now: 0, models, after: After::Start(Vec::new()) });
        Ok(())
    }

    /// Decodes some more; false at the end of the segment.
    fn more<R: Read>(&mut self, r: &mut Input<R>) -> io::Result<bool> {
        if self.running.is_none() {
            self.start()?;
        }
        let Some(run) = &mut self.running else { return Ok(false) };
        // Bytes as they are, many at a time.
        if run.models.is_none() && matches!(run.after, After::Pass) && run.now > 1 {
            if r.at == r.buf.len() && !r.fill()? {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let n = (run.now as usize).min(r.buf.len() - r.at);
            self.out.extend_from_slice(&r.buf[r.at..r.at + n]);
            r.at += n;
            run.now -= n as u32;
            return Ok(true);
        }
        for _ in 0..4096 {
            let c = run.byte(r)?;
            run.write(c, &self.bits, &mut self.out)?;
            if c.is_none() {
                return Ok(false);
            }
            if !self.out.is_empty() {
                // Enough at a time.
                if self.out.len() > 32 << 10 {
                    break;
                }
            }
        }
        Ok(true)
    }

    /// The contents of the segment; 0 at its end.
    pub fn read<R: Read>(&mut self, r: &mut Input<R>, buf: &mut [u8]) -> io::Result<usize> {
        while self.at == self.out.len() && !buf.is_empty() {
            if self.ended {
                return Ok(0);
            }
            self.at = 0;
            self.out.clear();
            self.ended = !self.more(r)?;
            self.sum.update(&self.out);
        }
        let n = buf.len().min(self.out.len() - self.at);
        buf[..n].copy_from_slice(&self.out[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }

    /// The end of a segment read whole: its checksum, if it has one, must be right.
    pub fn check<R: Read>(&mut self, r: &mut Input<R>) -> io::Result<()> {
        let sum = std::mem::take(&mut self.sum).finalize();
        match end(r, None)? {
            Some(s) if s[..] != sum[..] => Err(bad("a wrong checksum")),
            _ => Ok(()),
        }
    }

    /// Goes past a segment without decoding it: nothing more can be read of the block. Its checksum.
    pub fn pass<R: Read>(&mut self, r: &mut Input<R>) -> io::Result<Option<[u8; 20]>> {
        let after = if self.models.is_empty() {
            let mut left = u32::from_be_bytes([r.get()?, r.get()?, r.get()?, r.get()?]);
            while left > 0 {
                while left > 0 {
                    if r.at == r.buf.len() && !r.fill()? {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    let n = (left as usize).min(r.buf.len() - r.at);
                    r.at += n;
                    left -= n as u32;
                }
                left = u32::from_be_bytes([r.get()?, r.get()?, r.get()?, r.get()?]);
            }
            r.get()?
        } else {
            let mut last = 0;
            while last == 0 {
                last = r.get()? as u32;
            }
            while last != 0 {
                last = last << 8 | r.get()? as u32;
            }
            loop {
                match r.get()? {
                    0 => {}
                    b => break b,
                }
            }
        };
        self.ended = true;
        end(r, Some(after))
    }
}

/// The mark of the end of a segment, and the checksum it may have.
fn end<R: Read>(r: &mut Input<R>, mark: Option<u8>) -> io::Result<Option<[u8; 20]>> {
    match mark.map_or_else(|| r.get(), Ok)? {
        254 => Ok(None),
        253 => {
            let mut s = [0; 20];
            for b in &mut s {
                *b = r.get()?;
            }
            Ok(Some(s))
        }
        _ => Err(bad("a damaged segment")),
    }
}

impl Running {
    fn word<R: Read>(&mut self, r: &mut Input<R>) -> io::Result<()> {
        for _ in 0..4 {
            self.now = self.now << 8 | r.get()? as u32;
        }
        Ok(())
    }

    /// The next bit, a 1 with a chance of `p` in 65536.
    fn bit<R: Read>(&mut self, r: &mut Input<R>, p: u32) -> io::Result<u32> {
        if self.now < self.low || self.now > self.high {
            return Err(bad("damaged data"));
        }
        let mid = self.low + (((self.high - self.low) as u64 * p as u64) >> 16) as u32;
        let y = self.now <= mid;
        if y {
            self.high = mid;
        } else {
            self.low = mid + 1;
        }
        while (self.high ^ self.low) < 0x100_0000 {
            self.high = self.high << 8 | 255;
            self.low <<= 8;
            self.low += (self.low == 0) as u32;
            self.now = self.now << 8 | r.get()? as u32;
        }
        Ok(y as u32)
    }

    /// The next byte out of the models; none at the end of the segment.
    fn byte<R: Read>(&mut self, r: &mut Input<R>) -> io::Result<Option<u8>> {
        if self.now == 0 {
            self.word(r)?;
            if self.now == 0 && self.models.is_none() {
                return Ok(None);
            }
        }
        let Some(mut models) = self.models.take() else {
            self.now -= 1;
            return r.get().map(Some);
        };
        let t = &*TABLES;
        let mut decode = || {
            if self.bit(r, 0)? == 1 {
                return if self.now == 0 { Ok(None) } else { Err(bad("damaged data")) };
            }
            let mut c = 1;
            while c < 256 {
                let p = models.predict(t) as u32 * 2 + 1;
                let y = self.bit(r, p)?;
                c = c << 1 | y;
                models.update(t, y)?;
            }
            Ok(Some(c as u8))
        };
        let c = decode();
        self.models = Some(models);
        c
    }

    /// Passes a byte (or the end) on, through the program that came before the data, if there is one.
    fn write(&mut self, c: Option<u8>, bits: &[u8; 4], out: &mut Vec<u8>) -> io::Result<()> {
        match &mut self.after {
            After::Pass => out.extend(c),
            After::Program(m) => m.run(c.map_or(u32::MAX, u32::from), out)?,
            After::Start(head) => {
                head.push(c.ok_or_else(|| bad("a segment with no start"))?);
                match head[..] {
                    [0] => self.after = After::Pass,
                    [1] | [1, _] => {}
                    [1, a, b, ..] => {
                        let size = a as usize | (b as usize) << 8;
                        if size == 0 {
                            return Err(bad("an empty program"));
                        }
                        if head.len() == size + 3 {
                            self.after = After::Program(Box::new(Machine::new(head.split_off(3), bits[2], bits[3])));
                        }
                    }
                    _ => return Err(bad("an unknown kind of data")),
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sums that libzpaq checks its own tables with.
    #[test]
    fn tables() {
        let t = &*TABLES;
        let stretch = (0..32768u32).rev().fold(0u32, |s, i| s.wrapping_mul(3).wrapping_add(t.stretch(i) as u32));
        let squash = (0..4096).rev().fold(0u32, |s, i| s.wrapping_mul(3).wrapping_add(t.squash(i - 2048) as u32));
        assert_eq!((stretch, squash), (3_887_533_746, 2_278_286_169));
    }
}
