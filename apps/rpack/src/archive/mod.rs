//! What is inside an archive, read the same way whatever its format.
//!
//! - [`open`] finds the format by the first bytes (`detect`) and lists the
//!   entries ([`Listing`]).
//! - [`each`] reads the contents of the entries asked for, in the archive's
//!   order: extracting and testing (`crate::extract`) share it.
//!
//! Formats: zip (`zip`), 7z (`sevenz`), rar (`rar`), tar (`tar`); cab, lzh, arj, arc, zoo and ace (`old`);
//! cpio, rpm and ar or deb (`unix`); disc images (`disc`) and Windows images (`wim`); and files
//! compressed whole (`codec`), alone or around a tar or a cpio.
//! Work runs on a background thread; a [`Meter`] tells the window how far it
//! got and carries the request to stop.

pub(crate) mod aes7z;
pub mod codec;
pub mod detect;
mod disc;
mod dmg;
mod huffman0;
mod lizard;
mod lzms;
mod old;
mod rar;
mod sets;
mod sevenz;
mod streams;
mod tar;
mod unix;
mod wim;
mod xpress;
mod zip;
mod zpaq;
mod zpaql;

pub use codec::Codec;

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

/// How the entries are kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    Zip,
    SevenZ,
    Rar,
    Tar,
    Cab,
    Lzh,
    Arj,
    Arc,
    Zoo,
    Ace,
    Cpio,
    Rpm,
    /// Static libraries and `.deb` packages.
    Ar,
    Iso,
    Udf,
    Wim,
    Zpaq,
    Dmg,
    /// One file compressed whole (`notes.txt.gz`).
    Single,
}

/// The extensions of the archives (not those of the files compressed whole: `Codec::extensions`).
/// Some are zips with another name.
pub const EXTENSIONS: [&str; 39] = [
    "zip", "7z", "rar", "tar", "jar", "war", "ear", "aar", "apk", "xpi", "nupkg", "epub", "cbz", "cbr", "cb7", "s7z", "cab", "lzh", "lha",
    "arj", "arc", "zoo", "ace", "cpio", "rpm", "deb", "ar", "iso", "udf", "wim", "swm", "esd", "cbt", "ova", "gem", "crate", "whl", "zpaq",
    "dmg",
];

/// An archive's format: its container, and the compression around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub container: Container,
    pub codec: Option<Codec>,
}

impl Format {
    /// As shown: `ZIP`, `TAR`, `TAR + XZ`, `GZIP`.
    pub fn label(&self) -> String {
        let name = match self.container {
            Container::Zip => "ZIP",
            Container::SevenZ => "7Z",
            Container::Rar => "RAR",
            Container::Tar => "TAR",
            Container::Cab => "CAB",
            Container::Lzh => "LZH",
            Container::Arj => "ARJ",
            Container::Arc => "ARC",
            Container::Zoo => "ZOO",
            Container::Ace => "ACE",
            Container::Cpio => "CPIO",
            Container::Rpm => "RPM",
            Container::Ar => "AR",
            Container::Iso => "ISO",
            Container::Udf => "UDF",
            Container::Wim => "WIM",
            Container::Zpaq => "ZPAQ",
            Container::Dmg => "DMG",
            Container::Single => return self.codec.map_or("", |c| c.label()).into(),
        };
        match self.codec {
            Some(c) => format!("{name} + {}", c.label()),
            None => name.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    File,
    Dir,
    /// A symbolic or hard link: not extracted.
    Link,
    /// A device, a pipe...: listed, never extracted.
    Other,
}

/// One entry of an archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// The path as stored, with `/` between the names and no `/` at the
    /// start or the end.
    pub path: String,
    pub kind: Kind,
    /// Unknown for some compressed files (bzip2, brotli).
    pub size: Option<u64>,
    /// The size inside the archive; unknown for the entries of a compressed
    /// tar, which is compressed as a whole.
    pub packed: Option<u64>,
    /// Seconds since 1970 (UTC); 0 when unknown.
    pub mtime: i64,
    /// The compression method, as shown (`Deflate`, `LZMA`, `Store`).
    pub method: String,
    pub encrypted: bool,
    pub crc: Option<u32>,
    /// Unix permissions, when the archive keeps them.
    pub mode: Option<u32>,
    /// Where a link points.
    pub link: Option<String>,
    /// The link is a hard link, not a symbolic one.
    pub hard_link: bool,
    /// When it was created and last read (seconds since 1970; 0 when the format does not keep them).
    pub ctime: i64,
    pub atime: i64,
    /// Owner and group, by name and by number, where the format keeps them (tar).
    pub user: String,
    pub group: String,
    pub uid: Option<u64>,
    pub gid: Option<u64>,
    /// What the format says about the entry besides the rest, as 7-Zip's Characteristics: the host
    /// system, the Windows attributes, Encrypt...
    pub attrs: String,
    /// The entry's own comment (zip).
    pub comment: String,
    /// Devices (tar).
    pub dev_major: Option<u32>,
    pub dev_minor: Option<u32>,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == Kind::Dir
    }

