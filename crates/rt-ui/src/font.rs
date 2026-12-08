//! A font chooser drawn in the window, in its theme (Windows' own has no
//! dark mode): the families installed ([`rt_sys::fonts`]), a box to search
//! them, "fixed-width only", the size and a sample in the font chosen.
//!
//! Like [`crate::files::FileDialog`], the window passes it the pointer and
//! the keys while it shows, and it says when the user chose or cancelled.

use crate::controls::{Painter, Palette};
use rt_core::i18n::tr;
use rt_core::textedit::TextEdit;
use rt_gfx::{Align, Color, FontId, Gfx, Rect};
use rt_sys::fonts::Family;
use std::time::{Duration, Instant};
use winit::keyboard::{Key, NamedKey};

/// The sizes the − and + buttons go through, in points.
const SIZES: &[f32] = &[6.0, 7.0, 8.0, 9.0, 10.0, 10.5, 11.0, 12.0, 13.0, 14.0, 16.0, 18.0, 20.0, 22.0, 24.0, 28.0, 32.0, 36.0, 48.0, 72.0];

/// What the user did.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Nothing,
    Redraw,
    /// The family and the size in points.
    Chosen(String, f32),
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Search,
    Mono,
    Row(usize),
    List,
    Smaller,
    Bigger,
    Ok,
    Cancel,
    Track,
    Thumb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Search,
    List,
}

pub struct FontDialog {
    title: String,
    families: Vec<Family>,
    /// The families the search and "fixed-width only" let through (places in `families`).
    shown: Vec<usize>,
    /// The family chosen (its name: it stays chosen while the list changes).
    face: String,
    size: f32,
    mono_only: bool,
    search: TextEdit,
    focus: Focus,
    top: usize,
    rows_shown: usize,
    hot: Option<Hit>,
    hits: Vec<(Rect, Hit)>,
    track: Rect,
    drag: Option<(f32, usize)>,
    last_click: Option<(Instant, usize)>,
    /// The family loaded as the sample font, and whether it could be.
    sample: Option<(String, bool)>,
    pointer: (f32, f32),
}

impl FontDialog {
    /// A chooser titled `title`, starting on `face` at `size` points. "Fixed-width only" starts on when
    /// `face` is a fixed-width font.
    pub fn new(title: &str, face: &str, size: f32) -> FontDialog {
        FontDialog::with_families(title, face, size, rt_sys::fonts::families())
    }

    fn with_families(title: &str, face: &str, size: f32, families: Vec<Family>) -> FontDialog {
        let known = families.iter().find(|f| f.name.eq_ignore_ascii_case(face));
        let mono_only = known.is_some_and(|f| f.mono);
        let face = known.map_or_else(|| face.to_string(), |f| f.name.clone());
        let mut d = FontDialog {
            title: title.to_string(),
            families,
            shown: Vec::new(),
            face,
            size: size.clamp(SIZES[0], SIZES[SIZES.len() - 1]),
            mono_only,
            search: TextEdit::default(),
            focus: Focus::List,
            top: 0,
            rows_shown: 12,
            hot: None,
            hits: Vec::new(),
            track: Rect::default(),
            drag: None,
            last_click: None,
            sample: None,
            pointer: (-1.0, -1.0),
        };
        d.refilter();
        d.top = d.cursor().map_or(0, |i| i.saturating_sub(4));
        d
    }

    /// The family and the size chosen so far.
    pub fn choice(&self) -> (&str, f32) {
        (&self.face, self.size)
    }

    fn refilter(&mut self) {
        let q = self.search.text.trim().to_lowercase();
        self.shown = (0..self.families.len())
            .filter(|&i| {
                let f = &self.families[i];
                (!self.mono_only || f.mono) && (q.is_empty() || f.name.to_lowercase().contains(&q))
            })
            .collect();
        self.top = self.top.min(self.shown.len().saturating_sub(1));
    }

    /// The row of the family chosen, if the list shows it.
    fn cursor(&self) -> Option<usize> {
        self.shown.iter().position(|&i| self.families[i].name == self.face)
    }

    fn pick_row(&mut self, k: usize) {
        if let Some(&i) = self.shown.get(k) {
            self.face = self.families[i].name.clone();
            if k < self.top {
                self.top = k;
            } else if k >= self.top + self.rows_shown {
                self.top = k + 1 - self.rows_shown;
            }
        }
    }

