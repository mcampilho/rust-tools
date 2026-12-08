//! The Print dialog drawn in the window, in its theme (Windows' own has no
//! dark mode): the printer, the copies and the pages. A printer that prints
//! into a file (Microsoft Print to PDF, the XPS writer) asks where with the
//! drawn Save dialog. The printing itself is [`crate::print`]'s:
//! [`crate::print::start_on`] runs it on what was chosen here.

use crate::controls::{Painter, Palette};
use crate::files::{FileDialog, Filter, Mode};
use rt_core::i18n::tr;
use rt_gfx::{Align, Color, FontId, Gfx, Rect};
use rt_sys::win::print::PrinterInfo;
use std::path::PathBuf;
use winit::keyboard::{Key, NamedKey};

/// What the user chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub printer: String,
    pub copies: u32,
    /// First and last page (1-based), or None for all.
    pub pages: Option<(u32, u32)>,
    /// The file a printer that prints into files writes.
    pub output: Option<PathBuf>,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Nothing,
    Redraw,
    Chosen(Choice),
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Printer(usize),
    FewerCopies,
    MoreCopies,
    All,
    Range,
    FromLess,
    FromMore,
    ToLess,
    ToMore,
    Print,
    Cancel,
}

pub struct PrintDialog {
    /// The document's name: the title says it, and a file printed into is named after it.
    doc: String,
    printers: Vec<PrinterInfo>,
    sel: usize,
    copies: u32,
    range: bool,
    from: u32,
    to: u32,
    hot: Option<Hit>,
    hits: Vec<(Rect, Hit)>,
    /// Where a printer into files writes, being asked.
    file: Option<Box<FileDialog>>,
    pointer: (f32, f32),
}

impl PrintDialog {
    /// The dialog for printing `doc` (its name), on the printers of this computer, the default one chosen.
    pub fn new(doc: &str) -> PrintDialog {
        PrintDialog::with_printers(doc, rt_sys::win::print::printers())
    }

    fn with_printers(doc: &str, printers: Vec<PrinterInfo>) -> PrintDialog {
        let sel = printers.iter().position(|p| p.default).unwrap_or(0);
        PrintDialog {
            doc: doc.to_string(),
            printers,
            sel,
            copies: 1,
            range: false,
            from: 1,
            to: 1,
            hot: None,
            hits: Vec::new(),
            file: None,
            pointer: (-1.0, -1.0),
        }
    }

    fn choice(&self, output: Option<PathBuf>) -> Option<Choice> {
        let p = self.printers.get(self.sel)?;
        Some(Choice {
            printer: p.name.clone(),
            copies: self.copies,
            pages: self.range.then_some((self.from, self.to.max(self.from))),
            output,
        })
    }

    /// Print: at once, or first where the file goes.
    fn print(&mut self) -> Outcome {
        let Some(p) = self.printers.get(self.sel) else { return Outcome::Nothing };
        if !p.to_file {
            return self.choice(None).map_or(Outcome::Nothing, Outcome::Chosen);
        }
        let low = p.name.to_lowercase();
        let (filter, ext) = if low.contains("pdf") {
            (Filter::new(tr("PDF files"), "*.pdf"), "pdf")
        } else if low.contains("xps") {
            (Filter::new(tr("XPS documents"), "*.oxps;*.xps"), "oxps")
        } else {
            (Filter::all(), "")
        };
        let stem = std::path::Path::new(&self.doc).file_stem().map_or_else(|| self.doc.clone(), |s| s.to_string_lossy().into_owned());
        let name = if ext.is_empty() { stem } else { format!("{stem}.{ext}") };
        self.file = Some(Box::new(FileDialog::new(Mode::Save, tr("Print"), None, vec![filter], &name)));
        Outcome::Redraw
    }

