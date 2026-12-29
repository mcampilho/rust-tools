//! Rar archives made with the writer of `rars` (rpack only reads them), opened and read back.

use super::tests::{sample_files, scratch};
use super::*;
use rars::{ArchiveVersion, Builder, Timestamp};

const WHEN: i64 = 1_700_000_000;

fn sample(version: ArchiveVersion) -> Builder {
    let mut b = Builder::new(version);
    let when = Some(Timestamp::from_unix_seconds(WHEN));
    b.add_directory(b"docs".to_vec(), when, None).unwrap();
    for (name, data) in sample_files() {
        b.add_bytes(name.as_bytes().to_vec(), data, when, None).unwrap();
    }
    b
}

/// The entries `wanted` read whole: (path, contents or the error).
fn read_back(p: &Path, wanted: &dyn Fn(usize) -> bool) -> Vec<(String, Result<Vec<u8>, String>)> {
    let l = open(p, &Meter::default()).unwrap();
    let mut out = Vec::new();
    each(p, &l, wanted, &Meter::default(), &mut |i, r| {
        let read = r.map_err(|e| format!("{e:?}")).and_then(|r| {
            let mut v = Vec::new();
            r.read_to_end(&mut v).map(|_| v).map_err(|e| e.to_string())
        });
        out.push((l.entries[i].path.clone(), read));
        Ok(())
    })
    .unwrap();
    out
}

fn all_right(read: &[(String, Result<Vec<u8>, String>)]) {
    let files = sample_files();
    assert_eq!(read.len(), files.len());
    for ((path, data), (name, right)) in read.iter().zip(&files) {
        assert_eq!(path, name);
        assert!(data.as_ref() == Ok(right), "{name}");
    }
}

#[test]
fn every_version_reads_back() {
    let d = scratch("rar-versions");
    for (n, v) in [ArchiveVersion::Rar20, ArchiveVersion::Rar29, ArchiveVersion::Rar50, ArchiveVersion::Rar70].into_iter().enumerate() {
        for solid in [false, true] {
            // By its contents: the name says nothing.
            let p = d.join(format!("{n}-{solid}.bin"));
            sample(v).solid(solid).write_to_path(&p, None).unwrap();
            let l = open(&p, &Meter::default()).unwrap();
            assert_eq!(l.format.label(), "RAR");
            assert_eq!((l.entries.len(), l.files()), (5, 4));
            assert!(l.entries[0].is_dir());
            let text = &l.entries[2];
            assert_eq!(text.size, Some(sample_files()[1].1.len() as u64));
            assert!(text.packed.unwrap() < text.size.unwrap() / 2, "{v:?}");
            assert!(text.method.starts_with('m'), "{}", text.method);
            assert_eq!(text.mtime, WHEN);
            all_right(&read_back(&p, &|_| true));
            // One alone, from the middle.
            let one = read_back(&p, &|i| i == 2);
            assert_eq!(one.len(), 1);
            assert!(one[0].1.as_ref() == Ok(&sample_files()[1].1));
        }
    }
}

#[test]
fn a_set_opens_from_any_volume() {
    let d = scratch("rar-set");
    let noise: Vec<u8> = sample_files()[2].1.clone();
    let mut b = Builder::new(ArchiveVersion::Rar50).store(true).volume_size(Some(20_000));
    b.add_bytes(b"noise.bin".to_vec(), noise.clone(), None, None).unwrap();
    b.add_bytes(b"after.txt".to_vec(), b"after".to_vec(), None, None).unwrap();
    let parts = b.write_volumes_to_path(&d.join("x.part1.rar"), false, &Default::default(), None).unwrap();
    assert!(parts.len() >= 4, "{parts:?}");
    for p in &parts {
        let r = read_back(p, &|_| true);
        assert_eq!(r.len(), 2);
        assert!(r[0].1.as_ref() == Ok(&noise));
        assert_eq!(r[1].1, Ok(b"after".to_vec()));
    }
    let all: u64 = parts.iter().map(|p| std::fs::metadata(p).unwrap().len()).sum();
    assert_eq!(open(&parts[1], &Meter::default()).unwrap().file_size, all);
    // All of them selected: the set is taken once.
    let mut chosen = parts.clone();
    chosen.push(d.join("other.rar"));
    assert_eq!(one_per_set(&chosen), [parts[0].clone(), d.join("other.rar")]);
    // One missing: an error, never a hang or half a file taken for whole.
    std::fs::remove_file(&parts[2]).unwrap();
    if let Ok(l) = open(&parts[0], &Meter::default()) {
        let r = crate::extract::test(&parts[0], &l, &Meter::default());
        assert!(r.is_err() || !r.unwrap().errors.is_empty());
    }
}

#[test]
fn a_damaged_entry_does_not_stop_the_others() {
    let d = scratch("rar-damage");
    let p = d.join("x.rar");
    let mut b = Builder::new(ArchiveVersion::Rar50).store(true);
    for n in 0..4u8 {
        b.add_bytes(format!("{n}.bin").into_bytes(), vec![b'A' + n; 5000], None, None).unwrap();
    }
    let mut bytes = b.to_bytes().unwrap();
    let at = bytes.windows(100).position(|w| w == [b'B'; 100]).unwrap();
    bytes[at + 50] ^= 1;
    std::fs::write(&p, bytes).unwrap();
    let l = open(&p, &Meter::default()).unwrap();
    let r = crate::extract::test(&p, &l, &Meter::default()).unwrap();
    assert_eq!(r.files, 3);
    assert_eq!(r.errors.len(), 1);
    assert_eq!(r.errors[0].0, "1.bin");
}