    fn step_size(&mut self, up: bool) -> Outcome {
        let next = if up { SIZES.iter().find(|&&v| v > self.size + 0.01) } else { SIZES.iter().rev().find(|&&v| v < self.size - 0.01) };
        match next {
            Some(&v) => {
                self.size = v;
                Outcome::Redraw
            }
            None => Outcome::Nothing,
        }
    }

    fn accept(&self) -> Outcome {
        if self.face.is_empty() {
            return Outcome::Nothing;
        }
        Outcome::Chosen(self.face.clone(), self.size)
    }

    // ------------------------------------------------------------ drawing

    /// Draws the chooser over what is in `g`, centred in `full`.
    pub fn draw(&mut self, g: &mut Gfx, full: Rect, pal: &Palette, s: f32) {
        let t = *pal;
        // The sample font follows the family chosen.
        if self.sample.as_ref().is_none_or(|(f, _)| *f != self.face) {
            let ok = g.set_sample(rt_sys::fonts::file(&self.face).as_deref());
            self.sample = Some((self.face.clone(), ok));
        }
        g.fill_rect(full, Color::rgba(0x000000, if is_dark(&t) { 0x90 } else { 0x60 }));
        let w = (640.0 * s).min(full.w - 24.0 * s).max(200.0 * s);
        let h = (500.0 * s).min(full.h - 24.0 * s).max(200.0 * s);
        let panel = Rect::new((full.x + (full.w - w) / 2.0).round(), (full.y + (full.h - h) / 2.0).round(), w.round(), h.round());
        let rad = (8.0 * s).round();
        for i in 1..=4 {
            let d = i as f32 * s;
            g.fill_rrect(
                Rect::new(panel.x - d, panel.y - d + 2.0 * s, panel.w + 2.0 * d, panel.h + 2.0 * d),
                rad + d,
                Color::rgba(0, 0x18),
            );
        }
        g.fill_rrect(panel, rad, t.bg);
        g.stroke_rrect(panel, rad, 1.0, t.border);
        let mut p = Painter::new(g, pal, s, self.hot, full);
        let pad = (14.0 * s).round();
        let mut area = Rect::new(panel.x + pad, panel.y + pad, panel.w - 2.0 * pad, panel.h - 2.0 * pad);

        let title = area.take_top((28.0 * s).round());
        p.label(&self.title, title, 15.0, FontId::Semibold, t.text);
        area.take_top((6.0 * s).round());

        // OK and Cancel at the bottom.
        let buttons = area.take_bottom((30.0 * s).round());
        area.take_bottom((12.0 * s).round());
        let (ok, cancel) = ("OK", tr("Cancel"));
        let (bw1, bw2) = (p.text_width(ok, 96.0).round(), p.text_width(cancel, 96.0).round());
        let cancel_r = Rect::new(buttons.right() - bw2, buttons.y, bw2, buttons.h);
        let ok_r = Rect::new(cancel_r.x - (8.0 * s).round() - bw1, buttons.y, bw1, buttons.h);
        p.button(ok_r, ok, Hit::Ok, !self.face.is_empty(), true);
        p.button(cancel_r, cancel, Hit::Cancel, true, false);

        // The families on the left: the search box, "fixed-width only" and the list.
        let left = area.take_left((area.w * 0.46).round());
        area.take_left((14.0 * s).round());
        let mut col = left;
        let search = col.take_top((30.0 * s).round());
        search_box(&mut p, search, &self.search, self.focus == Focus::Search, tr("Search fonts"));
        col.take_top((6.0 * s).round());
        let mono = col.take_top((26.0 * s).round());
        p.choice(mono.x, mono.y, mono.w, tr("Fixed-width fonts only"), self.mono_only, false, Hit::Mono);
        col.take_top((6.0 * s).round());
        let list = col;
        p.g.fill_rrect(list, (6.0 * s).round(), t.field);
        p.g.stroke_rrect(list.inset(0.5), (6.0 * s).round(), 1.0, if self.focus == Focus::List { t.accent } else { t.border });
        let mut inner = list.inset((1.0 * s).round());
        let track = inner.take_right((10.0 * s).round());
        let rh = (24.0 * s).round();
        self.rows_shown = ((inner.h / rh).floor() as usize).max(1);
        self.top = self.top.min(self.shown.len().saturating_sub(self.rows_shown));
        p.hit(inner, Hit::List);
        p.g.set_clip(Some(inner));
        let cursor = self.cursor();
        for (k, &i) in self.shown.iter().enumerate().skip(self.top).take(self.rows_shown + 1) {
            let r = Rect::new(inner.x, inner.y + (k - self.top) as f32 * rh, inner.w, rh);
            if cursor == Some(k) {
                p.g.fill_rect(r, t.accent.with_alpha(if self.focus == Focus::List { 0x48 } else { 0x28 }));
            } else if p.hot == Some(Hit::Row(k)) {
                p.g.fill_rect(r, t.hover);
            }
            let tr_ = Rect::new(r.x + (10.0 * s).round(), r.y, r.w - (16.0 * s).round(), r.h);
            p.label(&self.families[i].name, tr_, 12.5, FontId::Regular, t.text);
            p.hit(r.intersect(&inner), Hit::Row(k));
        }
        p.g.set_clip(None);
        if self.shown.is_empty() {
            p.g.text_in(
                tr("No fonts match."),
                Rect::new(inner.x, inner.y + rh, inner.w, rh),
                12.5 * s,
                FontId::Italic,
                t.dim,
                Align::Center,
            );
        }
        self.track = track;
        if self.shown.len() > self.rows_shown {
            p.hit(track, Hit::Track);
            let thumb = thumb_rect(track, self.top, self.rows_shown, self.shown.len(), s);
            let c = if p.hot == Some(Hit::Thumb) || self.drag.is_some() { t.dim } else { t.border };
            p.g.fill_rrect(thumb.inset((2.0 * s).round()), (3.0 * s).round(), c);
            p.hit(thumb, Hit::Thumb);
        }

        // The size and the sample on the right.
        let mut right = area;
        let head = right.take_top((26.0 * s).round());
        p.label(tr("Size"), head, 12.5, FontId::Semibold, t.text);
        let row = right.take_top((28.0 * s).round());
        let size = if self.size.fract() == 0.0 { format!("{} pt", self.size) } else { format!("{:.1} pt", self.size) };
        p.stepper(row.x, row.y, &size, Hit::Smaller, Hit::Bigger);
        right.take_top((16.0 * s).round());
        let head = right.take_top((26.0 * s).round());
        p.label(tr("Preview"), head, 12.5, FontId::Semibold, t.text);
        let sample = right;
        p.g.fill_rrect(sample, (6.0 * s).round(), t.field);
        p.g.stroke_rrect(sample.inset(0.5), (6.0 * s).round(), 1.0, t.border);
        let inner = sample.inset((12.0 * s).round());
        let ok_sample = self.sample.as_ref().is_some_and(|(_, ok)| *ok);
        if ok_sample {
            // Points to pixels at 96 dpi, times the window's scale.
            let px = (self.size * 96.0 / 72.0 * s).round();
            p.g.set_clip(Some(inner));
            let (asc, _) = p.g.metrics(px, FontId::Sample);
            let mut y = inner.y + asc;
            for line in ["AaBbCc XxYyZz", "0123456789 Il1| O0", "{ } [ ] ( ) < > = ; -> =>", self.face.as_str()] {
                if y - asc > inner.bottom() {
                    break;
                }
                p.g.text(line, inner.x, y.round(), px, FontId::Sample, t.text);
                y += px * 1.35;
            }
            p.g.set_clip(None);
        } else if !self.face.is_empty() {
            p.g.text_in(tr("This font cannot be shown."), inner, 12.5 * s, FontId::Italic, t.dim, Align::Center);
        }
        self.hits = std::mem::take(&mut p.hits);
    }

