//! Formats read with `unarc-rs`: cab, lzh, arj, arc, zoo and ace. It decodes each file whole in
//! memory, checks it, and then it is handed over. Sets of several files: `sets`.

use super::{input, sets, sevenz::windows_attributes, Container, Contents, Entry, Error, Format, Kind, Listing, Meter};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use unarc_rs::date_time::DosDateTime;
use unarc_rs::{ace, arc, arj, cab, lha, zoo, ArchiveError};

/// Larger files are refused: they would have to fit in memory.
const LARGEST: u64 = 2 << 30;

impl From<ArchiveError> for Error {
    fn from(e: ArchiveError) -> Error {
        match e {
            ArchiveError::Io(e) => e.into(),
            ArchiveError::PasswordRequired { .. } | ArchiveError::EncryptionRequired { .. } | ArchiveError::InvalidPassword { .. } => {
                Error::Password
            }
            ArchiveError::UnsupportedMethod { method, .. } => Error::Unsupported(method),
            ArchiveError::UnsupportedFormat(m) => Error::Unsupported(m),
            // Archives in several files are read only one by one.
            e if e.to_string().contains("volume") => Error::Unsupported("several volumes".into()),
            e => Error::Corrupt(e.to_string()),
        }
    }
}

/// A DOS date (local time) in seconds since 1970.
fn secs(t: DosDateTime) -> i64 {
    if u32::from(t) >> 16 == 0 {
        return 0;
    }
    rt_scan::format::day_start(t.year() as i32, t.month() as u32, t.day() as u32)
        .map_or(0, |d| d + t.hour() as i64 * 3600 + t.minute() as i64 * 60 + t.second() as i64)
}

fn clean_path(name: &str) -> String {
    name.replace('\\', "/").trim_start_matches("./").trim_matches('/').to_string()
}

fn entry(name: &str, dir: bool, size: u64, packed: Option<u64>, time: DosDateTime, method: String) -> Entry {
    Entry {
        path: clean_path(name),
        kind: if dir { Kind::Dir } else { Kind::File },
        size: Some(size),
        packed,
        mtime: secs(time),
        method,
        ..Entry::default()
    }
}

fn of_cab(h: &cab::header::CabFileHeader) -> Entry {
    // The compressed size is that of the whole folder.
    let e = entry(&h.name, false, h.original_size as u64, None, h.date_time, h.compression_method.to_string());
    Entry { attrs: windows_attributes(h.attributes as u32 & 0x27), ..e }
}

fn of_lzh(h: &lha::lha_archive::LhaFileHeader) -> Entry {
    let method = if h.is_directory { String::new() } else { h.compression_method.to_uppercase() };
    let time = h.date_time.unwrap_or(DosDateTime::new(0));
    entry(&h.name, h.is_directory, h.original_size, Some(h.compressed_size), time, method)
}

fn of_arj(h: &arj::local_file_header::LocalFileHeader) -> Entry {
    use arj::local_file_header::{CompressionMethod as M, FileType as T};
    let method = match h.compression_method {
        M::Stored => "Store".into(),
        M::CompressedMost => "m1".into(),
        M::Compressed => "m2".into(),
        M::CompressedFaster => "m3".into(),
        M::CompressedFastest => "m4".into(),
        m => format!("{m:?}"),
    };
    let dir = h.file_type == T::Directory;
    let e = entry(&h.name, dir, h.original_size as u64, Some(h.compressed_size as u64), h.date_time_modified, method);
    Entry {
        kind: if matches!(h.file_type, T::Binary | T::Text7Bit | T::Directory) { e.kind } else { Kind::Other },
        crc: (!dir).then_some(h.original_crc32),
        encrypted: h.is_garbled(),
        comment: h.comment.clone(),
        ..e
    }
}

fn of_arc(h: &arc::local_file_header::LocalFileHeader) -> Entry {
    use arc::local_file_header::CompressionMethod as M;
    let method = match h.compression_method {
        M::Unpacked(_) => "Store".into(),
        M::RLE90 => "Packed".into(),
        M::Crunched(_) => "Crunched".into(),
        m => format!("{m:?}"),
    };
    entry(&h.name, false, h.original_size as u64, Some(h.compressed_size as u64), h.date_time, method)
}

