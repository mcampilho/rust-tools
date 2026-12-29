//! The Telemetry and AI page: what Windows sends to Microsoft or keeps for
//! its AI (`telemetry`), one row each with a switch and what turning it off
//! does. Turning one off asks first and keeps what the registry had, so
//! turning it on puts exactly that back. Most need administrator rights.

use crate::i18n::{tf, tr};
use crate::restore::{self, Outcome};
use crate::telemetry::{self, Item};
use rt_gfx::gfx::{Align, Color, FontId, Gfx, Rect};
use rt_ui::page::{Dialogs, Effects};
use rt_ui::theme::Theme;
use std::path::PathBuf;
use winit::window::CursorIcon;

/// What the pointer can be on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    /// A button of the bar (index into `ACTIONS`).
    Action(usize),
    /// A row's switch.
    Switch(usize),
    Row(usize),
}

/// What the buttons above the list do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Off,
    On,
    Refresh,
}

pub const ACTIONS: [Action; 3] = [Action::Off, Action::On, Action::Refresh];

impl Action {
    /// The menu label (a translation key with its access key).
    pub fn label_key(self) -> &'static str {
        match self {
            Action::Off => "Turn &Off",
            Action::On => "Turn O&n",
            Action::Refresh => "&Refresh",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub area: Rect,
    pub actions: [Rect; 3],
    pub list: Rect,
    pub row_h: f32,
    /// The texts of a row, and how it is (x, width); the switch is before them.
    pub text: (f32, f32),
    pub state: (f32, f32),
    pub status: Rect,
}

impl Layout {
    pub fn page_rows(&self) -> usize {
        if self.row_h <= 0.0 {
            return 1;
        }
        ((self.list.h / self.row_h).floor() as usize).max(1)
    }

    fn switch_at(&self, row_y: f32, s: f32) -> Rect {
        Rect::new(self.list.x + 12.0 * s, row_y + (self.row_h - 18.0 * s) / 2.0, 34.0 * s, 18.0 * s)
    }
}

/// How a change ended: the row, on or off, how it went, the restore point.
type Changed = (usize, bool, Result<(), String>, Option<Outcome>);

#[derive(Default)]
pub struct TelemetryPage {
    pub items: Vec<Item>,
    pub sel: Option<usize>,
    pub scroll: usize,
    pub layout: Layout,
    pub hot: Option<Hit>,
    pub cursor_icon: CursorIcon,
    /// What the page asks of the window (see `rt_ui::page`).
    pub fx: Effects,
    /// Running with administrator rights: every option can be changed.
    pub admin: bool,
    /// The list was read at least once.
    pub read: bool,
    /// A line for the status bar (what was just done).
    pub note: Option<String>,
    /// Where the copy is kept (rcare's data folder).
    pub dir: PathBuf,
    scale: f32,
    /// Reading the registry.
    loading: crate::bg::Job<Vec<Item>>,
    /// A change under way.
    changing: crate::bg::Job<Changed>,
}

impl TelemetryPage {
    pub fn new(admin: bool, dir: PathBuf) -> TelemetryPage {
        TelemetryPage { admin, dir, scale: 1.0, ..TelemetryPage::default() }
    }

    /// Reads the options again in a thread; `animate` takes them (always the same rows).
    pub fn refresh(&mut self) {
        self.loading.start(telemetry::read);
        self.fx.redraw();
    }

    pub fn busy(&self) -> bool {
        self.loading.busy() || self.changing.busy()
    }

    /// While reading or changing: takes what came, and when to look again.
    pub fn animate(&mut self) -> Option<std::time::Instant> {
        if let Some(list) = self.loading.take() {
            self.items = list;
            self.scroll = self.scroll.min(self.items.len().saturating_sub(1));
            self.read = true;
            self.fx.menus();
            self.fx.redraw();
        }
        if let Some((i, on, res, point)) = self.changing.take() {
            self.changed(i, on, res);
            if let (Some(p), Some(n)) = (point, &mut self.note) {
                *n = format!("{n} {}", p.text());
            }
        }
        self.busy().then(crate::bg::soon)
    }