    // ------------------------------------------------------------ input

    /// The window's event while the chooser shows: None for those it leaves to the window.
    pub fn window_event(&mut self, event: &winit::event::WindowEvent, mods: winit::keyboard::ModifiersState) -> Option<Outcome> {
        use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
        Some(match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = (position.x as f32, position.y as f32);
                self.mouse_move(self.pointer.0, self.pointer.1)
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.press(self.pointer.0, self.pointer.1)
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => self.release(),
            WindowEvent::MouseInput { .. } | WindowEvent::DroppedFile(_) => Outcome::Nothing,
            WindowEvent::MouseWheel { delta, .. } => self.wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => *y,
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
            }),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(&event.logical_key, event.text.as_deref(), mods.control_key())
            }
            WindowEvent::KeyboardInput { .. } => Outcome::Nothing,
            _ => return None,
        })
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) -> Outcome {
        if let Some((y0, top0)) = self.drag {
            let rh = self.track.h / self.shown.len().max(1) as f32;
            let top =
                ((top0 as f32 + (y - y0) / rh.max(0.01)).round().max(0.0) as usize).min(self.shown.len().saturating_sub(self.rows_shown));
            if top != self.top {
                self.top = top;
                return Outcome::Redraw;
            }
            return Outcome::Nothing;
        }
        let hot = Painter::hit_at(&self.hits, x, y).filter(|h| !matches!(h, Hit::List | Hit::Track));
        if hot != self.hot {
            self.hot = hot;
            return Outcome::Redraw;
        }
        Outcome::Nothing
    }

    pub fn press(&mut self, x: f32, y: f32) -> Outcome {
        match Painter::hit_at(&self.hits, x, y) {
            None => Outcome::Nothing,
            Some(Hit::Search) => {
                self.focus = Focus::Search;
                Outcome::Redraw
            }
            Some(Hit::Mono) => {
                self.mono_only = !self.mono_only;
                self.refilter();
                if let Some(k) = self.cursor() {
                    self.top = k.saturating_sub(4);
                }
                Outcome::Redraw
            }
            Some(Hit::Row(k)) => {
                self.focus = Focus::List;
                let now = Instant::now();
                let double = self.last_click.is_some_and(|(t, j)| j == k && now.duration_since(t) < Duration::from_millis(500));
                self.last_click = Some((now, k));
                self.pick_row(k);
                if double {
                    return self.accept();
                }
                Outcome::Redraw
            }
            Some(Hit::List) => {
                self.focus = Focus::List;
                Outcome::Redraw
            }
            Some(Hit::Smaller) => self.step_size(false),
            Some(Hit::Bigger) => self.step_size(true),
            Some(Hit::Ok) => self.accept(),
            Some(Hit::Cancel) => Outcome::Cancelled,
            Some(Hit::Thumb) => {
                self.drag = Some((y, self.top));
                Outcome::Redraw
            }
            Some(Hit::Track) => {
                let thumb = thumb_rect(self.track, self.top, self.rows_shown, self.shown.len(), 1.0);
                let page = self.rows_shown.saturating_sub(1).max(1) as i32;
                self.scroll_by(if y < thumb.y { -page } else { page })
            }
        }
    }

    pub fn release(&mut self) -> Outcome {
        if self.drag.take().is_some() {
            Outcome::Redraw
        } else {
            Outcome::Nothing
        }
    }

    pub fn wheel(&mut self, lines: f32) -> Outcome {
        self.scroll_by(-(lines * 3.0).round() as i32)
    }

    fn scroll_by(&mut self, rows: i32) -> Outcome {
        let max = self.shown.len().saturating_sub(self.rows_shown) as i32;
        let top = (self.top as i32 + rows).clamp(0, max.max(0)) as usize;
        if top == self.top {
            return Outcome::Nothing;
        }
        self.top = top;
        Outcome::Redraw
    }

    /// A key, with the text it types (if any). Up and Down move in the list
    /// from the search box too; Ctrl+Up and Ctrl+Down (or + and − in the list) change the size.
    pub fn key(&mut self, key: &Key, text: Option<&str>, ctrl: bool) -> Outcome {
        let n = self.shown.len();
        let page = self.rows_shown.saturating_sub(1).max(1) as i64;
        let cur = self.cursor().map_or(-1, |c| c as i64);
        let go = |d: i64| (cur + d).clamp(0, n.saturating_sub(1) as i64) as usize;
        let target = match key {
            Key::Named(NamedKey::Escape) => return Outcome::Cancelled,
            Key::Named(NamedKey::Enter) => return self.accept(),
            Key::Named(NamedKey::Tab) => {
                self.focus = if self.focus == Focus::List { Focus::Search } else { Focus::List };
                return Outcome::Redraw;
            }
            Key::Named(NamedKey::ArrowUp) if ctrl => return self.step_size(true),
            Key::Named(NamedKey::ArrowDown) if ctrl => return self.step_size(false),
            Key::Named(NamedKey::ArrowDown) => Some(go(1)),
            Key::Named(NamedKey::ArrowUp) => Some(if cur < 0 { 0 } else { go(-1) }),
            Key::Named(NamedKey::PageDown) => Some(go(page)),
            Key::Named(NamedKey::PageUp) => Some(go(-page)),
            Key::Named(NamedKey::Home) if self.focus == Focus::List => Some(0),
            Key::Named(NamedKey::End) if self.focus == Focus::List => Some(n.saturating_sub(1)),
            _ => None,
        };
        if let Some(k) = target {
            if n == 0 {
                return Outcome::Nothing;
            }
            self.pick_row(k);
            return Outcome::Redraw;
        }
        match self.focus {
            Focus::List => match text {
                Some("+") => self.step_size(true),
                Some("-") => self.step_size(false),
                // Typing in the list searches.
                Some(t) if !ctrl && !t.chars().any(char::is_control) => {
                    self.focus = Focus::Search;
                    self.search.insert(t);
                    self.searched()
                }
                _ => Outcome::Nothing,
            },
            Focus::Search => {
                let e = &mut self.search;
                match key {
                    Key::Named(NamedKey::ArrowLeft) => e.move_caret(true, false, ctrl, false),
                    Key::Named(NamedKey::ArrowRight) => e.move_caret(false, false, ctrl, false),
                    Key::Named(NamedKey::Home) => e.move_caret(true, true, false, false),
                    Key::Named(NamedKey::End) => e.move_caret(false, true, false, false),
                    Key::Named(NamedKey::Backspace) => e.delete(false, ctrl),
                    Key::Named(NamedKey::Delete) => e.delete(true, ctrl),
                    Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") => e.select_all(),
                    Key::Character(c) if ctrl && c.eq_ignore_ascii_case("v") => {
                        if let Some(t) = rt_sys::clipboard_text() {
                            e.insert(t.lines().next().unwrap_or(""));
                        }
                    }
                    _ => match text.filter(|t| !ctrl && !t.chars().any(char::is_control)) {
                        Some(t) => e.insert(t),
                        None => return Outcome::Nothing,
                    },
                }
                self.searched()
            }
        }
    }

    /// The search changed: the list shows what matches, and the first match is chosen when the family
    /// chosen is not among them.
    fn searched(&mut self) -> Outcome {
        self.refilter();
        match self.cursor() {
            Some(k) => self.top = k.saturating_sub(4).min(self.shown.len().saturating_sub(self.rows_shown)),
            None => {
                self.top = 0;
                if !self.search.text.trim().is_empty() {
                    self.pick_row(0);
                }
            }
        }
        Outcome::Redraw
    }
}

