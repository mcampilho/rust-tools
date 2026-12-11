//! The window, drawn each frame: the buttons above, the programs (left),
//! the macros of the program selected and the editor of the macro selected
//! (right), the status bar, and the chooser of programs over it all.
//!
//! Drawing notes where each clickable thing went ([`Drawn`]); the page finds
//! what the pointer is on from it.

use super::gfx::{Align, Color, FontId, Gfx, Rect};
use super::theme::Theme;
use crate::commands::{Command, ACTIONS};
use crate::i18n::{tf, tr};
use crate::keys::{self, Trigger, TRIGGERS};
use crate::macros::Rule;
use crate::page::KeysPage;
use crate::sequence;
use rt_gfx::dialog::{ellipsize, ellipsize_middle};
use rt_ui::controls::{Painter, Palette};
use std::time::Duration;

/// How long the caret stays on, and off.
pub const BLINK: Duration = Duration::from_millis(530);

/// What the pointer is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hot {
    #[default]
    None,
    /// A button above the lists (index into `commands::ACTIONS`).
    Action(usize),
    Slower,
    Faster,
    Program(usize),
    Macro(usize),
    /// Remove the program selected.
    Remove,
    /// Delete the macro selected.
    Delete,
    /// A key of the editor.
    Chip(Trigger),
    /// A state of the window (index into `Rule::ALL`).
    Rule(u8),
    Field,
    /// A program of the chooser.
    Pick(usize),
    PickCancel,
}

/// Where the last frame put things.
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub hits: Vec<(Rect, Hot)>,
    pub prog_list: Rect,
    pub mac_list: Rect,
    /// The rows each list shows at once.
    pub prog_rows: usize,
    pub mac_rows: usize,
    pub pick_rows: usize,
    /// The chooser's panel (empty when closed).
    pub picker: Rect,
    /// The sequence's box, and where each character of it ends (byte
    /// offset, x); the start is `field_x0`.
    pub field: Rect,
    field_x0: f32,
    field_ends: Vec<(usize, f32)>,
}

impl Drawn {
    pub fn hit_at(&self, x: f32, y: f32) -> Hot {
        Painter::hit_at(&self.hits, x, y).unwrap_or_default()
    }

    /// The offset in the sequence nearest to `x`.
    pub fn offset_in_field(&self, _text: &str, x: f32) -> usize {
        let mut best = (0, (x - self.field_x0).abs());
        for &(at, end) in &self.field_ends {
            if (x - end).abs() < best.1 {
                best = (at, (x - end).abs());
            }
        }
        best.0
    }
}

/// A label without its access key and dots.
pub fn plain(label: &str) -> String {
    rt_core::i18n::strip_mnemonic(label).trim_end_matches("...").trim_end_matches('…').to_string()
}

/// A button's label above the lists, in capitals.
pub fn action_label(c: Command, paused: bool) -> String {
    if c == Command::PauseMacros && paused {
        return plain(&tr("&Resume Macros")).to_uppercase();
    }
    plain(&c.label()).to_uppercase()
}

/// The status bar.
pub fn status_text(p: &KeysPage) -> String {
    let state = if p.paused { tr("Macros paused.") } else { tr("Macros on.") };
    let counts = format!(
        "{} · {}",
        tf("{} programs", &[&p.table.programs.len().to_string()]),
        tf("{} macros", &[&p.table.macro_count().to_string()])
    );
    match &p.note {
        Some(n) => format!("{n}   —   {counts}"),
        None => format!("{state}   —   {counts}"),
    }
}

/// `r` narrowed by `d` on the left and right.
fn inset_x(r: Rect, d: f32) -> Rect {
    Rect::new(r.x + d, r.y, (r.w - 2.0 * d).max(0.0), r.h)
}

fn px(s: f32) -> f32 {
    12.5 * s
}

