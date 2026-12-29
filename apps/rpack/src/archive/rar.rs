//! RAR archives, only read (`rars`): RAR 1.3 to 7, solid ones and sets of volumes (`x.part1.rar`,
//! or `x.rar` with `x.r00`...), opened from any of their parts.
//!
//! `rars` pushes the contents of the entries into writers, while the rest of rpack reads them, so
//! the decoder runs on a thread of its own and the contents come through a short channel.

use super::{sevenz::windows_attributes, Container, Contents, Entry, Error, Format, Kind, Listing, Meter};
use rars::{Archive, ArchiveMember, ArchiveMemberDetail, ArchiveReadOptions, ArchiveReader, AttrSource, ErrorKind, ExtractionDecision};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The largest dictionary accepted: what WinRAR takes without asking. RAR 7 allows 64 GB, which a
/// small archive could claim to need.
const DICTIONARY: u64 = 4 << 30;

/// How much is decoded ahead of the reader, in pieces.
const AHEAD: usize = 32;

impl From<rars::Error> for Error {
    fn from(e: rars::Error) -> Error {
        match e.kind() {
            ErrorKind::PasswordRequired | ErrorKind::BadPassword => Error::Password,
            ErrorKind::UnsupportedFormat | ErrorKind::UnsupportedFeature | ErrorKind::ResourceLimit => Error::Unsupported(e.to_string()),
            ErrorKind::Io => Error::Io(e.to_string()),
            ErrorKind::Cancelled => Error::Stopped,
            _ => Error::Corrupt(e.to_string()),
        }
    }
}

/// The files of the set `path` is part of, in order; `path` alone when it is not of a set.
pub fn volumes(path: &Path) -> Vec<PathBuf> {
    rars::volume_name::find_set(path)
}

/// Opens the archive, with every volume of its set.
fn read(path: &Path, meter: &Meter) -> Result<(Vec<Archive>, Vec<ArchiveMember>, u64), Error> {
    let password = meter.password();
    let cancel = rars::ReadCancellation::new();
    let open = |paths: &[PathBuf]| -> Result<(Vec<Archive>, Vec<ArchiveMember>, u64), Error> {
        let (mut set, mut size) = (Vec::with_capacity(paths.len()), 0);
        for p in paths {
            meter.check()?;
            let options = ArchiveReadOptions::with_optional_password(password.as_deref().map(str::as_bytes));
            set.push(ArchiveReader::read_path_with_options(p, options.with_cancellation(&cancel))?);
            size += std::fs::metadata(p).map_or(0, |m| m.len());
        }
        let members = rars::volume_members(&set)?;
        Ok((set, members, size))
    };
    let paths = volumes(path);
    match open(&paths) {
        // Names that look like a set's, of archives that have nothing to do with each other.
        Err(e) if paths.len() > 1 && e != Error::Stopped => open(&[path.to_path_buf()]).map_err(|_| e),
        r => r,
    }
}

/// A name as stored: UTF-8, or the DOS code page of old archives that keep no Unicode name.
fn name_of(m: &ArchiveMember) -> String {
    let raw = &m.meta.name;
    if !m.name_is_unicode() && std::str::from_utf8(raw).is_err() {
        if let Ok(n) = m.decoded_name(Some(rars::filename::LegacyNameEncoding::Cp437)) {
            return String::from_utf8_lossy(&n).into_owned();
        }
    }
    String::from_utf8_lossy(raw).into_owned()
}

/// The compression, as shown: `Store`, or the level from m1 (fastest) to m5 (best).
fn method_of(m: &ArchiveMember) -> String {
    if m.meta.is_directory {
        return String::new();
    }
    if m.meta.is_stored {
        return "Store".into();
    }
    match m.detail {
        ArchiveMemberDetail::Rar50Plus { compression_info, .. } => format!("m{}", compression_info >> 7 & 7),
        ArchiveMemberDetail::Rar15To40 { method, .. } => format!("m{}", method.saturating_sub(0x30)),
        ArchiveMemberDetail::Rar13 { method, .. } => format!("m{method}"),
        _ => String::new(),
    }
}

