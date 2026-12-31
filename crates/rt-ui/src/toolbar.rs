//! A toolbar of quick buttons under the menu bar, like the ones of 7-Zip or
//! Notepad++: the app gives the buttons (its own command type, a Segoe MDL2
//! glyph, a short name, whether it can be used now) and this places them,
//! draws them in the theme and says which one is under the pointer.
//!
//! Two looks: [`Look::Large`], the glyph over its name, and [`Look::Small`],
//! the glyph alone. Without the icon font (Linux) the buttons show their
//! names. Buttons that do not fit a narrow window are left out: the menus
//! still have them.

use rt_gfx::gfx::{Align, Color, FontId, Gfx, Rect};

/// One button.
#[derive(Clone, Debug)]
pub struct Tool<T> {
    pub id: T,
    /// A Segoe MDL2 Assets code point.
    pub icon: char,
    /// The name shown (Large) or used when there are no icons.
    pub label: String,
    pub enabled: bool,
    /// For a setting that is on or off: drawn pressed while on.
    pub on: Option<bool>,
    /// The glyph's colour, as in 7-Zip; `None` draws it in the text colour.
    pub tint: Option<Color>,
    /// The tip under the pointer (the name and its shortcut); `None`: the name, in the Small look.
    pub tip: Option<String>,
}

impl<T> Tool<T> {
    pub fn new(id: T, icon: char, label: impl Into<String>, enabled: bool) -> Tool<T> {
        Tool { id, icon, label: label.into(), enabled, on: None, tint: None, tip: None }
    }

    pub fn tint(mut self, c: u32) -> Tool<T> {
        self.tint = Some(Color::rgb(c));
        self
    }

    pub fn tip(mut self, tip: impl Into<String>) -> Tool<T> {
        self.tip = Some(tip.into());
        self
    }

    pub fn on(mut self, on: bool) -> Tool<T> {
        self.on = Some(on);
        self
    }
}

#[derive(Clone, Debug)]
pub enum Item<T> {
    Tool(Tool<T>),
    /// A thin line between groups.
    Sep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Look {
    /// The glyph over its name.
    #[default]
    Large,
    /// The glyph alone.
    Small,
}

/// The colours, from the app's theme.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub dark: bool,
    pub bg: Color,
    pub text: Color,
    pub dim: Color,
    pub border: Color,
    pub hover: Color,
    pub accent: Color,
}

/// The buttons placed in a bar.
#[derive(Clone, Debug)]
pub struct Toolbar<T> {
    pub rect: Rect,
    pub look: Look,
    items: Vec<Item<T>>,
    /// Where each item went; `None` for what did not fit.
    rects: Vec<Option<Rect>>,
}

impl<T> Default for Toolbar<T> {
    fn default() -> Toolbar<T> {
        Toolbar { rect: Rect::default(), look: Look::default(), items: Vec::new(), rects: Vec::new() }
    }
}

/// The height of a bar of this look at scale `s`.
pub fn height(look: Look, s: f32) -> f32 {
    match look {
        Look::Large => (54.0 * s).round(),
        Look::Small => (36.0 * s).round(),
    }
}

fn label_px(s: f32) -> f32 {
    (12.0 * s).round()
}

impl<T: Copy + PartialEq> Toolbar<T> {
    /// Places `items` in `r`, left to right.
    pub fn place(g: &mut Gfx, items: Vec<Item<T>>, r: Rect, look: Look, s: f32) -> Toolbar<T> {
        let icons = g.has_icons();
        let pad = (4.0 * s).round();
        let mut x = r.x + (6.0 * s).round();
        let (y, h) = (r.y + pad, r.h - 2.0 * pad);
        let mut rects = Vec::with_capacity(items.len());
        let mut full = false;
        for it in &items {
            let w = match it {
                Item::Sep => (9.0 * s).round(),
                Item::Tool(t) => {
                    let text = g.measure(&t.label, label_px(s), FontId::Regular) + (16.0 * s).round();
                    match (look, icons) {
                        (Look::Small, true) => (32.0 * s).round(),
                        (Look::Large, true) => text.max((56.0 * s).round()).round(),
                        _ => text.max((32.0 * s).round()).round(),
                    }
                }
            };
            full = full || x + w > r.right() - pad;
            if full {
                rects.push(None);
                continue;
            }
            rects.push(Some(Rect::new(x, y, w, h)));
            x += w + if matches!(it, Item::Sep) { 0.0 } else { (2.0 * s).round() };
        }
        // A line at the end, with nothing after it, is left out.
        if let Some(i) = rects.iter().rposition(Option::is_some) {
            if matches!(items[i], Item::Sep) {
                rects[i] = None;
            }
        }
        Toolbar { rect: r, look, items, rects }
    }