/// The keys of the editor, flowing in `w` from (x, y): their places, and the
/// height they take.
fn chip_places(g: &mut Gfx, x: f32, y: f32, w: f32, s: f32) -> (Vec<Rect>, f32) {
    let (h, gap) = ((26.0 * s).round(), (5.0 * s).round());
    let mut places = vec![Rect::default(); TRIGGERS.len()];
    let mut cy = y;
    for row in keys::rows() {
        let mut cx = x;
        for t in row {
            let cw = (g.measure(&keys::label(t as Trigger), 12.0 * s, FontId::Regular) + 18.0 * s).max(34.0 * s).round();
            if cx > x && cx + cw > x + w {
                cx = x;
                cy += h + gap;
            }
            places[t] = Rect::new(cx, cy, cw, h);
            cx += cw + gap;
        }
        cy += h + gap;
    }
    (places, cy - y)
}

/// The editor's height for a width `w`.
fn editor_height(g: &mut Gfx, w: f32, s: f32) -> f32 {
    let (_, chips) = chip_places(g, 0.0, 0.0, w, s);
    (12.0 + 24.0) * s + chips + (8.0 + 24.0 + 28.0 + 14.0 + 24.0 + 30.0 + 26.0 + 10.0) * s
}

/// Draws the page in `full`; returns what went where.
pub fn draw(g: &mut Gfx, page: &KeysPage, full: Rect, th: &Theme, s: f32) -> Drawn {
    let pal = Palette::new(th.dark, Some(th.accent));
    let hot = page.hot;
    let mut d = Drawn::default();
    let mut p = Painter::new(g, &pal, s, Some(hot), full);
    p.g.fill_rect(full, th.bg);
    let mut area = full;
    let status = area.take_bottom((24.0 * s).round());
    let bar = area.take_top((48.0 * s).round());
    draw_actions(&mut p, page, bar, th, s);
    // The programs.
    let left_w = (260.0 * s).min(area.w * 0.36).round();
    let mut left = area.take_left(left_w);
    p.g.fill_rect(left, th.panel);
    p.g.fill_rect(Rect::new(left.right() - 1.0, left.y, 1.0, left.h), th.border);
    let head = left.take_top((28.0 * s).round());
    p.g.text_in(&tr("Programs"), inset_x(head, 12.0 * s), px(s), FontId::Semibold, th.dim, Align::Left);
    let row_h = (36.0 * s).round();
    d.prog_list = left;
    d.prog_rows = ((left.h / row_h).floor() as usize).max(1);
    p.g.set_clip(Some(left));
    if page.table.programs.is_empty() {
        p.note(&tr("No programs yet."), left.x + 12.0 * s, left.y + 8.0 * s, left.w - 24.0 * s, false);
    }
    for (k, i) in (page.prog_scroll..page.table.programs.len()).enumerate().take(d.prog_rows + 1) {
        let prog = &page.table.programs[i];
        let r = Rect::new(left.x, left.y + k as f32 * row_h, left.w - 1.0, row_h);
        if page.prog == Some(i) {
            p.g.fill_rect(r, th.selection);
        } else if hot == Hot::Program(i) {
            p.g.fill_rect(r, th.hover);
        }
        let n = prog.macros.len().to_string();
        let nw = p.g.measure(&n, px(s), FontId::Regular);
        let text = Rect::new(r.x + 12.0 * s, r.y, r.w - nw - 32.0 * s, r.h);
        let name = ellipsize(p.g, &prog.name, text.w, px(s), FontId::Regular);
        p.g.text_in(&name, text, px(s), FontId::Regular, th.text, Align::Left);
        p.g.text_in(&n, Rect::new(r.right() - nw - 12.0 * s, r.y, nw, r.h), px(s), FontId::Regular, th.dim, Align::Left);
        p.hit(r, Hot::Program(i));
    }
    p.g.set_clip(None);
    // The program selected.
    draw_program(&mut p, page, area, th, s, &mut d);
    // The status bar.
    p.g.fill_rect(status, th.status);
    p.g.fill_rect(Rect::new(status.x, status.y, status.w, 1.0), th.border);
    let text = ellipsize(p.g, &status_text(page), status.w - 20.0 * s, px(s) * 0.95, FontId::Regular);
    let colour = if page.paused { th.warn } else { th.dim };
    p.g.text_in(&text, inset_x(status, 10.0 * s), px(s) * 0.95, FontId::Regular, colour, Align::Left);
    if page.picking.is_some() {
        p.hits.clear();
        draw_picker(&mut p, page, full, th, s, &mut d);
    }
    d.hits = std::mem::take(&mut p.hits);
    d
}

