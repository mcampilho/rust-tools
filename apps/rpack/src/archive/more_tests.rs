//! Archives made by other programs (`tests/data`): those that nothing here writes.

use super::tests::scratch;
use super::*;
use std::io::Write;

/// The files of an archive, with their contents.
fn read_all(p: &Path) -> Result<Vec<(String, Vec<u8>)>, Error> {
    let meter = Meter::with_password(std::env::var("RPACK_PASSWORD").ok());
    let l = open(p, &meter)?;
    let mut out = Vec::new();
    each(p, &l, &|_| true, &meter, &mut |i, r| {
        let mut b = Vec::new();
        r?.read_to_end(&mut b)?;
        assert!(l.format.container == Container::Single || l.entries[i].size == Some(b.len() as u64), "{:?}", l.entries[i]);
        out.push((l.entries[i].path.clone(), b));
        Ok(())
    })?;
    assert_eq!(out.len(), l.files());
    Ok(out)
}

/// Every archive in `RPACK_SAMPLES`, read whole; with `RPACK_SOURCE`, the files are compared with
/// those of that folder (by path, or by name).
#[test]
#[ignore]
fn samples_corpus() {
    let Some(dir) = std::env::var_os("RPACK_SAMPLES") else { return };
    let source = std::env::var_os("RPACK_SOURCE").map(PathBuf::from);
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    paths.sort();
    for p in paths {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let label = open(&p, &Meter::default()).map(|l| l.format.label()).unwrap_or_default();
        match read_all(&p) {
            Err(e) => println!("FAIL {name} {label}: {e:?}"),
            Ok(files) => {
                let same = |(path, data): &(String, Vec<u8>)| {
                    let Some(s) = &source else { return true };
                    let path = path.strip_prefix("1/").or(path.strip_prefix("2/")).unwrap_or(path);
                    let wanted = if s.join(path).is_file() { s.join(path) } else { s.join("docs/text.txt") };
                    std::fs::read(wanted).is_ok_and(|w| w == *data)
                };
                let bad: Vec<&str> = files.iter().filter(|f| !same(f)).map(|f| f.0.as_str()).collect();
                println!("{} {name} {label}: {} files {bad:?}", if bad.is_empty() { "ok  " } else { "DIFF" }, files.len());
            }
        }
    }
}
fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

const LONG: &str = "docs/a rather long name for a small file.bin";

/// The files that were put in the archives of `tests/data`.
fn sources() -> Vec<(&'static str, Vec<u8>)> {
    let text = (0..2000).flat_map(|i| format!("line {i} of the sample text\n").into_bytes()).collect();
    let noise = (0..5000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    // Calls to a few places, as in a program: what the filters change.
    let code = (0..4000i32)
        .flat_map(|i| {
            let [a, b, c, d] = ((i * 7 % 50) * 1000 - (i * 6 + 5)).to_le_bytes();
            [0xE8, a, b, c, d, 0x90]
        })
        .collect();
    vec![("text.txt", text), (LONG, noise), ("docs/empty.txt", Vec::new()), ("code.bin", code)]
}

fn check(p: &Path, names: &[&str]) {
    let mut got = read_all(p).unwrap_or_else(|e| panic!("{}: {e:?}", p.display()));
    got.sort();
    let mut want: Vec<_> = sources().into_iter().filter(|(n, _)| names.contains(n)).map(|(n, d)| (n.to_string(), d)).collect();
    want.sort();
    let paths = |v: &[(String, Vec<u8>)]| v.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&got), paths(&want), "{}", p.display());
    assert!(got == want, "{}: the contents differ", p.display());
}

const ALL: [&str; 4] = ["text.txt", LONG, "docs/empty.txt", "code.bin"];

fn label(p: &Path) -> String {
    open(p, &Meter::default()).unwrap().format.label()
}