fn of_zoo(h: &zoo::dirent::DirectoryEntry) -> Entry {
    use zoo::dirent::CompressionMethod as M;
    let method = match h.compression_method {
        M::Stored => "Store".into(),
        M::Compressed => "LZW".into(),
        M::CompressedLh5 => "LH5".into(),
        M::Unknown(n) => format!("Method {n}"),
    };
    let e = entry(&h.name, false, h.org_size as u64, Some(h.size_now as u64), h.date_time, method);
    // Kept in the archive until it is packed again, but no longer one of its files.
    Entry { kind: if h.deleted { Kind::Other } else { Kind::File }, ..e }
}

fn of_ace(h: &ace::FileHeader) -> Entry {
    let dir = h.is_directory();
    let e = entry(&h.filename, dir, h.original_size, Some(h.packed_size), h.datetime, h.compression_type.to_string());
    Entry {
        crc: (!dir).then_some(!h.crc32),
        encrypted: h.is_encrypted(),
        attrs: windows_attributes(h.attributes),
        comment: String::from_utf8_lossy(&h.comment).trim_end_matches('\0').to_string(),
        ..e
    }
}

/// Goes through an archive: `see` is given each entry and says whether its contents are wanted,
/// `take` gets them.
macro_rules! walk {
    ($archive:expr, $of:path, $solid:expr, $meter:expr, $see:expr, $take:expr) => {{
        let mut a = $archive;
        let solid: bool = $solid(&a);
        let mut i = 0;
        loop {
            $meter.check()?;
            let h = match a.get_next_entry() {
                Ok(Some(h)) => h,
                Ok(None) => break,
                // Many archives lack the mark of the end.
                Err(ArchiveError::Io(e)) if e.kind() == ErrorKind::UnexpectedEof && i > 0 => break,
                Err(e) => return Err(e.into()),
            };
            let e = $of(&h);
            let file = e.kind == Kind::File;
            let large = e.size.is_some_and(|s| s > LARGEST) || e.packed.is_some_and(|s| s > LARGEST);
            match $see(i, e) {
                See::Stop => break,
                See::Read if large => {
                    $take(i, Err(Error::Unsupported("larger than 2 GB".into())))?;
                    a.skip(&h)?;
                }
                See::Read => match a.read(&h) {
                    Ok(data) => $take(i, Ok(&mut &data[..]))?,
                    Err(e) => $take(i, Err(e.into()))?,
                },
                // The files of a solid archive need the ones before them.
                See::Pass if solid && file && !large => {
                    let _ = a.read(&h);
                }
                See::Pass | See::List => a.skip(&h)?,
            }
            i += 1;
        }
    }};
}

enum See {
    Read,
    /// Not wanted.
    Pass,
    /// Only its name and the like: nothing is decoded, not even in a solid archive.
    List,
    Stop,
}

type Seen<'a> = &'a mut dyn FnMut(usize, Entry) -> See;
type Taken<'a> = &'a mut dyn FnMut(usize, Contents) -> Result<(), Error>;

const FIRST_MISSING: &str = "the first volume is missing";

/// Hands over a file, read, or why it could not be.
fn give(i: usize, data: Result<Vec<u8>, ArchiveError>, rest: &sets::Rest, meter: &Meter, take: Taken) -> Result<(), Error> {
    let (data, e) = match data {
        Ok(d) => (d, None),
        Err(e) => (Vec::new(), Some(e.into())),
    };
    match rest.done(meter, e) {
        Some(e) => take(i, Err(e)),
        None => take(i, Ok(&mut &data[..])),
    }
}

fn too_large(e: &Entry) -> bool {
    e.size.is_some_and(|s| s > LARGEST) || e.packed.is_some_and(|s| s > LARGEST)
}

/// An arj, in one file or several: each volume is an archive, whose first file may go on from the one before.
fn go_arj(set: &[PathBuf], meter: &Meter, see: Seen, take: Taken) -> Result<(), Error> {
    let rest = sets::Rest::new(set);
    let mut i = 0;
    for (n, path) in set.iter().enumerate() {
        let mut a = arj::arj_archive::ArjArchive::new(input(path, meter)?)?;
        a.set_volume_provider(rest.clone());
        if let Some(p) = meter.password() {
            a.set_password(&p);
        }
        loop {
            meter.check()?;
            let h = match a.get_next_entry() {
                Ok(Some(h)) => h,
                Ok(None) => break,
                Err(ArchiveError::Io(e)) if e.kind() == ErrorKind::UnexpectedEof && i > 0 => break,
                Err(e) => return Err(e.into()),
            };
            if h.is_ext_file() {
                if n == 0 {
                    return Err(Error::Corrupt(FIRST_MISSING.into()));
                }
                a.skip(&h)?;
                continue;
            }
            let mut e = of_arj(&h);
            if h.is_volume() {
                // Each part has its own checksum, and says its own size.
                e.crc = None;
                let whole = h.original_size_even_for_volumes as u64;
                e.size = Some(whole.max(h.original_size as u64));
                e.packed = None;
            }
            let large = too_large(&e);
            match see(i, e) {
                See::Stop => return Ok(()),
                See::Read if large => {
                    take(i, Err(Error::Unsupported("larger than 2 GB".into())))?;
                    a.skip(&h)?;
                }
                See::Read => {
                    rest.next.store(n + 1, Ordering::Relaxed);
                    give(i, a.read(&h), &rest, meter, take)?;
                }
                See::Pass | See::List => a.skip(&h)?,
            }
            i += 1;
        }
    }
    Ok(())
}