    /// A change ended: the row follows it, or why not is said.
    fn changed(&mut self, i: usize, on: bool, res: Result<(), String>) {
        let Some(e) = self.items.get_mut(i) else { return };
        let name = tr(e.opt.label);
        match res {
            Ok(()) => {
                e.on = on;
                self.note = Some(if on {
                    tf("“{}” is as it was before.", &[&name])
                } else {
                    tf("“{}” was turned off. It may take effect only after you sign in again.", &[&name])
                });
            }
            Err(why) => {
                self.note = None;
                self.fx.info(&tr("Telemetry and AI"), &tf("Could not change “{}”: {}", &[&name, &why]));
            }
        }
        self.fx.menus();
        self.fx.redraw();
    }

    /// Whether this option can be changed from here now.
    pub fn changeable(&self, i: usize) -> bool {
        !self.busy() && self.items.get(i).is_some_and(|e| e.here && (self.admin || !e.opt.needs_admin()))
    }

    pub fn enabled(&self, a: Action) -> bool {
        let sel = self.sel.and_then(|i| self.items.get(i).map(|e| (i, e)));
        match a {
            Action::Off => sel.is_some_and(|(i, e)| e.on && self.changeable(i)),
            Action::On => sel.is_some_and(|(i, e)| !e.on && self.changeable(i)),
            Action::Refresh => !self.busy(),
        }
    }

    /// Turns the option `i` off (after asking) or on; says why not when it cannot.
    fn set(&mut self, i: usize, on: bool, dialogs: &mut dyn Dialogs) {
        let Some(e) = self.items.get(i).cloned() else { return };
        if e.on == on || self.busy() {
            return;
        }
        if !self.changeable(i) {
            let why = if e.here {
                tr("Changing these needs administrator rights: restart rcare as administrator (File menu).")
            } else {
                tr("This version of Windows does not have it.")
            };
            self.fx.info(&tr("Telemetry and AI"), &why);
            return;
        }
        let admin = e.opt.needs_admin();
        if !on {
            let mut text = format!("{}\n\n{}", tf("Turn off “{}”?", &[&tr(e.opt.label)]), tr(e.opt.about));
            if let Some(w) = e.opt.warning {
                text.push_str(&format!("\n\n{}", tr(w)));
            }
            text.push_str(&format!("\n\n{}", tr("What the registry has now is kept, so it can be turned on again.")));
            if admin {
                text.push_str(&format!("\n\n{}", tr("A Windows restore point is asked for before that, which can take a minute.")));
            }
            if !dialogs.confirm(&tr("Telemetry and AI"), &text) {
                return;
            }
        }
        let dir = self.dir.clone();
        self.changing.start(move || {
            let point = if admin { restore::before_change() } else { None };
            (i, on, telemetry::set_here(e.opt, on, &dir), point)
        });
        self.note = Some(tr("Changing…"));
        self.fx.menus();
        self.fx.redraw();
    }

    /// Does what a button, a switch or a menu entry asks.
    pub fn act(&mut self, a: Action, dialogs: &mut dyn Dialogs) {
        match a {
            // Without rights the switch still says why.
            Action::Off | Action::On => {
                if let Some(i) = self.sel {
                    self.set(i, a == Action::On, dialogs);
                }
            }
            Action::Refresh if self.enabled(a) => self.refresh(),
            Action::Refresh => {}
        }
    }

    // ------------------------------------------------------------ drawing

