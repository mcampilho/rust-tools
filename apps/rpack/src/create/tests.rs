use super::*;
use crate::archive::tests::{sample_files, scratch};
use crate::archive::{open, Container, Format};
use crate::extract::{extract, test, Job, Overwrite};

/// The sample files in a folder `src` inside `d`, plus an empty folder.
fn source(d: &Path) -> PathBuf {
    let src = d.join("src");
    for (name, data) in sample_files() {
        let p = src.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }
    fs::create_dir_all(src.join("nothing")).unwrap();
    src
}

fn check(dest: &Path) {
    for (name, data) in sample_files() {
        assert!(fs::read(dest.join("src").join(name)).unwrap() == data, "{name}");
    }
    assert!(dest.join("src/nothing").is_dir());
}

#[test]
fn every_kind_reads_back() {
    let d = scratch("create");
    let src = source(&d);
    for kind in Kind::ALL.into_iter().filter(|k| !k.needs_one_file()) {
        for level in [Level::Store, Level::Fastest, Level::Normal] {
            for solid in [true, false] {
                if solid && kind != Kind::SevenZ {
                    continue;
                }
                let name = format!("a-{}-{level:?}-{solid}.{}", kind.ext().replace('.', "-"), kind.ext());
                let out = d.join(&name);
                let spec = Spec { kind, level, solid, ..Spec::default() };
                let made = create(std::slice::from_ref(&src), &out, &spec, &Meter::default()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                assert_eq!((made.files, made.dirs), (4, 4), "{name}");
                assert!(made.size > 0 && made.skipped.is_empty());
                let l = open(&out, &Meter::default()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
                let want = match kind {
                    Kind::SevenZ => Format { container: Container::SevenZ, codec: None },
                    Kind::Zip => Format { container: Container::Zip, codec: None },
                    Kind::Tar(c) => Format { container: Container::Tar, codec: c },
                    Kind::Single(_) => unreachable!(),
                };
                assert_eq!(l.format, want, "{name}");
                let x = d.join(format!("x-{name}"));
                let r = extract(
                    &out,
                    &l,
                    &Job { dest: x.clone(), wanted: None, strip: String::new(), overwrite: Overwrite::Replace },
                    &Meter::default(),
                )
                .unwrap();
                assert!(r.errors.is_empty(), "{name}: {r:?}");
                check(&x);
                assert!(test(&out, &l, &Meter::default()).unwrap().errors.is_empty(), "{name}");
                // No temporary file is left beside it.
                assert!(!temp_of(&out).exists());
            }
        }
    }
}

#[test]
fn zip_methods_and_single_files() {
    let d = scratch("create-zip");
    let src = source(&d);
    for m in ZipMethod::ALL {
        let out = d.join(format!("{}.zip", m.label()));
        create(std::slice::from_ref(&src), &out, &Spec { kind: Kind::Zip, zip_method: m, ..Spec::default() }, &Meter::default()).unwrap();
        let l = open(&out, &Meter::default()).unwrap();
        assert!(test(&out, &l, &Meter::default()).unwrap().errors.is_empty(), "{m:?}");
    }
    // Each 7z method, solid and not, reads back the same files.
    for m in SevenMethod::ALL {
        for solid in [true, false] {
            let name = format!("{}-{solid}.7z", m.label());
            let out = d.join(&name);
            let spec = Spec { kind: Kind::SevenZ, seven_method: m, solid, level: Level::Fast, ..Spec::default() };
            create(std::slice::from_ref(&src), &out, &spec, &Meter::default()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
            let l = open(&out, &Meter::default()).unwrap();
            let x = d.join(format!("x-{name}"));
            let r = extract(
                &out,
                &l,
                &Job { dest: x.clone(), wanted: None, strip: String::new(), overwrite: Overwrite::Replace },
                &Meter::default(),
            )
            .unwrap();
            assert!(r.errors.is_empty(), "{name}: {r:?}");
            check(&x);
        }
    }
    let file = src.join("docs/text.txt");
    for kind in Kind::ALL.into_iter().filter(|k| k.needs_one_file()) {
        let out = d.join(suggested_name(std::slice::from_ref(&file), kind));
        create(std::slice::from_ref(&file), &out, &Spec { kind, ..Spec::default() }, &Meter::default()).unwrap();
        let l = open(&out, &Meter::default()).unwrap();
        assert_eq!(l.entries[0].path, "text.txt", "{kind:?}");
        let x = d.join(format!("x-{}", kind.ext()));
        extract(&out, &l, &Job { dest: x.clone(), wanted: None, strip: String::new(), overwrite: Overwrite::Replace }, &Meter::default())
            .unwrap();
        assert!(fs::read(x.join("text.txt")).unwrap() == sample_files()[1].1);
    }
    assert!(create(
        &[src.clone(), file.clone()],
        &d.join("two.gz"),
        &Spec { kind: Kind::Single(Codec::Gzip), ..Spec::default() },
        &Meter::default()
    )
    .is_err());
}

#[test]
fn names_and_stopping() {
    let d = scratch("create-names");
    let src = source(&d);
    assert_eq!(suggested_name(std::slice::from_ref(&src), Kind::SevenZ), "src.7z");
    assert_eq!(suggested_name(&[src.join("readme.txt")], Kind::Zip), "readme.zip");
    assert_eq!(suggested_name(&[src.join("readme.txt")], Kind::Single(Codec::Xz)), "readme.txt.xz");
    assert_eq!(suggested_name(&[src.join("readme.txt"), src.join("docs")], Kind::Tar(Some(Codec::Zstd))), "src.tar.zst");
    assert_eq!(Kind::from_key("tar.gz"), Some(Kind::Tar(Some(Codec::Gzip))));
    let m = Meter::default();
    m.stop();
    let out = d.join("stopped.7z");
    assert_eq!(create(std::slice::from_ref(&src), &out, &Spec::default(), &m), Err(Error::Stopped));
    assert!(!out.exists() && !temp_of(&out).exists());
}

/// What each container keeps of a file's Unix permissions comes back when it is extracted.
#[cfg(unix)]
#[test]
fn unix_permissions_come_back() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch("create-modes");
    let src = d.join("src");
    fs::create_dir_all(&src).unwrap();
    let files = [("run.sh", 0o755), ("private.txt", 0o600), ("plain.txt", 0o644)];
    for (name, mode) in files {
        fs::write(src.join(name), name).unwrap();
        fs::set_permissions(src.join(name), fs::Permissions::from_mode(mode)).unwrap();
    }
    for kind in [Kind::SevenZ, Kind::Zip, Kind::Tar(None)] {
        let out = d.join(format!("a.{}", kind.ext()));
        create(std::slice::from_ref(&src), &out, &Spec { kind, ..Spec::default() }, &Meter::default()).unwrap();
        let l = open(&out, &Meter::default()).unwrap();
        let x = d.join(format!("x-{}", kind.ext()));
        let job = Job { dest: x.clone(), wanted: None, strip: String::new(), overwrite: Overwrite::Replace };
        assert!(extract(&out, &l, &job, &Meter::default()).unwrap().errors.is_empty(), "{}", kind.ext());
        for (name, mode) in files {
            let got = fs::metadata(x.join("src").join(name)).unwrap().permissions().mode() & 0o777;
            assert_eq!(got, mode, "{} {name}", kind.ext());
        }
    }
}

/// Archives for other programs to read: `RPACK_MADE=<folder>`, `RPACK_SOURCE=<what goes in them>`.
#[test]
#[ignore]
fn made_for_others() {
    let (Ok(out), Ok(src)) = (std::env::var("RPACK_MADE"), std::env::var("RPACK_SOURCE")) else { return };
    let (out, src) = (PathBuf::from(out), PathBuf::from(src));
    fs::create_dir_all(&out).unwrap();
    let make = |name: String, from: &Path, spec: Spec| {
        let t = std::time::Instant::now();
        let made = create(&[from.to_path_buf()], &out.join(&name), &spec, &Meter::default()).unwrap_or_else(|e| panic!("{name}: {e:?}"));
        println!("{name}: {} -> {} in {:?}", made.bytes, made.size, t.elapsed());
    };
    for m in [SevenMethod::Lz4, SevenMethod::Lz5, SevenMethod::Lizard] {
        for level in Level::ALL {
            for solid in [true, false] {
                let spec = Spec { kind: Kind::SevenZ, seven_method: m, level, solid, ..Spec::default() };
                make(format!("{}-{level:?}-{solid}.7z", m.label()), &src, spec);
            }
        }
    }
    let file = gather(std::slice::from_ref(&src)).0.into_iter().filter(|i| !i.dir).max_by_key(|i| i.size).unwrap().path;
    for c in [Codec::Lz5, Codec::Lizard] {
        make(format!("s.tar.{}", c.extensions().0[0]), &src, Spec { kind: Kind::Tar(Some(c)), ..Spec::default() });
        make(format!("big.{}", c.extensions().0[0]), &file, Spec { kind: Kind::Single(c), ..Spec::default() });
    }
}

/// LZ5 and Lizard at every kind of level, with contents around the limits of their blocks.
#[test]
fn lz5_and_lizard_blocks() {
    let text: Vec<u8> = (0..400_000u64).flat_map(|i| format!("{} line {i}\n", i * 7919 % 1000).into_bytes()).collect();
    let noise: Vec<u8> = (0..5_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13 ^ i >> 7) as u8).collect();
    let block = 4 << 20;
    for (f, codec, levels) in [
        (rt_lizard::Format::Lz5, Codec::Lz5, &[1, 4, 9, 12, 15][..]),
        (rt_lizard::Format::Lizard, Codec::Lizard, &[10, 17, 19, 21, 29, 32, 39, 41, 45, 49][..]),
    ] {
        // Each level on a thread of its own: the last ones are slow.
        std::thread::scope(|s| {
            for &level in levels {
                let (text, noise) = (&text, &noise);
                s.spawn(move || {
                    for data in [text, noise] {
                        // More than one block only at the first level and one in the middle.
                        let last = if [1, 9, 10, 41].contains(&level) { block + 1 } else { 262_145 };
                        for n in [0, 1, 12, 13, 20, 300, 70_000, 131_073, last] {
                            let data = &data[..n];
                            let mut e = rt_lizard::Encoder::new(Vec::new(), f, level, 1);
                            e.write_all(data).unwrap();
                            let packed = e.finish().unwrap();
                            let mut back = Vec::new();
                            crate::archive::codec::decoder(codec, &packed[..]).unwrap().read_to_end(&mut back).unwrap();
                            assert!(back == *data, "{f:?} {level} {n}");
                        }
                    }
                });
            }
        });
    }
}

#[test]
fn passwords() {
    let d = scratch("create-password");
    let src = source(&d);
    let word = "pão ✓ 1";
    let specs = [true, false].into_iter().flat_map(|solid| {
        SevenMethod::ALL.map(|seven_method| Spec { kind: Kind::SevenZ, level: Level::Fastest, seven_method, solid, ..Spec::default() })
    });
    let zips = ZipMethod::ALL.map(|zip_method| Spec { kind: Kind::Zip, level: Level::Fastest, zip_method, ..Spec::default() });
    let stored = [Kind::SevenZ, Kind::Zip].map(|kind| Spec { kind, level: Level::Store, ..Spec::default() });
    std::thread::scope(|s| {
        for (n, spec) in specs.chain(zips).chain(stored).enumerate() {
            let (d, src) = (&d, &src);
            s.spawn(move || {
                let out = d.join(format!("{n}.{}", spec.kind.ext()));
                let spec = Spec { password: if spec.kind == Kind::Zip { "a word" } else { word }.into(), ..spec };
                create(std::slice::from_ref(src), &out, &spec, &Meter::default()).unwrap_or_else(|e| panic!("{spec:?}: {e:?}"));
                let word = spec.password.as_str();
                let with = |p: &str| Meter::with_password(Some(p.into()));
                // 7z hides the names too.
                if spec.kind == Kind::SevenZ {
                    assert_eq!(open(&out, &Meter::default()), Err(Error::Password), "{spec:?}");
                    assert_eq!(open(&out, &with("other")), Err(Error::WrongPassword), "{spec:?}");
                }
                let l = open(&out, &with(word)).unwrap_or_else(|e| panic!("{spec:?}: {e:?}"));
                assert_eq!(test(&out, &l, &Meter::default()), Err(Error::Password), "{spec:?}");
                assert_eq!(test(&out, &l, &with("other")), Err(Error::WrongPassword), "{spec:?}");
                let x = d.join(format!("x{n}"));
                let job = Job { dest: x.clone(), wanted: None, strip: String::new(), overwrite: Overwrite::Replace };
                let r = extract(&out, &l, &job, &with(word)).unwrap_or_else(|e| panic!("{spec:?}: {e:?}"));
                assert!(r.errors.is_empty(), "{spec:?}: {r:?}");
                check(&x);
            });
        }
    });
    // Only where there is something to encrypt with.
    let tar = Spec { kind: Kind::Tar(None), password: word.into(), ..Spec::default() };
    assert_eq!(tar.password(), None);
    assert!(tar.portable_password() && !Spec { kind: Kind::Zip, ..tar }.portable_password());
}
