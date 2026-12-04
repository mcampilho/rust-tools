//! Tar archives, plain or compressed whole (`.tar.gz`, `.tar.xz`...). A
//! compressed tar can only be read from the start: listing it reads it all,
//! and extracting part of it reads up to the last entry wanted.

use super::{codec, input, Codec, Contents, Entry, Error, Format, Kind, Listing, Meter};
use std::io::Read;
use std::path::Path;
use tar::EntryType;

fn reader<'m>(path: &Path, c: Option<Codec>, meter: &'m Meter) -> Result<Box<dyn Read + 'm>, Error> {
    let file = input(path, meter)?;
    Ok(match c {
        Some(c) => codec::decoder(c, file)?,
        None => Box::new(file),
    })
}

fn clean_path(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    s.trim_start_matches("./").trim_matches('/').to_string()
}

/// What 7-Zip shows as the characteristics of a tar entry: the type flag, the header's flavour, and
/// that the numbers are in ASCII (`5 GNU ASCII`) or binary (base 256, for the very large).
fn characteristics(h: &tar::Header) -> String {
    let flavour = if h.as_gnu().is_some() {
        "GNU"
    } else if h.as_ustar().is_some() {
        "POSIX"
    } else {
        "V7"
    };
    let flag = h.entry_type().as_byte() as char;
    let binary = h.as_bytes()[124] & 0x80 != 0 || h.as_bytes()[136] & 0x80 != 0;
    format!("{flag} {flavour} {}", if binary { "BINARY" } else { "ASCII" })
}

pub fn list(path: &Path, c: Option<Codec>, meter: &Meter) -> Result<Listing, Error> {
    let mut ar = tar::Archive::new(reader(path, c, meter)?);
    let mut entries = Vec::new();
    for e in ar.entries()? {
        let e = e?;
        let h = e.header();
        let kind = match h.entry_type() {
            EntryType::Regular | EntryType::Continuous | EntryType::GNUSparse => Kind::File,
            EntryType::Directory => Kind::Dir,
            EntryType::Symlink | EntryType::Link => Kind::Link,
            _ => Kind::Other,
        };
        let link = e.link_name_bytes().map(|b| String::from_utf8_lossy(&b).into_owned());
        let path = clean_path(&e.path_bytes());
        // `./` alone: the archive's own root.
        if path.is_empty() && kind == Kind::Dir {
            entries.push(Entry { path, kind: Kind::Other, size: Some(0), ..Entry::default() });
            continue;
        }
        let gnu = h.as_gnu();
        let name = |b: Option<&[u8]>| b.map(|b| String::from_utf8_lossy(b).trim_end_matches('\0').to_string()).unwrap_or_default();
        entries.push(Entry {
            path,
            kind,
            size: Some(if kind == Kind::File { e.size() } else { 0 }),
            packed: if c.is_none() && kind == Kind::File { Some(e.size()) } else { None },
            mtime: h.mtime().map_or(0, |t| t as i64),
            method: c.map_or("Store", |c| c.label()).to_string(),
            mode: h.mode().ok(),
            hard_link: h.entry_type() == EntryType::Link,
            link,
            // Only the GNU header keeps them (a PAX record would, too: not read).
            atime: gnu.and_then(|g| g.atime().ok()).map_or(0, |t| t as i64),
            ctime: gnu.and_then(|g| g.ctime().ok()).map_or(0, |t| t as i64),
            user: name(h.username_bytes()),
            group: name(h.groupname_bytes()),
            uid: h.uid().ok(),
            gid: h.gid().ok(),
            attrs: characteristics(h),
            dev_major: h.device_major().ok().flatten(),
            dev_minor: h.device_minor().ok().flatten(),
            ..Entry::default()
        });
        meter.entries.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    Ok(Listing { format: Format { container: super::Container::Tar, codec: c }, entries, file_size: 0, comment: String::new() })
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let Some(last) = (0..listing.entries.len()).rev().find(|&i| wanted(i)) else { return Ok(()) };
    let mut ar = tar::Archive::new(reader(path, listing.format.codec, meter)?);
    for (i, e) in ar.entries()?.enumerate() {
        let mut e = e?;
        if wanted(i) {
            f(i, Ok(&mut e))?;
        }
        if i >= last {
            break;
        }
    }
    Ok(())
}
