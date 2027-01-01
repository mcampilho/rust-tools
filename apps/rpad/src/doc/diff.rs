//! Which lines of a text are not in another version of it. Exact after any undo, as it compares the texts.
//!
//! The equal start and end are skipped (nearly everything, while editing); what is left is split at the lines that
//! occur once on each side, and each part is compared with Myers' algorithm, up to a number of differences.

use ropey::{Rope, RopeSlice};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// Lines added or changed, as sorted ranges.
    pub lines: Vec<(usize, usize)>,
    /// Lines above which others were removed (the line count, when they were the last ones).
    pub removed: Vec<usize>,
}

impl Changes {
    pub fn has(&self, line: usize) -> bool {
        let i = self.lines.partition_point(|r| r.1 <= line);
        self.lines.get(i).is_some_and(|r| r.0 <= line)
    }

    pub fn removed_at(&self, line: usize) -> bool {
        self.removed.binary_search(&line).is_ok()
    }
}

/// Differences looked for in one part before it is compared line by line, or taken as all changed.
const MAX_STEPS: usize = 300;

/// Old lines `.0` became new lines `.1`.
type Hunk = ((usize, usize), (usize, usize));

pub fn changes(old: &Rope, new: &Rope) -> Changes {
    let (lo, ln) = (old.len_bytes(), new.len_bytes());
    let start = common(old.chunks(), new.chunks(), false).min(lo).min(ln);
    if start == lo && start == ln {
        return Changes::default();
    }
    let end = common(old.chunks_at_byte(lo).0.reversed(), new.chunks_at_byte(ln).0.reversed(), true).min(lo.min(ln) - start);
    // Whole lines in the equal start, and after the first line break of the equal end.
    let top = old.byte_to_line(start).min(new.byte_to_line(start));
    let below = |r: &Rope| r.len_lines() - 1 - r.byte_to_line(r.len_bytes() - end);
    let bottom = below(old).min(below(new));
    let (eo, en) = ((old.len_lines() - bottom).max(top), (new.len_lines() - bottom).max(top));
    let (a, b) = (hashes(old, top, eo), hashes(new, top, en));
    let mut hunks = Vec::new();
    compare(&a, &b, (0, a.len()), (0, b.len()), &mut hunks);
    let mut out = Changes::default();
    for (_, (x, y)) in hunks {
        if x == y {
            out.removed.push(top + x);
        } else if let Some(last) = out.lines.last_mut().filter(|l| l.1 == top + x) {
            last.1 = top + y;
        } else {
            out.lines.push((top + x, top + y));
        }
    }
    out.removed.dedup();
    out
}

/// Equal bytes at the start of two lists of pieces (at the end, `back`, with the pieces in reverse).
fn common<'a>(mut a: impl Iterator<Item = &'a str>, mut b: impl Iterator<Item = &'a str>, back: bool) -> usize {
    let (mut x, mut y): (&[u8], &[u8]) = (&[], &[]);
    let mut n = 0;
    loop {
        while x.is_empty() {
            let Some(s) = a.next() else { return n };
            x = s.as_bytes();
        }
        while y.is_empty() {
            let Some(s) = b.next() else { return n };
            y = s.as_bytes();
        }
        let m = x.len().min(y.len());
        let (p, q) = if back { (&x[x.len() - m..], &y[y.len() - m..]) } else { (&x[..m], &y[..m]) };
        if p != q {
            let same = |(c, d): &(&u8, &u8)| c == d;
            return n + if back {
                p.iter().rev().zip(q.iter().rev()).take_while(same).count()
            } else {
                p.iter().zip(q).take_while(same).count()
            };
        }
        n += m;
        (x, y) = if back { (&x[..x.len() - m], &y[..y.len() - m]) } else { (&x[m..], &y[m..]) };
    }
}

fn hashes(r: &Rope, from: usize, to: usize) -> Vec<u64> {
    let last = r.len_lines();
    (from..to)
        .map(|l| {
            let s: RopeSlice = r.line(l);
            // The line break is not part of the line.
            let s = if l + 1 < last { s.slice(..s.len_chars() - 1) } else { s };
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for c in s.bytes() {
                c.hash(&mut h);
            }
            h.finish()
        })
        .collect()
}