/// The search box: its text and caret, or the placeholder.
fn search_box(p: &mut Painter<'_, Hit>, r: Rect, e: &TextEdit, focus: bool, placeholder: &str) {
    let t = *p.t;
    let s = p.s;
    let rad = (4.0 * s).round();
    p.g.fill_rrect(r, rad, t.field);
    p.g.stroke_rrect(r.inset(0.5), rad, if focus { 1.5 } else { 1.0 }, if focus { t.accent } else { t.border });
    let inner = Rect::new(r.x + 8.0 * s, r.y, r.w - 16.0 * s, r.h);
    let px = 12.5 * s;
    if e.text.is_empty() && !focus {
        p.g.text_in(placeholder, inner, px, FontId::Italic, t.dim, Align::Left);
    } else {
        let caret_x = p.g.measure(&e.text[..e.caret.min(e.text.len())], px, FontId::Regular);
        let shift = (caret_x - inner.w + 4.0 * s).max(0.0);
        p.g.set_clip(Some(inner));
        if focus {
            if let Some((a, b)) = e.selection() {
                let xa = p.g.measure(&e.text[..a], px, FontId::Regular);
                let xb = p.g.measure(&e.text[..b], px, FontId::Regular);
                p.g.fill_rect(Rect::new(inner.x + xa - shift, r.y + 5.0 * s, xb - xa, r.h - 10.0 * s), t.accent.with_alpha(0x60));
            }
        }
        let (asc, _) = p.g.metrics(px, FontId::Regular);
        let base = (r.y + (r.h + asc) / 2.0 - px * 0.12).round();
        p.g.text(&e.text, inner.x - shift, base, px, FontId::Regular, t.text);
        if focus {
            let cx = (inner.x + caret_x - shift).round();
            p.g.fill_rect(Rect::new(cx, r.y + 6.0 * s, (1.0 * s).max(1.0), r.h - 12.0 * s), t.text);
        }
        p.g.set_clip(None);
    }
    p.hit(r, Hit::Search);
}