    pub fn layout_in(&self, area: Rect, s: f32) -> Layout {
        let pad = (24.0 * s).round();
        let inner = Rect::new(area.x + pad, area.y + pad, (area.w - 2.0 * pad).max(0.0), (area.h - pad).max(0.0));
        let bh = (30.0 * s).round();
        let top = inner.y + (62.0 * s).round();
        let mut x = inner.x;
        let mut actions = [Rect::default(); 3];
        let wants = ACTIONS.map(|a| match a {
            Action::Refresh => 110.0,
            _ => 120.0,
        });
        // On a narrow page the buttons shrink together to fit.
        let gap = 8.0 * s;
        let fit = ((inner.w - 2.0 * gap) / (wants.iter().sum::<f32>() * s)).min(1.0);
        for (i, want) in wants.iter().enumerate() {
            let w = (want * s * fit).floor();
            actions[i] = Rect::new(x, top, w, bh);
            x += w + gap;
        }
        let list_y = top + bh + (14.0 * s).round();
        let status_h = (24.0 * s).round();
        let list = Rect::new(inner.x, list_y, inner.w, (area.bottom() - status_h - list_y).max(0.0));
        let status = Rect::new(area.x, area.bottom() - status_h, area.w, status_h);
        let switch_w = 58.0 * s;
        let rest = (inner.w - switch_w).max(0.0);
        let state = (rest * 0.24).max(110.0 * s).min(rest);
        let text = (inner.x + switch_w, rest - state);
        let state = (text.0 + text.1, state);
        Layout { area, actions, list, row_h: (62.0 * s).round(), text, state, status }
    }

    /// Lays out and draws the page in `area`.
    pub fn render(&mut self, g: &mut Gfx, area: Rect, th: &Theme, s: f32) {
        use rt_core::i18n::strip_mnemonic;
        use rt_gfx::dialog::{ellipsize, wrap_words};
        self.scale = s;
        let l = self.layout_in(area, s);
        g.fill_rect(area, th.bg);
        let pad = (24.0 * s).round();
        let (x, w) = (area.x + pad, (area.w - 2.0 * pad).max(0.0));
        g.text_in(&tr("Telemetry and AI"), Rect::new(x, area.y + pad, w, 30.0 * s), 20.0 * s, FontId::Semibold, th.text, Align::Left);
        let about = ellipsize(
            g,
            &tr("What Windows sends to Microsoft or keeps for its AI. On means that nothing forbids it here: Settings may still have it off."),
            w,
            12.5 * s,
            FontId::Regular,
        );
        g.text_in(&about, Rect::new(x, area.y + pad + 32.0 * s, w, 22.0 * s), 12.5 * s, FontId::Regular, th.dim, Align::Left);
        for (i, a) in ACTIONS.iter().enumerate() {
            let r = l.actions[i];
            let on = self.enabled(*a);
            g.fill_rrect(r, 5.0 * s, th.bg);
            if on && self.hot == Some(Hit::Action(i)) {
                g.fill_rrect(r, 5.0 * s, th.hover);
            }
            g.stroke_rrect(r, 5.0 * s, 1.0, th.border);
            let label = ellipsize(g, &strip_mnemonic(&tr(a.label_key())), r.w - 10.0 * s, 12.5 * s, FontId::Regular);
            g.text_in(&label, r, 12.5 * s, FontId::Regular, if on { th.text } else { th.dim }, Align::Center);
        }
        // Rows: the name, what turning it off does (two lines at most), how it is.
        let p = 13.0 * s;
        let end = (self.scroll + l.page_rows()).min(self.items.len());
        g.set_clip(Some(l.list));
        for i in self.scroll..end {
            let e = &self.items[i];
            let y = l.list.y + (i - self.scroll) as f32 * l.row_h;
            let row = Rect::new(l.list.x, y, l.list.w, l.row_h);
            if self.sel == Some(i) {
                g.fill_rect(row, th.selection);
            } else if self.hot == Some(Hit::Row(i)) || self.hot == Some(Hit::Switch(i)) {
                g.fill_rect(row, th.hover);
            }
            g.fill_rect(Rect::new(row.x, row.bottom() - 1.0, row.w, 1.0), th.border);
            let on = e.on && e.here;
            let can = self.changeable(i);
            let sw = l.switch_at(y, s);
            let track = if on { th.accent } else { th.bar_track };
            g.fill_rrect(sw, sw.h / 2.0, if can { track } else { track.mix(th.bg, 0.5) });
            let knob = sw.h - 6.0 * s;
            let kx = if on { sw.right() - knob - 3.0 * s } else { sw.x + 3.0 * s };
            g.fill_circle(kx + knob / 2.0, sw.y + sw.h / 2.0, knob / 2.0, Color::rgb(0xFFFFFF));
            let (tx, tw) = (l.text.0 + 6.0 * s, (l.text.1 - 12.0 * s).max(0.0));
            let name = ellipsize(g, &tr(e.opt.label), tw, p, FontId::Semibold);
            let color = if e.here { th.text } else { th.dim };
            g.text_in(&name, Rect::new(tx, y + 5.0 * s, tw, 20.0 * s), p, FontId::Semibold, color, Align::Left);
            let small = 11.5 * s;
            let mut lines = wrap_words(g, &tf("Off: {}", &[&tr(e.opt.about)]), tw, small, FontId::Regular);
            if lines.len() > 2 {
                let rest = lines.split_off(1).join(" ");
                lines.push(ellipsize(g, &rest, tw, small, FontId::Regular));
            }
            for (k, line) in lines.iter().enumerate() {
                let r = Rect::new(tx, y + (25.0 + 15.0 * k as f32) * s, tw, 16.0 * s);
                g.text_in(line, r, small, FontId::Regular, th.dim, Align::Left);
            }
            let state = if !e.here {
                tr("Not in this version of Windows")
            } else if !self.admin && e.opt.needs_admin() {
                format!("{} — {}", tr(if e.on { "On" } else { "Off" }), tr("Needs administrator rights"))
            } else {
                tr(if e.on { "On" } else { "Off" })
            };
            let sw = (l.state.1 - 12.0 * s).max(0.0);
            let lines = wrap_words(g, &state, sw, small, FontId::Regular);
            let top = y + (l.row_h - 15.0 * s * lines.len() as f32) / 2.0;
            for (k, line) in lines.iter().enumerate() {
                let r = Rect::new(l.state.0 + 6.0 * s, top + 15.0 * s * k as f32, sw, 15.0 * s);
                g.text_in(line, r, small, FontId::Regular, th.dim, Align::Left);
            }
        }
        g.set_clip(None);
        // Status bar.
        g.fill_rect(l.status, th.status);
        g.fill_rect(Rect::new(l.status.x, l.status.y, l.status.w, 1.0), th.border);
        let here = self.items.iter().filter(|e| e.here);
        let (on, off): (Vec<&Item>, Vec<&Item>) = here.partition(|e| e.on);
        let left = self.note.clone().unwrap_or_else(|| tf("On: {}. Turned off: {}.", &[&on.len().to_string(), &off.len().to_string()]));
        let sr = Rect::new(l.status.x + 10.0 * s, l.status.y, (l.status.w - 20.0 * s).max(0.0), l.status.h);
        let left = ellipsize(g, &left, sr.w, 12.0 * s, FontId::Regular);
        g.text_in(&left, sr, 12.0 * s, FontId::Regular, th.dim, Align::Left);
        self.layout = l;
    }