    fn file_outcome(&mut self, o: crate::files::Outcome) -> Outcome {
        match o {
            crate::files::Outcome::Nothing => Outcome::Nothing,
            crate::files::Outcome::Redraw => Outcome::Redraw,
            crate::files::Outcome::Cancelled => {
                self.file = None;
                Outcome::Redraw
            }
            crate::files::Outcome::Chosen(p) => {
                self.file = None;
                self.choice(p.into_iter().next()).map_or(Outcome::Redraw, Outcome::Chosen)
            }
        }
    }

    // ------------------------------------------------------------ drawing

    /// Draws the dialog over what is in `g`, centred in `full`.
    pub fn draw(&mut self, g: &mut Gfx, full: Rect, pal: &Palette, s: f32) {
        let t = *pal;
        g.fill_rect(full, Color::rgba(0x000000, if is_dark(&t) { 0x90 } else { 0x60 }));
        let w = (520.0 * s).min(full.w - 24.0 * s).max(200.0 * s);
        let h = (440.0 * s).min(full.h - 24.0 * s).max(200.0 * s);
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
        let hot = if self.file.is_some() { None } else { self.hot };
        let mut p = Painter::new(g, pal, s, hot, full);
        let pad = (16.0 * s).round();
        let mut area = Rect::new(panel.x + pad, panel.y + pad, panel.w - 2.0 * pad, panel.h - 2.0 * pad);
        let title = area.take_top((28.0 * s).round());
        let heading = if self.doc.is_empty() { tr("Print").to_string() } else { format!("{} — {}", tr("Print"), self.doc) };
        p.label(&heading, title, 15.0, FontId::Semibold, t.text);
        area.take_top((8.0 * s).round());

        // Print and Cancel at the bottom.
        let buttons = area.take_bottom((30.0 * s).round());
        area.take_bottom((12.0 * s).round());
        let (print, cancel) = (tr("Print"), tr("Cancel"));
        let (bw1, bw2) = (p.text_width(print, 96.0).round(), p.text_width(cancel, 96.0).round());
        let cancel_r = Rect::new(buttons.right() - bw2, buttons.y, bw2, buttons.h);
        let print_r = Rect::new(cancel_r.x - (8.0 * s).round() - bw1, buttons.y, bw1, buttons.h);
        p.button(print_r, print, Hit::Print, !self.printers.is_empty(), true);
        p.button(cancel_r, cancel, Hit::Cancel, true, false);

        // Pages, then copies, from the bottom up; the printers get what is left.
        let range_row = area.take_bottom((30.0 * s).round());
        let all_row = area.take_bottom((28.0 * s).round());
        let pages_head = area.take_bottom((26.0 * s).round());
        area.take_bottom((10.0 * s).round());
        let copies_row = area.take_bottom((30.0 * s).round());
        area.take_bottom((10.0 * s).round());
        p.label(tr("Pages"), pages_head, 12.5, FontId::Semibold, t.text);
        p.choice(all_row.x, all_row.y, all_row.w, tr("All pages"), !self.range, true, Hit::All);
        let used =
            p.choice(range_row.x, range_row.y + (2.0 * s).round(), (150.0 * s).round(), tr("Pages from"), self.range, true, Hit::Range);
        let mut x = range_row.x + used.max(120.0 * s) + (6.0 * s).round();
        x += p.stepper(x, range_row.y + (2.0 * s).round(), &self.from.to_string(), Hit::FromLess, Hit::FromMore);
        let tw = p.g.measure(tr("to"), 12.5 * s, FontId::Regular);
        p.g.text_in(tr("to"), Rect::new(x, range_row.y, tw + 16.0 * s, range_row.h), 12.5 * s, FontId::Regular, t.text, Align::Center);
        x += tw + 16.0 * s;
        p.stepper(x, range_row.y + (2.0 * s).round(), &self.to.max(self.from).to_string(), Hit::ToLess, Hit::ToMore);
        let lw = p.g.measure(tr("Copies"), 12.5 * s, FontId::Semibold) + (14.0 * s).round();
        p.label(tr("Copies"), Rect::new(copies_row.x, copies_row.y, lw, copies_row.h), 12.5, FontId::Semibold, t.text);
        p.stepper(copies_row.x + lw, copies_row.y + (2.0 * s).round(), &self.copies.to_string(), Hit::FewerCopies, Hit::MoreCopies);

        // The printers.
        let head = area.take_top((26.0 * s).round());
        p.label(tr("Printer"), head, 12.5, FontId::Semibold, t.text);
        let list = area;
        p.g.fill_rrect(list, (6.0 * s).round(), t.field);
        p.g.stroke_rrect(list.inset(0.5), (6.0 * s).round(), 1.0, t.border);
        let inner = list.inset((1.0 * s).round());
        let rh = (26.0 * s).round();
        // The list scrolls to keep the printer chosen in view.
        let fits = ((inner.h / rh).floor() as usize).max(1);
        let top = self.sel.saturating_sub(fits - 1);
        p.g.set_clip(Some(inner));
        for (k, pr) in self.printers.iter().enumerate().skip(top).take(fits + 1) {
            let r = Rect::new(inner.x, inner.y + (k - top) as f32 * rh, inner.w, rh);
            if k == self.sel {
                p.g.fill_rect(r, t.accent.with_alpha(0x48));
            } else if p.hot == Some(Hit::Printer(k)) {
                p.g.fill_rect(r, t.hover);
            }
            let name = if pr.default { format!("{} {}", pr.name, tr("(default)")) } else { pr.name.clone() };
            p.label(&name, Rect::new(r.x + (10.0 * s).round(), r.y, r.w - (16.0 * s).round(), r.h), 12.5, FontId::Regular, t.text);
            p.hit(r.intersect(&inner), Hit::Printer(k));
        }
        p.g.set_clip(None);
        if self.printers.is_empty() {
            p.g.text_in(tr("No printers are installed."), inner, 12.5 * s, FontId::Italic, t.dim, Align::Center);
        }
        self.hits = std::mem::take(&mut p.hits);
        if let Some(f) = &mut self.file {
            f.draw(g, full, pal, s);
        }
    }

