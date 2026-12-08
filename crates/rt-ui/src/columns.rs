//! Columns of a list that the user widens or narrows with the mouse: the
//! line between two headers is dragged, and a double click on it puts the
//! column back to its own width. The widths chosen are kept by the app in its
//! settings ([`Widths::to_text`], [`Widths::parse`]), without the scale.
//!
//! The apps lay out their columns themselves; one of them (the name, most
//! often) is elastic and takes what the others leave. The line dragged
//! resizes the column on the far side of the elastic one, so the line follows
//! the pointer whether the fixed columns are at the left or at the right of it.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// The widths the user gave columns, by the column's key, unscaled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Widths(BTreeMap<String, f32>);

impl Widths {
    /// The width of `key`, unscaled: the user's, or `default`.
    pub fn or(&self, key: &str, default: f32) -> f32 {
        self.0.get(key).copied().unwrap_or(default)
    }

    pub fn get(&self, key: &str) -> Option<f32> {
        self.0.get(key).copied()
    }

    pub fn set(&mut self, key: &str, unscaled: f32) {
        self.0.insert(key.to_string(), unscaled.round());
    }

    /// Back to the column's own width.
    pub fn reset(&mut self, key: &str) {
        self.0.remove(key);
    }

    /// Takes `other`'s widths whose keys start with `prefix`, in place of
    /// those this has: one page's columns into the settings of a window with
    /// several pages.
    pub fn take_from(&mut self, other: &Widths, prefix: &str) {
        self.0.retain(|k, _| !k.starts_with(prefix));
        self.0.extend(other.0.iter().filter(|(k, _)| k.starts_with(prefix)).map(|(k, w)| (k.clone(), *w)));
    }

    /// `name:120,size:90`: what the settings keep.
    pub fn to_text(&self) -> String {
        self.0.iter().map(|(k, w)| format!("{k}:{w}")).collect::<Vec<_>>().join(",")
    }

    /// Reads [`Widths::to_text`]; what cannot be read is left out.
    pub fn parse(text: &str) -> Widths {
        let mut w = Widths::default();
        for part in text.split(',') {
            if let Some((k, v)) = part.split_once(':') {
                if let Ok(v) = v.trim().parse::<f32>() {
                    if v.is_finite() && v > 0.0 && !k.trim().is_empty() {
                        w.set(k.trim(), v.min(4000.0));
                    }
                }
            }
        }
        w
    }
}

/// A column as it is laid out now (scaled): its key, where it is, and the
/// least it may be. The elastic column's `min` is what it keeps when another
/// column grows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub key: &'static str,
    pub x: f32,
    pub w: f32,
    pub elastic: bool,
    pub min: f32,
}

impl Span {
    pub fn new(key: &'static str, x: f32, w: f32, min: f32) -> Span {
        Span { key, x, w, elastic: false, min }
    }

    pub fn elastic(key: &'static str, x: f32, w: f32, min: f32) -> Span {
        Span { key, x, w, elastic: true, min }
    }
}

/// How near the line, in unscaled pixels, the pointer takes it.
const GRIP: f32 = 4.0;
/// Two presses on the same line within this are a double click.
const DOUBLE: Duration = Duration::from_millis(450);

/// The line under `x` (the columns shown, left to right, without hidden
/// ones): the index of the column it resizes, and whether that column grows
/// when the line goes right.
pub fn grip_at(cols: &[Span], x: f32, s: f32) -> Option<(usize, bool)> {
    let elastic = cols.iter().position(|c| c.elastic);
    let shown: Vec<usize> = (0..cols.len()).filter(|&i| cols[i].w > 0.0).collect();
    for pair in shown.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let line = cols[a].x + cols[a].w;
        if (x - line).abs() > GRIP * s {
            continue;
        }
        // The column on the far side of the elastic one; with none, the left one.
        return Some(match elastic {
            Some(e) if b <= e => (a, true),
            Some(e) if a >= e => (b, false),
            Some(_) => (if cols[a].elastic { b } else { a }, cols[b].elastic),
            None => (a, true),
        });
    }
    None
}