    /// What an error reading it means: noise in an encrypted entry is the wrong key's.
    pub fn why(&self, e: Error) -> Error {
        match e {
            Error::Corrupt(_) if self.encrypted => Error::WrongPassword,
            e => e,
        }
    }

    /// The last name of the path.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// What an archive holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub format: Format,
    pub entries: Vec<Entry>,
    /// The size of the archive file.
    pub file_size: u64,
    pub comment: String,
}

impl Listing {
    /// Total size of the files, as far as known.
    pub fn size(&self) -> u64 {
        self.entries.iter().filter_map(|e| e.size).sum()
    }

    pub fn files(&self) -> usize {
        self.entries.iter().filter(|e| e.kind == Kind::File).count()
    }
}

/// Why an archive could not be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The system's reason (the file is gone, in use, no rights...).
    Io(String),
    /// Not an archive that rpack knows.
    Unknown,
    /// Damaged or cut short: what was found wrong.
    Corrupt(String),
    /// A method or a feature rpack does not read.
    Unsupported(String),
    /// Encrypted: needs a password.
    Password,
    /// Encrypted, and the password given does not open it.
    WrongPassword,
    /// Stopped by the user.
    Stopped,
}

/// The error a metered reader returns when the user stops. Not
/// `Interrupted`, which readers retry.
#[derive(Debug)]
struct Stop;

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(STOPPED)
    }
}

impl std::error::Error for Stop {}

const STOPPED: &str = "rpack: stopped";

/// Whether `e` is the error of a reader that the user stopped.
pub(crate) fn is_stop(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|i| i.is::<Stop>()) || e.to_string().contains(STOPPED)
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        if is_stop(&e) {
            return Error::Stopped;
        }
        // The decoders report damaged data in their own words; an archive cut
        // short ends in the middle of something.
        match e.kind() {
            io::ErrorKind::InvalidData | io::ErrorKind::InvalidInput | io::ErrorKind::UnexpectedEof | io::ErrorKind::Other => {
                Error::Corrupt(e.to_string())
            }
            _ => Error::Io(e.to_string()),
        }
    }
}

/// How far the work on an archive got, read by the window while it runs,
/// and the request to stop.
#[derive(Debug, Default)]
pub struct Meter {
    pub cancel: AtomicBool,
    /// Bytes of the archive file read.
    pub read: AtomicU64,
    /// Bytes of contents written (or checked).
    pub done: AtomicU64,
    /// Entries done.
    pub entries: AtomicU64,
    /// What `done` goes up to, when the work learns it as it goes (0: unknown).
    pub total: AtomicU64,
    /// The entry being read.
    pub current: Mutex<String>,
    /// The password for what is encrypted.
    password: Mutex<Option<String>>,
}

impl Meter {
    /// A meter for work that has a password.
    pub fn with_password(password: Option<String>) -> Meter {
        Meter { password: Mutex::new(password), ..Meter::default() }
    }

    pub fn password(&self) -> Option<String> {
        self.password.lock().ok().and_then(|p| p.clone())
    }

    /// What an error means when a password was given: that it is not the right one.
    fn locked(&self, e: Error) -> Error {
        match e {
            Error::Password if self.password().is_some() => Error::WrongPassword,
            e => e,
        }
    }

    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// An error for the readers to return when the user stopped.
    pub fn check(&self) -> io::Result<()> {
        if self.stopped() {
            Err(io::Error::other(Stop))
        } else {
            Ok(())
        }
    }

    pub fn set_current(&self, s: &str) {
        if let Ok(mut c) = self.current.lock() {
            c.clear();
            c.push_str(s);
        }
    }

    pub fn current(&self) -> String {
        self.current.lock().map(|c| c.clone()).unwrap_or_default()
    }
}

/// Reads the archive file, counting into the meter and stopping when asked.
pub(crate) struct Metered<'m, R> {
    inner: R,
    meter: &'m Meter,
}

impl<'m, R> Metered<'m, R> {
    pub fn new(inner: R, meter: &'m Meter) -> Self {
        Metered { inner, meter }
    }
}

impl<R: Read> Read for Metered<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.meter.check()?;
        let n = self.inner.read(buf)?;
        self.meter.read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl<R: io::BufRead> io::BufRead for Metered<'_, R> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        self.meter.check()?;
        self.inner.fill_buf()
    }

    fn consume(&mut self, n: usize) {
        self.meter.read.fetch_add(n as u64, Ordering::Relaxed);
        self.inner.consume(n);
    }
}

