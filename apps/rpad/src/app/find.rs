//! Find and replace in the active document.

use super::{App, Focus, Host};
use crate::doc::{After, Edit, Kind, Sel};
use crate::i18n::{tf, tr};
use crate::search::{self, Query};
use crate::ui::lineedit::LineEdit;
use std::sync::{mpsc, Arc};

/// Documents larger than this (bytes) are counted on a background thread.
const BACKGROUND_SIZE: usize = 4 * 1024 * 1024;
/// Matches kept for highlighting.
const MAX_HIGHLIGHTS: usize = 100_000;
const MAX_COUNT: usize = 10_000_000;
const MARK_DELAY: std::time::Duration = std::time::Duration::from_millis(300);

/// Document, text version, query, scope, and whether only the lines that match are shown.
type MatchKey = (u64, u64, Query, Option<(usize, usize)>, bool);
/// Result of a background match count: key, capped matches, total, and the lines that match.
type CountResult = (MatchKey, Vec<(usize, usize)>, usize, Option<Vec<usize>>);

/// The word or text at the caret whose other occurrences are highlighted.
pub struct Marked {
    text: Vec<char>,
    /// Only whole words.
    whole: bool,
    /// Where the one at the caret starts.
    at: usize,
}

impl Marked {
    /// The occurrences in a line that starts at `start`, as char columns.
    pub fn in_line(&self, line: &[char], start: usize) -> Vec<(usize, usize)> {
        let n = self.text.len();
        let word = |i: usize| line.get(i).copied().is_some_and(crate::doc::ops::is_word_char);
        let mut out = Vec::new();
        let mut i = 0;
        while i + n <= line.len() {
            let hit = line[i] == self.text[0] && line[i..i + n] == self.text[..];
            if hit && !(self.whole && ((i > 0 && word(i - 1)) || word(i + n))) {
                if start + i != self.at {
                    out.push((i, i + n));
                }
                i += n;
            } else {
                i += 1;
            }
        }
        out
    }
}

#[derive(Default)]
pub struct FindState {
    pub visible: bool,
    pub replace_mode: bool,
    pub find: LineEdit,
    pub replace: LineEdit,
    pub case: bool,
    pub word: bool,
    pub regex: bool,
    pub in_selection: bool,
    /// Show only the lines that match.
    pub only: bool,
    /// The text changed since the lines shown were last found: the ones being edited stay.
    pub edited: bool,
    /// Char range the search is limited to (In selection).
    pub scope: Option<(usize, usize)>,
    pub error: Option<String>,
    /// Char ranges of matches (capped) and the total count.
    pub matches: Vec<(usize, usize)>,
    pub total: usize,
    pub counting: bool,
    key: Option<MatchKey>,
    rx: Option<mpsc::Receiver<CountResult>>,
    text: Option<(u64, u64, Arc<String>)>,
}

impl FindState {
    pub fn query(&self) -> Query {
        self.query_with(&self.find.text)
    }

    pub fn query_with(&self, text: &str) -> Query {
        Query { text: text.to_string(), case: self.case, word: self.word, regex: self.regex }
    }

    pub fn invalidate(&mut self) {
        self.key = None;
    }

    /// Index of the match equal to `sel` (for "3 of 12").
    pub fn current_index(&self, sel: (usize, usize)) -> Option<usize> {
        self.matches.binary_search_by(|m| m.0.cmp(&sel.0)).ok().filter(|&i| self.matches[i] == sel)
    }
}

impl App {
    /// Text of the active document as a `String`, cached per version.
    fn search_text(&mut self) -> Arc<String> {
        let d = &self.docs[self.active];
        if let Some((id, v, t)) = &self.find.text {
            if *id == d.id && *v == d.buf.version {
                return t.clone();
            }
        }
        let t = Arc::new(d.buf.text.to_string());
        self.find.text = Some((d.id, d.buf.version, t.clone()));
        t
    }