/// The columns at the left and right of the line under `x` (shown ones).
fn line_sides(cols: &[Span], x: f32, s: f32) -> Option<(usize, usize)> {
    let shown: Vec<usize> = (0..cols.len()).filter(|&i| cols[i].w > 0.0).collect();
    shown.windows(2).map(|p| (p[0], p[1])).find(|&(a, _)| (x - (cols[a].x + cols[a].w)).abs() <= GRIP * s)
}

/// Draws the lines between the headers of `cols` in `header`, so the user
/// sees where to drag; the one under the pointer (`over`, its x) or being
/// dragged is drawn in `strong`.
pub fn draw_lines(
    g: &mut rt_gfx::Gfx,
    header: rt_gfx::Rect,
    cols: &[Span],
    over: Option<f32>,
    s: f32,
    color: rt_gfx::Color,
    strong: rt_gfx::Color,
) {
    let shown: Vec<&Span> = cols.iter().filter(|c| c.w > 0.0).collect();
    for pair in shown.windows(2) {
        let line = (pair[0].x + pair[0].w).round();
        let hot = over.is_some_and(|x| (x - line).abs() <= GRIP * s);
        let (y, h) = if hot { (header.y, header.h - 1.0) } else { (header.y + 5.0 * s, header.h - 10.0 * s) };
        g.fill_rect(
            rt_gfx::Rect::new(line - if hot { 1.0 } else { 0.0 }, y, if hot { 2.0 } else { 1.0 }, h),
            if hot { strong } else { color },
        );
    }
}

/// A line being dragged.
#[derive(Clone, Debug)]
struct Drag {
    key: &'static str,
    grows_right: bool,
    x0: f32,
    w0: f32,
    min: f32,
    max: f32,
    /// With Shift: the column at the other side of the line, which gives or
    /// takes what this one takes or gives (its key, and the two widths
    /// together), so the other columns do not move.
    other: Option<(&'static str, f32)>,
}

/// What a press in a header did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Not on a line: the header's own click (sorting).
    No,
    /// A drag started.
    Drag,
    /// A double click: this column goes back to its own width.
    Reset(&'static str),
}

/// The drag of a line, kept by the page between the mouse's events.
#[derive(Clone, Debug, Default)]
pub struct Resizer {
    drag: Option<Drag>,
    last: Option<(&'static str, Instant)>,
}

impl Resizer {
    /// A press at `x` in a header whose columns are `cols`: the column on the
    /// far side of the elastic one is resized, and the columns between them move.
    pub fn press(&mut self, cols: &[Span], x: f32, s: f32) -> Press {
        self.press_with(cols, x, s, false)
    }

    /// As [`Resizer::press`]; with `pair` (Shift held), only the two columns
    /// at the sides of the line change, and the others stay where they are.
    /// Next to the elastic column it is the same: that one takes the change.
    pub fn press_with(&mut self, cols: &[Span], x: f32, s: f32, pair: bool) -> Press {
        let Some((i, grows_right)) = grip_at(cols, x, s) else { return Press::No };
        let c = cols[i];
        let now = Instant::now();
        if self.last.is_some_and(|(k, t)| k == c.key && now.duration_since(t) < DOUBLE) {
            self.last = None;
            self.drag = None;
            return Press::Reset(c.key);
        }
        self.last = Some((c.key, now));
        let (a, b) = line_sides(cols, x, s).unwrap_or((i, i));
        if pair && !cols[a].elastic && !cols[b].elastic && a != b {
            let (l, r) = (cols[a], cols[b]);
            self.drag = Some(Drag {
                key: l.key,
                grows_right: true,
                x0: x,
                w0: l.w,
                min: l.min.min(l.w),
                max: l.w + (r.w - r.min.min(r.w)).max(0.0),
                other: Some((r.key, l.w + r.w)),
            });
            return Press::Drag;
        }
        // It may grow as far as the elastic column can give.
        let room = cols.iter().find(|e| e.elastic).map_or(f32::INFINITY, |e| (e.w - e.min).max(0.0));
        self.drag = Some(Drag { key: c.key, grows_right, x0: x, w0: c.w, min: c.min.min(c.w), max: c.w + room, other: None });
        Press::Drag
    }

