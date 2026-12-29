//! 7z archives (`sevenz-rust2`): LZMA, LZMA2, BZip2, PPMd, Deflate, Zstandard, Brotli, LZ4, the
//! filters, solid blocks. The blocks with LZ5, Lizard and Deflate64, which it does not know, are
//! read here. A solid block is read from its start, so extracting one file
//! of it reads the files before it in the block too.

use super::lizard::{self, Variant};
use super::{input, unix_secs, Contents, Entry, Error, Format, Kind, Listing, Meter};
use sevenz_rust2::{Archive, ArchiveReader, Block, BlockDecoder, EncoderMethod, EntryDecision, Password};
use std::collections::HashMap;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

impl From<sevenz_rust2::Error> for Error {
    fn from(e: sevenz_rust2::Error) -> Error {
        use sevenz_rust2::Error as E;
        match e {
            E::PasswordRequired | E::MaybeBadPassword(_) => Error::Password,
            E::Io(e, _) | E::FileOpen(e, _) => e.into(),
            E::UnsupportedCompressionMethod(m) => Error::Unsupported(m),
            E::Unsupported(m) => Error::Unsupported(m.into_owned()),
            e => Error::Corrupt(e.to_string()),
        }
    }
}

fn clean_path(name: &str) -> String {
    name.replace('\\', "/").trim_start_matches("./").trim_matches('/').to_string()
}

/// The Windows attributes as letters (`R` read-only, `H` hidden, `S` system, `D` folder, `A` archive,
/// `L` link, `C` compressed, `E` encrypted), as 7-Zip writes them.
pub fn windows_attributes(a: u32) -> String {
    [(0x1, 'R'), (0x2, 'H'), (0x4, 'S'), (0x10, 'D'), (0x20, 'A'), (0x400, 'L'), (0x800, 'C'), (0x4000, 'E')]
        .iter()
        .filter(|(bit, _)| a & bit != 0)
        .map(|(_, c)| *c)
        .collect()
}

const LZ5: &[u8] = &[4, 0xF7, 0x11, 5];
const LIZARD: &[u8] = &[4, 0xF7, 0x11, 6];
const DEFLATE64: &[u8] = &[4, 1, 9];
const LZMA: &[u8] = &[3, 1, 1];
const BCJ2: &[u8] = &[3, 3, 1, 0x1B];
const AES: &[u8] = &[6, 0xF1, 7, 1];

/// The password as the library takes it (none: empty).
fn key(meter: &Meter) -> Password {
    meter.password().map_or_else(Password::empty, |p| Password::new(&p))
}

/// Whether a block is read here and not by the library.
fn ours(b: &Block) -> bool {
    b.coders.iter().any(|c| [LZ5, LIZARD, DEFLATE64].contains(&c.encoder_method_id()))
}

/// The methods of a block, as shown.
fn methods(b: &Block) -> String {
    let name = |id: &[u8]| match id {
        LZ5 => "LZ5",
        LIZARD => "LIZARD",
        DEFLATE64 => "DEFLATE64",
        id => EncoderMethod::by_id(id).map_or("?", |m| m.name()),
    };
    b.coders.iter().map(|c| name(c.encoder_method_id())).collect::<Vec<_>>().join(" ")
}

pub fn list(path: &Path, meter: &Meter) -> Result<Listing, Error> {
    let reader = ArchiveReader::new(input(path, meter)?, key(meter))?;
    let archive = reader.archive();
    let mut entries = Vec::with_capacity(archive.files.len());
    let names: Vec<String> = archive.blocks.iter().map(methods).collect();
    for (i, f) in archive.files.iter().enumerate() {
        meter.check()?;
        let block = archive.stream_map.file_block_index.get(i).copied().flatten().filter(|_| f.has_stream);
        let method = block.and_then(|b| names.get(b)).cloned().unwrap_or_default();
        entries.push(Entry {
            path: clean_path(f.name()),
            kind: if f.is_directory() { Kind::Dir } else { Kind::File },
            size: Some(f.size()),
            // The packed size of a file in a solid block is not its own.
            packed: (!archive.is_solid).then_some(f.compressed_size),
            mtime: if f.has_last_modified_date { unix_secs(f.last_modified_date().into()) } else { 0 },
            method,
            encrypted: archive.is_file_encrypted(i),
            crc: f.has_crc.then_some(f.crc as u32),
            // 7-Zip on Unix keeps the mode in the high half of the attributes (flag 0x8000).
            mode: (f.has_windows_attributes && f.windows_attributes & 0x8000 != 0).then_some(f.windows_attributes >> 16),
            ctime: if f.has_creation_date { unix_secs(f.creation_date().into()) } else { 0 },
            atime: if f.has_access_date { unix_secs(f.access_date().into()) } else { 0 },
            attrs: if f.has_windows_attributes { windows_attributes(f.windows_attributes) } else { String::new() },
            ..Entry::default()
        });
    }
    Ok(Listing { format: Format { container: super::Container::SevenZ, codec: None }, entries, file_size: 0, comment: String::new() })
}

