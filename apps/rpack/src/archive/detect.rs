//! Finds an archive's format by its first bytes, whatever its name: a file
//! renamed, or with no extension, still opens. Only lzma and brotli, which
//! have no mark of their own, go by the extension.

use super::lizard::Variant;
use super::{streams, unix, wim, zpaq, Codec, Container};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    Zip,
    SevenZ,
    Rar,
    Tar,
    /// One of those that `old` reads.
    Old(Container),
    Cpio,
    Rpm,
    Ar,
    Wim,
    Zpaq,
    /// Compressed whole: what is inside is found after decompressing.
    Codec(Codec),
}

/// The format of a file that starts with `head` (up to 1 KB) and is named
/// `name` (in lower case).
pub fn sniff(head: &[u8], name: &str) -> Option<Found> {
    if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") || head.starts_with(b"PK\x07\x08") {
        return Some(Found::Zip);
    }
    if head.starts_with(&[b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C]) {
        return Some(Found::SevenZ);
    }
    // RAR 1.5 and later, and the older 1.3 and 1.4.
    if head.starts_with(b"Rar!\x1a\x07") || head.starts_with(b"RE~^") {
        return Some(Found::Rar);
    }
    if let Some(c) = codec_of(head, name) {
        return Some(Found::Codec(c));
    }
    if head.starts_with(b"MSCF\0\0\0\0") {
        return Some(Found::Old(Container::Cab));
    }
    if head.starts_with(&[0xED, 0xAB, 0xEE, 0xDB]) {
        return Some(Found::Rpm);
    }
    if head.starts_with(unix::AR) {
        return Some(Found::Ar);
    }
    if head.starts_with(wim::MAGIC) {
        return Some(Found::Wim);
    }
    if zpaq::is_zpaq(head) {
        return Some(Found::Zpaq);
    }
    if head.get(7..14) == Some(b"**ACE**") {
        return Some(Found::Old(Container::Ace));
    }
    if head.get(20..24) == Some(&[0xDC, 0xA7, 0xC4, 0xFD]) {
        return Some(Found::Old(Container::Zoo));
    }
    if is_tar(head) {
        return Some(Found::Tar);
    }
    if unix::is_cpio(head) {
        return Some(Found::Cpio);
    }
    // `-lh5-`, `-lz4-`, `-pm2-`: the method, after two bytes that may be any.
    if matches!(head.get(2..7), Some([b'-', b'l' | b'p', b'h' | b'z' | b'm', _, b'-'])) {
        return Some(Found::Old(Container::Lzh));
    }
    // The size of the first header is never more than this.
    if matches!(head, [0x60, 0xEA, a, b, ..] if (1..=2600).contains(&u16::from_le_bytes([*a, *b]))) {
        return Some(Found::Old(Container::Arj));
    }
    // Two bytes say little: the name has to agree.
    if matches!(head, [0x1A, 1..=11, ..]) && [".arc", ".ark", ".pak"].iter().any(|e| name.ends_with(e)) {
        return Some(Found::Old(Container::Arc));
    }
    // Encrypted whole: nothing in it says what it is.
    if name.ends_with(".zpaq") && head.len() >= 32 {
        return Some(Found::Zpaq);
    }
    None
}

/// A program, of Windows or of Linux.
pub fn is_program(head: &[u8]) -> bool {
    head.starts_with(b"MZ") || head.starts_with(b"\x7fELF")
}

/// A compressed stream, by its mark (or its extension for the two without one).
fn codec_of(head: &[u8], name: &str) -> Option<Codec> {
    let ext = |e: &str| name.ends_with(e);
    if head.starts_with(&[0x1F, 0x8B]) {
        Some(Codec::Gzip)
    } else if head.len() >= 4 && head.starts_with(b"BZh") && (b'1'..=b'9').contains(&head[3]) {
        Some(Codec::Bzip2)
    } else if head.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0x00]) {
        Some(Codec::Xz)
    } else if head.starts_with(b"LZIP") {
        Some(Codec::Lzip)
    } else if head.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        Some(Codec::Zstd)
    } else if head.len() >= 16 && head[0] & 0xF0 == 0x50 && head[1..4] == [0x2A, 0x4D, 0x18] {
        // A frame to skip: what comes after it says which this is (zstd when it is too far).
        let size = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if size == 8 && &head[12..14] == b"BR" {
            return Some(Codec::Brotli);
        }
        let next = size.checked_add(8).and_then(|n| head.get(n..)).and_then(|h| codec_of(h, ""));
        Some(next.filter(|c| matches!(c, Codec::Lz4 | Codec::Lz5 | Codec::Lizard)).unwrap_or(Codec::Zstd))
    } else if head.starts_with(&[0x04, 0x22, 0x4D, 0x18]) {
        Some(Codec::Lz4)
    } else if head.starts_with(&Variant::Lz5.magic().to_le_bytes()) {
        Some(Codec::Lz5)
    } else if head.starts_with(&Variant::Lizard.magic().to_le_bytes()) {
        Some(Codec::Lizard)
    } else if head.starts_with(&streams::LZOP) {
        Some(Codec::Lzop)
    } else if head.starts_with(&[0x1F, 0x9D]) {
        Some(Codec::Compress)
    } else if (ext(".lzma") || ext(".tlzma")) && head.first().is_some_and(|&p| p < 225) {
        Some(Codec::Lzma)
    } else if ext(".br") || ext(".tbr") {
        Some(Codec::Brotli)
    } else {
        None
    }
}