/// The buttons above the lists, and the pause between steps.
fn draw_actions(p: &mut Painter<Hot>, page: &KeysPage, bar: Rect, th: &Theme, s: f32) {
    p.g.fill_rect(bar, th.panel);
    p.g.fill_rect(Rect::new(bar.x, bar.bottom() - 1.0, bar.w, 1.0), th.border);
    let h = (30.0 * s).round();
    let y = (bar.y + (bar.h - h) / 2.0).round();
    let mut x = bar.x + 10.0 * s;
    let on_fill = if th.dark { Color::rgb(0x000000) } else { Color::rgb(0xFFFFFF) };
    for (i, &c) in ACTIONS.iter().enumerate() {
        let label = action_label(c, page.paused);
        let w = (p.g.measure(&label, px(s), FontId::Semibold) + 32.0 * s).round();
        let r = Rect::new(x, y, w, h);
        x += w + 6.0 * s;
        let enabled = page.enabled(c);
        let lit = enabled && p.hot == Some(Hot::Action(i));
        let fill = match c {
            Command::AddProgram => Some(th.accent),
            Command::PauseMacros if page.paused => Some(th.warn),
            _ => None,
        };
        match fill {
            Some(f) => {
                p.g.fill_rrect(r, 5.0 * s, if lit { f.mix(th.bg, 0.18) } else { f });
                p.g.text_in(&label, r, px(s), FontId::Semibold, on_fill, Align::Center);
            }
            None => {
                p.g.fill_rrect(r, 5.0 * s, if lit { th.hover } else { th.bg });
                p.g.stroke_rrect(r, 5.0 * s, 1.0, if lit { th.accent } else { th.border });
                p.g.text_in(&label, r, px(s), FontId::Semibold, if enabled { th.text } else { th.dim }, Align::Center);
            }
        }
        if enabled {
            p.hit(r, Hot::Action(i));
        }
    }
    // The pause between steps, at the right.
    let value = tf("{} ms", &[&page.delay.to_string()]);
    let label = tr("Pause between steps:");
    let vw = p.g.measure(&value, px(s), FontId::Semibold).max(28.0 * s) + 12.0 * s + 52.0 * s;
    let lw = p.g.measure(&label, px(s), FontId::Regular);
    let sx = bar.right() - 12.0 * s - vw;
    if sx - lw - 8.0 * s > x + 10.0 * s {
        p.g.text_in(&label, Rect::new(sx - lw - 8.0 * s, bar.y, lw, bar.h), px(s), FontId::Regular, th.dim, Align::Left);
        p.stepper(sx, (bar.y + (bar.h - 26.0 * s) / 2.0).round(), &value, Hot::Faster, Hot::Slower);
    }
}

