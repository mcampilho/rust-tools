//! An image file shown as a document: whole in the window until it is zoomed, over squares where it is transparent.
//! It is kept like a PDF page (`Viewer::pdf`: one page of the picture's size, in its own pixels), so selecting a
//! rectangle and copying it work the same way.

use super::*;
use crate::media::Picture;
use std::rc::Rc;

/// The picture being shown, at its size and each time half of it.
pub(super) struct Shown {
    pub levels: Rc<Vec<Pixmap>>,
    see_through: bool,
}

impl Viewer {
    pub(super) fn picture_opened(&mut self, p: Picture) {
        let levels: Vec<Pixmap> = p.levels.into_iter().filter_map(pixmap).collect();
        self.pdf.sizes = vec![(p.size.0 as f32, p.size.1 as f32)];
        self.picture = Some(Shown { levels: Rc::new(levels), see_through: p.see_through });
        self.state = State::Ready(Content::Image);
    }

    /// The picture is larger than the window on one side or both: dragging moves it.
    pub fn picture_overflows(&self) -> bool {
        self.kind == Kind::Image && (self.overflows(Axis::Horizontal) || self.overflows(Axis::Vertical))
    }

    /// There is more of the document than fits in the window.
    pub fn overflows(&self, axis: Axis) -> bool {
        match axis {
            Axis::Horizontal => self.content.0 > self.view.w + 0.5,
            Axis::Vertical => self.content.1 > self.view.h + 0.5,
        }
    }

    /// Where the picture is at a zoom, in document coordinates: centred in the window when it is smaller.
    pub(super) fn picture_rect(&self, zoom: f32) -> Rect {
        let (w, h) = self.pdf.sizes.first().copied().unwrap_or((1.0, 1.0));
        let (pw, ph) = ((w * zoom).round().max(1.0), (h * zoom).round().max(1.0));
        Rect::new(((self.view.w - pw) / 2.0).max(0.0).round(), ((self.view.h - ph) / 2.0).max(0.0).round(), pw, ph)
    }

    pub(super) fn draw_picture(&mut self, g: &mut Gfx, area: Rect, th: &Theme, s: f32) {
        g.fill_rect(area, th.canvas);
        let Some(&(w, h)) = self.pdf.sizes.first() else { return };
        if self.fit {
            // Whole, and never larger than it is. One pixel of the picture is one of the screen at 100 %.
            self.zoom = (area.w / w).min(area.h / h).clamp(MIN_PICTURE_ZOOM, 1.0);
        }
        let rect = self.picture_rect(self.zoom);
        self.content = (rect.w, rect.h);
        settle(&mut self.restore, &mut self.scroll, self.content, self.view);
        self.pdf.rects = vec![rect];
        let dest = Rect::new(rect.x + area.x - self.scroll.0, rect.y + area.y - self.scroll.1, rect.w, rect.h);
        let Some(shown) = &self.picture else { return };
        if shown.see_through {
            squares(g, dest, area, (8.0 * s).round().max(4.0), th.dark);
        }
        if let Some(p) = shown.levels.iter().rev().find(|p| p.width() as f32 >= rect.w - 0.5).or(shown.levels.first()) {
            g.draw_image(p, dest);
        }
        if let Some(r) = self.pdf_region(0) {
            let cut = Rect::new(dest.x + r.x * self.zoom, dest.y + r.y * self.zoom, r.w * self.zoom, r.h * self.zoom);
            g.fill_rect(cut, th.selection);
            g.stroke_rrect(cut, 0.0, 1.0, Color::rgb(0x3390FF));
        }
    }
}