    fn placed(&self) -> impl Iterator<Item = (&Item<T>, Rect)> {
        self.items.iter().zip(&self.rects).filter_map(|(i, r)| r.map(|r| (i, r)))
    }

    /// The buttons shown, with where they are.
    pub fn tools(&self) -> impl Iterator<Item = (&Tool<T>, Rect)> {
        self.placed().filter_map(|(i, r)| match i {
            Item::Tool(t) => Some((t, r)),
            Item::Sep => None,
        })
    }

    /// The button under the pointer, if it can be used.
    pub fn at(&self, x: f32, y: f32) -> Option<T> {
        self.tools().find(|(t, r)| t.enabled && r.contains(x, y)).map(|(t, _)| t.id)
    }

    /// Where a button is shown (to open a menu under it).
    pub fn rect_of(&self, id: T) -> Option<Rect> {
        self.tools().find(|(t, _)| t.id == id).map(|(_, r)| r)
    }

    /// Draws the bar; `hot` is the button under the pointer.
    pub fn draw(&self, g: &mut Gfx, st: &Style, s: f32, hot: Option<T>) {
        let r = self.rect;
        g.fill_rect(r, st.bg);
        g.fill_rect(Rect::new(r.x, r.bottom() - 1.0, r.w, 1.0), st.border);
        let icons = g.has_icons();
        let rad = (4.0 * s).round();
        for (it, b) in self.placed() {
            let t = match it {
                Item::Sep => {
                    let inset = (6.0 * s).round();
                    g.fill_rect(Rect::new((b.x + b.w / 2.0).round(), b.y + inset, 1.0, b.h - 2.0 * inset), st.border);
                    continue;
                }
                Item::Tool(t) => t,
            };
            if t.on == Some(true) {
                g.fill_rrect(b, rad, st.accent.with_alpha(0x38));
                g.stroke_rrect(b, rad, 1.0, st.accent.with_alpha(0x90));
            }
            if t.enabled && hot == Some(t.id) {
                g.fill_rrect(b, rad, st.hover);
            }
            let text = if t.enabled { st.text } else { st.dim.with_alpha(0x80) };
            // Tints are mid tones: a little lighter on a dark bar.
            let glyph = match t.tint {
                Some(c) if t.enabled => {
                    if st.dark {
                        c.mix(Color::rgb(0xFFFFFF), 0.2)
                    } else {
                        c
                    }
                }
                _ => text,
            };
            let lp = label_px(s);
            match (self.look, icons) {
                (Look::Large, true) => {
                    let top = Rect::new(b.x, b.y + (3.0 * s).round(), b.w, (24.0 * s).round());
                    g.text_in(&t.icon.to_string(), top, (20.0 * s).round(), FontId::Icons, glyph, Align::Center);
                    let bottom = Rect::new(b.x + 2.0, top.bottom(), b.w - 4.0, b.bottom() - top.bottom());
                    g.text_in(&t.label, bottom, lp, FontId::Regular, text, Align::Center);
                }
                (Look::Small, true) => {
                    g.text_in(&t.icon.to_string(), b, (16.0 * s).round(), FontId::Icons, glyph, Align::Center);
                }
                _ => {
                    g.text_in(&t.label, b, lp, FontId::Regular, text, Align::Center);
                }
            }
        }
    }
}