#[test]
fn seven_zip_with_the_methods_of_7zip_zs() {
    let three = ["text.txt", LONG, "docs/empty.txt"];
    let cases: [(&str, &[&str], &str); 9] = [
        ("lz5.7z", &ALL, "LZ5"),
        ("lizard10.7z", &three, "LIZARD"),
        ("lizard20.7z", &three, "LIZARD"),
        ("lizard30.7z", &three, "LIZARD"),
        ("lizard40.7z", &three, "LIZARD"),
        ("deflate64.7z", &ALL, "DEFLATE64"),
        ("bcj.7z", &["code.bin"], "LZ5"),
        ("bcj2.7z", &["code.bin"], "BCJ2"),
        ("mixed.7z", &ALL, "LZ5"),
    ];
    for (name, files, method) in cases {
        check(&data(name), files);
        let l = open(&data(name), &Meter::default()).unwrap();
        assert!(l.entries.iter().any(|e| e.method.contains(method)), "{name}: {:?}", l.entries);
    }
    // One file alone, the last of a solid block: the others are passed over.
    let l = open(&data("lz5.7z"), &Meter::default()).unwrap();
    let i = l.entries.iter().position(|e| e.path == "text.txt").unwrap();
    let mut n = 0;
    each(&data("lz5.7z"), &l, &|k| k == i, &Meter::default(), &mut |k, r| {
        assert_eq!(k, i);
        n = io::copy(r?, &mut io::sink())?;
        Ok(())
    })
    .unwrap();
    assert_eq!(Some(n), l.entries[i].size);
}

#[test]
fn compressed_files() {
    let d = scratch("more-single");
    for (name, label_) in [("text.lz5", "LZ5"), ("text.liz", "LIZARD"), ("text.lz4", "LZ4"), ("text.br", "BROTLI")] {
        assert_eq!(label(&data(name)), label_);
        let bytes = std::fs::read(data(name)).unwrap();
        // Two streams, one after the other, are one file; brotli has no such thing without frames.
        for times in if name == "text.br" && !bytes.starts_with(&streams::SKIPPABLE) { 1..2 } else { 1..3 } {
            let p = d.join(name);
            std::fs::write(&p, bytes.repeat(times)).unwrap();
            assert!(read_all(&p).unwrap()[0].1 == sources()[0].1.repeat(times), "{name} x{times}");
        }
    }
    // lzop: the header, then blocks with the checksum of their contents.
    let text = &sources()[0].1;
    let mut z = streams::LZOP.to_vec();
    z.extend([0x10, 0x40, 0x20, 0xA0, 0x09, 0x40, 1, 5]);
    z.extend(0x0000_0100u32.to_be_bytes());
    z.extend([0; 12]);
    z.extend(b"\x08text.txt\0\0\0\0");
    for part in text.chunks(20_000).chain([&b"xyz"[..]]) {
        let mut packed = lzokay_native::compress(part).unwrap();
        if packed.len() >= part.len() {
            packed = part.to_vec();
        }
        z.extend((part.len() as u32).to_be_bytes());
        z.extend((packed.len() as u32).to_be_bytes());
        z.extend(crc32fast::hash(part).to_be_bytes());
        z.extend(packed);
    }
    z.extend([0; 4]);
    let p = d.join("text.txt.lzo");
    std::fs::write(&p, &z).unwrap();
    assert_eq!(label(&p), "LZOP");
    assert!(read_all(&p).unwrap() == [("text.txt".to_string(), [&text[..], b"xyz"].concat())]);
    let n = z.len();
    z[n - 6] ^= 1;
    std::fs::write(&p, &z).unwrap();
    assert!(matches!(read_all(&p), Err(Error::Corrupt(_))));
}

#[test]
fn containers() {
    for (name, label_) in [
        ("files.tar.Z", "TAR + COMPRESS"),
        ("newc.cpio.gz", "CPIO + GZIP"),
        ("odc.cpio.gz", "CPIO + GZIP"),
        ("mszip.cab", "CAB"),
        ("lzx.cab", "CAB"),
        ("stored.wim", "WIM"),
    ] {
        assert_eq!(label(&data(name)), label_);
        check(&data(name), &ALL);
    }
    // LZMS: each file on its own, and both together.
    for name in ["lzms.wim", "lzms.esd"] {
        assert_eq!(label(&data(name)), "WIM");
        check(&data(name), &["text.txt", "code.bin"]);
        assert!(open(&data(name), &Meter::default()).unwrap().entries.iter().all(|e| e.method == "LZMS"));
    }
    // ar has no folders, and keeps the long names apart.
    let got = read_all(&data("names.a")).unwrap();
    let names: Vec<&str> = got.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(names, ["text.txt", "code.bin", "a rather long name for a small file.bin"]);
    assert!(got[2].1 == sources()[1].1);
    // An rpm: the lead, an empty signature, an empty header and the cpio.
    let d = scratch("more-rpm");
    let mut rpm = vec![0; 96];
    rpm[..4].copy_from_slice(&[0xED, 0xAB, 0xEE, 0xDB]);
    for _ in 0..2 {
        rpm.extend([0x8E, 0xAD, 0xE8, 1]);
        rpm.extend([0; 12]);
    }
    rpm.extend(std::fs::read(data("newc.cpio.gz")).unwrap());
    std::fs::write(d.join("a.rpm"), rpm).unwrap();
    assert_eq!(label(&d.join("a.rpm")), "RPM + GZIP");
    check(&d.join("a.rpm"), &ALL);
}