    // ------------------------------------------------------------ input

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        let l = &self.layout;
        if let Some(i) = l.actions.iter().position(|r| r.contains(x, y)) {
            return Some(Hit::Action(i));
        }
        if !l.list.contains(x, y) || l.row_h <= 0.0 {
            return None;
        }
        let i = self.scroll + ((y - l.list.y) / l.row_h) as usize;
        if i >= self.items.len() {
            return None;
        }
        let row_y = l.list.y + (i - self.scroll) as f32 * l.row_h;
        Some(if l.switch_at(row_y, self.scale).contains(x, y) { Hit::Switch(i) } else { Hit::Row(i) })
    }

    /// What the pointer is on; `blocked` while a message is open.
    pub fn pointer(&mut self, x: f32, y: f32, blocked: bool) {
        let hot = if blocked { None } else { self.hit(x, y) };
        if hot != self.hot {
            self.hot = hot;
            self.fx.redraw();
        }
        self.cursor_icon = match hot {
            Some(Hit::Action(i)) if self.enabled(ACTIONS[i]) => CursorIcon::Pointer,
            Some(Hit::Switch(i)) if self.changeable(i) => CursorIcon::Pointer,
            _ => CursorIcon::Default,
        };
    }

    pub fn pointer_left(&mut self) {
        if self.hot.take().is_some() {
            self.fx.redraw();
        }
    }