fn entry_of(m: &ArchiveMember) -> Entry {
    let meta = &m.meta;
    let unix = meta.attr_source() == AttrSource::Unix;
    let times = m.times().unwrap_or_default();
    let secs = |t: Option<rars::Timestamp>| t.map_or(0, |t| t.unix_seconds());
    let link = m.readable_redirection();
    let is_link = meta.is_redirection || (unix && meta.file_attr & 0o170_000 == 0o120_000);
    Entry {
        path: name_of(m).replace('\\', "/").trim_start_matches("./").trim_matches('/').to_string(),
        kind: if is_link {
            Kind::Link
        } else if meta.is_directory {
            Kind::Dir
        } else {
            Kind::File
        },
        size: Some(meta.unpacked_size),
        packed: Some(meta.packed_size),
        mtime: secs(times.modified),
        ctime: secs(times.created),
        atime: secs(times.accessed),
        method: method_of(m),
        encrypted: meta.is_encrypted,
        crc: m.crc32().filter(|_| !meta.is_directory),
        mode: unix.then_some((meta.file_attr & 0o7777) as u32),
        attrs: if meta.attr_source() == AttrSource::Dos { windows_attributes(meta.file_attr as u32) } else { String::new() },
        link: link.map(|l| String::from_utf8_lossy(&l.target_name).into_owned()),
        // 1 to 3 are symbolic links and junctions, 4 a hard link, 5 a copy of another file.
        hard_link: link.is_some_and(|l| l.redirection_type >= 4),
        ..Entry::default()
    }
}

pub fn list(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let (set, members, file_size) = read(path, meter)?;
    let comment = set[0]
        .comment(meter.password().as_deref().map(str::as_bytes))
        .ok()
        .flatten()
        .map(|c| String::from_utf8_lossy(&c).trim_end_matches('\0').to_string());
    Ok(Listing {
        format: Format { container: Container::Rar, codec: None },
        entries: members.iter().map(entry_of).collect(),
        file_size,
        comment: comment.unwrap_or_default(),
    })
}

/// What the decoder sends.
enum Piece {
    /// The contents of this entry come next.
    Start(usize),
    Data(Vec<u8>),
    /// All of them came, and their checksum is right.
    End,
    /// This entry cannot be read (any more).
    Failed(usize, Error),
}

/// The entry being decoded, for its writer and for the errors.
type Current = Arc<Mutex<Option<usize>>>;

/// Where the decoder writes an entry.
struct Out {
    to: SyncSender<Piece>,
    current: Current,
}

impl Write for Out {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.to.send(Piece::Data(buf.to_vec())).map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }

    /// Called once, after the checksum was found right.
    fn flush(&mut self) -> io::Result<()> {
        if self.current.lock().is_ok_and(|mut c| c.take().is_some()) {
            self.to.send(Piece::End).map_err(|_| io::ErrorKind::BrokenPipe)?;
        }
        Ok(())
    }
}

/// Reads what the decoder sends of one entry.
struct Incoming<'a> {
    from: &'a Receiver<Piece>,
    meter: &'a Meter,
    cancel: &'a rars::ReadCancellation,
    data: Vec<u8>,
    at: usize,
    over: bool,
}