#[test]
fn encrypted_entries_ask_for_a_password() {
    let d = scratch("rar-password");
    let p = d.join("x.rar");
    let mut b = Builder::new(ArchiveVersion::Rar50);
    b.add_bytes(b"open.txt".to_vec(), b"open".to_vec(), None, None).unwrap();
    b.add_bytes(b"secret.txt".to_vec(), b"secret".to_vec(), None, None).unwrap();
    b.set_entry_encryption(b"secret.txt", Some(b"word".to_vec()), None).unwrap();
    b.write_to_path(&p, None).unwrap();
    let l = open(&p, &Meter::default()).unwrap();
    assert_eq!(l.entries.iter().map(|e| e.encrypted).collect::<Vec<_>>(), [false, true]);
    let with = |p: &str| Meter::with_password(Some(p.into()));
    assert_eq!(crate::extract::test(&p, &l, &Meter::default()), Err(Error::Password));
    assert_eq!(crate::extract::test(&p, &l, &with("other")), Err(Error::WrongPassword));
    let r = crate::extract::test(&p, &l, &with("word")).unwrap();
    assert_eq!((r.files, r.errors), (2, vec![]));
    // The names encrypted too.
    let q = d.join("y.rar");
    sample(ArchiveVersion::Rar50).password(Some(b"word".to_vec())).header_encryption(true).write_to_path(&q, None).unwrap();
    assert_eq!(open(&q, &Meter::default()), Err(Error::Password));
    assert_eq!(open(&q, &with("other")), Err(Error::WrongPassword));
    let l = open(&q, &with("word")).unwrap();
    assert!(crate::extract::test(&q, &l, &with("word")).unwrap().errors.is_empty());
    // RAR 4, which says less about its passwords.
    let q = d.join("z.rar");
    sample(ArchiveVersion::Rar29).password(Some(b"word".to_vec())).write_to_path(&q, None).unwrap();
    let l = open(&q, &Meter::default()).unwrap();
    assert_eq!(crate::extract::test(&q, &l, &with("other")), Err(Error::WrongPassword));
    assert!(crate::extract::test(&q, &l, &with("word")).unwrap().errors.is_empty());
}

#[test]
fn stopping_ends_the_decoder() {
    let d = scratch("rar-stop");
    let p = d.join("x.rar");
    let mut b = Builder::new(ArchiveVersion::Rar50).solid(true);
    for n in 0..6u8 {
        b.add_bytes(format!("{n}.bin").into_bytes(), vec![n; 20 << 20], None, None).unwrap();
    }
    b.write_to_path(&p, None).unwrap();
    let l = open(&p, &Meter::default()).unwrap();
    let meter = Meter::default();
    let mut seen = 0;
    let r = each(&p, &l, &|_| true, &meter, &mut |_, r| {
        seen += 1;
        let r = r?;
        let mut some = [0; 10];
        r.read_exact(&mut some).unwrap();
        if seen == 2 {
            meter.stop();
        }
        Ok(())
    });
    assert_eq!(r, Err(Error::Stopped));
    assert_eq!(seen, 2);
}

/// Every truncation and many changed bytes: errors, never a panic.
#[test]
fn damage_is_never_a_panic() {
    let d = scratch("rar-fuzz");
    for (n, v) in [ArchiveVersion::Rar29, ArchiveVersion::Rar50].into_iter().enumerate() {
        let mut b = Builder::new(v).solid(true);
        b.add_bytes(b"a.txt".to_vec(), sample_files()[1].1[..6000].to_vec(), None, None).unwrap();
        b.add_bytes(b"b.txt".to_vec(), b"second ".repeat(50), None, None).unwrap();
        let bytes = b.to_bytes().unwrap();
        let p = d.join(format!("{n}.rar"));
        let mut seed = 7u32;
        for round in 0..400 {
            let mut x = bytes.clone();
            if round % 4 == 0 {
                x.truncate(round * bytes.len() / 400);
            } else {
                for _ in 0..round % 4 {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    let at = 8 + (seed >> 8) as usize % (x.len() - 8);
                    x[at] ^= (seed >> 3) as u8 | 1;
                }
            }
            std::fs::write(&p, &x).unwrap();
            if let Ok(l) = open(&p, &Meter::default()) {
                let _ = crate::extract::test(&p, &l, &Meter::default());
            }
        }
    }
}

/// Real archives, tested whole: `RPACK_RAR=<folder>` (`cargo test -- --ignored rar_corpus`).
#[test]
#[ignore = "needs a folder of rar archives"]
fn rar_corpus() {
    let mut folders = vec![PathBuf::from(std::env::var("RPACK_RAR").unwrap())];
    while let Some(d) = folders.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                folders.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rar")) {
                let r = open(&p, &Meter::default()).and_then(|l| crate::extract::test(&p, &l, &Meter::default()));
                let name = p.file_name().unwrap().to_string_lossy().into_owned();
                match r {
                    Ok(r) if r.errors.is_empty() => println!("ok\t{name}\t{}\t{}", r.files, r.bytes),
                    Ok(r) => println!("ERR\t{name}\t{}\t{}\t{:?}", r.files, r.bytes, r.errors),
                    Err(e) => println!("ERR\t{name}\t\t\t{e:?}"),
                }
            }
        }
    }
}