/// The program selected: its name, its macros, and the editor.
fn draw_program(p: &mut Painter<Hot>, page: &KeysPage, mut area: Rect, th: &Theme, s: f32, d: &mut Drawn) {
    let pad = 14.0 * s;
    let Some(prog) = page.program() else {
        let r = area.inset(pad);
        let text = tr("Choose ADD PROGRAM to give a program running its key macros.");
        p.note(&text, r.x, r.y + 8.0 * s, r.w, false);
        return;
    };
    // The name and the path, and Remove.
    let head = area.take_top((58.0 * s).round());
    let bw = p.text_width(&plain(&Command::RemoveProgram.label()), 110.0);
    let br = Rect::new(head.right() - pad - bw, head.y + (head.h - 28.0 * s) / 2.0, bw, (28.0 * s).round());
    p.button(br, &plain(&Command::RemoveProgram.label()), Hot::Remove, true, false);
    let tw = br.x - head.x - 2.0 * pad;
    let name = ellipsize(p.g, &prog.name, tw, 15.0 * s, FontId::Semibold);
    p.g.text_in(&name, Rect::new(head.x + pad, head.y + 8.0 * s, tw, 22.0 * s), 15.0 * s, FontId::Semibold, th.text, Align::Left);
    let path = ellipsize_middle(p.g, &prog.path.display().to_string(), tw, 11.5 * s, FontId::Regular);
    p.g.text_in(&path, Rect::new(head.x + pad, head.y + 31.0 * s, tw, 18.0 * s), 11.5 * s, FontId::Regular, th.dim, Align::Left);
    // The editor, at the bottom.
    let editor = if page.mac.is_some() {
        let h = editor_height(p.g, area.w - 2.0 * pad, s).min((area.h - 26.0 * s * 4.0).max(0.0)).round();
        Some(area.take_bottom(h))
    } else {
        None
    };
    // The macros.
    let header = area.take_top((26.0 * s).round());
    p.g.fill_rect(header, th.header);
    p.g.fill_rect(Rect::new(header.x, header.y, header.w, 1.0), th.border);
    p.g.fill_rect(Rect::new(header.x, header.bottom() - 1.0, header.w, 1.0), th.border);
    let key_w = (130.0 * s).round();
    let rule_w = (170.0 * s).round();
    let cols = [(tr("Key"), header.x + pad, key_w), (tr("Window"), header.x + pad + key_w, rule_w)];
    for (t, x, w) in &cols {
        p.g.text_in(t, Rect::new(*x, header.y, *w, header.h), px(s), FontId::Semibold, th.dim, Align::Left);
    }
    let seq_x = header.x + pad + key_w + rule_w;
    let seq_w = header.right() - seq_x - pad;
    p.g.text_in(&tr("Sequence"), Rect::new(seq_x, header.y, seq_w, header.h), px(s), FontId::Semibold, th.dim, Align::Left);
    let row_h = (26.0 * s).round();
    d.mac_list = area;
    d.mac_rows = ((area.h / row_h).floor() as usize).max(1);
    p.g.set_clip(Some(area));
    if prog.macros.is_empty() {
        p.note(&tr("No macros yet: NEW MACRO adds one."), area.x + pad, area.y + 8.0 * s, area.w - 2.0 * pad, false);
    }
    for (k, i) in (page.mac_scroll..prog.macros.len()).enumerate().take(d.mac_rows + 1) {
        let m = &prog.macros[i];
        let r = Rect::new(area.x, area.y + k as f32 * row_h, area.w, row_h);
        if page.mac == Some(i) {
            p.g.fill_rect(r, th.selection);
        } else if p.hot == Some(Hot::Macro(i)) {
            p.g.fill_rect(r, th.hover);
        }
        p.g.text_in(
            &keys::label(m.trigger),
            Rect::new(r.x + pad, r.y, key_w - 8.0 * s, r.h),
            px(s),
            FontId::Semibold,
            th.text,
            Align::Left,
        );
        let rule = ellipsize(p.g, &tr(m.rule.label_key()), rule_w - 10.0 * s, px(s), FontId::Regular);
        p.g.text_in(&rule, Rect::new(r.x + pad + key_w, r.y, rule_w, r.h), px(s), FontId::Regular, th.dim, Align::Left);
        let (text, colour) = match m.steps() {
            Ok(steps) if steps.is_empty() => (tr("(nothing to type)"), th.dim),
            Ok(_) => (m.text.clone(), th.text),
            Err(e) => (format!("{}  —  {}", m.text, e.message()), th.warn),
        };
        let text = ellipsize(p.g, &text, seq_w, px(s), FontId::Regular);
        p.g.text_in(&text, Rect::new(seq_x, r.y, seq_w, r.h), px(s), FontId::Regular, colour, Align::Left);
        p.hit(r, Hot::Macro(i));
    }
    p.g.set_clip(None);
    if let (Some(e), Some(m)) = (editor, page.selected()) {
        draw_editor(p, page, m.trigger, m.rule, e, th, s, d);
    }
}