impl<R: Seek> Seek for Metered<'_, R> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// Reads up to `buf.len()` bytes: fewer only at the end.
pub(crate) fn read_up_to(r: &mut dyn Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted && !is_stop(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// The archive file, buffered and metered.
pub(crate) fn input<'m>(path: &Path, meter: &'m Meter) -> io::Result<Metered<'m, BufReader<File>>> {
    Ok(Metered::new(BufReader::with_capacity(256 << 10, File::open(path)?), meter))
}

/// `paths` with one volume of each set: any of them opens all of it.
pub fn one_per_set(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out = Vec::new();
    for p in paths {
        if seen.contains(p) {
            continue;
        }
        seen.extend(rar::volumes(p));
        seen.extend(sets::volumes(p));
        out.push(p.clone());
    }
    out
}

/// Whether a file on disk is an archive, by its first bytes, without opening it.
pub fn is_archive(path: &Path) -> bool {
    let mut head = [0u8; 1024];
    let Ok(mut f) = File::open(path) else { return false };
    let n = read_up_to(&mut f, &mut head).unwrap_or(0);
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    detect::sniff(&head[..n], &name).is_some()
        || (crate::app::looks_like_archive(&name) && (head.starts_with(b"PK") || disc::is_disc(&mut f)))
        || dmg::is_marked(&mut f)
        || (crate::app::looks_like_archive(&name) && dmg::is_disc(path))
}

/// Lists what the archive at `path` holds.
pub fn open(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    // Whatever a decoder made of the stop, it is a stop.
    open_inner(path, meter).map_err(|e| match e {
        _ if meter.stopped() => Error::Stopped,
        // The names are encrypted too: the wrong key makes noise of them.
        Error::Corrupt(_) if meter.password().is_some() => Error::WrongPassword,
        e => meter.locked(e),
    })
}

fn open_inner(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let mut f = File::open(path)?;
    let file_size = f.metadata()?.len();
    let mut head = [0u8; 1024];
    let n = read_up_to(&mut f, &mut head)?;
    let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut listing = match detect::sniff(&head[..n], &name) {
        // Its first bytes are those of whatever its first chunk holds.
        _ if dmg::is_marked(&mut f) => dmg::list(path, meter)?,
        Some(detect::Found::Zip) => zip::list(path, meter)?,
        Some(detect::Found::SevenZ) => sevenz::list(path, meter)?,
        Some(detect::Found::Rar) => rar::list(path, meter)?,
        Some(detect::Found::Tar) => tar::list(path, None, meter)?,
        Some(detect::Found::Old(c)) => old::list(path, c, meter)?,
        Some(detect::Found::Cpio) => unix::list_cpio(path, false, None, meter)?,
        Some(detect::Found::Rpm) => unix::list_cpio(path, true, None, meter)?,
        Some(detect::Found::Ar) => unix::list_ar(path, meter)?,
        Some(detect::Found::Wim) => wim::list(path, meter)?,
        Some(detect::Found::Zpaq) => zpaq::list(path, meter)?,
        Some(detect::Found::Codec(c)) => {
            // A tar or a cpio inside, or one file.
            let mut d = codec::decoder(c, BufReader::new(File::open(path)?))?;
            let mut inner = [0u8; 512];
            let k = read_up_to(&mut d, &mut inner).unwrap_or(0);
            drop(d);
            if detect::is_tar(&inner[..k]) {
                tar::list(path, Some(c), meter)?
            } else if unix::is_cpio(&inner[..k]) {
                unix::list_cpio(path, false, Some(c), meter)?
            } else {
                single(path, c, &mut f, file_size)?
            }
        }
        // Images of discs say what they are after an empty start.
        None if disc::is_disc(&mut BufReader::new(File::open(path)?)) => disc::list(path, meter)?,
        None if dmg::is_disc(path) => dmg::list(path, meter)?,
        // A zip or a rar after a program (a self-extracting one), or nothing known.
        None => {
            let unknown = |e| if matches!(e, Error::Stopped | Error::Io(_) | Error::Password) { e } else { Error::Unknown };
            match zip::list(path, meter).map_err(unknown) {
                Err(Error::Unknown) if detect::is_program(&head[..n]) => rar::list(path, meter).map_err(unknown)?,
                r => r?,
            }
        }
    };
    // A set of volumes already has the size of all of them.
    listing.file_size = listing.file_size.max(file_size);
    Ok(listing)
}