#[test]
fn disc_images() {
    let d = scratch("more-iso");
    for (name, label_) in [("rock.iso", "ISO"), ("joliet.iso", "ISO"), ("udf.iso", "UDF")] {
        let gz = File::open(data(&format!("{name}.gz"))).unwrap();
        let mut out = File::create(d.join(name)).unwrap();
        io::copy(&mut flate2::read::GzDecoder::new(gz), &mut out).unwrap();
        out.flush().unwrap();
        assert_eq!(label(&d.join(name)), label_);
        check(&d.join(name), &ALL);
        let l = open(&d.join(name), &Meter::default()).unwrap();
        assert!(l.entries.iter().any(|e| e.is_dir() && e.path == "docs"), "{name}");
        // 2024-05-06 07:08:10 UTC, up to a time zone: the images of Windows keep the local time.
        let e = l.entries.iter().find(|e| e.path == "text.txt").unwrap();
        assert!((e.mtime - 1_714_979_290).abs() <= 14 * 3600, "{name}: {}", e.mtime);
        // Found by what they hold, not by the name.
        std::fs::copy(d.join(name), d.join("image.bin")).unwrap();
        assert_eq!(label(&d.join("image.bin")), label_);
        assert!(is_archive(&d.join(name)));
    }
}

/// The same text (a licence) in each of the old formats.
#[test]
fn old_formats() {
    let mut texts = Vec::new();
    for (name, label_) in [("method1.arj", "ARJ"), ("crunch.arc", "ARC"), ("default.zoo", "ZOO"), ("license1.ace", "ACE")] {
        assert_eq!(label(&data(name)), label_);
        let mut got = read_all(&data(name)).unwrap();
        assert_eq!(got.len(), 1, "{name}");
        texts.push(got.remove(0).1);
    }
    assert!(texts.iter().all(|t| *t == texts[0]) && texts[0].len() > 10_000);
    // The data of the arj in an lzh: the same compression with another header.
    let arj = std::fs::read(data("method1.arj")).unwrap();
    let l = open(&data("method1.arj"), &Meter::default()).unwrap();
    let packed = l.entries[0].packed.unwrap() as usize;
    // An arj ends with an empty header of 4 bytes.
    let body = &arj[arj.len() - 4 - packed..arj.len() - 4];
    let mut h = b"-lh6-".to_vec();
    h.extend((packed as u32).to_le_bytes());
    h.extend((texts[0].len() as u32).to_le_bytes());
    h.extend([0, 0, 0xA6, 0x58, 0x20, 0, 7]);
    h.extend(b"LICENSE");
    h.extend(crc::Crc::<u16>::new(&crc::CRC_16_ARC).checksum(&texts[0]).to_le_bytes());
    let sum = h.iter().fold(0u8, |s, b| s.wrapping_add(*b));
    let lzh = [&[h.len() as u8, sum][..], &h, body, &[0]].concat();
    let p = scratch("more-lzh").join("a.lzh");
    std::fs::write(&p, lzh).unwrap();
    assert_eq!(label(&p), "LZH");
    assert!(read_all(&p).unwrap() == [("LICENSE".to_string(), texts.remove(0))]);
}