/// The editor of the macro selected.
#[allow(clippy::too_many_arguments)]
fn draw_editor(p: &mut Painter<Hot>, page: &KeysPage, trigger: Trigger, rule: Rule, area: Rect, th: &Theme, s: f32, d: &mut Drawn) {
    p.g.fill_rect(area, th.panel);
    p.g.fill_rect(Rect::new(area.x, area.y, area.w, 1.0), th.border);
    let pad = 14.0 * s;
    let (x, w) = (area.x + pad, area.w - 2.0 * pad);
    p.g.set_clip(Some(area));
    let mut y = area.y + 12.0 * s;
    // The key, and Delete.
    p.heading(&tr("Key that starts it"), x, y, w);
    let label = plain(&Command::DeleteMacro.label());
    let bw = p.text_width(&label, 100.0);
    p.button(Rect::new(x + w - bw, y - 2.0 * s, bw, (26.0 * s).round()), &label, Hot::Delete, true, false);
    y += 24.0 * s + 4.0 * s;
    let used = page.program().map(|p| p.used()).unwrap_or_default();
    let (places, h) = chip_places(p.g, x, y, w, s);
    for (t, r) in places.iter().enumerate() {
        let t = t as Trigger;
        let other = t != trigger && used.contains(&t);
        p.button(*r, &keys::label(t), Hot::Chip(t), !other, t == trigger);
    }
    y += h + 4.0 * s;
    // The window.
    p.heading(&tr("Window in front"), x, y, w);
    y += 24.0 * s;
    let buttons: Vec<rt_ui::controls::Button<Hot>> =
        Rule::ALL.iter().enumerate().map(|(i, r)| (tr(r.label_key()), Hot::Rule(i as u8), true, *r == rule)).collect();
    p.segments(x, y, w, &buttons, 200.0);
    y += 28.0 * s + 14.0 * s;
    // The sequence.
    p.heading(&tr("Sequence"), x, y, w);
    y += 24.0 * s;
    let field = Rect::new(x, y, w, (30.0 * s).round());
    draw_field(p, page, field, th, s, d);
    y += field.h + 4.0 * s;
    let (text, colour) = match sequence::parse(&page.edit.text) {
        Ok(steps) if steps.is_empty() => (tr("For example: CTRL+H amanha TAB amanhã ENTER  (F1: how to write sequences)"), th.dim),
        Ok(steps) => match crate::lists::missing(page.dir(), &steps) {
            missing if missing.is_empty() => (sequence::describe(&steps), th.good),
            missing => {
                let names = missing.iter().map(|n| format!("<{n}>")).collect::<Vec<_>>().join(", ");
                (format!("{}  —  {}", sequence::describe(&steps), tf("Missing or empty list: {}", &[&names])), th.warn)
            }
        },
        Err(e) => (e.message(), th.warn),
    };
    let text = ellipsize(p.g, &text, w, 11.5 * s, FontId::Regular);
    p.g.text_in(&text, Rect::new(x, y, w, 20.0 * s), 11.5 * s, FontId::Regular, colour, Align::Left);
    p.g.set_clip(None);
}

/// The sequence's box: its text scrolled so the caret shows, the selection,
/// the caret.
fn draw_field(p: &mut Painter<Hot>, page: &KeysPage, r: Rect, th: &Theme, s: f32, d: &mut Drawn) {
    let edit = &page.edit;
    let focus = page.editing;
    let size = 13.0 * s;
    let font = FontId::Regular;
    p.g.fill_rrect(r, 4.0 * s, if th.dark { Color::rgb(0x161616) } else { Color::rgb(0xFFFFFF) });
    p.g.stroke_rrect(r.inset(0.5), 4.0 * s, if focus { 1.5 } else { 1.0 }, if focus { th.accent } else { th.border });
    let inner = inset_x(r, 8.0 * s);
    let before = p.g.measure(&edit.text[..edit.caret.min(edit.text.len())], size, font);
    let x0 = inner.x - (before - (inner.w - 4.0 * s)).max(0.0);
    p.g.set_clip(Some(r.inset(1.0)));
    if let Some((a, b)) = edit.selection() {
        let from = p.g.measure(&edit.text[..a], size, font);
        let to = p.g.measure(&edit.text[..b], size, font);
        p.g.fill_rect(Rect::new(x0 + from, r.y + 5.0 * s, to - from, r.h - 10.0 * s), th.accent.with_alpha(0x50));
    }
    let wide = p.g.measure(&edit.text, size, font) + 8.0 * s;
    p.g.text_in(&edit.text, Rect::new(x0, r.y, wide, r.h), size, font, th.text, Align::Left);
    if focus && page.caret {
        p.g.fill_rect(Rect::new((x0 + before).round(), r.y + 6.0 * s, (1.0 * s).max(1.0), r.h - 12.0 * s), th.text);
    }
    p.g.set_clip(None);
    d.field = r;
    d.field_x0 = x0;
    d.field_ends =
        edit.text.char_indices().map(|(i, c)| (i + c.len_utf8(), x0 + p.g.measure(&edit.text[..i + c.len_utf8()], size, font))).collect();
    p.hit(r, Hot::Field);
}

