//! The font families installed, for a font chooser drawn by the app, and the
//! file of a family (to show it, or to use it).

use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    pub name: String,
    /// Every character as wide as the others (a font for code).
    pub mono: bool,
}

/// The families installed, sorted by name, each once.
pub fn families() -> Vec<Family> {
    let mut v = installed();
    v.sort_by_key(|a| a.name.to_lowercase());
    v.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    v
}

/// The file of the family `face`, or None when it is not installed (or is
/// not in a file the app can read).
pub fn file(face: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    return super::win::dialogs::font_file(face);
    #[cfg(target_os = "linux")]
    return super::linux::font_file(face);
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = face;
        None
    }
}

#[cfg(windows)]
fn installed() -> Vec<Family> {
    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::Graphics::Gdi::{EnumFontFamiliesExW, GetDC, ReleaseDC, LOGFONTW, TEXTMETRICW};
    unsafe extern "system" fn each(lf: *const LOGFONTW, _tm: *const TEXTMETRICW, kind: u32, out: LPARAM) -> i32 {
        const RASTER: u32 = 1;
        const FIXED_PITCH: u8 = 1;
        // SAFETY: the system passes a valid LOGFONTW, and `out` is the Vec given below, alive during the call.
        let (lf, out) = unsafe { (&*lf, &mut *(out as *mut Vec<Family>)) };
        let name = super::win::from_wide(&lf.lfFaceName);
        // '@' names are the same fonts turned for vertical writing; raster fonts have no file to draw with.
        if !name.is_empty() && !name.starts_with('@') && kind & RASTER == 0 {
            out.push(Family { name, mono: lf.lfPitchAndFamily & 3 == FIXED_PITCH });
        }
        1
    }
    let mut out: Vec<Family> = Vec::new();
    // SAFETY: a zeroed LOGFONTW (DEFAULT_CHARSET, any face) asks for every family; the DC of the screen is released.
    unsafe {
        let mut lf: LOGFONTW = std::mem::zeroed();
        lf.lfCharSet = 1; // DEFAULT_CHARSET
        let dc = GetDC(std::ptr::null_mut());
        EnumFontFamiliesExW(dc, &lf, Some(each), &mut out as *mut Vec<Family> as LPARAM, 0);
        ReleaseDC(std::ptr::null_mut(), dc);
    }
    out
}

#[cfg(target_os = "linux")]
fn installed() -> Vec<Family> {
    let Ok(out) = std::process::Command::new("fc-list").args([":", "family", "spacing"]).output() else { return Vec::new() };
    String::from_utf8_lossy(&out.stdout).lines().filter_map(parse_fc_line).collect()
}

#[cfg(not(any(windows, target_os = "linux")))]
fn installed() -> Vec<Family> {
    Vec::new()
}

/// A line of `fc-list : family spacing`: "DejaVu Sans Mono,DejaVu Sans Mono Book:spacing=100".
#[cfg(any(target_os = "linux", test))]
fn parse_fc_line(line: &str) -> Option<Family> {
    let (names, rest) = line.split_once(':').unwrap_or((line, ""));
    let name = names.split(',').next()?.trim().to_string();
    // 100: mono; 90: dual (wide characters twice as wide), as good for code.
    let mono = rest.contains("spacing=100") || rest.contains("spacing=90");
    (!name.is_empty()).then_some(Family { name, mono })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fc_lines() {
        assert_eq!(
            parse_fc_line("DejaVu Sans Mono,DejaVu Sans Mono Book:spacing=100"),
            Some(Family { name: "DejaVu Sans Mono".into(), mono: true })
        );
        assert_eq!(parse_fc_line("Noto Sans"), Some(Family { name: "Noto Sans".into(), mono: false }));
        assert_eq!(parse_fc_line(":spacing=100"), None);
    }

    #[cfg(windows)]
    #[test]
    fn the_families_of_this_pc() {
        let f = families();
        assert!(f.iter().any(|f| f.name == "Consolas" && f.mono), "Consolas is on every Windows");
        assert!(f.iter().any(|f| f.name == "Segoe UI" && !f.mono));
        assert!(file("Consolas").is_some_and(|p| p.is_file()));
        assert!(f.windows(2).all(|w| w[0].name.to_lowercase() <= w[1].name.to_lowercase()));
    }
}