/// A chunk of each compression of Windows images, as Windows writes them.
#[test]
fn chunks_of_windows_images() {
    let text = &sources()[0].1[..32 << 10];
    let mut out = Vec::new();
    xpress::xpress(&std::fs::read(data("text.xpress")).unwrap(), text.len(), &mut out).unwrap();
    assert!(out == text);
    // LZX: the same in cabinets, but for a bit at the start and the size of the block.
    let cab = std::fs::read(data("chunk.cab")).unwrap();
    let at = u32::from_le_bytes(cab[36..40].try_into().unwrap()) as usize;
    let size = u16::from_le_bytes([cab[at + 4], cab[at + 5]]) as usize;
    let bits: Vec<bool> = cab[at + 8..at + 8 + size]
        .chunks(2)
        .flat_map(|w| {
            let w = u16::from_le_bytes([w[0], w.get(1).copied().unwrap_or(0)]);
            (0..16).rev().map(move |i| w >> i & 1 == 1)
        })
        .collect();
    let bits = &bits[if bits[0] { 33 } else { 1 }..];
    let block = bits[3..27].iter().fold(0, |n, b| n << 1 | *b as usize);
    assert_eq!(block, text.len());
    // In an image one bit stands for a block of 32 KB.
    let mut bits = [&bits[..3], &[true], &bits[27..]].concat();
    bits.resize(bits.len().next_multiple_of(16), false);
    let chunk: Vec<u8> = bits.chunks(16).flat_map(|w| w.iter().fold(0u16, |n, b| n << 1 | *b as u16).to_le_bytes()).collect();
    out.clear();
    xpress::lzx(&chunk, text.len(), 15, &mut out).unwrap();
    assert!(out == text);
}

/// Whatever is changed in an archive, or cut from it, reading it ends without a panic.
#[test]
fn damage_never_panics() {
    let d = scratch("more-damage");
    let mut files: Vec<PathBuf> = std::fs::read_dir(data("")).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    // The images, without the gzip around them.
    for name in ["rock.iso", "joliet.iso", "udf.iso"] {
        let p = d.join(name);
        let gz = File::open(data(&format!("{name}.gz"))).unwrap();
        io::copy(&mut flate2::read::GzDecoder::new(gz), &mut File::create(&p).unwrap()).unwrap();
        files.push(p);
    }
    let mut seed = 1u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 8) as usize % n
    };
    for f in files {
        let good = std::fs::read(&f).unwrap();
        // In an image, only where something is.
        let places: Vec<usize> = (0..good.len()).filter(|&i| good.len() < 200_000 || good[i] != 0).collect();
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let p = d.join(format!("bad-{name}"));
        for round in 0..60 {
            let mut b = good.clone();
            if round % 10 == 9 {
                b.truncate(next(good.len()));
            } else {
                for _ in 0..1 + round % 4 {
                    // Half of the changes in the headers, at the start.
                    let k = next(if round % 2 == 0 { places.len() } else { places.len().min(2000) });
                    b[places[k]] = next(256) as u8;
                }
            }
            std::fs::write(&p, &b).unwrap();
            let r = std::panic::catch_unwind(|| read_unchecked(&p));
            if r.is_err() {
                std::fs::write(d.with_file_name(format!("panic-{name}")), &b).unwrap();
                panic!("{name}, round {round}");
            }
        }
    }
}

/// Reads all it can, whatever comes.
fn read_unchecked(p: &Path) {
    let m = Meter::default();
    if let Ok(l) = open(p, &m) {
        let _ = each(p, &l, &|_| true, &m, &mut |_, r| {
            if let Ok(r) = r {
                let _ = io::copy(&mut r.take(50 << 20), &mut io::sink());
            }
            Ok(())
        });
    }
}

/// Archives of 7-Zip ZS with the password `secret`; the first hides the names too.
#[test]
fn passwords() {
    let with = |p: &str| Meter::with_password(Some(p.into()));
    for name in ["password-lz5.7z", "password-lzma2.7z", "password.zip", "password-aes.zip"] {
        let p = data(name);
        let l = match name {
            "password-lz5.7z" => {
                assert_eq!(open(&p, &Meter::default()), Err(Error::Password), "{name}");
                assert_eq!(open(&p, &with("Secret")), Err(Error::WrongPassword), "{name}");
                open(&p, &with("secret")).unwrap()
            }
            _ => open(&p, &Meter::default()).unwrap(),
        };
        assert!(l.entries[0].encrypted, "{name}");
        assert_eq!(crate::extract::test(&p, &l, &Meter::default()), Err(Error::Password), "{name}");
        assert_eq!(crate::extract::test(&p, &l, &with("Secret")), Err(Error::WrongPassword), "{name}");
        let mut text = String::new();
        each(&p, &l, &|_| true, &with("secret"), &mut |_, r| Ok(r?.read_to_string(&mut text).map(|_| ())?)).unwrap();
        assert!(text.starts_with("line 1 of") && text.trim_end().ends_with("line 60 of the secret file"), "{name}");
    }
}