fn compare(a: &[u64], b: &[u64], (mut a0, mut a1): (usize, usize), (mut b0, mut b1): (usize, usize), out: &mut Vec<Hunk>) {
    while a0 < a1 && b0 < b1 && a[a0] == b[b0] {
        (a0, b0) = (a0 + 1, b0 + 1);
    }
    while a0 < a1 && b0 < b1 && a[a1 - 1] == b[b1 - 1] {
        (a1, b1) = (a1 - 1, b1 - 1);
    }
    if a0 == a1 || b0 == b1 {
        if a0 < a1 || b0 < b1 {
            out.push(((a0, a1), (b0, b1)));
        }
        return;
    }
    let mut pairs = anchors(a, b, (a0, a1), (b0, b1));
    if !pairs.is_empty() {
        pairs.push((a1, b1));
        let (mut x, mut y) = (a0, b0);
        for (i, j) in pairs {
            compare(a, b, (x, i), (y, j), out);
            // The anchors themselves are equal.
            (x, y) = (i + 1, j + 1);
        }
        return;
    }
    let (p, q) = (&a[a0..a1], &b[b0..b1]);
    let equal = myers(p, q).unwrap_or_else(|| {
        if p.len() == q.len() {
            (0..p.len()).filter(|&i| p[i] == q[i]).map(|i| (i, i)).collect()
        } else {
            Vec::new()
        }
    });
    let (mut x, mut y) = (0, 0);
    for (i, j) in equal.into_iter().chain([(p.len(), q.len())]) {
        if x < i || y < j {
            out.push(((a0 + x, a0 + i), (b0 + y, b0 + j)));
        }
        (x, y) = (i + 1, j + 1);
    }
}

/// The lines that occur once on each side, as many as come in the same order on both.
fn anchors(a: &[u64], b: &[u64], (a0, a1): (usize, usize), (b0, b1): (usize, usize)) -> Vec<(usize, usize)> {
    // Line → times in a, times in b, where in a.
    let mut seen: HashMap<u64, (u32, u32, usize)> = HashMap::new();
    for (i, h) in a[a0..a1].iter().enumerate() {
        let e = seen.entry(*h).or_default();
        (e.0, e.2) = (e.0 + 1, a0 + i);
    }
    for h in &b[b0..b1] {
        if let Some(e) = seen.get_mut(h) {
            e.1 += 1;
        }
    }
    let both: Vec<(usize, usize)> = (b0..b1).filter_map(|j| seen.get(&b[j]).filter(|e| e.0 == 1 && e.1 == 1).map(|e| (e.2, j))).collect();
    // The longest run that grows in a too.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = Vec::with_capacity(both.len());
    for (k, p) in both.iter().enumerate() {
        let at = ends.partition_point(|&e| both[e].0 < p.0);
        before.push(at.checked_sub(1).map(|i| ends[i]));
        if at == ends.len() {
            ends.push(k);
        } else {
            ends[at] = k;
        }
    }
    let mut out = Vec::with_capacity(ends.len());
    let mut k = ends.last().copied();
    while let Some(i) = k {
        out.push(both[i]);
        k = before[i];
    }
    out.reverse();
    out
}

/// Myers' shortest edit script: the pairs of equal lines. None after too many differences.
fn myers(a: &[u64], b: &[u64]) -> Option<Vec<(usize, usize)>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = ((n + m) as usize).min(MAX_STEPS) as isize;
    let at = |k: isize| (k + max + 1) as usize;
    let mut v = vec![0isize; 2 * max as usize + 3];
    let mut trace: Vec<Vec<isize>> = Vec::new();
    for d in 0..=max {
        trace.push(v[at(-d - 1)..=at(d + 1)].to_vec());
        for k in (-d..=d).step_by(2) {
            let mut x = if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) { v[at(k + 1)] } else { v[at(k - 1)] + 1 };
            while x < n && x - k < m && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            v[at(k)] = x;
            if x >= n && x - k >= m {
                return Some(walk_back(&trace, n, m));
            }
        }
    }
    None
}

