//! Following a file another program keeps writing (a log): a thread looks at it every second and sends what was
//! added, or the whole text when the file was written again from the start.

use crate::io::encoding::{decode, normalize_eol, system_legacy, Decoded, Enc};
use crate::io::file::{stamp, Stamp, MAX_FILE_SIZE};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

const INTERVAL: Duration = Duration::from_secs(1);
/// Bytes before the end that must still be there for the rest to be an addition.
const TAIL: usize = 256;

pub enum News {
    /// The whole file: the first time, and when it is no longer what was read before.
    All(Box<Decoded>, Option<Stamp>),
    More(String, Option<Stamp>),
    /// The file grew over the largest size rpad opens; it is no longer followed.
    TooLarge,
}

/// Stops following when dropped.
pub struct Follower {
    rx: Receiver<News>,
    _stop: Sender<()>,
}

impl Follower {
    pub fn start(path: &Path, enc: Enc, wake: Option<Arc<dyn Fn() + Send + Sync>>) -> Follower {
        let (tx, rx) = channel();
        let (stop, stopped) = channel::<()>();
        let mut reader = Reader { path: path.to_path_buf(), enc, read: 0, tail: Vec::new(), last: None };
        std::thread::spawn(move || loop {
            if let Some(news) = reader.look() {
                let end = matches!(news, News::TooLarge);
                if tx.send(news).is_err() {
                    return;
                }
                if let Some(w) = &wake {
                    w();
                }
                if end {
                    return;
                }
            }
            if stopped.recv_timeout(INTERVAL) != Err(RecvTimeoutError::Timeout) {
                return;
            }
        });
        Follower { rx, _stop: stop }
    }

    pub fn news(&self) -> Vec<News> {
        self.rx.try_iter().collect()
    }
}

struct Reader {
    path: PathBuf,
    enc: Enc,
    /// Bytes already sent, and the last of them.
    read: u64,
    tail: Vec<u8>,
    last: Option<Stamp>,
}

impl Reader {
    /// What changed since the last look. A file that is missing or cannot be read now is looked at again later.
    fn look(&mut self) -> Option<News> {
        let now = stamp(&self.path)?;
        if self.last == Some(now) {
            return None;
        }
        if now.len > MAX_FILE_SIZE {
            return Some(News::TooLarge);
        }
        let first = self.last.is_none();
        let mut f = std::fs::File::open(&self.path).ok()?;
        let from = self.read - self.tail.len() as u64;
        let mut bytes = Vec::new();
        let more = !first && self.read > 0 && now.len >= self.read;
        if more {
            f.seek(SeekFrom::Start(from)).ok()?;
            (&mut f).take(MAX_FILE_SIZE).read_to_end(&mut bytes).ok()?;
        }
        if more && bytes.starts_with(&self.tail) {
            let new = &bytes[self.tail.len()..];
            let n = complete(new, self.enc);
            self.last = Some(now);
            if n == 0 {
                return None;
            }
            let text = match self.enc {
                // A byte order mark belongs to the start of the file only.
                Enc::Utf8 | Enc::Utf8Bom => normalize_eol(&String::from_utf8_lossy(&new[..n])).0,
                e => decode(&new[..n], Some(e), system_legacy()).text,
            };
            self.advance(&bytes[..self.tail.len() + n], n as u64);
            return Some(News::More(text, Some(now)));
        }
        f.seek(SeekFrom::Start(0)).ok()?;
        bytes.clear();
        (&mut f).take(MAX_FILE_SIZE).read_to_end(&mut bytes).ok()?;
        let n = complete(&bytes, self.enc);
        self.last = Some(now);
        self.read = 0;
        self.advance(&bytes[..n], n as u64);
        Some(News::All(Box::new(decode(&bytes[..n], Some(self.enc), system_legacy())), Some(now)))
    }

    fn advance(&mut self, seen: &[u8], n: u64) {
        self.read += n;
        self.tail = seen[seen.len().saturating_sub(TAIL)..].to_vec();
    }
}

/// How much of `b` can be decoded now: the writer may have stopped in the middle of a character or of a CR LF.
fn complete(b: &[u8], enc: Enc) -> usize {
    match enc {
        Enc::Utf8 | Enc::Utf8Bom => {
            let mut n = b.len();
            // At most the last three bytes can be the start of an unfinished character.
            for back in 1..=3.min(b.len()) {
                let c = b[b.len() - back];
                let size = match c {
                    0xC0..=0xDF => 2,
                    0xE0..=0xEF => 3,
                    0xF0..=0xF7 => 4,
                    0x80..=0xBF => continue,
                    _ => 1,
                };
                if size > back {
                    n -= back;
                }
                break;
            }
            n - usize::from(n > 0 && b[n - 1] == b'\r')
        }
        Enc::Utf16Le | Enc::Utf16Be => {
            let le = enc == Enc::Utf16Le;
            let mut n = b.len() & !1;
            let unit = |n: usize| if le { u16::from_le_bytes([b[n - 2], b[n - 1]]) } else { u16::from_be_bytes([b[n - 2], b[n - 1]]) };
            if n >= 2 && (matches!(unit(n), 0xD800..=0xDBFF) || unit(n) == 0x0D) {
                n -= 2;
            }
            n
        }
        // A character may take two bytes: whole lines only.
        Enc::Legacy(e) if !e.is_single_byte() => b.iter().rposition(|&c| c == b'\n').map_or(0, |p| p + 1),
        Enc::Legacy(_) => b.len() - usize::from(b.last() == Some(&b'\r')),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unfinished_characters_wait() {
        assert_eq!(complete("aé".as_bytes(), Enc::Utf8), 3);
        assert_eq!(complete(&"aé".as_bytes()[..2], Enc::Utf8), 1);
        assert_eq!(complete(&"a😀".as_bytes()[..4], Enc::Utf8), 1);
        assert_eq!(complete(b"a\r", Enc::Utf8), 1);
        assert_eq!(complete(b"a\r\n", Enc::Utf8), 3);
        assert_eq!(complete(b"", Enc::Utf8), 0);
        assert_eq!(complete(b"a\0b", Enc::Utf16Le), 2);
        assert_eq!(complete(b"\0a\0\r", Enc::Utf16Be), 2);
        assert_eq!(complete(&[b'a', b'\n', 0x82], Enc::Legacy(encoding_rs::SHIFT_JIS)), 2);
    }

    #[test]
    fn additions_rewrites_and_absences() {
        let p = std::env::temp_dir().join(format!("rpad-follow-{}.log", std::process::id()));
        std::fs::write(&p, "one\r\n").unwrap();
        let mut r = Reader { path: p.clone(), enc: Enc::Utf8, read: 0, tail: Vec::new(), last: None };
        assert!(matches!(r.look(), Some(News::All(d, _)) if d.text == "one\n"));
        assert!(r.look().is_none());
        let add = |s: &[u8]| {
            use std::io::Write;
            std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(s).unwrap();
        };
        add(b"two \xC3");
        assert!(matches!(r.look(), Some(News::More(t, _)) if t == "two "));
        add(b"\xA9\n");
        assert!(matches!(r.look(), Some(News::More(t, _)) if t == "é\n"));
        // Shorter, and then longer but another text.
        std::fs::write(&p, "new\n").unwrap();
        assert!(matches!(r.look(), Some(News::All(d, _)) if d.text == "new\n"));
        std::fs::write(&p, "something else\n").unwrap();
        assert!(matches!(r.look(), Some(News::All(d, _)) if d.text == "something else\n"));
        std::fs::remove_file(&p).unwrap();
        assert!(r.look().is_none());
    }
}