/// A tar header: `ustar` at 257, or an old header whose checksum adds up.
pub fn is_tar(head: &[u8]) -> bool {
    if head.len() < 512 {
        return false;
    }
    if &head[257..262] == b"ustar" {
        return true;
    }
    // Old tar: the checksum (octal at 148..156) is the sum of the header's
    // bytes, with the checksum's own field counted as spaces.
    let field = &head[148..156];
    let digits: String = field.iter().map(|&b| b as char).filter(|c| c.is_ascii_digit()).collect();
    let Ok(stored) = u32::from_str_radix(&digits, 8) else { return false };
    let sum: u32 = head[..512].iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { b as u32 }).sum();
    // An empty block would add up too (all spaces in the field).
    stored == sum && head[0] != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks() {
        assert_eq!(sniff(b"PK\x03\x04rest", "x.bin"), Some(Found::Zip));
        assert_eq!(sniff(&[b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C, 0, 4], "x"), Some(Found::SevenZ));
        assert_eq!(sniff(&[0x1F, 0x8B, 8, 0], "a"), Some(Found::Codec(Codec::Gzip)));
        assert_eq!(sniff(b"Rar!\x1a\x07\x01\x00", "a"), Some(Found::Rar));
        assert_eq!(sniff(b"BZh9", "a"), Some(Found::Codec(Codec::Bzip2)));
        assert_eq!(sniff(b"BZhx", "a"), None);
        assert_eq!(sniff(&[0xFD, b'7', b'z', b'X', b'Z', 0], "a"), Some(Found::Codec(Codec::Xz)));
        assert_eq!(sniff(b"LZIP\x01", "a"), Some(Found::Codec(Codec::Lzip)));
        assert_eq!(sniff(&[0x28, 0xB5, 0x2F, 0xFD], "a"), Some(Found::Codec(Codec::Zstd)));
        assert_eq!(sniff(&[0x04, 0x22, 0x4D, 0x18], "a"), Some(Found::Codec(Codec::Lz4)));
        assert_eq!(sniff(&[0x5D, 0, 0, 0x80, 0], "a.lzma"), Some(Found::Codec(Codec::Lzma)));
        assert_eq!(sniff(&[0x5D, 0, 0, 0x80, 0], "a.bin"), None);
        assert_eq!(sniff(b"anything", "a.br"), Some(Found::Codec(Codec::Brotli)));
        assert_eq!(sniff(b"plain text", "a.txt"), None);
        assert_eq!(sniff(b"MSCF\0\0\0\0", "a"), Some(Found::Old(Container::Cab)));
        assert_eq!(sniff(b"\x20\x00-lh5-", "a"), Some(Found::Old(Container::Lzh)));
        assert_eq!(sniff(&[0x60, 0xEA, 0x2A, 0], "a"), Some(Found::Old(Container::Arj)));
        assert_eq!(sniff(&[0x1A, 8, b'A'], "a.arc"), Some(Found::Old(Container::Arc)));
        assert_eq!(sniff(&[0x1A, 8, b'A'], "a.bin"), None);
        assert_eq!(sniff(b"!<arch>\ndebian-binary", "a"), Some(Found::Ar));
        assert_eq!(sniff(b"070701", "a"), Some(Found::Cpio));
        // What comes after a frame to skip.
        let framed = |next: [u8; 4]| [&[0x50, 0x2A, 0x4D, 0x18, 4, 0, 0, 0, 9, 9, 9, 9][..], &next].concat();
        assert_eq!(sniff(&framed([0x04, 0x22, 0x4D, 0x18]), "a"), Some(Found::Codec(Codec::Lz4)));
        assert_eq!(sniff(&framed([0x05, 0x22, 0x4D, 0x18]), "a"), Some(Found::Codec(Codec::Lz5)));
        assert_eq!(sniff(&framed([0x28, 0xB5, 0x2F, 0xFD]), "a"), Some(Found::Codec(Codec::Zstd)));
        assert_eq!(sniff(b"\x50\x2A\x4D\x18\x08\0\0\0\x01\0\0\0BR\0\0", "a"), Some(Found::Codec(Codec::Brotli)));
    }

    #[test]
    fn tar_headers() {
        let mut h = [0u8; 512];
        h[..5].copy_from_slice(b"a.txt");
        h[257..262].copy_from_slice(b"ustar");
        assert!(is_tar(&h));
        // An old header: no `ustar`, a checksum that adds up.
        let mut old = [0u8; 512];
        old[..5].copy_from_slice(b"a.txt");
        old[156] = b'0';
        let sum: u32 = old.iter().enumerate().map(|(i, &b)| if (148..156).contains(&i) { 32 } else { b as u32 }).sum();
        old[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        assert!(is_tar(&old));
        old[0] = b'b';
        assert!(!is_tar(&old));
        assert!(!is_tar(&[0u8; 512]));
        assert!(!is_tar(&[0u8; 100]));
    }
}