    /// The pointer moved to `x`: the columns being resized and their widths
    /// now (scaled), while a line is dragged; empty when none is.
    pub fn moved(&self, x: f32) -> Vec<(&'static str, f32)> {
        let Some(d) = self.drag.as_ref() else { return Vec::new() };
        let dx = if d.grows_right { x - d.x0 } else { d.x0 - x };
        let w = (d.w0 + dx).clamp(d.min, d.max.max(d.min)).round();
        match d.other {
            // The two together keep their width.
            Some((key, sum)) => vec![(d.key, w), (key, (sum - w).round())],
            None => vec![(d.key, w)],
        }
    }

    /// The button went up: true when a line was being dragged.
    pub fn release(&mut self) -> bool {
        self.drag.take().is_some()
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// Whether `x` is on a line (for the pointer's shape).
    pub fn over(cols: &[Span], x: f32, s: f32) -> bool {
        grip_at(cols, x, s).is_some()
    }
}

/// The least a column laid out by [`lay`] may be made, unscaled.
pub const LEAST: f32 = 40.0;

/// A column for [`lay`]: its key and the width it has when the user gave
/// none (unscaled): a share of the room, at least `px` and, when `cap` is not
/// 0, at most `cap`. The elastic column takes what the others leave and keeps
/// at least `px`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Def {
    pub key: &'static str,
    pub share: f32,
    pub px: f32,
    pub cap: f32,
    pub elastic: bool,
}

impl Def {
    pub const fn fixed(key: &'static str, px: f32) -> Def {
        Def { key, share: 0.0, px, cap: 0.0, elastic: false }
    }

    pub const fn share(key: &'static str, share: f32, px: f32, cap: f32) -> Def {
        Def { key, share, px, cap, elastic: false }
    }

    pub const fn elastic(key: &'static str, least: f32) -> Def {
        Def { key, share: 0.0, px: least, cap: 0.0, elastic: true }
    }
}

/// Lays out `defs`, left to right, in `room` from `x`: the widths the user
/// gave, or each column's own; when they leave the elastic column less than
/// its least, they shrink alike.
pub fn lay(x: f32, room: f32, s: f32, defs: &[Def], widths: &Widths) -> Vec<Span> {
    let own = |d: &Def| {
        let w = (d.share * room).max(d.px * s);
        if d.cap > 0.0 {
            w.min(d.cap * s)
        } else {
            w
        }
    };
    let want: Vec<f32> = defs.iter().map(|d| if d.elastic { 0.0 } else { widths.get(d.key).map_or_else(|| own(d), |w| w * s) }).collect();
    let fixed: f32 = want.iter().sum();
    let least: f32 = defs.iter().filter(|d| d.elastic).map(|d| d.px * s).sum();
    let fit = if fixed > 0.0 && fixed + least > room { ((room - least) / fixed).clamp(0.0, 1.0) } else { 1.0 };
    let elastic = (room - fixed * fit).max(0.0);
    let mut cx = x;
    defs.iter()
        .zip(want)
        .map(|(d, w)| {
            let w = if d.elastic { elastic } else { (w * fit).round() };
            let span = if d.elastic { Span::elastic(d.key, cx, w, d.px * s) } else { Span::new(d.key, cx, w, LEAST * s) };
            cx += w;
            span
        })
        .collect()
}

/// The columns of a page whose header the user drags: what [`lay`] gave,
/// the widths the user chose, and the line being dragged. The page calls
/// [`Grid::lay`] when it lays out, [`Grid::pointer`] when the pointer moves,
/// [`Grid::press`] first on a click, [`Grid::drag`] and [`Grid::release`].
#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub widths: Widths,
    resizer: Resizer,
    spans: Vec<Span>,
    header: rt_gfx::Rect,
    s: f32,
    /// Where the pointer is across, when it is on a line.
    over: Option<f32>,
    /// Shift is held: a drag changes only the two columns at the line
    /// (the window keeps this up to date).
    pub shift: bool,
}

impl Grid {
    /// Lays out the columns in the header from `x` (what is left of it is
    /// not a column): (x, width) of each, in the order of `defs`.
    pub fn lay(&mut self, header: rt_gfx::Rect, x: f32, s: f32, defs: &[Def]) -> Vec<(f32, f32)> {
        self.spans = lay(x, (header.right() - x).max(0.0), s, defs, &self.widths);
        self.header = header;
        self.s = s;
        self.spans.iter().map(|c| (c.x, c.w)).collect()
    }

