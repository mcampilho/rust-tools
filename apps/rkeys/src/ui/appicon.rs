//! The application icon (original artwork): a key cap on a dark rounded
//! tile, and a round blue badge with two chevrons: a key that types for you.
//! Drawn with tiny-skia at any size; used at runtime for the window and tray
//! icon and by `build.rs` for the `.ico` resource.
//!
//! Must stay self-contained (only `tiny_skia`) because `build.rs` includes it.

use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};

fn rounded(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.quad_to(x1, y0, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.quad_to(x1, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.quad_to(x0, y1, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.quad_to(x0, y0, x0 + r, y0);
    pb.close();
    pb.finish()
}

fn solid(r: u8, g: u8, b: u8, a: u8) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(r, g, b, a);
    p.anti_alias = true;
    p
}

/// Renders the icon at `n`×`n` pixels as straight (non-premultiplied) RGBA.
pub fn render(n: u32) -> Vec<u8> {
    let mut pm = Pixmap::new(n, n).expect("icon size");
    let s = n as f32 / 256.0;
    let id = Transform::identity();
    let mut fill = |p: Option<tiny_skia::Path>, paint: &Paint| {
        if let Some(p) = p {
            pm.fill_path(&p, paint, FillRule::Winding, id, None);
        }
    };
    fill(rounded(10.0 * s, 10.0 * s, 246.0 * s, 246.0 * s, 34.0 * s), &solid(0x26, 0x2B, 0x38, 255));
    // The key cap: its side, darker, and its top.
    fill(rounded(36.0 * s, 40.0 * s, 182.0 * s, 192.0 * s, 22.0 * s), &solid(0xA9, 0xB1, 0xC2, 255));
    fill(rounded(48.0 * s, 48.0 * s, 170.0 * s, 166.0 * s, 16.0 * s), &solid(0xF2, 0xF4, 0xF8, 255));
    // A letter on the key: a small "K" in lines.
    let mut pb = PathBuilder::new();
    pb.move_to(86.0 * s, 78.0 * s);
    pb.line_to(86.0 * s, 136.0 * s);
    pb.move_to(130.0 * s, 78.0 * s);
    pb.line_to(90.0 * s, 108.0 * s);
    pb.line_to(132.0 * s, 136.0 * s);
    if let Some(p) = pb.finish() {
        let mut st = Stroke { width: 13.0 * s, ..Stroke::default() };
        st.line_cap = tiny_skia::LineCap::Round;
        st.line_join = tiny_skia::LineJoin::Round;
        pm.stroke_path(&p, &solid(0x26, 0x2B, 0x38, 255), &st, id, None);
    }
    // The badge: a blue disc with two white chevrons, ringed by the tile's colour.
    let (cx, cy) = (186.0 * s, 186.0 * s);
    for (r, colour) in [(62.0, solid(0x26, 0x2B, 0x38, 255)), (50.0, solid(0x3D, 0x8B, 0xF2, 255))] {
        if let Some(p) = PathBuilder::from_circle(cx, cy, r * s) {
            pm.fill_path(&p, &colour, FillRule::Winding, id, None);
        }
    }
    let mut pb = PathBuilder::new();
    for dx in [-14.0, 10.0] {
        pb.move_to(cx + (dx - 10.0) * s, cy - 20.0 * s);
        pb.line_to(cx + (dx + 10.0) * s, cy);
        pb.line_to(cx + (dx - 10.0) * s, cy + 20.0 * s);
    }
    if let Some(p) = pb.finish() {
        let mut st = Stroke { width: 10.0 * s, ..Stroke::default() };
        st.line_cap = tiny_skia::LineCap::Round;
        st.line_join = tiny_skia::LineJoin::Round;
        pm.stroke_path(&p, &solid(0xFF, 0xFF, 0xFF, 255), &st, id, None);
    }
    // Un-premultiply for straight RGBA output.
    pm.pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn all_sizes_render() {
        for n in [16, 20, 24, 32, 48, 256] {
            let px = super::render(n);
            assert_eq!(px.len(), (n * n * 4) as usize);
            assert!(px.chunks(4).any(|p| p[3] == 255), "opaque pixels at {n}");
        }
    }
}