    /// The button was let go: nothing here is dragged.
    pub fn release(&mut self) {}

    /// The action of what was clicked on the selected row.
    fn flip(&self, i: usize) -> Action {
        if self.items[i].on {
            Action::Off
        } else {
            Action::On
        }
    }

    /// A click: a row is selected; a button or a switch gives the action for
    /// the window to do (turning off asks first).
    pub fn press(&mut self) -> Option<Action> {
        self.note = None;
        let out = match self.hot {
            Some(Hit::Action(i)) => Some(ACTIONS[i]),
            Some(Hit::Switch(i)) => {
                self.sel = Some(i);
                Some(self.flip(i))
            }
            Some(Hit::Row(i)) => {
                self.sel = Some(i);
                None
            }
            None => None,
        };
        self.fx.menus();
        self.fx.redraw();
        out
    }

    /// The arrows move; Space gives the action for the selected option, F5 reads again.
    pub fn key(&mut self, key: &winit::keyboard::Key) -> Option<Action> {
        use winit::keyboard::{Key, NamedKey};
        let n = self.items.len();
        if let Key::Named(NamedKey::F5) = key {
            return Some(Action::Refresh);
        }
        if n == 0 {
            return None;
        }
        let page = self.layout.page_rows() as isize;
        let cur = self.sel.map_or(-1, |i| i as isize);
        let to = |d: isize| (cur + d).clamp(0, n as isize - 1) as usize;
        match key {
            Key::Named(NamedKey::ArrowDown) => self.sel = Some(to(1)),
            Key::Named(NamedKey::ArrowUp) => self.sel = Some(to(-1)),
            Key::Named(NamedKey::PageDown) => self.sel = Some(to(page)),
            Key::Named(NamedKey::PageUp) => self.sel = Some(to(-page)),
            Key::Named(NamedKey::Home) => self.sel = Some(0),
            Key::Named(NamedKey::End) => self.sel = Some(n - 1),
            Key::Named(NamedKey::Space) => return self.sel.map(|i| self.flip(i)),
            _ => return None,
        }
        // Keep the selection in view.
        if let Some(i) = self.sel {
            if i < self.scroll {
                self.scroll = i;
            } else if i >= self.scroll + self.layout.page_rows() {
                self.scroll = i + 1 - self.layout.page_rows();
            }
        }
        self.note = None;
        self.fx.menus();
        self.fx.redraw();
        None
    }

    /// The mouse wheel scrolls the list.
    pub fn wheel(&mut self, delta: winit::event::MouseScrollDelta) {
        let rows = match delta {
            winit::event::MouseScrollDelta::LineDelta(_, l) => (-l * 3.0).round() as isize,
            winit::event::MouseScrollDelta::PixelDelta(p) => (-p.y as f32 / self.layout.row_h.max(20.0)).round() as isize,
        };
        let max = self.items.len().saturating_sub(self.layout.page_rows());
        self.scroll = (self.scroll as isize + rows).clamp(0, max as isize) as usize;
        self.fx.redraw();
    }

    /// The page's nodes for the screen readers: the rows are 100 + their index.
    pub fn accessibility(
        &self,
        nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
        children: &mut Vec<accesskit::NodeId>,
    ) -> Option<accesskit::NodeId> {
        use accesskit::{Node, NodeId, Role, Toggled};
        let mut focus = None;
        let mut list = Node::new(Role::List);
        list.set_label(tr("Telemetry and AI"));
        let mut rows = Vec::new();
        let end = (self.scroll + self.layout.page_rows()).min(self.items.len());
        for i in self.scroll..end {
            let e = &self.items[i];
            let nid = NodeId(100 + i as u64);
            let mut n = Node::new(Role::CheckBox);
            n.set_label(tr(e.opt.label));
            n.set_description(if e.here { tf("Off: {}", &[&tr(e.opt.about)]) } else { tr("Not in this version of Windows") });
            n.set_toggled(if e.on && e.here { Toggled::True } else { Toggled::False });
            n.set_selected(self.sel == Some(i));
            n.add_action(accesskit::Action::Click);
            if self.sel == Some(i) {
                focus = Some(nid);
            }
            rows.push(nid);
            nodes.push((nid, n));
        }
        list.set_children(rows);
        nodes.push((NodeId(1), list));
        children.push(NodeId(1));
        focus
    }

