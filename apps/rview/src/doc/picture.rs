//! Image files opened as documents: which ones, and the previous and next one of a folder.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// The image types opened as pictures (`.svg` is shown as text). HEIC and AVIF need the codec that Windows
/// offers in its Store; Linux has none.
#[cfg(windows)]
pub const EXTENSIONS: &[&str] =
    &["png", "jpg", "jpeg", "jpe", "jfif", "gif", "bmp", "dib", "tif", "tiff", "ico", "webp", "heic", "heif", "avif"];
#[cfg(not(windows))]
pub const EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "jpe", "jfif", "gif", "bmp", "dib", "tif", "tiff", "ico", "webp"];

/// The filter of the Open dialog.
pub fn patterns() -> String {
    EXTENSIONS.iter().map(|e| format!("*.{e}")).collect::<Vec<_>>().join(";")
}

/// The image after (`dir` > 0) or before `path` in its folder, by name; `None` at either end. Reads the folder:
/// not for the window's thread.
pub fn neighbour(path: &Path, dir: i32) -> Option<PathBuf> {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let order = |a: &str, b: &str| rt_core::natural::cmp(a, b).then_with(|| a.cmp(b));
    let here = name(path);
    let wanted = if dir > 0 { Ordering::Greater } else { Ordering::Less };
    std::fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| super::Kind::of(p) == super::Kind::Image && order(&name(p), &here) == wanted)
        .min_by(|a, b| if dir > 0 { order(&name(a), &name(b)) } else { order(&name(b), &name(a)) })
        .filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_go_by_name_and_stop_at_the_ends() {
        let dir = std::env::temp_dir().join(format!("rview-next-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["p10.png", "P2.JPG", "p1.png", "notes.txt", "p3.svg"] {
            std::fs::write(dir.join(n), b"x").unwrap();
        }
        let step = |from: &str, d: i32| neighbour(&dir.join(from), d).map(|p| p.file_name().unwrap().to_string_lossy().into_owned());
        assert_eq!(step("p1.png", 1).as_deref(), Some("P2.JPG"));
        assert_eq!(step("P2.JPG", 1).as_deref(), Some("p10.png"));
        assert_eq!(step("p10.png", 1), None);
        assert_eq!(step("p10.png", -1).as_deref(), Some("P2.JPG"));
        assert_eq!(step("p1.png", -1), None);
        // From one that is no longer there.
        assert_eq!(step("p5.png", 1).as_deref(), Some("p10.png"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
