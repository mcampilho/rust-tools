//! rview's file types for the Explorer integration of `rt-sys`
//! (`rt_sys::win::assoc`): "Open with rview" on their context menu, and
//! rview as their default viewer when asked.

pub use rt_sys::win::assoc::{list, open_default_apps, Error, Status};
use rt_sys::win::assoc::{Keys, Spec};

static SPEC: Spec = Spec {
    name: "rview",
    description: "A small, fast, portable document viewer.",
    exts: &[
        (".pdf", "rview.pdf"),
        (".md", "rview.md"),
        (".markdown", "rview.md"),
        (".html", "rview.html"),
        (".htm", "rview.html"),
        (".txt", "rview.txt"),
        (".log", "rview.txt"),
        (".csv", "rview.csv"),
        (".tsv", "rview.csv"),
        (".nfo", "rview.txt"),
        (".rst", "rview.txt"),
        (".adoc", "rview.txt"),
        (".asciidoc", "rview.txt"),
        (".tex", "rview.txt"),
        (".rtf", "rview.txt"),
        (".srt", "rview.txt"),
        (".vtt", "rview.txt"),
        (".ics", "rview.txt"),
        (".vcf", "rview.txt"),
        (".json", "rview.txt"),
        (".jsonl", "rview.txt"),
        (".ndjson", "rview.txt"),
        (".xml", "rview.txt"),
        (".yaml", "rview.txt"),
        (".yml", "rview.txt"),
        (".toml", "rview.txt"),
        (".ini", "rview.txt"),
        (".cfg", "rview.txt"),
        (".conf", "rview.txt"),
        (".env", "rview.txt"),
        (".properties", "rview.txt"),
        (".reg", "rview.txt"),
        (".svg", "rview.txt"),
        (".png", "rview.image"),
        (".jpg", "rview.image"),
        (".jpeg", "rview.image"),
        (".jpe", "rview.image"),
        (".jfif", "rview.image"),
        (".gif", "rview.image"),
        (".bmp", "rview.image"),
        (".dib", "rview.image"),
        (".tif", "rview.image"),
        (".tiff", "rview.image"),
        (".ico", "rview.image"),
        (".webp", "rview.image"),
        (".heic", "rview.image"),
        (".heif", "rview.image"),
        (".avif", "rview.image"),
    ],
    progids: &[
        ("rview.pdf", "PDF Document"),
        ("rview.md", "Markdown Document"),
        ("rview.html", "HTML Document"),
        ("rview.txt", "Text Document"),
        ("rview.csv", "CSV Document"),
        ("rview.image", "Image"),
    ],
};

/// rview's file types, for the Default app panel (`rt_ui::assoc`).
pub fn spec() -> &'static Spec {
    &SPEC
}

/// The supported extensions.
pub fn extensions() -> Vec<&'static str> {
    SPEC.exts.iter().map(|(e, _)| *e).collect()
}

pub fn status(exe: &str) -> Status {
    rt_sys::win::assoc::status(&SPEC, &Keys::user(SPEC.name), exe)
}

pub fn register(exe: &str, verb: &str) -> Result<(), Error> {
    rt_sys::win::assoc::register(&SPEC, &Keys::user(SPEC.name), exe, verb)
}

/// Types that get the "Open with rview" entry but are never made rview's by `--associate`: other programs own them
/// (`.reg` merges into the registry when opened).
const NOT_BY_DEFAULT: &[&str] =
    &[".reg", ".svg", ".ics", ".vcf", ".rtf", ".json", ".xml", ".yaml", ".yml", ".toml", ".ini", ".cfg", ".conf"];

/// `--associate` leaves pictures to the program that shows them now, as those of `NOT_BY_DEFAULT`.
fn by_default(ext: &str) -> bool {
    !NOT_BY_DEFAULT.contains(&ext) && !crate::doc::picture::EXTENSIONS.contains(&ext.trim_start_matches('.'))
}

pub fn associate(exe: &str, verb: &str) -> Result<rt_sys::win::assoc::Defaults, Error> {
    let want: Vec<&str> = extensions().into_iter().filter(|e| by_default(e)).collect();
    rt_sys::win::assoc::set_defaults(&SPEC, &Keys::user(SPEC.name), exe, verb, &want)
}