/// A file compressed whole: one entry, named after the archive.
fn single(path: &Path, c: Codec, f: &mut File, file_size: u64) -> Result<Listing, Error> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let entry = Entry {
        path: codec::inner_name(&name, c),
        kind: Kind::File,
        size: codec::size(c, f, file_size),
        packed: Some(file_size),
        mtime: std::fs::metadata(path).ok().and_then(|m| m.modified().ok()).map_or(0, unix_secs),
        method: c.label().to_string(),
        ..Entry::default()
    };
    Ok(Listing { format: Format { container: Container::Single, codec: Some(c) }, entries: vec![entry], file_size, comment: String::new() })
}

pub(crate) fn unix_secs(t: std::time::SystemTime) -> i64 {
    match t.duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

/// What [`each`] hands over for an entry: its contents, or why they cannot
/// be read.
pub type Contents<'a> = Result<&'a mut dyn Read, Error>;

/// Reads the entries for which `wanted` is true (files only), in the
/// archive's order, and hands each to `f` with its index in the listing.
/// An error from `f` stops the reading and is returned (the user stopped, the
/// disk is full); `f` keeps the errors of single entries itself.
pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut f = |i: usize, contents: Contents| f(i, contents.map_err(|e| meter.locked(listing.entries[i].why(e))));
    each_inner(path, listing, wanted, meter, &mut f).map_err(|e| if meter.stopped() { Error::Stopped } else { meter.locked(e) })
}

/// How much of an entry is read to believe the password.
const ENOUGH: u64 = 1 << 20;

/// Whether the password opens the entries for which `wanted` is true, before anything is done with
/// them: `Password` when they need one, `WrongPassword` when it is not this one.
pub fn check_password(path: &Path, listing: &Listing, wanted: &dyn Fn(usize) -> bool, meter: &Meter) -> Result<(), Error> {
    let locked = |i: &usize| listing.entries[*i].kind == Kind::File && listing.entries[*i].encrypted && wanted(*i);
    let mut which = (0..listing.entries.len()).filter(locked);
    let Some(first) = which.next() else { return Ok(()) };
    if meter.password().is_none() {
        return Err(Error::Password);
    }
    // These have to decode a whole file to give its first byte.
    let whole = matches!(listing.format.container, Container::Arj | Container::Zip);
    let one = if whole { which.chain([first]).min_by_key(|&i| listing.entries[i].size).unwrap_or(first) } else { first };
    let try_out = Meter::with_password(meter.password());
    let mut found = Ok(());
    let read = each(path, listing, &|i| i == one, &try_out, &mut |i, contents| {
        found = contents.and_then(|r| {
            meter.check()?;
            io::copy(&mut r.take(ENOUGH), &mut io::sink()).map(|_| ()).map_err(|e| listing.entries[i].why(e.into()))
        });
        // No more than this one.
        Err(Error::Stopped)
    });
    match (found, read) {
        (Err(Error::WrongPassword), _) | (Ok(()), Err(Error::WrongPassword)) => Err(Error::WrongPassword),
        // Any other trouble is told by the work itself.
        _ => meter.check().map_err(Error::from),
    }
}

fn each_inner(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let wanted_file = |i: usize| listing.entries.get(i).is_some_and(|e| e.kind == Kind::File) && wanted(i);
    match listing.format.container {
        Container::Zip => zip::each(path, listing, &wanted_file, meter, f),
        Container::SevenZ => sevenz::each(path, listing, &wanted_file, meter, f),
        Container::Rar => rar::each(path, listing, &wanted_file, meter, f),
        Container::Tar => tar::each(path, listing, &wanted_file, meter, f),
        Container::Cab | Container::Lzh | Container::Arj | Container::Arc | Container::Zoo | Container::Ace => {
            old::each(path, listing, &wanted_file, meter, f)
        }
        Container::Cpio | Container::Rpm => unix::each_cpio(path, listing, &wanted_file, meter, f),
        Container::Ar => unix::each_ar(path, listing, &wanted_file, meter, f),
        Container::Iso | Container::Udf => disc::each(path, listing, &wanted_file, meter, f),
        Container::Wim => wim::each(path, listing, &wanted_file, meter, f),
        Container::Zpaq => zpaq::each(path, listing, &wanted_file, meter, f),
        Container::Dmg => dmg::each(path, listing, &wanted_file, meter, f),
        Container::Single => {
            if !wanted_file(0) {
                return Ok(());
            }
            let c = listing.format.codec.ok_or(Error::Unknown)?;
            let mut d = codec::decoder(c, input(path, meter)?)?;
            f(0, Ok(&mut d))
        }
    }
}

#[cfg(test)]
mod more_tests;
#[cfg(test)]
mod rar_tests;
#[cfg(test)]
pub(crate) mod tests;