fn thumb_rect(track: Rect, top: usize, shown: usize, total: usize, s: f32) -> Rect {
    if total == 0 {
        return track;
    }
    let h = (track.h * shown as f32 / total as f32).max(24.0 * s).min(track.h);
    let max_top = total.saturating_sub(shown).max(1) as f32;
    let y = track.y + (track.h - h) * (top as f32 / max_top).min(1.0);
    Rect::new(track.x, y, track.w, h)
}

fn is_dark(t: &Palette) -> bool {
    let c = t.bg;
    (u32::from(c.r) + u32::from(c.g) + u32::from(c.b)) < 3 * 128
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fams() -> Vec<Family> {
        [("Arial", false), ("Cascadia Mono", true), ("Consolas", true), ("Segoe UI", false)]
            .iter()
            .map(|(n, m)| Family { name: n.to_string(), mono: *m })
            .collect()
    }

    fn named(k: &str) -> Key {
        Key::Named(match k {
            "down" => NamedKey::ArrowDown,
            "up" => NamedKey::ArrowUp,
            "enter" => NamedKey::Enter,
            _ => NamedKey::Escape,
        })
    }

    #[test]
    fn starts_on_the_face_and_fixed_width_follows_it() {
        let d = FontDialog::with_families("Font", "consolas", 11.0, fams());
        assert_eq!(d.choice(), ("Consolas", 11.0));
        assert!(d.mono_only && d.shown.len() == 2);
        let d = FontDialog::with_families("Font", "Arial", 11.0, fams());
        assert!(!d.mono_only && d.shown.len() == 4);
    }

    #[test]
    fn keys_move_search_and_size() {
        let mut d = FontDialog::with_families("Font", "Cascadia Mono", 11.0, fams());
        assert_eq!(d.key(&named("down"), None, false), Outcome::Redraw);
        assert_eq!(d.choice().0, "Consolas");
        assert_eq!(d.key(&named("down"), None, false), Outcome::Redraw);
        assert_eq!(d.choice().0, "Consolas", "the last stays");
        d.key(&named("up"), None, true);
        assert_eq!(d.choice().1, 12.0, "Ctrl+Up: the next size");
        d.key(&Key::Character("-".into()), Some("-"), false);
        assert_eq!(d.choice().1, 11.0);
        // Typing searches, and picks the first match.
        d.mono_only = false;
        d.refilter();
        d.key(&Key::Character("s".into()), Some("s"), false);
        d.key(&Key::Character("e".into()), Some("e"), false);
        assert_eq!(d.shown.len(), 1);
        assert_eq!(d.choice().0, "Segoe UI");
        assert_eq!(d.key(&named("enter"), None, false), Outcome::Chosen("Segoe UI".into(), 11.0));
        assert_eq!(d.key(&named("esc"), None, false), Outcome::Cancelled);
    }

    #[test]
    fn sizes_stop_at_the_ends() {
        let mut d = FontDialog::with_families("Font", "Arial", 72.0, fams());
        assert_eq!(d.step_size(true), Outcome::Nothing);
        let mut d = FontDialog::with_families("Font", "Arial", 10.2, fams());
        d.step_size(true);
        assert_eq!(d.size, 10.5, "an odd size goes to the next in the list");
    }

    /// Draws the chooser in both themes to `target/screens/font-*.png`, to look at.
    #[test]
    #[ignore]
    fn screenshots() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/screens");
        std::fs::create_dir_all(&dir).unwrap();
        for dark in [false, true] {
            let mut g = Gfx::new().unwrap();
            g.resize(900, 620);
            let pal = Palette::new(dark, None);
            g.clear(pal.panel);
            let full = Rect::new(0.0, 0.0, g.width(), g.height());
            let mut d = FontDialog::new("Font", "Consolas", 11.0);
            d.draw(&mut g, full, &pal, 1.0);
            g.pix.save_png(dir.join(format!("font-{}.png", if dark { "dark" } else { "light" }))).unwrap();
        }
    }
}