/// An arj with its file garbled here, as arj does it: XOR with the password.
#[test]
fn arj_password() {
    let d = scratch("arj-password");
    let mut b = std::fs::read(data("method1.arj")).unwrap();
    let size = |b: &[u8], at: usize| u16::from_le_bytes([b[at + 2], b[at + 3]]) as usize;
    // The archive's header, then the file's: a mark, a size, the header, its checksum, and an empty one.
    let file = 4 + size(&b, 0) + 4 + 2;
    let (from, to) = (file + 4, file + 4 + size(&b, file));
    b[from + 4] |= 1;
    b[8] |= 1;
    b[from + 7] = 7;
    for (from, to) in [(4, file - 6), (from, to)] {
        let crc = crc32fast::hash(&b[from..to]);
        b[to..to + 4].copy_from_slice(&crc.to_le_bytes());
    }
    let packed = u32::from_le_bytes([b[from + 12], b[from + 13], b[from + 14], b[from + 15]]) as usize;
    for (i, x) in b[to + 6..to + 6 + packed].iter_mut().enumerate() {
        *x ^= b"word"[i % 4].wrapping_add(7);
    }
    let p = d.join("x.arj");
    std::fs::write(&p, b).unwrap();
    let l = open(&p, &Meter::default()).unwrap();
    assert!(l.entries[0].encrypted);
    let with = |p: &str| Meter::with_password(Some(p.into()));
    assert_eq!(crate::extract::test(&p, &l, &Meter::default()), Err(Error::Password));
    assert_eq!(crate::extract::test(&p, &l, &with("other")), Err(Error::WrongPassword));
    assert!(crate::extract::test(&p, &l, &with("word")).unwrap().errors.is_empty());
}

/// A copy of the files of `tests/data/sets` whose names start with `name`.
fn a_set(d: &Path, name: &str) -> Vec<PathBuf> {
    let mut set = Vec::new();
    for e in std::fs::read_dir(data("sets")).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with(name) {
            set.push(d.join(e.file_name()));
            std::fs::copy(e.path(), d.join(e.file_name())).unwrap();
        }
    }
    // The .arj is the first of its set.
    set.sort_by_key(|p| (p.extension().is_none_or(|e| e != "arj"), p.clone()));
    set
}

/// Sets of several files open from any of them.
#[test]
fn sets() {
    let d = scratch("sets");
    for (name, format, n) in [("set-mszip", "CAB", 5), ("set-lzx", "CAB", 3), ("test_file", "ARJ", 3)] {
        let set = a_set(&d, name);
        assert!(set.len() >= n, "{name}");
        let all: u64 = set.iter().map(|p| p.metadata().unwrap().len()).sum();
        for p in &set {
            let l = open(p, &Meter::default()).unwrap();
            assert_eq!((l.format.label().as_str(), l.file_size), (format, all), "{}", p.display());
            if format == "CAB" {
                let got = read_all(p).unwrap();
                let names: Vec<&str> = got.iter().map(|f| f.0.as_str()).collect();
                assert_eq!(names, ["text.txt", "noise.bin", "code.bin"]);
                let from = sources();
                assert!(got[0].1 == from[0].1 && got[1].1 == from[1].1 && got[2].1 == from[3].1, "{}", p.display());
            } else {
                assert_eq!(l.entries.len(), 1);
                assert_eq!(read_all(p).unwrap()[0].1.len() as u64, l.entries[0].size.unwrap());
            }
        }
        assert_eq!(super::one_per_set(&set), [set[0].clone()]);
        // One in the middle is missing: no panic, and nothing passes for whole.
        std::fs::remove_file(&set[1]).unwrap();
        for p in [&set[0], set.last().unwrap()] {
            assert!(read_all(p).is_err(), "{}", p.display());
        }
    }
}