/// The squares seen through a transparent picture, where it is inside the window.
fn squares(g: &mut Gfx, dest: Rect, area: Rect, side: f32, dark: bool) {
    let (a, b) = if dark { (0x3C3C3C, 0x4C4C4C) } else { (0xFFFFFF, 0xDDDDDD) };
    let (x0, y0) = (dest.x.max(area.x), dest.y.max(area.y));
    let (x1, y1) = (dest.right().min(area.right()), dest.bottom().min(area.bottom()));
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    g.fill_rect(Rect::new(x0, y0, x1 - x0, y1 - y0), Color::rgb(a));
    // The squares go with the picture when it moves.
    let mut row = ((y0 - dest.y) / side).floor();
    while dest.y + row * side < y1 {
        let mut col = ((x0 - dest.x) / side).floor();
        if (row + col).rem_euclid(2.0) < 0.5 {
            col += 1.0;
        }
        while dest.x + col * side < x1 {
            let (l, t) = ((dest.x + col * side).max(x0), (dest.y + row * side).max(y0));
            let (r, u) = ((dest.x + (col + 1.0) * side).min(x1), (dest.y + (row + 1.0) * side).min(y1));
            g.fill_rect(Rect::new(l, t, r - l, u - t), Color::rgb(b));
            col += 2.0;
        }
        row += 1.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::Bitmap;

    const AREA: Rect = Rect { x: 0.0, y: 0.0, w: 800.0, h: 600.0 };

    /// A picture whose colours say where each pixel is; the right half transparent if asked.
    fn open(w: u32, h: u32, see_through: bool) -> Option<(Viewer, Gfx, Media)> {
        let mut g = Gfx::new().ok()?;
        g.resize(800, 600);
        let mut v = Viewer::new(true);
        v.begin(Path::new("a.png"), false, None);
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let p = [(x * 255 / w) as u8, (y * 255 / h) as u8, 60, 255];
                rgba.extend(if see_through && x >= w / 2 { [0; 4] } else { p });
            }
        }
        v.picture_opened(Picture { size: (w, h), levels: vec![Bitmap { w, h, rgba }], see_through });
        let media = Media::start(std::sync::Arc::new(|| {}));
        v.draw(&mut g, AREA, &Theme::new(true), 1.0, &media);
        Some((v, g, media))
    }

    #[test]
    fn a_large_picture_fits_and_a_small_one_keeps_its_size() {
        let Some((v, _, _)) = open(1600, 600, false) else { return };
        assert_eq!((v.zoom, v.pdf.rects[0]), (0.5, Rect::new(0.0, 150.0, 800.0, 300.0)));
        assert!(!v.picture_overflows());
        assert!(v.status().iter().any(|s| s.contains("1600 × 600")), "{:?}", v.status());
        let Some((v, _, _)) = open(100, 50, false) else { return };
        assert_eq!((v.zoom, v.pdf.rects[0]), (1.0, Rect::new(350.0, 275.0, 100.0, 50.0)));
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let Some((mut v, mut g, media)) = open(1600, 1200, false) else { return };
        assert_eq!(v.zoom, 0.5);
        // The pixel of the picture under a point of the window.
        let under = |v: &Viewer, x: f32, y: f32| {
            let r = v.pdf.rects[0];
            ((x + v.scroll.0 - r.x) / v.zoom, (y + v.scroll.1 - r.y) / v.zoom)
        };
        let before = under(&v, 600.0, 200.0);
        for z in [1.0, 3.0, 0.75] {
            v.set_zoom(z, Some((600.0, 200.0)));
            v.draw(&mut g, AREA, &Theme::new(false), 1.0, &media);
            let now = under(&v, 600.0, 200.0);
            assert!((now.0 - before.0).abs() < 3.0 && (now.1 - before.1).abs() < 3.0, "{z}: {before:?} {now:?}");
            assert!(v.picture_overflows());
        }
        v.fit_width();
        v.draw(&mut g, AREA, &Theme::new(false), 1.0, &media);
        assert_eq!(v.zoom, 0.5);
        // Down from a fit below the smallest step it still gets smaller, and never larger.
        let Some((mut v, mut g, media)) = open(20_000, 10, false) else { return };
        assert_eq!(v.zoom, 0.04);
        v.zoom_step(-1, None);
        v.draw(&mut g, AREA, &Theme::new(false), 1.0, &media);
        assert!(v.zoom < 0.04);
    }

    #[test]
    fn copying_takes_the_rectangle_or_the_whole_picture() {
        let Some((mut v, mut g, _)) = open(400, 200, false) else { return };
        // Centred at (200, 200).
        v.select_press(&mut g, 210.0, 220.0, false, false, 1);
        v.select_drag(&mut g, 240.0, 230.0);
        let img = v.payload(false).and_then(|p| p.image).expect("a picture");
        assert_eq!((img.w, img.h), (30, 10));
        assert_eq!(&img.rgba[..3], &[(10 * 255 / 400) as u8, (20 * 255 / 200) as u8, 60]);
        v.select_all();
        let img = v.payload(false).and_then(|p| p.image).expect("a picture");
        assert_eq!((img.w, img.h), (400, 200));
        assert!(v.payload(true).is_none(), "there is no text to copy");
    }

    /// Writes how pictures look to `target/screens/picture-*.png`: `-- --ignored picture_screens`.
    #[test]
    #[ignore]
    fn picture_screens() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screens");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, dark, zoom) in [("fit", true, None), ("light", false, None), ("zoomed", true, Some(3.0))] {
            let Some((mut v, mut g, media)) = open(1200, 700, true) else { return };
            if let Some(z) = zoom {
                v.set_zoom(z, Some((400.0, 300.0)));
            }
            v.draw(&mut g, AREA, &Theme::new(dark), 1.0, &media);
            v.select_press(&mut g, 300.0, 200.0, false, true, 1);
            v.select_drag(&mut g, 500.0, 300.0);
            v.draw(&mut g, AREA, &Theme::new(dark), 1.0, &media);
            g.pix.save_png(dir.join(format!("picture-{name}.png"))).unwrap();
        }
    }
}
