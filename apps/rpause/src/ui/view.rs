//! The window, drawn each frame: the buttons (or what is being done), the
//! buttons of the kinds of program, the list by kind, the details of the
//! row selected, and the status bar.
//!
//! [`layout`] decides where things go; the page uses the same [`Layout`] to
//! find what the pointer is on.

use super::gfx::{Align, Color, FontId, Gfx, Rect};
use super::theme::Theme;
use crate::app::{App, Item, Row, Status};
use crate::category::Category;
use crate::commands::Command;
use crate::i18n::{tf, tr};
use crate::state::Mode;
use rt_gfx::dialog::{ellipsize, ellipsize_middle, wrap_words};
use rt_ui::columns::{Span, Widths};

/// What the pointer is on, for hover effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Hot {
    #[default]
    None,
    /// A button above the list (index into `commands::ACTIONS`).
    Action(usize),
    /// A button of a kind (index into `Category::ALL`).
    Kind(usize),
    /// A row's box.
    Check(usize),
    Row(usize),
    Details,
    /// The line between two headers.
    Grip,
}

impl Hot {
    pub fn clickable(self) -> bool {
        !matches!(self, Hot::None | Hot::Row(_) | Hot::Details | Hot::Grip)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub full: Rect,
    /// The drawn menu bar (not on Windows).
    pub bar: Rect,
    pub status: Rect,
    pub action_bar: Rect,
    pub actions: Vec<Rect>,
    /// The buttons of the kinds, one per `Category::ALL` (empty: not shown).
    pub kind_bar: Rect,
    pub kinds: Vec<Rect>,
    pub header: Rect,
    /// Columns: processes, memory, state (x, width); the name takes the rest.
    pub procs_col: (f32, f32),
    pub memory_col: (f32, f32),
    pub state_col: (f32, f32),
    pub list: Rect,
    pub row_h: f32,
    pub track: Rect,
    /// The services' pane (as administrator): its bar of buttons, its list
    /// and scroll bar (all empty without it).
    pub service_bar: Rect,
    pub service_list: Rect,
    pub service_track: Rect,
    /// The details of the row selected (empty when the window is narrow).
    pub details: Rect,
}

impl Layout {
    pub fn row_at(&self, app: &App, x: f32, y: f32) -> Option<usize> {
        if self.row_h <= 0.0 {
            return None;
        }
        if self.list.contains(x, y) {
            let i = app.scroll + ((y - self.list.y) / self.row_h) as usize;
            return (i < app.split).then_some(i);
        }
        if self.service_list.contains(x, y) {
            let i = app.split + app.service_scroll + ((y - self.service_list.y) / self.row_h) as usize;
            return (i < app.rows.len()).then_some(i);
        }
        None
    }

    /// The rows the services' list shows at once.
    pub fn service_rows(&self) -> usize {
        if self.row_h <= 0.0 {
            return 1;
        }
        ((self.service_list.h / self.row_h).floor() as usize).max(1)
    }

    /// Where a row's box is, across: (from, to).
    pub fn check_area(&self, app: &App, row: usize) -> (f32, f32) {
        let indent = if matches!(app.rows.get(row), Some(Row::Item(_))) { 22.0 * self.scale() } else { 0.0 };
        let x = self.list.x + indent;
        (x, x + self.row_h * 1.25)
    }

    /// The columns, left to right, as [`rt_ui::columns`] takes them.
    pub fn spans(&self) -> Vec<Span> {
        let s = self.scale();
        let fixed = |key, (x, w): (f32, f32)| Span::new(key, x, w, MIN_COL * s);
        vec![
            Span::elastic("name", self.list.x, self.procs_col.0 - self.list.x, MIN_NAME * s),
            fixed("procs", self.procs_col),
            fixed("memory", self.memory_col),
            fixed("state", self.state_col),
        ]
    }

    fn scale(&self) -> f32 {
        self.row_h / 26.0
    }