pub fn each(
    path: &Path,
    listing: &Listing,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let mut reader = ArchiveReader::new(input(path, meter)?, key(meter))?;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
    reader.set_thread_count(threads);
    if reader.archive().blocks.iter().any(ours) {
        let archive = reader.archive().clone();
        return each_block(&archive, &mut reader.into_inner(), threads, wanted, meter, f);
    }
    // The entries come by name, in the archive's order; the same name twice
    // takes the indexes in turn.
    let mut by_name: HashMap<String, std::collections::VecDeque<usize>> = HashMap::new();
    for (i, e) in listing.entries.iter().enumerate() {
        by_name.entry(e.path.clone()).or_default().push_back(i);
    }
    let left = std::cell::Cell::new((0..listing.entries.len()).filter(|&i| wanted(i)).count());
    let mut failed: Option<Error> = None;
    let result = reader.for_each_entries_with_decision(|entry, r| {
        if left.get() == 0 {
            return Ok(EntryDecision::Stop);
        }
        let Some(i) = by_name.get_mut(&clean_path(entry.name())).and_then(|q| q.pop_front()) else { return Ok(EntryDecision::Continue) };
        if !wanted(i) {
            return Ok(EntryDecision::Continue);
        }
        left.set(left.get() - 1);
        if let Err(e) = f(i, Ok(r)) {
            failed = Some(e);
            return Ok(EntryDecision::Stop);
        }
        Ok(EntryDecision::Continue)
    });
    if let Some(e) = failed {
        return Err(e);
    }
    result.map_err(Error::from)
}

/// The same for an archive with blocks that the library does not know, block by block.
fn each_block(
    archive: &Archive,
    r: &mut (impl Read + Seek),
    threads: u32,
    wanted: &dyn Fn(usize) -> bool,
    meter: &Meter,
    f: &mut dyn FnMut(usize, Contents) -> Result<(), Error>,
) -> Result<(), Error> {
    let of = &archive.stream_map.file_block_index;
    for (i, _) in archive.files.iter().enumerate().filter(|(i, e)| !e.has_stream && wanted(*i)) {
        f(i, Ok(&mut io::empty()))?;
    }
    for (b, block) in archive.blocks.iter().enumerate() {
        meter.check()?;
        let files: Vec<usize> = (0..archive.files.len()).filter(|&i| of.get(i) == Some(&Some(b)) && archive.files[i].has_stream).collect();
        let Some(last) = files.iter().copied().rev().find(|&i| wanted(i)) else { continue };
        if !ours(block) {
            let mut left = files.iter().copied();
            let mut failed = None;
            let password = key(meter);
            let result = BlockDecoder::new(threads, b, archive, &password, r).for_each_entries(&mut |entry, data| {
                if !entry.has_stream {
                    return Ok(true);
                }
                let Some(i) = left.next() else { return Ok(false) };
                if wanted(i) {
                    if let Err(e) = f(i, Ok(data)) {
                        failed = Some(e);
                        return Ok(false);
                    }
                }
                Ok(i < last)
            });
            if let Some(e) = failed {
                return Err(e);
            }
            result?;
            continue;
        }
        let mut data = match decode(archive, b, r, &key(meter)) {
            Ok(d) => d,
            Err(e @ (Error::Io(_) | Error::Stopped)) => return Err(e),
            Err(e) => {
                for &i in files.iter().filter(|&&i| wanted(i)) {
                    f(i, Err(e.clone()))?;
                }
                continue;
            }
        };
        for i in files.into_iter().filter(|&i| i <= last) {
            let e = &archive.files[i];
            let crc = e.has_crc.then_some(e.crc as u32);
            let mut one = Checked { r: &mut data, left: e.size(), hash: crc32fast::Hasher::new(), crc };
            if wanted(i) {
                f(i, Ok(&mut one))?;
            }
            // What was not read, up to the next file.
            io::copy(&mut one, &mut io::sink())?;
        }
    }
    Ok(())
}