    // ------------------------------------------------------------ input

    /// The window's event while the dialog shows: None for those it leaves to the window.
    pub fn window_event(&mut self, event: &winit::event::WindowEvent, mods: winit::keyboard::ModifiersState) -> Option<Outcome> {
        use winit::event::{ElementState, MouseButton, WindowEvent};
        if let Some(f) = &mut self.file {
            let o = f.window_event(event, mods)?;
            return Some(self.file_outcome(o));
        }
        Some(match event {
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = (position.x as f32, position.y as f32);
                self.mouse_move(self.pointer.0, self.pointer.1)
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.press(self.pointer.0, self.pointer.1, mods.shift_key())
            }
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::DroppedFile(_) => Outcome::Nothing,
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.key(&event.logical_key),
            WindowEvent::KeyboardInput { .. } => Outcome::Nothing,
            _ => return None,
        })
    }

    pub fn mouse_move(&mut self, x: f32, y: f32) -> Outcome {
        let hot = Painter::hit_at(&self.hits, x, y);
        if hot != self.hot {
            self.hot = hot;
            return Outcome::Redraw;
        }
        Outcome::Nothing
    }

    /// A click; with Shift, the − and + buttons go by ten.
    pub fn press(&mut self, x: f32, y: f32, shift: bool) -> Outcome {
        let step = if shift { 10 } else { 1 };
        let less = |v: u32| v.saturating_sub(step).max(1);
        let more = |v: u32| (v + step).min(9999);
        match Painter::hit_at(&self.hits, x, y) {
            None => return Outcome::Nothing,
            Some(Hit::Printer(k)) => self.sel = k,
            Some(Hit::FewerCopies) => self.copies = less(self.copies).min(999),
            Some(Hit::MoreCopies) => self.copies = more(self.copies).min(999),
            Some(Hit::All) => self.range = false,
            Some(Hit::Range) => self.range = true,
            Some(Hit::FromLess) => {
                self.range = true;
                self.from = less(self.from);
            }
            Some(Hit::FromMore) => {
                self.range = true;
                self.from = more(self.from);
                self.to = self.to.max(self.from);
            }
            Some(Hit::ToLess) => {
                self.range = true;
                self.to = less(self.to.max(self.from)).max(self.from);
            }
            Some(Hit::ToMore) => {
                self.range = true;
                self.to = more(self.to.max(self.from));
            }
            Some(Hit::Print) => return self.print(),
            Some(Hit::Cancel) => return Outcome::Cancelled,
        }
        Outcome::Redraw
    }

    /// Enter prints, Esc cancels, Up and Down choose the printer.
    pub fn key(&mut self, key: &Key) -> Outcome {
        match key {
            Key::Named(NamedKey::Escape) => Outcome::Cancelled,
            Key::Named(NamedKey::Enter) => self.print(),
            Key::Named(NamedKey::ArrowUp) if self.sel > 0 => {
                self.sel -= 1;
                Outcome::Redraw
            }
            Key::Named(NamedKey::ArrowDown) if self.sel + 1 < self.printers.len() => {
                self.sel += 1;
                Outcome::Redraw
            }
            _ => Outcome::Nothing,
        }
    }
}