impl<T: Copy + PartialEq> Toolbar<T> {
    /// The tip of the button under the pointer, in a box under it, kept inside `full`. Drawn last, over
    /// the page. Nothing in the Large look without a tip of its own: the name is already shown.
    pub fn draw_tip(&self, g: &mut Gfx, full: Rect, st: &Style, s: f32, hot: Option<T>) {
        let Some((t, b)) = self.tools().find(|(t, _)| Some(t.id) == hot) else { return };
        let text = match (&t.tip, self.look) {
            (Some(tip), _) => tip.clone(),
            (None, Look::Small) => t.label.clone(),
            (None, Look::Large) => return,
        };
        let px = label_px(s);
        let w = (g.measure(&text, px, FontId::Regular) + (16.0 * s).round()).min(full.w);
        let h = (24.0 * s).round();
        let x = b.x.min(full.right() - w).max(full.x);
        let r = Rect::new(x.round(), (b.bottom() + (6.0 * s).round()).min(full.bottom() - h), w.round(), h);
        let rad = (4.0 * s).round();
        g.fill_rrect(r, rad, if st.dark { Color::rgb(0x2D2D30) } else { Color::rgb(0xFFFFFF) });
        g.stroke_rrect(r, rad, 1.0, st.border);
        g.text_in(&text, r, px, FontId::Regular, st.text, Align::Center);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum C {
        A,
        B,
        Off,
    }

    fn items() -> Vec<Item<C>> {
        vec![
            Item::Tool(Tool::new(C::A, '\u{E710}', "Add", true).tint(0x2E9E44)),
            Item::Sep,
            Item::Tool(Tool::new(C::B, '\u{E896}', "Extract", true).on(true)),
            Item::Tool(Tool::new(C::Off, '\u{E74D}', "Delete", false).tint(0xD83B3B)),
        ]
    }

    #[test]
    fn places_finds_and_leaves_out() {
        let Ok(mut g) = Gfx::new() else { return };
        let bar = Toolbar::place(&mut g, items(), Rect::new(0.0, 0.0, 800.0, height(Look::Large, 1.0)), Look::Large, 1.0);
        assert_eq!(bar.tools().count(), 3);
        let a = bar.rect_of(C::A).unwrap();
        assert_eq!(bar.at(a.x + 2.0, a.y + 2.0), Some(C::A));
        // A button that cannot be used is never under the pointer.
        let off = bar.rect_of(C::Off).unwrap();
        assert_eq!(bar.at(off.x + 2.0, off.y + 2.0), None);
        // Too narrow: what does not fit is left out, and so is a line at the end.
        let narrow = Toolbar::place(&mut g, items(), Rect::new(0.0, 0.0, a.right() + 12.0, 54.0), Look::Large, 1.0);
        assert_eq!(narrow.tools().count(), 1);
        assert_eq!(narrow.placed().count(), 1);
    }

    /// Pictures of both looks in both themes, in `target/screens`, to look at.
    #[test]
    fn pictures() {
        let Ok(mut g) = Gfx::new() else { return };
        let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("screens");
        std::fs::create_dir_all(&out).unwrap();
        for dark in [false, true] {
            let st = if dark {
                Style {
                    dark,
                    bg: Color::rgb(0x252526),
                    text: Color::rgb(0xE4E4E4),
                    dim: Color::rgb(0x9A9A9A),
                    border: Color::rgb(0x3A3A3A),
                    hover: Color::rgba(0xFFFFFF, 0x12),
                    accent: Color::rgb(0x4CC2FF),
                }
            } else {
                Style {
                    dark,
                    bg: Color::rgb(0xF0F0F0),
                    text: Color::rgb(0x1B1B1B),
                    dim: Color::rgb(0x616161),
                    border: Color::rgb(0xDADADA),
                    hover: Color::rgba(0x000000, 0x0C),
                    accent: Color::rgb(0x0067C0),
                }
            };
            g.resize(420, 130);
            let large = Toolbar::place(&mut g, items(), Rect::new(0.0, 0.0, 420.0, height(Look::Large, 1.0)), Look::Large, 1.0);
            large.draw(&mut g, &st, 1.0, Some(C::A));
            let small = Toolbar::place(&mut g, items(), Rect::new(0.0, 60.0, 420.0, height(Look::Small, 1.0)), Look::Small, 1.0);
            small.draw(&mut g, &st, 1.0, Some(C::B));
            small.draw_tip(&mut g, Rect::new(0.0, 0.0, 420.0, 130.0), &st, 1.0, Some(C::B));
            g.pix.save_png(out.join(format!("toolbar-{}.png", if dark { "dark" } else { "light" }))).unwrap();
        }
    }
}