    /// What to highlight the other occurrences of: the word at the caret, or the text selected on one line. Not while
    /// typing (the view is drawn again when it stops).
    pub fn word_to_mark(&self) -> Option<Marked> {
        let b = &self.doc().buf;
        if !self.settings.mark_occurrences || b.sels.len() != 1 || self.last_edit.elapsed() < MARK_DELAY {
            return None;
        }
        let s = b.primary_sel();
        let word = b.word_at(s.start());
        let (from, to) = if s.is_empty() { word? } else { (s.start(), s.end()) };
        if !(2..=200).contains(&(to - from)) || b.line_of(from) != b.line_of(to) {
            return None;
        }
        let text: Vec<char> = b.text.slice(from..to).chars().collect();
        let whole = word == Some((from, to));
        (!text.iter().all(|c| c.is_whitespace())).then_some(Marked { text, whole, at: from })
    }

    pub fn open_find(&mut self, replace: bool) {
        let f = &mut self.find;
        f.visible = true;
        f.replace_mode = replace;
        let d = &self.docs[self.active];
        let sel = d.buf.primary_sel();
        if !sel.is_empty() {
            let t = d.buf.slice(sel.start(), sel.end());
            if t.contains('\n') {
                // A multi-line selection becomes the search scope.
                self.find.in_selection = true;
                self.find.scope = Some((sel.start(), sel.end()));
            } else {
                self.find.find.set(&t);
                self.find.in_selection = false;
                self.find.scope = None;
            }
        }
        self.find.find.select_all();
        self.focus = if replace && !self.find.find.is_empty() && self.focus == Focus::Find { Focus::Replace } else { Focus::Find };
        self.find.invalidate();
    }

    pub fn close_find(&mut self) {
        self.find.visible = false;
        self.find.matches.clear();
        self.find.total = 0;
        self.find.scope = None;
        self.find.in_selection = false;
        self.show_every_line();
        self.focus = Focus::Editor;
    }

    /// Shows only the lines that match the search, or all of them again.
    pub fn toggle_only(&mut self) {
        if !self.find.visible {
            self.open_find(false);
            self.find.only = true;
        } else if self.find.only {
            self.show_every_line();
        } else {
            self.find.only = true;
        }
        self.find.invalidate();
    }

    fn show_every_line(&mut self) {
        if std::mem::take(&mut self.find.only) {
            for d in self.docs.iter_mut() {
                d.only = None;
            }
            self.reveal_caret = true;
        }
    }

    fn set_only(&mut self, lines: Option<Vec<usize>>) {
        let edited = std::mem::take(&mut self.find.edited);
        let d = &mut self.docs[self.active];
        d.only = lines;
        if d.only.is_none() {
            return;
        }
        if edited {
            for s in d.buf.sels.clone() {
                d.reveal(d.buf.line_of(s.head));
            }
        }
        if d.is_hidden(d.top) {
            d.top = d.nearest_shown(d.top).unwrap_or(0);
            d.top_row = 0;
        }
    }

    pub fn toggle_in_selection(&mut self) {
        self.find.in_selection = !self.find.in_selection;
        self.find.scope = if self.find.in_selection {
            let s = self.doc().buf.primary_sel();
            (!s.is_empty()).then(|| (s.start(), s.end()))
        } else {
            None
        };
        if self.find.in_selection && self.find.scope.is_none() {
            self.find.in_selection = false;
            self.notify(tr("Select the text to search in first"));
        }
        self.find.invalidate();
    }

