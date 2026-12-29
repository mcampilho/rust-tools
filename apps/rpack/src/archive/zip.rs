//! Zip archives (`zip` crate): stored, deflate, deflate64, bzip2, lzma, xz,
//! zstd and PPMd, zip64. The entries are read in the order of the central
//! directory, each from its own place in the file.

use super::{input, Contents, Entry, Error, Format, Kind, Listing, Meter};
use std::path::Path;
use zip::extra_fields::ExtraField;
use zip::result::ZipError;

impl From<ZipError> for Error {
    fn from(e: ZipError) -> Error {
        match e {
            ZipError::Io(e) => e.into(),
            ZipError::InvalidPassword => Error::Password,
            ZipError::UnsupportedArchive(m) if m.to_lowercase().contains("password") => Error::Password,
            ZipError::UnsupportedArchive(m) => Error::Unsupported(m.to_string()),
            ZipError::CompressionMethodNotSupported(m) => Error::Unsupported(method_name(m)),
            e => Error::Corrupt(e.to_string()),
        }
    }
}

/// The method's number in the zip format (the crate names only those it reads).
#[allow(deprecated)]
fn code(m: zip::CompressionMethod) -> u16 {
    m.to_u16()
}

/// The method as shown, by its number in the zip format.
fn method_name(code: u16) -> String {
    match code {
        0 => "Store".into(),
        1 => "Shrink".into(),
        2..=5 => "Reduce".into(),
        6 => "Implode".into(),
        8 => "Deflate".into(),
        9 => "Deflate64".into(),
        12 => "BZip2".into(),
        14 => "LZMA".into(),
        20 | 93 => "ZSTD".into(),
        95 => "XZ".into(),
        96 => "JPEG".into(),
        97 => "WavPack".into(),
        98 => "PPMd".into(),
        99 => "AES".into(),
        n => format!("Method {n}"),
    }
}
/// A DOS date and time (local time) in seconds since 1970 (UTC).
fn dos_time(t: zip::DateTime) -> i64 {
    if !t.is_valid() || t.year() < 1981 {
        return 0;
    }
    let day = rt_scan::format::day_start(t.year() as i32, t.month() as u32, t.day() as u32).unwrap_or(0);
    day + t.hour() as i64 * 3600 + t.minute() as i64 * 60 + t.second() as i64
}

/// Archives with more entries than this do not show the created and accessed times.
const EXTRA_LIMIT: usize = 5000;

/// A Windows file time (100 ns since 1601) in seconds since 1970; `None` for 0 (not set).
fn filetime(t: u64) -> Option<i64> {
    (t > 0).then(|| (t / 10_000_000) as i64 - 11_644_473_600)
}

/// What 7-Zip shows as the characteristics of a zip entry: the system that made it, and `Encrypt`.
fn characteristics(system: zip::System, encrypted: bool) -> String {
    let host = match system {
        zip::System::Dos => "FAT",
        zip::System::Unix => "Unix",
        zip::System::WindowsNTFS => "NTFS",
        zip::System::Macintosh | zip::System::OsDarwin => "Mac OS",
        _ => "",
    };
    [host, if encrypted { "Encrypt" } else { "" }].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ")
}

/// Names from old zips are in the system's code page; `zip` reads them as
/// CP437 unless they are marked UTF-8, and backslashes are folders too.
fn clean_path(name: &str) -> String {
    name.replace('\\', "/").trim_start_matches("./").trim_matches('/').to_string()
}

/// The letters of the DOS code page 850, from 128 on.
const CP850: &str =
    "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";

/// A password as bytes: UTF-8, and, for one with other than plain ASCII, as older programs in Windows
/// write it.
fn in_bytes(password: &str) -> Vec<Vec<u8>> {
    let mut ways = vec![password.as_bytes().to_vec()];
    if !password.is_ascii() {
        let dos = |c: char| if c.is_ascii() { Some(c as u8) } else { CP850.chars().position(|d| d == c).map(|i| i as u8 + 128) };
        ways.extend(password.chars().map(dos).collect::<Option<Vec<u8>>>());
        ways.extend(password.chars().map(|c| u8::try_from(c).ok()).collect::<Option<Vec<u8>>>());
    }
    ways
}