    pub fn page_rows(&self) -> usize {
        if self.row_h <= 0.0 {
            return 1;
        }
        ((self.list.h / self.row_h).floor() as usize).max(1)
    }
}

/// A kind's name as a heading of the list.
pub fn category_label(c: Category) -> String {
    rt_core::i18n::strip_mnemonic(&tr(c.label_key()))
}

/// A command's label on a button: no access key, no dots; those that pause
/// and start again in capitals, as asked.
pub fn action_label(c: Command) -> String {
    let text = rt_core::i18n::strip_mnemonic(&c.label()).trim_end_matches("...").trim_end_matches('…').to_string();
    if matches!(c, Command::Kill | Command::Suspend | Command::Restart | Command::StopServices | Command::RestartServices) {
        text.to_uppercase()
    } else {
        text
    }
}

/// Red: what is paused, or did not work.
pub fn red(th: &Theme) -> Color {
    if th.dark {
        Color::rgb(0xF1707B)
    } else {
        Color::rgb(0xC42B1C)
    }
}

fn px(s: f32) -> f32 {
    12.5 * s
}

/// The least a column may be made, unscaled.
const MIN_COL: f32 = 40.0;
/// What the name keeps when another column grows, unscaled.
const MIN_NAME: f32 = 180.0;

/// Where everything goes in a window of `full` at scale `s`; `widths` are
/// the ones the user gave the columns.
pub fn layout(g: &mut Gfx, app: &App, full: Rect, s: f32, menu_bar: bool, widths: &Widths) -> Layout {
    let mut l = Layout { full, ..Layout::default() };
    let mut area = full;
    if menu_bar {
        l.bar = area.take_top((28.0 * s).round());
    }
    l.status = area.take_bottom((24.0 * s).round());
    l.action_bar = area.take_top((46.0 * s).round());
    let p = px(s);
    let h = (30.0 * s).round();
    if app.busy.is_none() {
        let b = l.action_bar;
        let y = (b.y + (b.h - h) / 2.0).round();
        let mut x = b.x + 10.0 * s;
        for &c in &crate::commands::ACTIONS {
            // The services' buttons are on the services' bar, placed below.
            if crate::commands::service_action(c) {
                l.actions.push(Rect::default());
                continue;
            }
            let w = (g.measure(&action_label(c), p, FontId::Semibold) + 32.0 * s).round();
            let r = Rect::new(x, y, w, h);
            l.actions.push(if r.right() <= b.right() - 10.0 * s { r } else { Rect::default() });
            x += w + 6.0 * s;
        }
    }
    // The kinds there are in the list, as buttons.
    l.kind_bar = area.take_top((38.0 * s).round());
    {
        let b = l.kind_bar;
        let kh = (26.0 * s).round();
        let y = (b.y + (b.h - kh) / 2.0).round();
        let mut x = b.x + 10.0 * s;
        for c in Category::ALL {
            // The services have their own pane.
            if c == Category::Services || app.category_items(c).is_empty() {
                l.kinds.push(Rect::default());
                continue;
            }
            let w = (g.measure(&tr(c.short_key()), p * 0.95, FontId::Regular) + 26.0 * s).round();
            let r = Rect::new(x, y, w, kh);
            l.kinds.push(if r.right() <= b.right() - 10.0 * s { r } else { Rect::default() });
            x += w + 6.0 * s;
        }
    }
    if area.w >= 860.0 * s {
        let dw = (380.0 * s).min(area.w * 0.42).round();
        l.details = area.take_right(dw);
    }
    l.header = area.take_top((26.0 * s).round());
    l.row_h = (26.0 * s).round();
    if app.services_pane() {
        // Below the programs: the services' bar and list, as tall as their
        // rows, from 3 rows up to 45 % of the room.
        let rows = (app.rows.len() - app.split).max(3) as f32;
        let room = area.h - (46.0 * s).round();
        let list_h = (rows * l.row_h).min(room * 0.45).max((3.0 * l.row_h).min(room * 0.5)).round();
        let mut pane = area.take_bottom(list_h);
        l.service_bar = area.take_bottom((46.0 * s).round());
        l.service_track = pane.take_right((10.0 * s).round());
        l.service_list = pane;
        if app.busy.is_none() {
            let b = l.service_bar;
            let y = (b.y + (b.h - h) / 2.0).round();
            let mut x = b.x + 10.0 * s;
            for (k, &c) in crate::commands::ACTIONS.iter().enumerate() {
                if crate::commands::service_action(c) {
                    let w = (g.measure(&action_label(c), p, FontId::Semibold) + 32.0 * s).round();
                    let r = Rect::new(x, y, w, h);
                    l.actions[k] = if r.right() <= b.right() - 10.0 * s { r } else { Rect::default() };
                    x += w + 6.0 * s;
                }
            }
        }
    }
    l.track = area.take_right((10.0 * s).round());
    l.list = area;
    // The name takes what the others leave, and never less than its least:
    // widths chosen in a wider window shrink alike in a narrower one.
    use rt_ui::columns::Def;
    let mut defs = vec![Def::elastic("name", MIN_NAME), Def::fixed("procs", 80.0), Def::fixed("memory", 90.0)];
    if area.w >= 560.0 * s {
        defs.push(Def::fixed("state", 190.0));
    }
    let spans = rt_ui::columns::lay(area.x, area.w, s, &defs, widths);
    let at = |key: &str| spans.iter().find(|c| c.key == key).map_or((area.right(), 0.0), |c| (c.x, c.w));
    l.procs_col = at("procs");
    l.memory_col = at("memory");
    l.state_col = at("state");
    l
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tick {
    Off,
    On,
    /// Some of a kind.
    Some,
}

/// A box to tick, at `x`, centred on `cy`.
fn check_box(g: &mut Gfx, x: f32, cy: f32, th: &Theme, s: f32, state: Tick, usable: bool) {
    let b = (15.0 * s).round();
    let r = Rect::new(x.round(), (cy - b / 2.0).round(), b, b);
    let fg = if th.dark { Color::rgb(0x000000) } else { Color::rgb(0xFFFFFF) };
    let accent = if usable { th.accent } else { th.dim.with_alpha(0x80) };
    match state {
        Tick::On => {
            g.fill_rrect(r, 3.0 * s, accent);
            let pts = [(r.x + b * 0.24, r.y + b * 0.52), (r.x + b * 0.43, r.y + b * 0.70), (r.x + b * 0.77, r.y + b * 0.32)];
            g.polyline(&pts, 1.8 * s, fg, false);
        }
        Tick::Some => {
            g.fill_rrect(r, 3.0 * s, accent);
            g.fill_rect(Rect::new(r.x + b * 0.25, (r.center_y() - 1.0 * s).round(), b * 0.5, (2.0 * s).round()), fg);
        }
        Tick::Off => {
            g.fill_rrect(r, 3.0 * s, th.bg);
            g.stroke_rrect(r, 3.0 * s, 1.0, if usable { th.dim } else { th.dim.with_alpha(0x60) });
        }
    }
}

/// Memory as shown.
pub fn memory_text(bytes: u64) -> String {
    if bytes == 0 {
        String::new()
    } else {
        rt_scan::format::size(bytes)
    }
}

/// What the State column says of a program.
pub fn status_text_of(it: &Item) -> String {
    match &it.status {
        Status::Running if it.group.as_ref().is_some_and(|g| g.locked) => tr("Administrator only"),
        Status::Running if it.group.as_ref().and_then(|g| g.service.as_ref()).is_some_and(|s| s.paused) => tr("Paused"),
        Status::Running => String::new(),
        Status::Working => tr("Working…"),
        Status::Closed if it.service() && it.group.is_some() => tr("Stopped; it runs again"),
        Status::Closed if it.service() => tr("Stopped: to start again"),
        Status::Closed if it.group.is_some() => tr("Closed; it runs again"),
        Status::Closed => tr("Closed: to start again"),
        Status::Suspended if it.group.is_none() => tr("Suspended; it ended meanwhile"),
        Status::Suspended => tr("Suspended"),
        Status::NotClosed => tr("Did not close"),
        Status::Restarted => tr("Started again"),
        Status::Failed(why) => tf("Did not work: {}", &[why]),
    }
}

/// The colour of a program's State, and of its row's tint (None: none).
fn colours(it: &Item, th: &Theme) -> (Color, Option<Color>) {
    match &it.status {
        Status::Closed | Status::Suspended | Status::Failed(_) => (red(th), Some(red(th).with_alpha(0x22))),
        Status::Restarted => (th.good, Some(th.good.with_alpha(0x22))),
        Status::Working | Status::NotClosed => (th.warn, Some(th.warn.with_alpha(0x1C))),
        Status::Running => (th.dim, None),
    }
}

/// The buttons above the list, or what is being done.
fn draw_actions(g: &mut Gfx, app: &App, l: &Layout, th: &Theme, s: f32, hot: Hot, enabled: &dyn Fn(Command) -> bool) {
    let b = l.action_bar;
    g.fill_rect(b, th.panel);
    g.fill_rect(Rect::new(b.x, b.bottom() - 1.0, b.w, 1.0), th.border);
    let p = px(s);
    if let Some(busy) = &app.busy {
        let n = (busy.done + 1).min(busy.total).to_string();
        let total = busy.total.to_string();
        let text = match busy.what {
            0 => tf("Closing {} ({} of {})…", &[&busy.name, &n, &total]),
            1 => tf("Suspending {} ({} of {})…", &[&busy.name, &n, &total]),
            2 => tf("Starting {} again ({} of {})…", &[&busy.name, &n, &total]),
            4 => tf("Stopping {} ({} of {})…", &[&busy.name, &n, &total]),
            _ => tf("Ending {} ({} of {})…", &[&busy.name, &n, &total]),
        };
        let (cx, cy, rad) = (b.x + 22.0 * s, b.center_y() - 1.0 * s, 7.0 * s);
        let start = busy.phase * std::f32::consts::TAU * 2.0;
        g.polyline(
            &(0..=24)
                .map(|i| (cx + rad * (start + i as f32 / 24.0 * 4.4).cos(), cy + rad * (start + i as f32 / 24.0 * 4.4).sin()))
                .collect::<Vec<_>>(),
            2.0 * s,
            th.accent,
            false,
        );
        let room = Rect::new(b.x + 38.0 * s, b.y, b.w - 52.0 * s, b.h);
        let text = ellipsize(g, &text, room.w, p, FontId::Semibold);
        g.text_in(&text, room, p, FontId::Semibold, th.text, Align::Left);
        let bar = Rect::new(b.x, b.bottom() - (4.0 * s).round(), b.w, (4.0 * s).round());
        g.fill_rect(bar, th.bar_track);
        g.fill_rect(Rect::new(bar.x, bar.y, (bar.w * app.progress()).round(), bar.h), th.accent);
        return;
    }
    let fg_on_fill = if th.dark { Color::rgb(0x000000) } else { Color::rgb(0xFFFFFF) };
    for (i, (r, c)) in l.actions.iter().zip(crate::commands::ACTIONS).enumerate() {
        if r.w <= 0.0 {
            continue;
        }
        let on = enabled(c);
        let lit = on && hot == Hot::Action(i);
        // Kill and Stop are red, Restart green: filled when they can be used.
        let fill = match c {
            Command::Kill | Command::StopServices => Some(red(th)),
            Command::Restart | Command::RestartServices => Some(th.good),
            Command::Suspend => Some(th.accent),
            _ => None,
        };
        if let (Some(fill), true) = (fill, on) {
            g.fill_rrect(*r, 5.0 * s, if lit { fill.mix(th.bg, 0.18) } else { fill });
            g.text_in(&action_label(c), *r, p, FontId::Semibold, fg_on_fill, Align::Center);
            continue;
        }
        g.fill_rrect(*r, 5.0 * s, if lit { th.hover } else { th.panel });
        g.stroke_rrect(*r, 5.0 * s, 1.0, if lit { th.accent } else { th.border });
        g.text_in(&action_label(c), *r, p, FontId::Semibold, if on { th.text } else { th.dim.with_alpha(0x80) }, Align::Center);
    }
    // How many are ticked, and paused.
    let text = summary(app);
    let w = g.measure(&text, p, FontId::Semibold);
    let x0 = l.actions.iter().filter(|r| r.y < b.bottom()).map(|r| r.right()).fold(b.x, f32::max) + 12.0 * s;
    if b.right() - 12.0 * s - w > x0 {
        g.text_in(&text, Rect::new(b.right() - 12.0 * s - w, b.y, w, b.h), p, FontId::Semibold, th.dim, Align::Left);
    }
}

/// "3 ticked · 2 paused".
fn summary(app: &App) -> String {
    let ticked = app.items.iter().filter(|it| it.ticked).count();
    let mut text = tf("{} ticked", &[&ticked.to_string()]);
    let paused = app.paused_count();
    if paused > 0 {
        text += &format!(" · {}", tf("{} paused", &[&paused.to_string()]));
    }
    text
}

/// The buttons of the kinds: filled when all of a kind are ticked.
fn draw_kinds(g: &mut Gfx, app: &App, l: &Layout, th: &Theme, s: f32, hot: Hot) {
    let b = l.kind_bar;
    g.fill_rect(b, th.bg);
    g.fill_rect(Rect::new(b.x, b.bottom() - 1.0, b.w, 1.0), th.border);
    let p = px(s) * 0.95;
    let idle = app.busy.is_none();
    for (i, (r, c)) in l.kinds.iter().zip(Category::ALL).enumerate() {
        if r.w <= 0.0 {
            continue;
        }
        let (some, all) = app.category_tick(c);
        let lit = idle && hot == Hot::Kind(i);
        let radius = r.h / 2.0;
        let fg = if all {
            g.fill_rrect(*r, radius, if lit { th.accent.mix(th.bg, 0.18) } else { th.accent });
            if th.dark {
                Color::rgb(0x000000)
            } else {
                Color::rgb(0xFFFFFF)
            }
        } else {
            g.fill_rrect(
                *r,
                radius,
                if lit {
                    th.hover
                } else if some {
                    th.accent.with_alpha(0x26)
                } else {
                    th.bg
                },
            );
            g.stroke_rrect(*r, radius, 1.0, if some || lit { th.accent } else { th.border });
            if idle {
                th.text
            } else {
                th.dim
            }
        };
        g.text_in(&tr(c.short_key()), *r, p, FontId::Regular, fg, Align::Center);
    }
}

/// Draws the window.
pub fn draw(g: &mut Gfx, app: &App, l: &Layout, th: &Theme, s: f32, hot: Hot, enabled: &dyn Fn(Command) -> bool) {
    g.fill_rect(l.full, th.bg);
    // The services' bar, under its buttons (drawn with the others).
    if l.service_bar.h > 0.0 {
        let b = l.service_bar;
        g.fill_rect(b, th.panel);
        g.fill_rect(Rect::new(b.x, b.y, b.w, 1.0), th.border);
        g.fill_rect(Rect::new(b.x, b.bottom() - 1.0, b.w, 1.0), th.border);
    }
    draw_actions(g, app, l, th, s, hot, enabled);
    draw_kinds(g, app, l, th, s, hot);
    let p = px(s);
    let pad = 8.0 * s;
    // Header.
    g.fill_rect(l.header, th.header);
    g.fill_rect(Rect::new(l.header.x, l.header.bottom() - 1.0, l.header.w + l.track.w, 1.0), th.border);
    let name_r = Rect::new(l.header.x + pad, l.header.y, l.procs_col.0 - l.header.x - 2.0 * pad, l.header.h);
    g.text_in(&tr("Program"), name_r, p, FontId::Semibold, th.dim, Align::Left);
    for (title, (x, w), align) in
        [("Processes", l.procs_col, Align::Right), ("Memory", l.memory_col, Align::Right), ("State", l.state_col, Align::Left)]
    {
        if w > 0.0 {
            let r = Rect::new(x + pad, l.header.y, w - 2.0 * pad, l.header.h);
            let t = ellipsize(g, &tr(title), r.w, p, FontId::Semibold);
            g.text_in(&t, r, p, FontId::Semibold, th.dim, align);
        }
    }
    rt_ui::columns::draw_lines(g, l.header, &l.spans(), None, s, th.border, th.accent);
    // Rows: the programs', then the services' in their pane.
    if app.rows.is_empty() {
        let r = Rect::new(l.list.x + 16.0 * s, l.list.y + 12.0 * s, l.list.w - 32.0 * s, 24.0 * s);
        g.text_in(&tr("Looking at the programs running…"), r, p, FontId::Regular, th.dim, Align::Left);
    }
    draw_rows(g, app, l, th, s, hot, l.list, app.scroll, app.split);
    scroll_bar(g, l.track, app.split, l.page_rows(), app.scroll, th, s);
    if l.service_list.h > 0.0 {
        draw_rows(g, app, l, th, s, hot, l.service_list, app.split + app.service_scroll, app.rows.len());
        scroll_bar(g, l.service_track, app.rows.len() - app.split, l.service_rows(), app.service_scroll, th, s);
    }
    draw_details(g, app, l, th, s);
    // Status bar.
    let st = l.status;
    g.fill_rect(st, th.status);
    g.fill_rect(Rect::new(st.x, st.y, st.w, 1.0), th.border);
    let (left, right) = status_text(app);
    let rw = g.measure(&right, p * 0.95, FontId::Regular);
    g.text_in(&right, Rect::new(st.right() - rw - 10.0 * s, st.y, rw, st.h), p * 0.95, FontId::Regular, th.dim, Align::Left);
    let lr = Rect::new(st.x + 10.0 * s, st.y, (st.w - rw - 30.0 * s).max(0.0), st.h);
    let left = ellipsize(g, &left, lr.w, p * 0.95, FontId::Regular);
    g.text_in(&left, lr, p * 0.95, FontId::Regular, th.dim, Align::Left);
}

/// A scroll bar in `track` for `rows` rows, `page` of them shown from `first`.
fn scroll_bar(g: &mut Gfx, track: Rect, rows: usize, page: usize, first: usize, th: &Theme, s: f32) {
    if rows > page && track.h > 0.0 {
        let h = (track.h * page as f32 / rows as f32).max(24.0 * s);
        let y = track.y + (track.h - h) * first as f32 / (rows - page) as f32;
        g.fill_rrect(Rect::new(track.x + 2.0 * s, y, track.w - 4.0 * s, h), 3.0 * s, th.scrollbar);
    }
}

/// The rows `first..end` (as many as fit) in `list`.
#[allow(clippy::too_many_arguments)]
fn draw_rows(g: &mut Gfx, app: &App, l: &Layout, th: &Theme, s: f32, hot: Hot, list: Rect, first: usize, end: usize) {
    let p = px(s);
    let pad = 8.0 * s;
    g.set_clip(Some(list));
    let fit = ((list.h / l.row_h.max(1.0)).ceil() as usize).max(1);
    let end = (first + fit).min(end);
    for r in first..end {
        let y = list.y + (r - first) as f32 * l.row_h;
        let row = Rect::new(list.x, y, list.w, l.row_h);
        let heading = matches!(app.rows[r], Row::Category(_));
        if heading {
            g.fill_rect(row, th.panel);
        }
        let (x0, x1) = l.check_area(app, r);
        let (name, tick, usable, procs, memory, state, font, colour, tint) = match app.rows[r] {
            Row::Category(c) => {
                let (some, all) = app.category_tick(c);
                let tick = match (some, all) {
                    (_, true) => Tick::On,
                    (true, false) => Tick::Some,
                    _ => Tick::Off,
                };
                let items = app.category_items(c);
                let n: usize = items.iter().map(|&i| app.items[i].processes()).sum();
                let m: u64 = items.iter().map(|&i| app.items[i].memory()).sum();
                let usable = items.iter().any(|&i| app.items[i].tickable());
                let n = if n > 0 { n.to_string() } else { String::new() };
                (category_label(c), tick, usable, n, memory_text(m), String::new(), FontId::Semibold, th.dim, None)
            }
            Row::Item(i) => {
                let it = &app.items[i];
                let (colour, tint) = colours(it, th);
                let procs = if it.processes() > 0 { it.processes().to_string() } else { String::new() };
                (
                    it.name.clone(),
                    if it.ticked { Tick::On } else { Tick::Off },
                    it.tickable(),
                    procs,
                    memory_text(it.memory()),
                    status_text_of(it),
                    FontId::Regular,
                    colour,
                    tint,
                )
            }
        };
        if let Some(t) = tint {
            g.fill_rect(row, t);
        }
        if app.sel == Some(r) {
            g.fill_rect(row, th.selection);
        } else if hot == Hot::Row(r) || hot == Hot::Check(r) {
            g.fill_rect(row, th.hover);
        }
        check_box(g, x0 + pad, row.center_y(), th, s, tick, usable);
        let nr = Rect::new(x1, row.y, (l.procs_col.0 - x1 - pad).max(0.0), row.h);
        let name = ellipsize(g, &name, nr.w, p, font);
        let name_colour = if tint.is_some() && colour != th.dim {
            colour
        } else if usable {
            th.text
        } else {
            th.dim
        };
        g.text_in(&name, nr, p, font, name_colour, Align::Left);
        for (text, (x, w)) in [(procs, l.procs_col), (memory, l.memory_col)] {
            if w > 0.0 && !text.is_empty() {
                g.text_in(&text, Rect::new(x + pad, row.y, w - 2.0 * pad, row.h), p, font, th.text, Align::Right);
            }
        }
        if l.state_col.1 > 0.0 && !state.is_empty() {
            let sr = Rect::new(l.state_col.0 + pad, row.y, l.state_col.1 - 2.0 * pad, row.h);
            let state = ellipsize(g, &state, sr.w, p * 0.95, FontId::Semibold);
            g.text_in(&state, sr, p * 0.95, FontId::Semibold, colour, Align::Left);
        }
        if heading {
            g.fill_rect(Rect::new(row.x, row.bottom() - 1.0, row.w, 1.0), th.border);
        }
    }
    g.set_clip(None);
}

/// The scroll position for a pointer at `y` on the scroll bar `track`.
pub fn scroll_for(track: Rect, rows: usize, page: usize, y: f32) -> usize {
    if rows <= page || track.h <= 0.0 {
        return 0;
    }
    let f = ((y - track.y) / track.h).clamp(0.0, 1.0);
    ((rows - page) as f32 * f).round() as usize
}

/// A time saved (seconds since 1970) as the local date and time.
fn when_text(secs: u64) -> String {
    let now = crate::state::now();
    let ago = now.saturating_sub(secs);
    if ago < 60 {
        tr("just now")
    } else if ago < 3600 {
        tf("{} min ago", &[&(ago / 60).to_string()])
    } else if ago < 48 * 3600 {
        tf("{} h ago", &[&(ago / 3600).to_string()])
    } else {
        tf("{} days ago", &[&(ago / 86400).to_string()])
    }
}

/// The lines of the details panel: (text, kind) where kind is 0 title,
/// 1 heading, 2 text, 3 dim.
fn details_lines(app: &App) -> Vec<(String, u8)> {
    let mut out = Vec::new();
    let Some(row) = app.sel.and_then(|r| app.rows.get(r)) else { return out };
    match *row {
        Row::Category(c) => {
            out.push((category_label(c), 0));
            for i in app.category_items(c) {
                let it = &app.items[i];
                out.push((it.name.clone(), 2));
            }
        }
        Row::Item(i) => {
            let it = &app.items[i];
            out.push((it.name.clone(), 0));
            out.push((it.path.display().to_string(), 2));
            out.push((category_label(it.category), 3));
            let service = it.group.as_ref().and_then(|g| g.service.as_ref()).map(|s| s.name.clone());
            if let Some(name) = service.or_else(|| it.paused.as_ref().and_then(|p| p.service.clone())) {
                out.push((tf("Service: {}", &[&name]), 3));
            }
            if let Some(p) = it.paused.as_ref().filter(|p| !p.dependents.is_empty()) {
                out.push((tf("Stopped with it: {}", &[&p.dependents.join(", ")]), 3));
            }
            let state = status_text_of(it);
            if !state.is_empty() {
                out.push((state, 2));
            }
            if it.status == Status::Running && it.group.as_ref().is_some_and(|g| g.locked) {
                let hint = if it.service() {
                    tr("To stop it, restart rpause as administrator (File menu).")
                } else {
                    tr("To close it, restart rpause as administrator (File menu).")
                };
                out.push((hint, 3));
            }
            if let Some(p) = &it.paused {
                let how = match p.mode {
                    Mode::Closed if p.service.is_some() => tr("Stopped"),
                    Mode::Closed => tr("Closed"),
                    Mode::Suspended => tr("Suspended"),
                };
                out.push((format!("{how}, {}", when_text(p.when)), 3));
                if !p.again.is_empty() {
                    out.push((tr("Started again with"), 1));
                }
                for a in &p.again {
                    out.push((a.launch.command_line.clone(), 2));
                    if let Some(d) = &a.launch.dir {
                        out.push((tf("in {}", &[&d.display().to_string()]), 3));
                    }
                }
                if p.again.is_empty() && p.mode == Mode::Closed && p.service.is_none() {
                    out.push((tr("Its command line could not be read: start it yourself."), 3));
                }
            } else if let Some((key, launches)) = &app.launches {
                if *key == it.key && !launches.is_empty() {
                    out.push((tr("Command line"), 1));
                    for (_, l) in launches {
                        if let Some(l) = l {
                            out.push((l.command_line.clone(), 2));
                            if let Some(d) = &l.dir {
                                out.push((tf("in {}", &[&d.display().to_string()]), 3));
                            }
                        }
                    }
                }
            }
            if let Some(g) = &it.group {
                out.push((tf("Processes ({})", &[&g.procs.len().to_string()]), 1));
                for p in g.procs.iter().take(60) {
                    let mut line = format!("{}  {}", p.id, p.name);
                    if p.memory > 0 {
                        line += &format!("  {}", memory_text(p.memory));
                    }
                    if p.window {
                        line += &format!("  · {}", tr("window"));
                    }
                    out.push((line, 3));
                }
                if g.procs.len() > 60 {
                    out.push((tf("and {} more", &[&(g.procs.len() - 60).to_string()]), 3));
                }
            }
        }
    }
    out
}

/// The details as text (to copy).
pub fn details_text(app: &App) -> String {
    details_lines(app).into_iter().map(|(t, _)| t).collect::<Vec<_>>().join("\n")
}

/// How tall the details are, to scroll them.
pub fn details_height(g: &mut Gfx, app: &App, l: &Layout, s: f32) -> f32 {
    let w = l.details.w - 32.0 * s;
    let mut h = 16.0 * s;
    for (text, kind) in details_lines(app) {
        let (size, font) = line_style(kind, s);
        let n = if kind == 0 || is_path(&text) { 1 } else { wrap_words(g, &text, w, size, font).len() };
        h += n as f32 * size * 1.45 + if kind <= 1 { 10.0 * s } else { 2.0 * s };
    }
    h
}

/// A path: one line, cut in the middle.
fn is_path(text: &str) -> bool {
    text.contains(['\\', '/']) && !text.contains(' ')
}

fn line_style(kind: u8, s: f32) -> (f32, FontId) {
    match kind {
        0 => (15.0 * s, FontId::Semibold),
        1 => (13.0 * s, FontId::Semibold),
        3 => (11.5 * s, FontId::Regular),
        _ => (12.5 * s, FontId::Regular),
    }
}

fn draw_details(g: &mut Gfx, app: &App, l: &Layout, th: &Theme, s: f32) {
    let d = l.details;
    if d.w <= 0.0 {
        return;
    }
    g.fill_rect(d, th.panel);
    g.fill_rect(Rect::new(d.x, d.y, 1.0, d.h), th.border);
    g.set_clip(Some(d));
    let w = d.w - 32.0 * s;
    let x = d.x + 16.0 * s;
    let mut y = d.y + 16.0 * s - app.details_scroll;
    if app.sel.is_none() {
        let text = tr("Tick the programs to pause, or a kind above the list, then press KILL PROCESSES or SUSPEND PROCESSES. RESTART PROCESSES starts them again as they were.");
        for line in wrap_words(g, &text, w, 12.5 * s, FontId::Regular) {
            g.text_in(&line, Rect::new(x, y, w, 18.0 * s), 12.5 * s, FontId::Regular, th.dim, Align::Left);
            y += 18.0 * s;
        }
    }
    for (text, kind) in details_lines(app) {
        let (size, font) = line_style(kind, s);
        let colour = if kind == 3 { th.dim } else { th.text };
        let lh = size * 1.45;
        if kind == 1 {
            y += 8.0 * s;
        }
        let lines = if is_path(&text) || kind == 0 {
            vec![if kind == 0 { ellipsize(g, &text, w, size, font) } else { ellipsize_middle(g, &text, w, size, font) }]
        } else {
            wrap_words(g, &text, w, size, font)
        };
        for line in lines {
            g.text_in(&line, Rect::new(x, y, w, lh), size, font, colour, Align::Left);
            y += lh;
        }
        y += if kind == 0 { 8.0 * s } else { 2.0 * s };
    }
    g.set_clip(None);
}

/// The status bar: the row selected or a note (left), and the totals (right).
pub fn status_text(app: &App) -> (String, String) {
    let left = match app.note.clone() {
        Some(n) => n,
        None => match app.selected_item() {
            Some(it) => {
                let state = status_text_of(it);
                if state.is_empty() {
                    it.name.clone()
                } else {
                    format!("{}: {state}", it.name)
                }
            }
            None => String::new(),
        },
    };
    let programs = app.rows.iter().filter(|r| matches!(r, Row::Item(_))).count();
    let right = format!("{} · {}", tf("{} programs", &[&programs.to_string()]), summary(app));
    (left, right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{set_lang, Lang};
    use std::path::PathBuf;
    use tiny_skia::Pixmap;

    /// Columns widened in a maximised window leave the name its least in a
    /// smaller one (it was 30 px wide, and every name was "…").
    #[test]
    fn the_name_keeps_its_room() {
        let Ok(mut g) = Gfx::new() else { return };
        let app = crate::app::tests::sample();
        let widths = Widths::parse("memory:106,procs:386");
        for w in [1100.0, 900.0, 720.0, 600.0] {
            let l = layout(&mut g, &app, Rect::new(0.0, 0.0, w, 512.0), 1.0, false, &widths);
            assert!(l.procs_col.0 - l.list.x >= MIN_NAME - 0.5, "{w}: name {}", l.procs_col.0 - l.list.x);
            let end = if l.state_col.1 > 0.0 { l.state_col.0 + l.state_col.1 } else { l.memory_col.0 + l.memory_col.1 };
            assert!((end - l.list.right()).abs() < 1.0, "{w}: the columns end at {end}, the list at {}", l.list.right());
        }
        // In a wide window the user's widths stay as they are.
        let l = layout(&mut g, &app, Rect::new(0.0, 0.0, 1900.0, 900.0), 1.0, false, &widths);
        assert_eq!(l.procs_col.1, 386.0);
    }

    /// Draws the window to `target/screens/*.png` for a visual check:
    /// `cargo test -p rpause --lib screenshots -- --ignored`.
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
        let widths = std::cell::RefCell::new(Widths::default());
        let mut shot = |name: &str, app: &mut App, dark: bool, hot: Hot, w: u32, h: u32| {
            g.resize(w, h);
            let full = Rect::new(0.0, 0.0, w as f32, h as f32);
            let th = Theme::new(dark, None);
            let l = layout(&mut g, app, full, 1.0, false, &widths.borrow());
            app.page = l.page_rows();
            let enabled = |c: Command| match c {
                Command::Restart => !app.to_restart().is_empty(),
                Command::Kill | Command::Suspend => !app.to_pause().is_empty(),
                Command::StopServices => !app.to_stop().is_empty(),
                Command::RestartServices => !app.to_restart_services().is_empty(),
                _ => true,
            };
            draw(&mut g, app, &l, &th, 1.0, hot, &enabled);
            g.pix.save_png(out.join(format!("{name}.png"))).unwrap();
        };
        set_lang(Lang::EnUS);
        let mut app = crate::app::tests::sample();
        shot("list", &mut app, false, Hot::Kind(0), 1200, 620);
        app.toggle_category(Category::Browsers);
        app.select(2);
        shot("ticked", &mut app, false, Hot::Action(1), 1200, 620);
        crate::app::tests::pause_browsers(&mut app);
        shot("paused", &mut app, false, Hot::None, 1200, 620);
        shot("paused-dark", &mut app, true, Hot::Action(3), 1200, 620);
        app.busy = Some(crate::app::Busy { what: 0, done: 1, total: 2, name: "Firefox".into(), phase: 0.3 });
        shot("closing", &mut app, false, Hot::None, 1200, 620);
        app.busy = None;
        crate::app::tests::restart_all(&mut app);
        shot("restarted", &mut app, false, Hot::None, 1200, 620);
        set_lang(Lang::PtPT);
        shot("restarted-pt", &mut app, false, Hot::None, 1200, 620);
        shot("narrow-pt", &mut app, false, Hot::None, 720, 520);
        // Columns widened in a maximised window, in a smaller one.
        *widths.borrow_mut() = Widths::parse("memory:106,procs:386");
        shot("widened-small", &mut app, true, Hot::None, 1100, 512);
        *widths.borrow_mut() = Widths::default();
        set_lang(Lang::EnUS);
        // The services, as administrator: ticked, to stop.
        let mut app = crate::app::tests::with_services(true);
        app.toggle_category(Category::Services);
        shot("services", &mut app, true, Hot::Action(4), 1200, 620);
        set_lang(Lang::PtPT);
        shot("services-small-pt", &mut app, false, Hot::None, 760, 480);
        set_lang(Lang::EnUS);
        // This computer, as it is now (nothing is paused).
        let mut app = App::new(&[], false, true);
        let snap = crate::snapshot::take();
        let f = crate::snapshot::filter(false, crate::snapshot::admin(), snap.service_pids.clone());
        let mut groups = crate::model::group(&snap.procs, &f);
        groups.extend(crate::model::service_groups(&snap.services, &snap.procs, &f));
        let mut names = crate::snapshot::Names::default();
        app.refresh(groups, &[], &mut |k, p| names.of(k, p));
        shot("here", &mut app, false, Hot::None, 1200, 900);
    }
}