fn walk_back(trace: &[Vec<isize>], n: isize, m: isize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let (mut x, mut y) = (n, m);
    for (d, v) in trace.iter().enumerate().rev() {
        let d = d as isize;
        let get = |k: isize| v[(k + d + 1) as usize];
        let k = x - y;
        let from = if k == -d || (k != d && get(k - 1) < get(k + 1)) { k + 1 } else { k - 1 };
        let (px, py) = if d == 0 { (0, 0) } else { (get(from), get(from) - from) };
        while x > px && y > py {
            (x, y) = (x - 1, y - 1);
            out.push((x as usize, y as usize));
        }
        (x, y) = (px, py);
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diff(a: &str, b: &str) -> (Vec<(usize, usize)>, Vec<usize>) {
        let c = changes(&Rope::from_str(a), &Rope::from_str(b));
        (c.lines, c.removed)
    }

    #[test]
    fn changed_added_and_removed_lines() {
        assert_eq!(diff("a\nb\nc\n", "a\nb\nc\n"), (vec![], vec![]));
        assert_eq!(diff("a\nb\nc\n", "a\nX\nc\n"), (vec![(1, 2)], vec![]));
        assert_eq!(diff("a\nb\nc\n", "a\nX\nb\nc\n"), (vec![(1, 2)], vec![]));
        assert_eq!(diff("a\nb\nc\n", "a\nc\n"), (vec![], vec![1]));
        assert_eq!(diff("a\nb\nc", "a\nb"), (vec![], vec![2]));
        assert_eq!(diff("a\nb", "a\nb\n"), (vec![(2, 3)], vec![]), "the last line itself did not change");
        assert_eq!(diff("", "x\ny"), (vec![(0, 2)], vec![]));
        assert_eq!(diff("héllo\nb", "hèllo\nb"), (vec![(0, 1)], vec![]));
        // Apart, and among repeated lines.
        assert_eq!(diff("{\n}\n{\n}\nz\n", "{\nq\n}\n{\n}\nw\n"), (vec![(1, 2), (5, 6)], vec![]));
    }

    /// The equal lines left on both sides must be the same text, whatever was edited.
    #[test]
    fn what_is_not_marked_is_in_the_old_text() {
        let mut seed = 7u64;
        let mut rnd = |n: usize| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for round in 0..300 {
            let kinds = [3, 10, 1000][round % 3];
            let old: Vec<String> = (0..rnd(60)).map(|_| format!("line {}", rnd(kinds))).collect();
            let mut new = old.clone();
            let edits = rnd(12);
            for _ in 0..edits {
                let at = rnd(new.len() + 1);
                match rnd(3) {
                    0 => new.insert(at, format!("line {}", rnd(kinds))),
                    1 if at < new.len() => drop(new.remove(at)),
                    _ if at < new.len() => new[at] = "other".into(),
                    _ => {}
                }
            }
            let c = changes(&Rope::from_str(&old.join("\n")), &Rope::from_str(&new.join("\n")));
            let text = new.join("\n");
            let new: Vec<&str> = text.split('\n').collect();
            let marked = c.lines.iter().map(|r| r.1 - r.0).sum::<usize>();
            assert!(marked <= edits.max(1), "{marked} marked after {edits} edits");
            // The unmarked lines are found in the old text in the same order.
            let old_text = old.join("\n");
            let mut it = old_text.split('\n');
            for (i, l) in new.iter().enumerate().filter(|(i, _)| !c.has(*i)) {
                assert!(it.any(|o| o == *l), "line {i} {l:?}");
            }
        }
    }

    #[test]
    fn many_changes_stay_apart() {
        let old: Vec<String> = (0..20_000).map(|i| format!("row {}", i % 50)).collect();
        let mut new = old.clone();
        for i in (0..20_000).step_by(10) {
            new[i] = "changed".into();
        }
        let t = std::time::Instant::now();
        let c = changes(&Rope::from_str(&old.join("\n")), &Rope::from_str(&new.join("\n")));
        assert_eq!(c.lines.len(), 2000);
        assert!(t.elapsed().as_millis() < 2000, "{:?}", t.elapsed());
    }
}