/// An ace of stored files in several volumes, made here: one file in one volume, one in all three.
#[test]
fn ace_set() {
    let d = scratch("ace-set");
    let block = |b: &[u8]| {
        let crc = !crc32fast::hash(b) as u16;
        [&crc.to_le_bytes()[..], &(b.len() as u16).to_le_bytes(), b].concat()
    };
    let main = |n: u8| {
        let mut b = vec![0, 0, 8];
        b.extend(b"**ACE**");
        b.extend([20, 20, 2, n]);
        b.resize(26, 0);
        block(&b)
    };
    let file = |name: &str, part: &[u8], whole: &[u8], flags: u16| {
        let mut b = vec![1];
        b.extend((flags | 1).to_le_bytes());
        b.extend((part.len() as u32).to_le_bytes());
        b.extend((whole.len() as u32).to_le_bytes());
        b.extend(0x58A6_38E8u32.to_le_bytes());
        b.extend(0x20u32.to_le_bytes());
        b.extend((!crc32fast::hash(whole)).to_le_bytes());
        b.extend([0, 3, 10, 0, 0, 0]);
        b.extend((name.len() as u16).to_le_bytes());
        b.extend(name.as_bytes());
        [&block(&b), part].concat()
    };
    let (small, large): (&[u8], Vec<u8>) = (b"a small one", (0..9000u32).map(|i| ((i * i) >> 7) as u8).collect());
    let (from, to) = (0x1000, 0x2000);
    let volumes = [
        [main(0), file("small.txt", small, small, 0), file("large.bin", &large[..3000], &large, to)].concat(),
        [main(1), file("large.bin", &large[3000..5000], &large, from | to)].concat(),
        [main(2), file("large.bin", &large[5000..], &large, from), file("last.txt", small, small, 0)].concat(),
    ];
    let set = ["x.ace", "x.c00", "x.c01"].map(|n| d.join(n));
    for (p, b) in set.iter().zip(&volumes) {
        std::fs::write(p, b).unwrap();
    }
    for p in &set {
        let got = read_all(p).unwrap();
        let names: Vec<&str> = got.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["small.txt", "large.bin", "last.txt"]);
        assert!(got[0].1 == small && got[1].1 == large && got[2].1 == small);
    }
    std::fs::remove_file(&set[2]).unwrap();
    let l = open(&set[0], &Meter::default()).unwrap();
    let report = crate::extract::test(&set[0], &l, &Meter::default()).unwrap();
    assert_eq!(report.errors.len(), 1);
}

/// Damaged sets of cabinets: whatever they say, no panic.
#[test]
fn damaged_sets() {
    let d = scratch("sets-damaged");
    let mut seed = 7u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 8) as usize % n
    };
    for name in ["set-mszip", "set-lzx", "test_file"] {
        for round in 0..60 {
            let set = a_set(&d, name);
            let p = &set[next(set.len())];
            let mut b = std::fs::read(p).unwrap();
            for _ in 0..3 {
                // Half of the time in the tables at the start.
                let i = next(if round % 2 == 0 { 120 } else { b.len() });
                b[i] = next(256) as u8;
            }
            std::fs::write(p, b).unwrap();
            for p in &set {
                let _ = read_all(p);
            }
        }
    }
}

/// zpaq archives of every kind, and damaged ones.
#[test]
fn zpaq_archives() {
    let read = |p: &Path, password: Option<&str>| -> Result<Vec<(String, Vec<u8>)>, Error> {
        let meter = Meter::with_password(password.map(Into::into));
        let l = open(p, &meter)?;
        let mut out = Vec::new();
        each(p, &l, &|_| true, &meter, &mut |i, r| {
            let mut b = Vec::new();
            r?.read_to_end(&mut b)?;
            out.push((l.entries[i].path.clone(), b));
            Ok(())
        })?;
        out.sort();
        Ok(out)
    };
    let mut from: Vec<(String, Vec<u8>)> = sources().into_iter().map(|(n, b)| (n.to_string(), b)).collect();
    from.sort();
    // The last one had other files before: only its last version is seen.
    for name in ["method1", "method2", "method3", "method5", "stream", "versions"] {
        let p = data(&format!("zpaq/{name}.zpaq"));
        assert_eq!(label(&p), "ZPAQ");
        // A stream keeps no empty files.
        let left = |f: &&(String, Vec<u8>)| name != "stream" || !f.1.is_empty();
        assert!(read(&p, None).unwrap().iter().filter(left).eq(from.iter().filter(left)), "{name}");
    }
    let l = open(&data("zpaq/method1.zpaq"), &Meter::default()).unwrap();
    assert!(l.entries.iter().any(|e| e.is_dir() && e.path == "docs"));
    assert!(l.entries.iter().all(|e| e.mtime > 1_700_000_000));
    // Encrypted whole, with the names.
    let p = data("zpaq/password.zpaq");
    assert_eq!(read(&p, None), Err(Error::Password));
    assert_eq!(read(&p, Some("other")), Err(Error::WrongPassword));
    assert!(read(&p, Some("secret")).unwrap() == from);
    let d = scratch("zpaq");
    let mut seed = 3u32;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 8) as usize % n
    };
    for name in ["method1", "method2", "stream", "versions"] {
        let good = std::fs::read(data(&format!("zpaq/{name}.zpaq"))).unwrap();
        for round in 0..40 {
            let mut b = good.clone();
            if round % 10 == 9 {
                b.truncate(next(good.len()));
            }
            for _ in 0..3 {
                let i = next(b.len().max(1));
                if let Some(b) = b.get_mut(i) {
                    *b = next(256) as u8;
                }
            }
            let p = d.join("bad.zpaq");
            std::fs::write(&p, b).unwrap();
            let _ = read(&p, None);
        }
    }
}