    /// The pointer moved: whether it is on a line between two headers, or
    /// one is being dragged (the pointer is then a double arrow).
    pub fn pointer(&mut self, x: f32, y: f32) -> bool {
        self.over = (self.header.contains(x, y) && Resizer::over(&self.spans, x, self.s)).then_some(x);
        self.over.is_some() || self.resizer.dragging()
    }

    /// A click: true when it was on a line (a drag starts, or a double click
    /// puts the column back to its own width), and nothing else should take it.
    pub fn press(&mut self) -> bool {
        let Some(x) = self.over else { return false };
        if let Press::Reset(key) = self.resizer.press_with(&self.spans, x, self.s, self.shift) {
            self.widths.reset(key);
        }
        true
    }

    /// The pointer moved with the button down: true when a column changed.
    pub fn drag(&mut self, x: f32) -> bool {
        if self.resizer.dragging() {
            // The line follows the pointer: a double click there, without
            // moving, finds it.
            self.over = Some(x);
        }
        let mut changed = false;
        for (key, w) in self.resizer.moved(x) {
            let w = w / self.s.max(0.01);
            if self.widths.get(key) != Some(w.round()) {
                self.widths.set(key, w);
                changed = true;
            }
        }
        changed
    }

    /// Draws the lines between the headers (see [`draw_lines`]).
    pub fn draw_lines(&self, g: &mut rt_gfx::Gfx, color: rt_gfx::Color, strong: rt_gfx::Color) {
        draw_lines(g, self.header, &self.spans, self.over, self.s, color, strong);
    }

