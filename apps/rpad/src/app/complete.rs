//! Completing words: a list under the caret with the words of the document (the nearest first) and of its language.

use super::{App, Focus};
use crate::doc::ops::is_word_char;
use crate::doc::{After, Edit, Kind, Sel};
use crate::i18n::tr;
use crate::syntax::{self, Lang};
use ropey::Rope;
use std::collections::HashMap;

/// Characters looked at on each side of the caret.
const REACH: usize = 200_000;
const MAX_WORDS: usize = 50;
/// Letters typed before words are suggested.
const MIN_TYPED: usize = 3;

/// The list shown. It counts only while the text and the caret are as it found them.
pub struct Suggestions {
    pub words: Vec<String>,
    pub sel: usize,
    /// Asked for, or a word was picked with the arrows: Enter takes it.
    pub chosen: bool,
    /// Where the word being typed starts.
    pub start: usize,
    at: (u64, u64, usize),
}

/// The words that start with what is between `start` and `head`, without regard to case.
fn nearby(text: &Rope, start: usize, head: usize) -> Vec<String> {
    let prefix: Vec<char> = text.slice(start..head).chars().collect();
    let low: Vec<char> = prefix.iter().flat_map(|c| c.to_lowercase()).collect();
    let (from, to) = (start.saturating_sub(REACH), (head + REACH).min(text.len_chars()));
    // Word → (starts with other capitals, how far it is).
    let mut found: HashMap<String, (bool, usize)> = HashMap::new();
    let mut word = String::new();
    // A word cut at the edge is not whole.
    let mut cut = from > 0 && is_word_char(text.char(from - 1));
    let mut take = |word: &mut String, end: usize, cut: bool| {
        let n = word.chars().count();
        let begin = end - n;
        if !cut && n > prefix.len() && n <= 100 && begin != start {
            let same = word.chars().zip(&prefix).all(|(a, b)| a == *b);
            if same || word.chars().flat_map(char::to_lowercase).take(low.len()).eq(low.iter().copied()) {
                let far = begin.abs_diff(start);
                let e = found.entry(std::mem::take(word)).or_insert((!same, far));
                e.1 = e.1.min(far);
            }
        }
        word.clear();
    };
    for (i, c) in text.slice(from..to).chars().enumerate() {
        if is_word_char(c) {
            word.push(c);
        } else {
            if !word.is_empty() {
                take(&mut word, from + i, cut);
            }
            cut = false;
        }
    }
    if !word.is_empty() && !(to < text.len_chars() && is_word_char(text.char(to))) {
        take(&mut word, to, cut);
    }
    let mut v: Vec<(String, (bool, usize))> = found.into_iter().collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    v.into_iter().map(|(w, _)| w).take(MAX_WORDS).collect()
}

impl App {
    fn complete_key(&self) -> (u64, u64, usize) {
        let d = self.doc();
        (d.id, d.buf.version, d.buf.primary_sel().head)
    }

    /// The list, if it is showing.
    pub fn suggestions(&self) -> Option<&Suggestions> {
        self.complete.as_ref().filter(|c| {
            let s = &self.doc().buf.sels;
            c.at == self.complete_key() && s.len() == 1 && s[0].is_empty() && self.focus == Focus::Editor && self.palette.is_none()
        })
    }

    /// Looks for words that start as the one at the caret, with at least `min` letters typed.
    fn find_words(&mut self, min: usize, chosen: bool) {
        self.complete = None;
        let d = self.doc();
        let b = &d.buf;
        let head = b.primary_sel().head;
        if b.sels.len() != 1 || b.has_selection() || !d.editable() || b.char_at(head).is_some_and(is_word_char) {
            return;
        }
        let mut start = head;
        while start > 0 && head - start < 100 && is_word_char(b.text.char(start - 1)) {
            start -= 1;
        }
        if head - start < min || b.char_at(start).is_none_or(|c| c.is_numeric()) {
            return;
        }
        let mut words = nearby(&b.text, start, head);
        let def = syntax::def(d.lang);
        let typed = b.slice(start, head);
        for w in def.keywords.iter().chain(def.types).chain(def.constants) {
            if w.len() > typed.len() && w.starts_with(&typed) && words.iter().all(|x| x != w) {
                words.push(w.to_string());
            }
        }
        if !words.is_empty() {
            self.complete = Some(Suggestions { words, sel: 0, chosen, start, at: self.complete_key() });
        }
    }

    /// The command: a single word is written at once.
    pub(super) fn complete_word(&mut self) {
        if !self.doc().editable() {
            return self.notify(tr("This document is read-only"));
        }
        self.focus = Focus::Editor;
        self.find_words(1, true);
        match self.complete.as_ref().map(|c| c.words.len()) {
            None => self.notify(tr("No words to complete here")),
            Some(1) => self.take_suggestion(0),
            Some(_) if !self.macros.idle() => self.close_suggestions(),
            Some(_) => {}
        }
    }

    /// Keeps the list up to date as the text changes: `open` when it was showing (and `chosen`, its state).
    pub(super) fn suggest(&mut self, open: Option<bool>) {
        // What a list would take depends on the words of the moment, so macros do without it.
        if !self.macros.idle() {
            return;
        }
        if let Some(chosen) = open {
            return self.find_words(1, chosen);
        }
        let lang = self.doc().lang;
        let code = !matches!(
            lang,
            Lang::Plain
                | Lang::Markdown
                | Lang::Log
                | Lang::Csv
                | Lang::Rst
                | Lang::AsciiDoc
                | Lang::Tex
                | Lang::Subtitles
                | Lang::Card
                | Lang::Rtf
        );
        let head = self.doc().buf.primary_sel().head;
        if !self.settings.suggest_words || !code || self.doc().large || head == 0 {
            return;
        }
        self.find_words(MIN_TYPED, false);
        // Not in comments and strings, where the words are prose.
        if self.complete.is_some() && !super::TokenProbe::default().is_code(&mut self.docs[self.active], head - 1) {
            self.complete = None;
        }
    }

    pub(super) fn close_suggestions(&mut self) {
        self.complete = None;
    }

    /// Moves the choice in the list.
    pub(super) fn move_suggestion(&mut self, by: isize) {
        if let Some(c) = &mut self.complete {
            let n = c.words.len() as isize;
            c.sel = if by.abs() == 1 { (c.sel as isize + by).rem_euclid(n) } else { (c.sel as isize + by).clamp(0, n - 1) } as usize;
            c.chosen = true;
        }
    }

    /// Writes the `k`th word in place of what was typed.
    pub fn take_suggestion(&mut self, k: usize) {
        let Some((start, word)) = self.suggestions().and_then(|c| Some((c.start, c.words.get(k)?.clone()))) else { return };
        self.complete = None;
        let end = self.doc().buf.primary_sel().head;
        let caret = start + word.chars().count();
        self.edit(|b| b.apply(vec![Edit::new(start, end, word)], After::Sels(vec![Sel::caret(caret)]), Kind::Other));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_words_come_first() {
        let t = Rope::from_str("counter far\nCount count_all cou\n\ncount");
        let start = t.to_string().find("cou\n").unwrap();
        assert_eq!(nearby(&t, start, start + 3), ["count", "count_all", "counter", "Count"]);
        assert!(nearby(&Rope::from_str("abc abc"), 4, 7).is_empty(), "the word itself is no suggestion");
    }
}