pub fn unregister() -> Result<(), Error> {
    rt_sys::win::assoc::unregister(&SPEC, &Keys::user(SPEC.name))
}

/// The preview handler (`apps/rview/preview`): its DLL, and a COM class per kind of document with the file types
/// it previews. Its classes for HTML and text are not registered: Windows previews those itself.
const PREVIEW_DLL: &str = "rview_preview.dll";
const PREVIEWS: [(&str, &str, &[&str]); 3] = [
    ("{18D7BF79-9E94-415D-8D50-79DE29D7A167}", "rview PDF preview", &[".pdf", "rview.pdf", "SystemFileAssociations\\.pdf"]),
    (
        "{5F77E72F-CBE2-4BED-9B13-1F541E3E03DE}",
        "rview Markdown preview",
        &[".md", ".markdown", "rview.md", "SystemFileAssociations\\.md", "SystemFileAssociations\\.markdown"],
    ),
    (
        "{C6824252-DD0F-4438-9A2C-7C644E974E6B}",
        "rview CSV preview",
        &[".csv", ".tsv", "rview.csv", "SystemFileAssociations\\.csv", "SystemFileAssociations\\.tsv"],
    ),
];

/// The preview DLL inside rview.exe (see `build.rs`); empty in a build without it.
static EMBEDDED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/rview_preview.dll"));

/// Where the embedded DLL is written: `%LOCALAPPDATA%\rview\preview`.
fn preview_dir() -> Option<std::path::PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| std::path::PathBuf::from(d).join("rview").join("preview"))
}

/// The preview DLL to register: the one inside rview.exe, written out to [`preview_dir`], or else one beside
/// the program. `Ok(None)`: rview has none.
pub fn preview_dll(exe: &str) -> std::io::Result<Option<String>> {
    match preview_dir() {
        Some(dir) if !EMBEDDED.is_empty() => write_preview(&dir, EMBEDDED).map(|p| Some(p.display().to_string())),
        _ => {
            let dll = std::path::Path::new(exe).with_file_name(PREVIEW_DLL);
            Ok(dll.is_file().then(|| dll.display().to_string()))
        }
    }
}

/// Writes `bytes` to `dir` under a name of its own content (a DLL that Explorer has loaded cannot be replaced,
/// but another name can be written beside it), and deletes the other versions that are not in use.
fn write_preview(dir: &std::path::Path, bytes: &[u8]) -> std::io::Result<std::path::PathBuf> {
    let path = preview_path(dir, bytes);
    std::fs::create_dir_all(dir)?;
    if std::fs::read(&path).ok().as_deref() != Some(bytes) {
        let part = path.with_extension("part");
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, &path)?;
    }
    remove_previews(dir, Some(&path));
    Ok(path)
}

/// Where `bytes` are written in `dir`: a name of their own content (FNV-1a: a name per version, not a check
/// against tampering; the folder is the user's own).
fn preview_path(dir: &std::path::Path, bytes: &[u8]) -> std::path::PathBuf {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    dir.join(format!("rview_preview-{hash:016x}.dll"))
}