/// The contents of a whole block that the library does not decode.
fn decode<'a>(archive: &'a Archive, b: usize, r: &'a mut (impl Read + Seek), password: &Password) -> Result<Box<dyn Read + 'a>, Error> {
    let block = &archive.blocks[b];
    if block.coders.iter().any(|c| c.encoder_method_id() == BCJ2) {
        return decode_bcj2(archive, b, r);
    }
    let coders: Vec<_> = block.ordered_coder_iter().map(|(i, c)| (i, c.encoder_method_id().to_vec(), c.properties().to_vec())).collect();
    let map = &archive.stream_map;
    let place =
        map.block_first_pack_stream_index().get(b).and_then(|&p| Some((*map.pack_stream_offsets().get(p)?, *archive.pack_sizes().get(p)?)));
    let (offset, size) = place.ok_or_else(|| Error::Corrupt("a block out of the archive".into()))?;
    r.seek(SeekFrom::Start(sevenz_rust2::SIGNATURE_HEADER_SIZE + archive.pack_pos() + offset))?;
    let mut d: Box<dyn Read + 'a> = Box::new(r.take(size));
    for (i, id, properties) in coders {
        let size = block.get_unpack_size_at_index(i);
        d = match &id[..] {
            LZ5 => Box::new(lizard::Decoder::new(d, Variant::Lz5)),
            LIZARD => Box::new(lizard::Decoder::new(d, Variant::Lizard)),
            DEFLATE64 => Box::new(deflate64::Deflate64Decoder::with_buffer(BufReader::new(d))),
            [0] => d,
            // The filters that 7-Zip adds for programs and for sound.
            [3, 3, 1, 3] | [4] => Box::new(lzma_rust2::filter::bcj::BcjReader::new_x86(d, 0)),
            [3] => Box::new(lzma_rust2::filter::delta::DeltaReader::new(d, properties.first().map_or(1, |&n| n as usize + 1))),
            AES => Box::new(super::aes7z::Decoder::new(d, &properties, password.as_slice())?),
            _ => return Err(Error::Unsupported(methods(block))),
        };
        d = Box::new(d.take(size));
    }
    Ok(d)
}

/// A program as 7-Zip packs it: the addresses of its calls and jumps apart from the rest, each with
/// LZMA. The library does not say which stream goes where, but 7-Zip always writes them in this
/// order; the CRC of each file tells if another program did not.
fn decode_bcj2<'a>(archive: &'a Archive, b: usize, r: &'a mut (impl Read + Seek)) -> Result<Box<dyn Read + 'a>, Error> {
    let block = &archive.blocks[b];
    let map = &archive.stream_map;
    let first = map.block_first_pack_stream_index().get(b).copied().unwrap_or(usize::MAX);
    let ids: Vec<&[u8]> = block.coders.iter().map(|c| c.encoder_method_id()).collect();
    let (Some(offsets), Some(sizes), [LZMA, LZMA, main @ (LZ5 | LIZARD | DEFLATE64), BCJ2]) = (
        first.checked_add(4).and_then(|end| map.pack_stream_offsets().get(first..end)),
        first.checked_add(4).and_then(|end| archive.pack_sizes().get(first..end)),
        &ids[..],
    ) else {
        return Err(Error::Unsupported(methods(block)));
    };
    let start = sevenz_rust2::SIGNATURE_HEADER_SIZE + archive.pack_pos();
    // The main stream comes first and is read as it goes; the codes, the calls and the jumps are
    // small, and read whole.
    let mut small = Vec::new();
    for i in 1..4 {
        let mut data = Vec::new();
        r.seek(SeekFrom::Start(start + offsets[i]))?;
        if (&mut *r).take(sizes[i]).read_to_end(&mut data)? as u64 != sizes[i] {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
        }
        small.push(io::Cursor::new(data));
    }
    let mut small = small.into_iter();
    let codes: Box<dyn Read + 'a> = Box::new(small.next().unwrap_or_default());
    let mut lzma = |i: usize| -> Result<Box<dyn Read + 'a>, Error> {
        let (Some(data), [p, d0, d1, d2, d3, ..]) = (small.next(), block.coders[i].properties()) else {
            return Err(Error::Corrupt("a damaged block".into()));
        };
        let (size, dict) = (block.get_unpack_size_at_index(i), u32::from_le_bytes([*d0, *d1, *d2, *d3]));
        Ok(Box::new(lzma_rust2::LzmaReader::new_with_props(data, size, *p, dict, None)?))
    };
    let (calls, jumps) = (lzma(1)?, lzma(0)?);
    r.seek(SeekFrom::Start(start + offsets[0]))?;
    let packed = r.take(sizes[0]);
    let rest: Box<dyn Read + 'a> = match *main {
        LZ5 => Box::new(lizard::Decoder::new(packed, Variant::Lz5)),
        LIZARD => Box::new(lizard::Decoder::new(packed, Variant::Lizard)),
        _ => Box::new(deflate64::Deflate64Decoder::with_buffer(BufReader::new(packed))),
    };
    let rest: Box<dyn Read + 'a> = Box::new(rest.take(block.get_unpack_size_at_index(2)));
    Ok(Box::new(lzma_rust2::filter::bcj2::Bcj2Reader::new(vec![rest, calls, jumps, codes], block.get_unpack_size())))
}

/// One file of a block, checked at its end.
struct Checked<'r> {
    r: &'r mut dyn Read,
    left: u64,
    hash: crc32fast::Hasher,
    crc: Option<u32>,
}

impl Read for Checked<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            if self.crc.take().is_some_and(|c| c != self.hash.clone().finalize()) {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "wrong CRC"));
            }
            return Ok(0);
        }
        let most = buf.len().min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.r.read(&mut buf[..most])?;
        if n == 0 && most > 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.hash.update(&buf[..n]);
        self.left -= n as u64;
        Ok(n)
    }
}