    /// A screen reader clicked the row `i`: it is selected (turning it off or
    /// on goes through the Edit menu, which asks first).
    pub fn accessibility_click(&mut self, i: usize) {
        if i < self.items.len() {
            self.sel = Some(i);
            self.fx.menus();
            self.fx.redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Answer(bool, usize);

    impl Dialogs for Answer {
        fn confirm(&mut self, _title: &str, _text: &str) -> bool {
            self.1 += 1;
            self.0
        }
        fn pick_folder(&mut self, _title: &str) -> Option<PathBuf> {
            None
        }
        fn save_file(&mut self, _name: &str, _kind: (&str, &str), _dir: Option<&std::path::Path>) -> Option<PathBuf> {
            None
        }
    }

    fn page(admin: bool) -> TelemetryPage {
        let mut p = TelemetryPage::new(admin, std::env::temp_dir());
        p.items = telemetry::items(19045, |_| None);
        p.layout = p.layout_in(Rect::new(224.0, 0.0, 956.0, 700.0), 1.0);
        p
    }

    fn row(id: &str) -> usize {
        telemetry::OPTIONS.iter().position(|o| o.id == id).expect("the option")
    }

    #[test]
    fn what_can_be_done() {
        let mut p = page(false);
        assert!(!p.enabled(Action::Off) && p.enabled(Action::Refresh));
        // Without rights, or in a Windows without it: nothing is asked, and it says why.
        for (admin, id) in [(false, "copilot"), (false, "diagnostics"), (true, "recall")] {
            p.admin = admin;
            p.sel = Some(row(id));
            assert!(!p.enabled(Action::Off));
            let mut d = Answer(true, 0);
            p.act(Action::Off, &mut d);
            assert!(d.1 == 0 && !p.busy() && p.fx.take().info.is_some(), "{id}");
        }
        // The user's own setting needs none.
        p.admin = false;
        p.sel = Some(row("typing"));
        assert!(p.enabled(Action::Off) && !p.enabled(Action::On));
        // Said no: nothing starts.
        let mut no = Answer(false, 0);
        p.act(Action::Off, &mut no);
        assert!(no.1 == 1 && !p.busy());
    }

    #[test]
    fn a_change_ends() {
        let mut p = page(true);
        p.changed(0, false, Ok(()));
        assert!(!p.items[0].on && p.note.is_some());
        p.sel = Some(0);
        assert!(p.enabled(Action::On) && !p.enabled(Action::Off));
        p.changed(1, false, Err("no".into()));
        assert!(p.items[1].on && p.fx.take().info.is_some());
    }

    #[test]
    fn rows_are_found_under_the_pointer() {
        let mut p = page(true);
        let l = p.layout.clone();
        assert!(l.state.0 + l.state.1 <= l.list.right() + 0.5);
        assert_eq!(p.hit(l.text.0 + 20.0, l.list.y + l.row_h * 2.5), Some(Hit::Row(2)));
        let sw = l.switch_at(l.list.y + l.row_h * 3.0, 1.0);
        p.hot = p.hit(sw.x + 2.0, sw.y + 2.0);
        assert_eq!(p.press(), Some(Action::Off), "a switch that is on asks to turn off");
        assert_eq!(p.sel, Some(3));
        assert_eq!(p.hit(l.actions[2].x + 2.0, l.actions[2].y + 2.0), Some(Hit::Action(2)));
        p.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::End));
        assert_eq!(p.sel, Some(p.items.len() - 1));
        assert_eq!(p.key(&winit::keyboard::Key::Named(winit::keyboard::NamedKey::Space)), Some(Action::Off));
    }
}