/// The next piece; an error when the user stopped, None when the decoder ended.
fn next(from: &Receiver<Piece>, meter: &Meter, cancel: &rars::ReadCancellation) -> io::Result<Option<Piece>> {
    loop {
        meter.check().inspect_err(|_| cancel.cancel())?;
        match from.recv_timeout(Duration::from_millis(100)) {
            Ok(p) => return Ok(Some(p)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}

impl Read for Incoming<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.at == self.data.len() {
            if self.over {
                return Ok(0);
            }
            match next(self.from, self.meter, self.cancel)? {
                Some(Piece::Data(d)) => (self.data, self.at) = (d, 0),
                Some(Piece::End) => self.over = true,
                Some(Piece::Failed(_, why)) => {
                    self.over = true;
                    return Err(match why {
                        Error::Corrupt(w) | Error::Unsupported(w) | Error::Io(w) => io::Error::new(io::ErrorKind::InvalidData, w),
                        _ => io::ErrorKind::InvalidData.into(),
                    });
                }
                Some(Piece::Start(_)) | None => {
                    self.over = true;
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
            }
        }
        let n = buf.len().min(self.data.len() - self.at);
        buf[..n].copy_from_slice(&self.data[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

/// Finds the entries the decoder names, which come in the archive's order.
struct Order<'a> {
    members: &'a [ArchiveMember],
    at: usize,
}

impl Order<'_> {
    fn find(&mut self, name: &[u8]) -> Option<usize> {
        let i = self.at + self.members[self.at..].iter().position(|m| m.meta.name == name)?;
        self.at = i + 1;
        Some(i)
    }
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let (set, members, _) = read(path, meter)?;
    if members.len() != listing.entries.len() {
        return Err(Error::Corrupt("the archive changed".into()));
    }
    let mut take: Vec<bool> = (0..members.len()).map(wanted).collect();
    let password = meter.password();
    for (i, t) in take.iter_mut().enumerate() {
        if password.is_none() && *t && listing.entries[i].encrypted {
            *t = false;
            f(i, Err(Error::Password))?;
        }
    }
    let Some(last) = take.iter().rposition(|t| *t) else { return Ok(()) };
    let cancel = rars::ReadCancellation::new();
    let (to, from) = sync_channel(AHEAD);
    std::thread::scope(|s| {
        let decoder = s.spawn(|| decode(&set, &members, &take, last, password.as_deref(), to, &cancel));
        let result = (|| {
            while let Some(p) = next(&from, meter, &cancel)? {
                match p {
                    Piece::Start(i) => {
                        // Refused before anything came: said with its own reason.
                        let (data, over) = match next(&from, meter, &cancel)? {
                            Some(Piece::Failed(i, why)) => {
                                f(i, Err(why))?;
                                continue;
                            }
                            Some(Piece::Data(d)) => (d, false),
                            Some(Piece::End) => (Vec::new(), true),
                            Some(Piece::Start(_)) | None => {
                                f(i, Err(Error::Corrupt("the archive ends too soon".into())))?;
                                continue;
                            }
                        };
                        let mut r = Incoming { from: &from, meter, cancel: &cancel, data, at: 0, over };
                        f(i, Ok(&mut r))?;
                        // What was left unread (a file that is skipped).
                        while !r.over {
                            r.at = r.data.len();
                            if r.read(&mut [0]).is_err() {
                                meter.check()?;
                            }
                        }
                    }
                    Piece::Failed(i, why) => f(i, Err(why))?,
                    Piece::Data(_) | Piece::End => {}
                }
            }
            Ok(())
        })();
        // Nothing more is read: a decoder that is still writing ends with an error.
        cancel.cancel();
        drop(from);
        match decoder.join() {
            Ok(decoded) => result.and(decoded),
            Err(panic) => std::panic::resume_unwind(panic),
        }
    })
}

/// Decodes the entries of `take`, up to `last`, into the channel. An entry that cannot be read is
/// said there, and the next ones go on; the error is one that ends the archive.
fn decode(
    set: &[Archive],
    members: &[ArchiveMember],
    take: &[bool],
    last: usize,
    password: Option<&str>,
    to: SyncSender<Piece>,
    cancel: &rars::ReadCancellation,
) -> Result<(), Error> {
    let current: Current = Arc::default();
    let order = Mutex::new(Order { members, at: 0 });
    let find = |name: &[u8]| order.lock().ok().and_then(|mut o| o.find(name));
    let gone = || rars::Error::from(io::Error::from(io::ErrorKind::BrokenPipe));
    let start = |i: usize| -> rars::Result<Box<dyn Write>> {
        if let Ok(mut c) = current.lock() {
            *c = Some(i);
        }
        to.send(Piece::Start(i)).map_err(|_| gone())?;
        Ok(Box::new(Out { to: to.clone(), current: current.clone() }))
    };
    let failed = |m: &ArchiveMember, e: &rars::Error| {
        // The entry being written, or one that failed before it was asked for.
        let i = current.lock().ok().and_then(|mut c| c.take()).or_else(|| find(&m.meta.name));
        if let Some(i) = i.filter(|&i| take[i]) {
            to.send(Piece::Failed(i, e.clone().into())).map_err(|_| gone())?;
        }
        Ok(rars::ExtractionErrorAction::Continue)
    };
    let options = ArchiveReadOptions::with_optional_password(password.map(str::as_bytes))
        .with_cancellation(cancel)
        .with_max_rar50_dictionary_bytes(DICTIONARY);
    let mut over = false;
    let result = if set.len() == 1 && !set[0].has_solid_flag() && !members.iter().any(|m| m.is_solid()) {
        // The entries stand alone: those not wanted are not even read.
        let choose = |m: &ArchiveMember| match find(&m.meta.name) {
            Some(i) if take[i] => Ok(ExtractionDecision::Extract(start(i)?)),
            Some(i) if i > last => Ok(ExtractionDecision::Stop),
            None => Ok(ExtractionDecision::Stop),
            _ => Ok(ExtractionDecision::Skip),
        };
        set[0].extract_with_control_and_errors(options, choose, failed).map(|_| ())
    } else {
        rars::extract_volumes_to_with_options(set, options.with_member_error_handler(&failed), |m| match find(&m.name) {
            Some(i) if take[i] => start(i),
            Some(i) if i < last => Ok(Box::new(io::sink())),
            _ => {
                over = true;
                Err(rars::Error::Cancelled)
            }
        })
    };
    match result {
        Err(e) if !over => {
            // The entry it broke in is not said twice.
            let i = current.lock().ok().and_then(|mut c| c.take());
            let e = Error::from(e);
            match i {
                Some(i) if i == last => to.send(Piece::Failed(i, e)).map_or(Err(Error::Stopped), |()| Ok(())),
                _ => Err(e),
            }
        }
        _ => Ok(()),
    }
}
