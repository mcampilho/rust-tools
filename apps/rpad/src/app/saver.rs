//! Saving in the background.
//!
//! Writing a file can take a long time on a mechanical disk (`FlushFileBuffers`) or a network
//! drive (`ReplaceFileW`, and the copy for the local history): measured 2026-12-04, 40 ms on an
//! HDD and 40-300 ms on a share, for 1 KB. A save of a file that already has a path therefore
//! goes to a worker thread: the window keeps a cheap copy of the text (a rope clone) and goes on.
//! The document stays "modified" until the worker reports success, and only if the text did not
//! change meanwhile, so the crash recovery keeps covering it. One worker, so saves are done in
//! the order they were asked for.

use crate::app::session;
use crate::io::encoding::{Enc, Eol};
use crate::io::file::{self, SaveError, Stamp};
use crate::storage::Location;
use ropey::Rope;
use std::path::PathBuf;
use std::sync::{mpsc, Arc};

/// The copy of the old file kept before it is overwritten (the local history).
pub struct HistoryJob {
    pub loc: Location,
    pub stamp: String,
    pub keep: usize,
}

pub struct Job {
    pub doc: u64,
    /// `Buffer::version` of the text being saved.
    pub version: u64,
    pub path: PathBuf,
    pub text: Rope,
    pub enc: Enc,
    pub eol: Eol,
    pub history: Option<HistoryJob>,
}

pub struct Done {
    pub doc: u64,
    pub version: u64,
    pub path: PathBuf,
    pub result: Result<Option<Stamp>, SaveError>,
}

pub struct Saver {
    tx: mpsc::Sender<Job>,
    rx: mpsc::Receiver<Done>,
    pending: usize,
}

impl Saver {
    /// Starts the worker; `wake` tells the window there is a result to collect.
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Saver {
        let (tx, jobs) = mpsc::channel::<Job>();
        let (done_tx, rx) = mpsc::channel::<Done>();
        std::thread::spawn(move || {
            while let Ok(job) = jobs.recv() {
                if let Some(h) = &job.history {
                    if job.path.exists() {
                        let _ = session::snapshot_before_save(&h.loc, &job.path, &h.stamp, h.keep);
                    }
                }
                let result = file::save(&job.path, &job.text, job.enc, job.eol);
                let done = Done { doc: job.doc, version: job.version, path: job.path, result };
                if done_tx.send(done).is_err() {
                    break;
                }
                wake();
            }
        });
        Saver { tx, rx, pending: 0 }
    }

    pub fn submit(&mut self, job: Job) {
        if self.tx.send(job).is_ok() {
            self.pending += 1;
        }
    }

    #[cfg(test)]
    pub fn pending(&self) -> usize {
        self.pending
    }

    /// A finished save, if there is one.
    pub fn try_done(&mut self) -> Option<Done> {
        let d = self.rx.try_recv().ok()?;
        self.pending = self.pending.saturating_sub(1);
        Some(d)
    }

    /// Waits for the next result; `None` if nothing is pending (or the worker died).
    pub fn wait_one(&mut self) -> Option<Done> {
        if self.pending == 0 {
            return None;
        }
        match self.rx.recv() {
            Ok(d) => {
                self.pending -= 1;
                Some(d)
            }
            Err(_) => {
                self.pending = 0;
                None
            }
        }
    }
}
