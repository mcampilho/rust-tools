//! Two views side by side, or one over the other. The app always works on the pane in use (`active`, `layout` and the view
//! state of its document); the other pane is kept here, and the two change places when the user goes to the other.

use super::{App, EditorLayout, Focus};
use crate::doc::Sel;
use crate::ui::gfx::Rect;

/// The pane not in use. Where its view begins and its carets are kept by the buffer (`Buffer::pins`), which moves
/// them as the text changes.
pub struct Pane {
    doc: u64,
    top_row: usize,
    scroll_x: f32,
    primary: usize,
    goals: Vec<Option<usize>>,
    layout: EditorLayout,
}

pub struct Split {
    /// One over the other, rather than side by side.
    pub stacked: bool,
    /// The part of the room the first pane takes.
    pub ratio: f32,
    /// The pane in use is the second one.
    pub second: bool,
    other: Pane,
    /// As last drawn: the whole room, the two panes and the bar between them.
    pub area: Rect,
    pub panes: [Rect; 2],
    pub bar: Rect,
}

impl Split {
    /// The pane not in use, as last drawn.
    pub fn other_layout(&self) -> &EditorLayout {
        &self.other.layout
    }
}

impl App {
    /// The view of the pane in use, and its places in the text.
    fn park(&self) -> (Pane, Vec<usize>) {
        let d = self.doc();
        let mut pins = vec![d.buf.line_start(d.top.min(d.buf.line_count() - 1))];
        pins.extend(d.buf.sels.iter().flat_map(|s| [s.anchor, s.head]));
        let pane = Pane {
            doc: d.id,
            top_row: d.top_row,
            scroll_x: d.scroll_x,
            primary: d.buf.primary,
            goals: d.goals.clone(),
            layout: self.layout.clone(),
        };
        (pane, pins)
    }

    /// The two panes change places.
    fn swap_panes(&mut self) {
        let Some(mut s) = self.split.take() else { return };
        let (mine, pins) = self.park();
        let to = self.docs.iter().position(|d| d.id == s.other.doc).unwrap_or(self.active);
        let theirs = std::mem::replace(&mut s.other, mine);
        let places = std::mem::take(&mut self.docs[to].buf.pins);
        self.docs[self.active].buf.pins = pins;
        self.active = to;
        let d = &mut self.docs[to];
        // Its document was closed: the pane shows the one in use as it is.
        if theirs.doc == d.id && places.len() >= 3 {
            let len = d.buf.len();
            d.top = d.buf.line_of(places[0].min(len));
            if d.is_hidden(d.top) {
                d.top = d.prev_visible(d.top).unwrap_or(0);
            }
            d.top_row = theirs.top_row;
            d.scroll_x = theirs.scroll_x;
            let sels = places[1..].as_chunks::<2>().0.iter().map(|&[a, h]| Sel::new(a.min(len), h.min(len))).collect();
            d.buf.show_sels(sels, theirs.primary);
            d.goals = if theirs.goals.len() == d.buf.sels.len() { theirs.goals } else { Vec::new() };
        }
        self.layout = theirs.layout;
        s.second = !s.second;
        self.split = Some(s);
    }

    /// Divides the window, or changes how it is divided; the same again joins it.
    pub(super) fn set_split(&mut self, stacked: bool) {
        match &mut self.split {
            Some(s) if s.stacked == stacked => return self.unsplit(),
            Some(s) => s.stacked = stacked,
            None => {
                let (other, pins) = self.park();
                self.doc_mut().buf.pins = pins;
                self.split = Some(Split {
                    stacked,
                    ratio: 0.5,
                    second: false,
                    other,
                    area: Rect::default(),
                    panes: [Rect::default(); 2],
                    bar: Rect::default(),
                });
            }
        }
        self.reveal_caret = true;
    }

    /// One view again: the pane in use.
    pub(super) fn unsplit(&mut self) {
        self.split = None;
        for d in self.docs.iter_mut() {
            d.buf.pins.clear();
        }
        self.reveal_caret = true;
    }

    /// Goes to the other pane.
    pub fn switch_pane(&mut self) {
        if self.split.is_none() {
            return;
        }
        let before = self.doc().id;
        self.swap_panes();
        self.focus = Focus::Editor;
        self.menu_dirty = true;
        self.close_suggestions();
        if self.doc().id != before {
            self.find.invalidate();
        }
    }

    /// Runs `f` with the other pane in use. Nothing else of the app notices.
    pub fn in_other_pane(&mut self, f: impl FnOnce(&mut App)) {
        if self.split.is_none() {
            return;
        }
        let before = self.doc().id;
        let reveal = std::mem::take(&mut self.reveal_caret);
        let bracket = self.bracket_pair;
        self.swap_panes();
        // The matches found are those of the document in use.
        let matches = if self.doc().id != before { std::mem::take(&mut self.find.matches) } else { Vec::new() };
        let other = self.doc().id != before;
        self.other_pane = true;
        f(self);
        self.other_pane = false;
        if other {
            self.find.matches = matches;
        }
        self.swap_panes();
        self.bracket_pair = bracket;
        self.reveal_caret = reveal;
    }

    /// Whether the point is in the pane not in use.
    pub fn over_other_pane(&self, x: f32, y: f32) -> bool {
        self.split.as_ref().is_some_and(|s| s.panes[usize::from(!s.second)].contains(x, y))
    }

    pub fn over_split_bar(&self, x: f32, y: f32) -> bool {
        self.split.as_ref().is_some_and(|s| {
            let b = s.bar;
            // Easier to take than it is wide.
            let slack = 3.0;
            Rect::new(b.x - slack, b.y - slack, b.w + 2.0 * slack, b.h + 2.0 * slack).contains(x, y) && s.area.contains(x, y)
        })
    }

    /// The bar between the panes is being dragged and the pointer is there.
    pub fn drag_split(&mut self, x: f32, y: f32) {
        if let Some(s) = &mut self.split {
            let a = s.area;
            let r = if s.stacked { (y - a.y) / a.h.max(1.0) } else { (x - a.x) / a.w.max(1.0) };
            s.ratio = r.clamp(0.1, 0.9);
        }
    }
}