/// An ace, in one file or several, read as one: a solid one goes on from volume to volume.
fn go_ace(set: &[PathBuf], meter: &Meter, see: Seen, take: Taken) -> Result<(), Error> {
    let rest = sets::Rest::new(set);
    let (r, starts) = sets::ace(set, meter)?;
    let mut a = ace::AceArchive::new(r)?;
    a.set_volume_provider(rest.clone());
    if let Some(p) = meter.password() {
        a.set_password(p);
    }
    let solid = a.is_solid();
    let mut i = 0;
    while let Some(h) = a.get_next_entry()? {
        meter.check()?;
        if h.is_continued_from_prev() {
            if i == 0 {
                return Err(Error::Corrupt(FIRST_MISSING.into()));
            }
            a.skip(&h)?;
            continue;
        }
        let mut e = of_ace(&h);
        if h.is_continued_to_next() {
            (e.crc, e.packed) = (None, None);
        }
        let (file, large) = (e.kind == Kind::File, too_large(&e));
        rest.next.store(starts.partition_point(|s| *s < h.data_offset).max(1), Ordering::Relaxed);
        match see(i, e) {
            See::Stop => break,
            See::Read if large => {
                take(i, Err(Error::Unsupported("larger than 2 GB".into())))?;
                a.skip(&h)?;
            }
            See::Read => {
                give(i, a.read(&h), &rest, meter, take)?;
                a.skip(&h)?;
            }
            // The files of a solid archive need the ones before them.
            See::Pass if solid && file && !large => {
                let _ = a.read(&h);
                a.skip(&h)?;
            }
            See::Pass | See::List => a.skip(&h)?,
        }
        i += 1;
    }
    Ok(())
}
fn go(
    path: &Path,
    format: Container,
    meter: &Meter,
    see: &mut dyn FnMut(usize, Entry) -> See,
    take: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let set = sets::volumes(path);
    match format {
        Container::Arj => return go_arj(&set, meter, see, take),
        Container::Ace => return go_ace(&set, meter, see, take),
        Container::Cab if set.len() > 1 => {
            let r = sets::cab(&set, meter)?;
            walk!(cab::cab_archive::CabArchive::new(r)?, of_cab, |_: &_| false, meter, see, take);
            return Ok(());
        }
        _ => {}
    }
    let r = input(path, meter)?;
    match format {
        Container::Cab => walk!(cab::cab_archive::CabArchive::new(r)?, of_cab, |_: &_| false, meter, see, take),
        Container::Lzh => walk!(lha::lha_archive::LhaArchive::new(r)?, of_lzh, |_: &_| false, meter, see, take),
        Container::Arc => walk!(arc::arc_archive::ArcArchive::new(r)?, of_arc, |_: &_| false, meter, see, take),
        Container::Zoo => walk!(zoo::zoo_archive::ZooArchive::new(r)?, of_zoo, |_: &_| false, meter, see, take),
        _ => return Err(Error::Unknown),
    }
    Ok(())
}

pub fn list(path: &Path, format: Container, meter: &Meter) -> Result<Listing, Error> {
    let mut entries = Vec::new();
    let mut see = |_, e| {
        entries.push(e);
        See::List
    };
    go(path, format, meter, &mut see, &mut |_, _| Ok(()))?;
    let file_size = sets::size(&sets::volumes(path));
    Ok(Listing { format: Format { container: format, codec: None }, entries, file_size, comment: String::new() })
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let Some(last) = (0..listing.entries.len()).rev().find(|&i| wanted(i)) else { return Ok(()) };
    let mut see = |i: usize, _: Entry| match i {
        i if i > last => See::Stop,
        i if wanted(i) => See::Read,
        _ => See::Pass,
    };
    go(path, listing.format.container, meter, &mut see, f)
}
