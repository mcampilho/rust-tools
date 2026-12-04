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
    ],
    progids: &[
        ("rview.pdf", "PDF Document"),
        ("rview.md", "Markdown Document"),
        ("rview.html", "HTML Document"),
        ("rview.txt", "Text Document"),
        ("rview.csv", "CSV Document"),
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

pub fn associate(exe: &str, verb: &str) -> Result<rt_sys::win::assoc::Defaults, Error> {
    rt_sys::win::assoc::associate(&SPEC, &Keys::user(SPEC.name), exe, verb)
}

pub fn unregister() -> Result<(), Error> {
    rt_sys::win::assoc::unregister(&SPEC, &Keys::user(SPEC.name))
}

/// The preview handler of PDF files (`apps/rview/preview`): its COM class, its DLL, and the file types it
/// previews.
pub const PREVIEW_CLSID: &str = "{18D7BF79-9E94-415D-8D50-79DE29D7A167}";
const PREVIEW_DLL: &str = "rview_preview.dll";
const PREVIEW_TARGETS: [&str; 3] = [".pdf", "rview.pdf", "SystemFileAssociations\\.pdf"];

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
    // FNV-1a: a name per content, not a check against tampering (the folder is the user's own).
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    let path = dir.join(format!("rview_preview-{hash:016x}.dll"));
    std::fs::create_dir_all(dir)?;
    if std::fs::read(&path).ok().as_deref() != Some(bytes) {
        let part = path.with_extension("part");
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, &path)?;
    }
    remove_previews(dir, Some(&path));
    Ok(path)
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

pub fn register_preview(dll: &str) -> Result<(), Error> {
    rt_sys::win::assoc::register_preview(&Keys::user(SPEC.name), PREVIEW_CLSID, "rview PDF preview", dll, &PREVIEW_TARGETS)
}

/// Takes the preview handler out of the registry and deletes the DLLs rview wrote (those Explorer still has
/// loaded go at the next `--register` or `--unregister`).
pub fn unregister_preview() -> Result<(), Error> {
    rt_sys::win::assoc::unregister_preview(&Keys::user(SPEC.name), PREVIEW_CLSID, &PREVIEW_TARGETS)?;
    if let Some(dir) = preview_dir() {
        remove_previews(&dir, None);
        let _ = std::fs::remove_dir(&dir);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_preview_class_is_the_one_the_dll_serves() {
        assert_eq!(super::PREVIEW_CLSID, rview_preview::CLSID);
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