/// The chooser of programs, over the page.
fn draw_picker(p: &mut Painter<Hot>, page: &KeysPage, full: Rect, th: &Theme, s: f32, d: &mut Drawn) {
    let Some(pk) = &page.picking else { return };
    p.g.fill_rect(full, Color::rgba(0x000000, 0x60));
    let w = (640.0 * s).min(full.w - 40.0 * s).round();
    let h = (full.h * 0.82).min(640.0 * s).round();
    let panel = Rect::new((full.x + (full.w - w) / 2.0).round(), (full.y + (full.h - h) / 2.0).round(), w, h);
    d.picker = panel;
    p.g.fill_rrect(panel, 8.0 * s, th.bg);
    p.g.stroke_rrect(panel, 8.0 * s, 1.0, th.border);
    let pad = 16.0 * s;
    let mut inner = panel.inset(pad);
    p.g.text_in(&tr("Choose a program"), inner.take_top(26.0 * s), 15.0 * s, FontId::Semibold, th.text, Align::Left);
    let note = tr("Programs running now with a window. A key starts a macro only while the program is in front.");
    let y = p.note(&note, inner.x, inner.y, inner.w, false);
    inner.take_top(y - inner.y + 6.0 * s);
    let foot = inner.take_bottom(40.0 * s);
    let cancel = tr("Cancel");
    let bw = p.text_width(&cancel, 96.0);
    p.button(Rect::new(foot.right() - bw, foot.bottom() - 30.0 * s, bw, 30.0 * s), &cancel, Hot::PickCancel, true, false);
    let list = inner;
    p.g.fill_rect(list, th.panel);
    let row_h = (42.0 * s).round();
    d.pick_rows = ((list.h / row_h).floor() as usize).max(1);
    let Some(items) = &pk.list else {
        p.note(&tr("Looking at the programs running…"), list.x + 10.0 * s, list.y + 10.0 * s, list.w - 20.0 * s, false);
        return;
    };
    if items.is_empty() {
        p.note(&tr("No program with a window is running."), list.x + 10.0 * s, list.y + 10.0 * s, list.w - 20.0 * s, false);
    }
    p.g.set_clip(Some(list));
    for (k, i) in (pk.scroll..items.len()).enumerate().take(d.pick_rows + 1) {
        let c = &items[i];
        let r = Rect::new(list.x, list.y + k as f32 * row_h, list.w, row_h);
        if pk.sel == Some(i) {
            p.g.fill_rect(r, th.selection);
        } else if p.hot == Some(Hot::Pick(i)) && !c.locked {
            p.g.fill_rect(r, th.hover);
        }
        let colour = if c.locked { th.dim } else { th.text };
        let right = if c.locked { tr("Administrator only") } else { String::new() };
        let rw = p.g.measure(&right, 11.5 * s, FontId::Regular);
        let tw = r.w - rw - 34.0 * s;
        let name = ellipsize(p.g, &c.name, tw, px(s), FontId::Semibold);
        p.g.text_in(&name, Rect::new(r.x + 12.0 * s, r.y + 3.0 * s, tw, 20.0 * s), px(s), FontId::Semibold, colour, Align::Left);
        let path = ellipsize_middle(p.g, &c.path.display().to_string(), tw, 11.0 * s, FontId::Regular);
        p.g.text_in(&path, Rect::new(r.x + 12.0 * s, r.y + 21.0 * s, tw, 18.0 * s), 11.0 * s, FontId::Regular, th.dim, Align::Left);
        if c.locked {
            p.g.text_in(&right, Rect::new(r.right() - rw - 12.0 * s, r.y, rw, r.h), 11.5 * s, FontId::Regular, th.warn, Align::Left);
        } else {
            p.hit(r, Hot::Pick(i));
        }
    }
    p.g.set_clip(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set_lang, Lang};
    use std::path::PathBuf;
    use tiny_skia::Pixmap;

    /// Draws the window to `target/screens/*.png` for a visual check:
    /// `cargo test -p rkeys --lib screenshots -- --ignored`.
    #[test]
    #[ignore]
    fn screenshots() {
        let Ok(mut g) = Gfx::new() else { return };
        let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("screens");
        std::fs::create_dir_all(&out).unwrap();
        let icon_px = crate::ui::appicon::render(256);
        let mut icon = Pixmap::new(256, 256).unwrap();
        for (d, s) in icon.pixels_mut().iter_mut().zip(icon_px.chunks(4)) {
            *d = tiny_skia::ColorU8::from_rgba(s[0], s[1], s[2], s[3]).premultiply();
        }
        icon.save_png(out.join("icon.png")).unwrap();
        let mut shot = |name: &str, page: &mut KeysPage, dark: bool, w: u32, h: u32| {
            g.resize(w, h);
            let th = Theme::new(dark, None);
            page.render(&mut g, Rect::new(0.0, 0.0, w as f32, h as f32), &th, 1.0);
            g.pix.save_png(out.join(format!("{name}.png"))).unwrap();
        };
        set_lang(Lang::EnUS);
        let mut page = crate::page::tests::sample("shots");
        page.note = Some("10:42:07 F10 in rpad".into());
        shot("main", &mut page, false, 1100, 720);
        page.editing = true;
        page.hot = Hot::Chip(3);
        shot("main-dark", &mut page, true, 1100, 720);
        page.select_macro(Some(2));
        page.paused = true;
        shot("error", &mut page, false, 1100, 720);
        set_lang(Lang::PtPT);
        page.select_macro(Some(0));
        page.paused = false;
        shot("main-pt", &mut page, false, 900, 640);
        page.add_program();
        page.event(crate::page::Event::Candidates(
            page.picking.as_ref().map_or(0, |_| 1),
            vec![
                crate::picker::Candidate { name: "Brave".into(), path: r"C:\Program Files\Brave\brave.exe".into(), locked: false },
                crate::picker::Candidate { name: "Registry Editor".into(), path: r"C:\Windows\regedit.exe".into(), locked: true },
                crate::picker::Candidate {
                    name: "rpad".into(),
                    path: r"C:\Users\me\scoop\apps\rpad\current\rpad.exe".into(),
                    locked: false,
                },
            ],
        ));
        shot("picker-pt", &mut page, false, 900, 640);
        set_lang(Lang::EnUS);
        // This computer's programs, as the chooser lists them.
        let me = std::env::current_exe().unwrap_or_default();
        let list = crate::picker::candidates(&crate::picker::look(), false, &me, &mut |p| crate::picker::name_of(p));
        page.add_program();
        page.event(crate::page::Event::Candidates(2, list));
        shot("picker-here", &mut page, true, 1100, 720);
        // Lists: one there, one missing.
        page.picking = None;
        let folder = crate::lists::folder(page.dir());
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(crate::lists::file(page.dir(), "phrases 1"), "good morning\nsee you tomorrow\n").unwrap();
        page.table.programs[0].macros[0].text = "CTRL+F <phrases 1> ENTER".into();
        page.table.programs[0].macros[1].text = "<?phrases 1> TAB <names>".into();
        page.select_program(Some(0));
        page.select_macro(Some(0));
        shot("lists", &mut page, false, 1100, 720);
        page.select_macro(Some(1));
        shot("lists-missing", &mut page, false, 1100, 720);
    }
}