    /// The button went up: true when a line was dragged (the widths are to be saved).
    pub fn release(&mut self) -> bool {
        self.resizer.release()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_lays_out_and_is_dragged() {
        let defs = [Def::share("p.name", 0.3, 120.0, 0.0), Def::fixed("p.pid", 70.0), Def::elastic("p.path", 100.0)];
        let mut g = Grid::default();
        let head = rt_gfx::Rect::new(0.0, 0.0, 1000.0, 26.0);
        let cols = g.lay(head, 0.0, 1.0, &defs);
        assert_eq!(cols, vec![(0.0, 300.0), (300.0, 70.0), (370.0, 630.0)]);
        // The line after the name: the name grows to the right.
        assert!(g.pointer(301.0, 10.0));
        assert!(g.press());
        assert!(g.drag(341.0));
        assert!(g.release());
        assert_eq!(g.lay(head, 0.0, 1.0, &defs)[0], (0.0, 340.0));
        // Too narrow: the fixed ones shrink so the elastic keeps its least.
        let narrow = g.lay(rt_gfx::Rect::new(0.0, 0.0, 300.0, 26.0), 0.0, 1.0, &defs);
        assert!((narrow[2].1 - 100.0).abs() < 1.0, "{narrow:?}");
        // Away from the header nothing happens.
        assert!(!g.pointer(301.0, 100.0) && !g.press());
        let mut all = Widths::parse("q.a:5,p.name:1");
        all.take_from(&g.widths, "p.");
        assert_eq!(all.to_text(), "p.name:340,q.a:5");
    }

    #[test]
    fn widths_are_kept_as_text() {
        let mut w = Widths::default();
        w.set("size", 90.4);
        w.set("name", 200.0);
        assert_eq!(w.to_text(), "name:200,size:90");
        assert_eq!(Widths::parse(&w.to_text()), w);
        assert_eq!(Widths::parse("bad,x:,y:-3,z:nan,size:80").to_text(), "size:80");
        assert_eq!(w.or("date", 100.0), 100.0);
        w.reset("size");
        assert_eq!(w.get("size"), None);
    }

    /// Name elastic at the left, the fixed ones after it (rsize, rinst).
    fn left() -> Vec<Span> {
        vec![Span::elastic("name", 0.0, 300.0, 100.0), Span::new("size", 300.0, 80.0, 40.0), Span::new("date", 380.0, 100.0, 40.0)]
    }

    #[test]
    fn the_line_follows_the_pointer() {
        let mut r = Resizer::default();
        // Between name and size: size shrinks as the line goes right.
        assert_eq!(r.press(&left(), 301.0, 1.0), Press::Drag);
        assert_eq!(r.moved(321.0), vec![("size", 60.0)]);
        assert_eq!(r.moved(400.0), vec![("size", 40.0)], "not below its least");
        assert_eq!(r.moved(0.0), vec![("size", 280.0)], "the name keeps its least");
        assert!(r.release() && !r.dragging());
        // Between size and date: date, the far side.
        let mut r = Resizer::default();
        assert_eq!(r.press(&left(), 379.0, 1.0), Press::Drag);
        assert_eq!(r.moved(369.0), vec![("date", 110.0)]);
        // Not on a line.
        assert_eq!(Resizer::default().press(&left(), 340.0, 1.0), Press::No);
    }

    #[test]
    fn fixed_columns_at_the_left_grow_to_the_right() {
        // An elastic folder between a fixed name and the fixed size (rdup).
        let cols =
            vec![Span::new("name", 0.0, 200.0, 60.0), Span::elastic("folder", 200.0, 300.0, 80.0), Span::new("size", 500.0, 90.0, 40.0)];
        let mut r = Resizer::default();
        r.press(&cols, 200.0, 1.0);
        assert_eq!(r.moved(250.0), vec![("name", 250.0)]);
        let mut r = Resizer::default();
        r.press(&cols, 500.0, 1.0);
        assert_eq!(r.moved(450.0), vec![("size", 140.0)]);
    }

    #[test]
    fn a_double_click_resets() {
        let mut r = Resizer::default();
        assert_eq!(r.press(&left(), 300.0, 1.0), Press::Drag);
        r.release();
        assert_eq!(r.press(&left(), 300.0, 1.0), Press::Reset("size"));
        assert!(!r.dragging());
        // Hidden columns have no line.
        let mut cols = left();
        (cols[1].w, cols[2].x) = (0.0, 300.0);
        assert_eq!(grip_at(&cols, 300.0, 1.0), Some((2, false)));
        assert_eq!(grip_at(&cols, 380.0, 1.0), None);
    }

    #[test]
    fn with_shift_only_the_two_columns_at_the_line_change() {
        let mut r = Resizer::default();
        // Between size and date: size grows, date gives the same, the name does not move.
        assert_eq!(r.press_with(&left(), 380.0, 1.0, true), Press::Drag);
        assert_eq!(r.moved(400.0), vec![("size", 100.0), ("date", 80.0)]);
        assert_eq!(r.moved(500.0), vec![("size", 140.0), ("date", 40.0)], "date keeps its least");
        assert_eq!(r.moved(300.0), vec![("size", 40.0), ("date", 140.0)], "size keeps its least");
        // Next to the elastic name it is the plain drag.
        let mut r = Resizer::default();
        r.press_with(&left(), 300.0, 1.0, true);
        assert_eq!(r.moved(320.0), vec![("size", 60.0)]);
        // A grid with Shift held.
        let defs = [Def::fixed("a", 100.0), Def::fixed("b", 100.0), Def::elastic("c", 100.0)];
        let mut g = Grid::default();
        let head = rt_gfx::Rect::new(0.0, 0.0, 600.0, 26.0);
        g.lay(head, 0.0, 1.0, &defs);
        g.shift = true;
        assert!(g.pointer(100.0, 10.0) && g.press());
        assert!(g.drag(130.0) && g.release());
        assert_eq!(g.lay(head, 0.0, 1.0, &defs), vec![(0.0, 130.0), (130.0, 70.0), (200.0, 400.0)]);
    }
}