fn is_dark(t: &Palette) -> bool {
    let c = t.bg;
    (u32::from(c.r) + u32::from(c.g) + u32::from(c.b)) < 3 * 128
}

#[cfg(test)]
mod tests {
    use super::*;

    fn printers() -> Vec<PrinterInfo> {
        vec![
            PrinterInfo { name: "Office".into(), default: true, to_file: false },
            PrinterInfo { name: "Microsoft Print to PDF".into(), default: false, to_file: true },
        ]
    }

    #[test]
    fn prints_on_the_default_printer() {
        let mut d = PrintDialog::with_printers("notes.txt", printers());
        assert_eq!(
            d.key(&Key::Named(NamedKey::Enter)),
            Outcome::Chosen(Choice { printer: "Office".into(), copies: 1, pages: None, output: None })
        );
    }

    #[test]
    fn a_printer_into_files_asks_where_first() {
        let mut d = PrintDialog::with_printers("notes.txt", printers());
        d.key(&Key::Named(NamedKey::ArrowDown));
        d.copies = 2;
        d.range = true;
        (d.from, d.to) = (2, 3);
        assert_eq!(d.key(&Key::Named(NamedKey::Enter)), Outcome::Redraw);
        assert!(d.file.is_some(), "the Save dialog");
        let out = std::env::temp_dir().join("notes.pdf");
        assert_eq!(
            d.file_outcome(crate::files::Outcome::Chosen(vec![out.clone()])),
            Outcome::Chosen(Choice { printer: "Microsoft Print to PDF".into(), copies: 2, pages: Some((2, 3)), output: Some(out) })
        );
        assert!(d.file.is_none());
    }

    /// Draws the dialog in both themes to `target/screens/print-*.png`, to look at.
    #[test]
    #[ignore]
    fn screenshots() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/screens");
        std::fs::create_dir_all(&dir).unwrap();
        for dark in [false, true] {
            let mut g = Gfx::new().unwrap();
            g.resize(800, 560);
            let pal = Palette::new(dark, None);
            g.clear(pal.panel);
            let full = Rect::new(0.0, 0.0, g.width(), g.height());
            let mut d = PrintDialog::new("notes.txt");
            d.range = true;
            (d.from, d.to) = (2, 5);
            d.draw(&mut g, full, &pal, 1.0);
            g.pix.save_png(dir.join(format!("print-{}.png", if dark { "dark" } else { "light" }))).unwrap();
        }
    }
}
