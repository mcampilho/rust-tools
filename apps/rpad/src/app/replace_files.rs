//! Replace in files: changes what the last search of the results panel found. Files open in rpad change in their
//! tab (and can be undone there); the others on disk, by a thread, after a copy goes to their local history.

use super::{session, settings::Settings, timestamp, App, Host, ResultItem};
use crate::doc::{After, Edit, Kind};
use crate::i18n::{tf, tr};
use crate::search::{files, Query};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

/// What was searched: a replacement must be of the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Searched {
    query: Query,
    dir: String,
    filter: String,
}

/// A replacement under way.
pub struct Job {
    /// One message per file; the sender goes away when the thread ends.
    rx: mpsc::Receiver<(PathBuf, Result<usize, String>)>,
    done: usize,
    files: usize,
    skipped: usize,
}

impl App {
    pub(super) fn what_to_search(&self) -> Searched {
        Searched {
            query: self.find.query_with(&self.fif.query.text),
            dir: self.fif.dir.text.trim().to_string(),
            filter: self.fif.filter.text.clone(),
        }
    }

    pub fn replacing_files(&self) -> bool {
        self.fif.job.is_some()
    }

    /// Replaces in the files of the results. If they are not those of a finished search of what the form asks for, it
    /// searches first, for the user to look at them.
    pub fn replace_in_files(&mut self, host: &dyn Host) {
        if self.fif_running() {
            return;
        }
        let what = self.what_to_search();
        if self.fif.searched.as_ref() != Some(&what) {
            self.start_fif(host);
            if self.fif_running() {
                self.notify(tr("Look at what was found, then choose Replace All again"));
            }
            return;
        }
        let Some(items) = self.results.as_ref().filter(|r| r.fif).map(|r| &r.items) else { return };
        let title = tr("Replace in files");
        if items.is_empty() {
            return self.notify(tf("\"{}\" was not found", &[&what.query.text]));
        }
        if items.len() >= files::MAX_HITS {
            return host.error(&title, &tr("The search stopped at its limit, so the list is not complete. Search in fewer files."));
        }
        let Ok(re) = what.query.build() else { return };
        let lines = items.len();
        let mut paths: Vec<PathBuf> = Vec::new();
        for p in items.iter().filter_map(|i| i.path.as_ref()) {
            if paths.last() != Some(p) {
                paths.push(p.clone());
            }
        }
        let with = self.fif.replace.text.clone();
        let text = tf(
            "Replace \"{}\" with \"{}\" on {} line(s) in {} file(s)?\n\nFiles open in rpad change in their tabs, without being saved. The others are changed on disk, after a copy of each goes to its local history (File \u{203A} Local History).",
            &[&what.query.text, &with, &lines.to_string(), &paths.len().to_string()],
        );
        if !host.confirm(&title, &text) {
            return;
        }
        // Saves under way finish first, so no file is written twice at once.
        self.wait_saves(host);
        Settings::push_history(&mut self.settings.find_history, &what.query.text);
        Settings::push_history(&mut self.settings.replace_history, &with);
        self.fif.searched = None;
        if let Some(r) = self.results.as_mut() {
            (r.items, r.sel, r.scroll) = (Vec::new(), 0, 0);
            r.title = tf("Replace in files: {}", &[&what.query.text]);
        }
        let (tx, rx) = mpsc::channel();
        self.fif.job = Some(Job { rx, done: 0, files: 0, skipped: 0 });
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let open: HashMap<PathBuf, usize> =
            self.docs.iter().enumerate().filter_map(|(i, d)| d.path.as_ref().map(|p| (canon(p), i))).collect();
        let (tabs, paths): (Vec<_>, Vec<_>) = paths.into_iter().map(|p| (open.get(&canon(&p)).copied(), p)).partition(|(i, _)| i.is_some());
        for (i, p) in tabs {
            let r = self.replace_in_tab(i.expect("partitioned"), &re, &with, what.query.regex);
            self.file_replaced(p, r);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.fif.cancel = Some(cancel.clone());
        let (loc, stamp, keep) = (self.location.clone(), timestamp(), self.settings.history_keep);
        let wake = self.waker.clone();
        std::thread::spawn(move || {
            for (_, p) in paths {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let r = files::replace_in(&p, &re, &with, what.query.regex, |p| session::snapshot_before_save(&loc, p, &stamp, keep));
                let _ = tx.send((p, r));
                if let Some(w) = &wake {
                    w();
                }
            }
            drop(tx);
            if let Some(w) = &wake {
                w();
            }
        });
    }

    fn replace_in_tab(&mut self, i: usize, re: &regex::Regex, with: &str, regex_mode: bool) -> Result<usize, String> {
        let d = &self.docs[i];
        if !d.editable() {
            return Err(tr("This document is read-only"));
        }
        let rope = d.buf.text.clone();
        let plan = files::plan_lines(&rope.to_string(), re, with, regex_mode);
        let n = plan.len();
        if n > 0 {
            let edits = plan.into_iter().map(|p| Edit::new(rope.byte_to_char(p.start), rope.byte_to_char(p.end), p.text)).collect();
            let active = std::mem::replace(&mut self.active, i);
            self.edit(|b| b.apply(edits, After::Map, Kind::Other));
            self.active = active;
        }
        Ok(n)
    }

    fn file_replaced(&mut self, path: PathBuf, r: Result<usize, String>) {
        let Some(j) = &mut self.fif.job else { return };
        // The files left alone come first: they are what is still to do.
        let (at, text) = match r {
            Ok(0) => return,
            Ok(n) => {
                j.done += n;
                j.files += 1;
                (usize::MAX, tf("{} replaced", &[&n.to_string()]))
            }
            Err(e) => {
                j.skipped += 1;
                (j.skipped - 1, tf("Not changed: {}", &[&e]))
            }
        };
        if let Some(r) = self.results.as_mut().filter(|r| r.fif) {
            r.items.insert(at.min(r.items.len()), ResultItem { doc: None, path: Some(path), line: 0, text, col: (0, 0) });
        }
    }

    /// Takes what the replacement has done so far (called when woken).
    pub(super) fn pump_replace(&mut self) {
        loop {
            let Some(j) = &self.fif.job else { return };
            match j.rx.try_recv() {
                Ok((p, r)) => self.file_replaced(p, r),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    let Some(j) = self.fif.job.take() else { return };
                    self.fif.cancel = None;
                    let (n, f, s) = (j.done.to_string(), j.files.to_string(), j.skipped.to_string());
                    let text = if j.skipped > 0 {
                        tf("{} replaced in {} file(s); {} file(s) not changed", &[&n, &f, &s])
                    } else {
                        tf("{} replaced in {} file(s)", &[&n, &f])
                    };
                    if let Some(r) = self.results.as_mut().filter(|r| r.fif) {
                        r.status = text.clone();
                    }
                    self.notify(text);
                    return;
                }
            }
        }
        if let (Some(j), Some(r)) = (&self.fif.job, self.results.as_mut().filter(|r| r.fif)) {
            r.status = tf("Replacing… {} replaced in {} file(s)", &[&j.done.to_string(), &j.files.to_string()]);
        }
    }

    /// Stops a replacement and waits for the file being written (before quitting).
    pub fn finish_replace(&mut self) {
        if let Some(j) = self.fif.job.take() {
            if let Some(c) = &self.fif.cancel {
                c.store(true, Ordering::Relaxed);
            }
            while j.rx.recv().is_ok() {}
        }
    }
}