/// Deletes the written preview DLLs but `keep`; those in use stay until a later time.
fn remove_previews(dir: &std::path::Path, keep: Option<&std::path::Path>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let ours = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("rview_preview-"));
        if ours && Some(p.as_path()) != keep {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Registers the preview of PDF, Markdown and CSV files, all served by `dll`.
pub fn register_preview(dll: &str) -> Result<(), Error> {
    register_preview_in(&Keys::user(SPEC.name), dll)
}

fn register_preview_in(keys: &Keys, dll: &str) -> Result<(), Error> {
    for (clsid, name, targets) in PREVIEWS {
        rt_sys::win::assoc::register_preview(keys, clsid, name, dll, targets)?;
    }
    Ok(())
}

/// Brings a registered preview up to date with the one inside this rview, when rview starts: after an update
/// (`scoop update`, Check for Updates, a new rview.exe) the preview pane would keep the old handler until the next
/// `--register`. Nothing happens when the preview is not registered, or is this one already.
pub fn refresh_preview() {
    if let Some(dir) = preview_dir() {
        let _ = refresh_preview_in(&Keys::user(SPEC.name), &dir, EMBEDDED);
    }
}

/// [`refresh_preview`] with its registry keys, folder and DLL; whether it registered anew.
fn refresh_preview_in(keys: &Keys, dir: &std::path::Path, bytes: &[u8]) -> bool {
    if bytes.is_empty() {
        return false;
    }
    let ours = preview_path(dir, bytes).display().to_string();
    if rt_sys::win::assoc::preview_status(keys, PREVIEWS[0].0, &ours) != Status::Elsewhere {
        return false;
    }
    match write_preview(dir, bytes) {
        Ok(p) => register_preview_in(keys, &p.display().to_string()).is_ok(),
        Err(_) => false,
    }
}

/// Takes the preview handler out of the registry and deletes the DLLs rview wrote (those Explorer still has
/// loaded go at the next `--register` or `--unregister`).
pub fn unregister_preview() -> Result<(), Error> {
    for (clsid, _, targets) in PREVIEWS {
        rt_sys::win::assoc::unregister_preview(&Keys::user(SPEC.name), clsid, targets)?;
    }
    if let Some(dir) = preview_dir() {
        remove_previews(&dir, None);
        let _ = std::fs::remove_dir(&dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_image_type_is_listed_and_none_is_taken_by_associate() {
        for e in crate::doc::picture::EXTENSIONS {
            let ext = format!(".{e}");
            assert!(super::SPEC.exts.contains(&(ext.as_str(), "rview.image")), "{ext}");
            assert!(!super::by_default(&ext));
        }
        assert!(super::by_default(".pdf") && !super::by_default(".reg"));
    }

    #[test]
    fn the_preview_classes_are_the_ones_the_dll_serves() {
        use rview_preview::{Kind, CLASSES};
        let of = |k: Kind| CLASSES.iter().find(|(c, _)| *c == k).map(|(_, id)| *id);
        let ours: Vec<&str> = super::PREVIEWS.iter().map(|p| p.0).collect();
        assert_eq!(ours, [of(Kind::Pdf), of(Kind::Markdown), of(Kind::Csv)].map(Option::unwrap));
    }

    #[test]
    fn a_registered_preview_is_brought_up_to_date_and_nothing_else_is() {
        use super::{refresh_preview_in, register_preview_in, Keys, Status, PREVIEWS};
        use rt_sys::win::assoc::preview_status;
        let root = format!("Software\\rview-test-refresh-{}", std::process::id());
        let keys = Keys {
            classes: format!("{root}\\Classes"),
            app: format!("{root}\\App"),
            registered: format!("{root}\\RegisteredApplications"),
            file_exts: format!("{root}\\FileExts"),
            preview_handlers: format!("{root}\\PreviewHandlers"),
        };
        let dir = std::env::temp_dir().join(format!("rview-refresh-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!refresh_preview_in(&keys, &dir, b"new"), "not registered: left alone");
        assert!(!dir.exists(), "and nothing written");
        register_preview_in(&keys, "C:\\old\\rview_preview-0.dll").unwrap();
        assert!(refresh_preview_in(&keys, &dir, b"new"));
        let ours = super::preview_path(&dir, b"new").display().to_string();
        for (clsid, _, _) in PREVIEWS {
            assert_eq!(preview_status(&keys, clsid, &ours), Status::Here, "{clsid}");
        }
        assert!(!refresh_preview_in(&keys, &dir, b"new"), "already this one");
        assert!(!refresh_preview_in(&keys, &dir, b""), "a build without the DLL changes nothing");
        let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
        // SAFETY: a key of this test's own, under the current user.
        unsafe {
            windows_sys::Win32::System::Registry::RegDeleteTreeW(windows_sys::Win32::System::Registry::HKEY_CURRENT_USER, wide.as_ptr())
        };
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_written_preview_keeps_one_version_and_its_name_follows_the_content() {
        let dir = std::env::temp_dir().join(format!("rview-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = super::write_preview(&dir, b"one").unwrap();
        assert_eq!(super::write_preview(&dir, b"one").unwrap(), a, "the same content keeps its file");
        let b = super::write_preview(&dir, b"two").unwrap();
        assert_ne!(a, b);
        assert!(!a.exists(), "the old version is deleted when not in use");
        assert_eq!(std::fs::read(&b).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        super::remove_previews(&dir, None);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