/// macOS disk images: every method, HFS+ and APFS, links, and files compressed by the file system.
#[test]
fn disk_images() {
    let read = |p: &Path| {
        let l = open(p, &Meter::default()).unwrap();
        let mut out = std::collections::HashMap::new();
        each(p, &l, &|_| true, &Meter::default(), &mut |i, r| {
            let mut b = Vec::new();
            r?.read_to_end(&mut b)?;
            out.insert(l.entries[i].path.clone(), b);
            Ok(())
        })
        .unwrap();
        (l, out)
    };
    let from: Vec<(String, Vec<u8>)> = sources().into_iter().map(|(n, b)| (n.to_string(), b)).collect();
    let of = |name: &str| from.iter().find(|f| f.0 == name).unwrap().1.clone();
    let holds = |files: &std::collections::HashMap<String, Vec<u8>>, top: &str| {
        for (name, b) in &from {
            assert!(files[&format!("{top}{name}")] == *b, "{top}{name}");
        }
        assert!(files[&format!("{top}packed.txt")] == of("text.txt")[..3000]);
    };
    // Its chunks use each method in turn.
    let p = data("hfs.dmg");
    assert_eq!(label(&p), "DMG");
    let (l, files) = read(&p);
    holds(&files, "");
    // Two names of the same contents, which HFS+ keeps elsewhere.
    assert!(files["one name.bin"] == of("code.bin") && files["docs/other name.bin"] == of("code.bin"));
    assert_eq!(l.entries.iter().find(|e| e.path == "one name.bin").unwrap().size, Some(of("code.bin").len() as u64));
    let link = l.entries.iter().find(|e| e.kind == Kind::Link).unwrap();
    assert_eq!((link.path.as_str(), link.link.as_deref()), ("link", Some("docs/a")));
    assert!(l.entries.iter().all(|e| e.mtime == 1_700_000_000 && !e.path.contains("Private")));
    // A partition table, a container with an encrypted volume, and a volume of the old kind.
    let (l, files) = read(&data("volumes.dmg"));
    holds(&files, "New Disc/");
    holds(&files, "Old Disc/");
    let link = l.entries.iter().find(|e| e.path == "New Disc/link").unwrap();
    assert_eq!((link.kind, link.link.as_deref()), (Kind::Link, Some("docs/a")));
    let secret = l.entries.iter().find(|e| e.path == "Secret").unwrap();
    assert!(secret.encrypted && secret.kind == Kind::Other);
    // The checksum of the whole is looked at after everything was read.
    let d = scratch("dmg");
    let mut b = std::fs::read(&p).unwrap();
    let at = b.len() - 512 + 88;
    b[at] ^= 1;
    let bad = d.join("bad.dmg");
    std::fs::write(&bad, &b).unwrap();
    let l = open(&bad, &Meter::default()).unwrap();
    let all = each(&bad, &l, &|_| true, &Meter::default(), &mut |_, _| Ok(()));
    assert!(matches!(all, Err(Error::Corrupt(_))));
    assert_eq!(each(&bad, &l, &|i| i == 1, &Meter::default(), &mut |_, _| Ok(())), Ok(()));
    // The disc with no wrapping, under any name.
    let plain = d.join("disc.img");
    std::fs::write(&plain, super::dmg::plain(&p)).unwrap();
    assert_eq!(label(&plain), "DMG");
    holds(&read(&plain).1, "");
    let locked = d.join("locked.dmg");
    std::fs::write(&locked, b"encrcdsa\0\0\0\x02 and more").unwrap();
    assert!(matches!(open(&locked, &Meter::default()), Err(Error::Unsupported(_))));
}