    /// Recomputes match highlights if the query, document or scope changed.
    /// Large documents are counted on a background thread.
    pub fn update_matches(&mut self) {
        // Collect background results.
        if let Some(rx) = &self.find.rx {
            if let Ok((key, m, total, lines)) = rx.try_recv() {
                self.find.rx = None;
                self.find.counting = false;
                if self.find.key.as_ref() == Some(&key) {
                    self.find.matches = m;
                    self.find.total = total;
                    self.set_only(lines);
                }
            }
        }
        if !self.find.visible {
            return;
        }
        let q = self.find.query();
        let d = &self.docs[self.active];
        let key = (d.id, d.buf.version, q.clone(), self.find.scope, self.find.only);
        if self.find.key.as_ref() == Some(&key) {
            return;
        }
        self.find.key = Some(key.clone());
        self.find.error = None;
        self.find.matches.clear();
        self.find.total = 0;
        if q.is_empty() {
            return self.set_only(None);
        }
        let re = match q.build() {
            Ok(r) => r,
            Err(e) => {
                self.find.error = Some(e);
                return self.set_only(None);
            }
        };
        let text = self.search_text();
        let rope = self.docs[self.active].buf.text.clone();
        let scope = self.find.scope.map(|(a, b)| (rope.char_to_byte(a.min(rope.len_chars())), rope.char_to_byte(b.min(rope.len_chars()))));
        let only = self.find.only;
        let compute = move |text: &str| {
            let (lo, hi) = scope.unwrap_or((0, text.len()));
            let (m, total) = search::find_all(&text[..hi], &re, MAX_HIGHLIGHTS, MAX_COUNT);
            let m: Vec<(usize, usize)> = m.into_iter().filter(|r| r.0 >= lo).collect();
            let total = if scope.is_some() { m.len() } else { total };
            let chars = m.iter().map(|&(a, b)| (rope.byte_to_char(a), rope.byte_to_char(b))).collect::<Vec<_>>();
            let lines = only.then(|| {
                let mut v: Vec<usize> = Vec::new();
                for m in re.find_iter(&text[..hi]).filter(|m| m.start() >= lo) {
                    let (a, b) = (rope.byte_to_line(m.start()), rope.byte_to_line(m.end()));
                    // A match that takes the line break does not take the next line.
                    let b = if b > a && rope.line_to_byte(b) == m.end() { b - 1 } else { b };
                    v.extend(v.last().map_or(a, |l| a.max(l + 1))..=b);
                }
                v
            });
            (chars, total, lines)
        };
        if text.len() <= BACKGROUND_SIZE {
            let (m, t, lines) = compute(&text);
            self.find.matches = m;
            self.find.total = t;
            self.set_only(lines);
        } else {
            let (tx, rx) = mpsc::channel();
            let waker = self.waker.clone();
            self.find.counting = true;
            self.find.rx = Some(rx);
            std::thread::spawn(move || {
                let (m, t, lines) = compute(&text);
                let _ = tx.send((key, m, t, lines));
                if let Some(w) = waker {
                    w();
                }
            });
        }
    }

    /// Find next/previous from the primary selection, wrapping around.
    pub fn find_step(&mut self, forward: bool, host: &dyn Host) {
        let q = self.find.query();
        if q.is_empty() {
            self.open_find(false);
            return;
        }
        let re = match q.build() {
            Ok(r) => r,
            Err(e) => {
                self.find.error = Some(e.clone());
                host.error(&tr("Find"), &e);
                return;
            }
        };
        super::settings::Settings::push_history(&mut self.settings.find_history, &q.text);
        let text = self.search_text();
        let rope = self.docs[self.active].buf.text.clone();
        let sel = self.doc().buf.primary_sel();
        let from = rope.char_to_byte(if forward { sel.end() } else { sel.start() });
        let scope = self.find.scope.map(|(a, b)| (rope.char_to_byte(a.min(rope.len_chars())), rope.char_to_byte(b.min(rope.len_chars()))));
        let (lo, hi) = scope.unwrap_or((0, text.len()));
        let hay = &text[..hi];
        let found = search::find_next(hay, &re, from.clamp(lo, hi), forward, true).filter(|m| m.0 >= lo).or_else(|| {
            // Wrap inside the scope.
            if forward {
                search::find_next(hay, &re, lo, true, false).filter(|m| m.0 >= lo)
            } else {
                search::find_next(hay, &re, hi, false, false).filter(|m| m.0 >= lo)
            }
        });
        match found {
            Some((a, b)) => {
                let wrapped = if forward { a < from } else { a >= from };
                let (ca, cb) = (rope.byte_to_char(a), rope.byte_to_char(b));
                let d = self.doc_mut();
                let line = d.buf.line_of(ca);
                d.reveal(line);
                d.buf.set_sels(vec![Sel::new(ca, cb)], 0);
                self.reveal_caret = true;
                if wrapped {
                    let msg = tr(if forward { "Search wrapped to the beginning" } else { "Search wrapped to the end" });
                    if !self.halt_macro(msg.clone(), true) {
                        self.notify(msg);
                    }
                }
            }
            None => {
                let msg = tf("\"{}\" was not found", &[&q.text]);
                if !self.halt_macro(msg.clone(), false) {
                    self.notify(msg);
                }
            }
        }
    }