pub fn list(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let mut zip = zip::ZipArchive::new(input(path, meter)?)?;
    let mut entries = Vec::with_capacity(zip.len());
    for i in 0..zip.len() {
        meter.check()?;
        let e = zip.by_index_data(i)?;
        let raw = e.name().map(|n| n.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(e.name_raw()).into_owned());
        let kind = if e.is_dir() {
            Kind::Dir
        } else if e.is_symlink() {
            Kind::Link
        } else {
            Kind::File
        };
        entries.push(Entry {
            path: clean_path(&raw),
            kind,
            size: Some(e.size()),
            packed: Some(e.compressed_size()),
            mtime: e.last_modified().map_or(0, dos_time),
            method: method_name(code(e.compression())),
            encrypted: e.encrypted(),
            crc: (kind == Kind::File).then(|| e.crc32()),
            mode: e.unix_mode(),
            attrs: characteristics(e.system(), e.encrypted()),
            comment: e.comment().to_string(),
            ..Entry::default()
        });
    }
    // Created and accessed times live in the extra fields, which `by_index_data` does not give:
    // reading them costs a seek per entry, so only for archives that are not huge.
    if entries.len() <= EXTRA_LIMIT {
        for (i, entry) in entries.iter_mut().enumerate() {
            meter.check()?;
            let Ok(f) = zip.by_index_raw(i) else { continue };
            for x in f.extra_data_fields() {
                match x {
                    ExtraField::ExtendedTimestamp(t) => {
                        entry.ctime = t.cr_time().map_or(entry.ctime, i64::from);
                        entry.atime = t.ac_time().map_or(entry.atime, i64::from);
                    }
                    // NTFS times: 100 ns steps since 1601.
                    ExtraField::Ntfs(n) => {
                        entry.ctime = filetime(n.ctime()).unwrap_or(entry.ctime);
                        entry.atime = filetime(n.atime()).unwrap_or(entry.atime);
                    }
                    _ => {}
                }
            }
        }
    }
    let comment = String::from_utf8_lossy(zip.comment()).trim().to_string();
    Ok(Listing { format: Format { container: super::Container::Zip, codec: None }, entries, file_size: 0, comment })
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut zip = zip::ZipArchive::new(input(path, meter)?)?;
    let count = zip.len();
    let password = meter.password();
    for (i, entry) in listing.entries.iter().enumerate().take(count) {
        if !wanted(i) {
            continue;
        }
        meter.check()?;
        let file = match &password {
            Some(p) if entry.encrypted => {
                // Which bytes a letter with an accent is depends on the program that made it.
                let ways = in_bytes(p);
                let mut right = |w: &&Vec<u8>| !matches!(zip.by_index_decrypt(i, w), Err(ZipError::InvalidPassword));
                let way = if ways.len() == 1 { 0 } else { ways.iter().position(|w| right(&w)).unwrap_or(0) };
                zip.by_index_decrypt(i, &ways[way])
            }
            None if entry.encrypted => {
                f(i, Err(Error::Password))?;
                continue;
            }
            _ => zip.by_index(i),
        };
        match file {
            Ok(mut file) => f(i, Ok(&mut file))?,
            Err(e) => {
                let e = Error::from(e);
                if e == Error::Stopped {
                    return Err(e);
                }
                f(i, Err(e))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn passwords_in_bytes() {
        assert_eq!(super::CP850.chars().count(), 128);
        assert_eq!(super::in_bytes("ab"), [b"ab".to_vec()]);
        assert_eq!(super::in_bytes("pão"), ["pão".as_bytes().to_vec(), b"p\xC6o".to_vec(), b"p\xE3o".to_vec()]);
        assert_eq!(super::in_bytes("✓").len(), 1);
    }
}