    /// Replaces the current match (if selected) and moves to the next.
    pub fn replace_one(&mut self, host: &dyn Host) {
        if !self.doc().editable() {
            self.notify(tr("This document is read-only"));
            return;
        }
        let q = self.find.query();
        let Ok(re) = q.build() else {
            self.find_step(true, host);
            return;
        };
        super::settings::Settings::push_history(&mut self.settings.replace_history, &self.find.replace.text);
        let text = self.search_text();
        let rope = self.docs[self.active].buf.text.clone();
        let sel = self.doc().buf.primary_sel();
        let (sa, sb) = (rope.char_to_byte(sel.start()), rope.char_to_byte(sel.end()));
        let is_match = re.find_at(&text, sa).is_some_and(|m| m.start() == sa && m.end() == sb) && sa != sb;
        if is_match {
            let new = search::replacement_for(&text, &re, (sa, sb), &self.find.replace.text, q.regex);
            let n = new.chars().count();
            let start = sel.start();
            self.edit(|b| b.apply(vec![Edit::new(start, sel.end(), new)], After::Sels(vec![Sel::caret(start + n)]), Kind::Other));
        }
        self.find_step(true, host);
    }

    /// Replaces every match (in the scope) as one undo step, after showing
    /// a preview and asking for confirmation.
    pub fn replace_all(&mut self, host: &dyn Host) {
        if !self.doc().editable() {
            self.notify(tr("This document is read-only"));
            return;
        }
        let q = self.find.query();
        let re = match q.build() {
            Ok(r) => r,
            Err(e) => {
                host.error(&tr("Replace"), &e);
                return;
            }
        };
        super::settings::Settings::push_history(&mut self.settings.replace_history, &self.find.replace.text);
        let text = self.search_text();
        let rope = self.docs[self.active].buf.text.clone();
        let scope = self.find.scope.map(|(a, b)| (rope.char_to_byte(a.min(rope.len_chars())), rope.char_to_byte(b.min(rope.len_chars()))));
        let range = scope.unwrap_or((0, text.len()));
        let plan = search::plan_replace_all(&text, &re, &self.find.replace.text, q.regex, range);
        if plan.is_empty() {
            self.notify(tf("\"{}\" was not found", &[&q.text]));
            return;
        }
        let lines: std::collections::BTreeSet<usize> = plan.iter().map(|p| rope.byte_to_line(p.start)).collect();
        let mut preview = String::new();
        for p in plan.iter().take(6) {
            let line = rope.byte_to_line(p.start);
            let old: String = text[p.start..p.end].chars().take(40).collect();
            let new: String = p.text.chars().take(40).collect();
            preview.push_str(&format!(
                "  {}\n",
                tf(
                    "line {}: \"{}\" \u{2192} \"{}\"",
                    &[&(line + 1).to_string(), &old.replace('\n', "\u{21B5}"), &new.replace('\n', "\u{21B5}")]
                )
            ));
        }
        if plan.len() > 6 {
            preview.push_str(&format!("  {}\n", tf("… and {} more", &[&(plan.len() - 6).to_string()])));
        }
        let template = if scope.is_some() {
            "Replace {} occurrence(s) on {} line(s) in the selection?\n\n{}\nYou can undo this with Ctrl+Z."
        } else {
            "Replace {} occurrence(s) on {} line(s) in this document?\n\n{}\nYou can undo this with Ctrl+Z."
        };
        let ok = plan.len() == 1
            || host.confirm(&tr("Replace all"), &tf(template, &[&plan.len().to_string(), &lines.len().to_string(), &preview]));
        if !ok {
            return;
        }
        let edits: Vec<Edit> =
            plan.iter().map(|p| Edit::new(rope.byte_to_char(p.start), rope.byte_to_char(p.end), p.text.clone())).collect();
        let n = edits.len();
        self.edit(|b| b.apply(edits, After::Map, Kind::Other));
        if scope.is_some() {
            // Keep the scope covering the replaced region.
            self.find.scope = None;
            self.find.in_selection = false;
        }
        self.notify(tf("Replaced {} occurrence(s)", &[&n.to_string()]));
    }
}
