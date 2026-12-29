//! Background work on PDF pages and images. Windows has the engines built in
//! (nothing to ship): `Windows.Data.Pdf` and its imaging codecs (PNG, JPEG, GIF,
//! BMP, TIFF, ICO, WebP/HEIF when installed). Linux uses the hayro and image
//! crates. One worker thread owns the open PDF; page requests replace older
//! pending ones so scrolling never queues stale work.

use crate::doc::pdf::PageText;
use crate::i18n::tf;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};

/// Decoded pixels, premultiplied RGBA.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

pub enum Job {
    OpenPdf {
        path: PathBuf,
        gen: u64,
    },
    RenderPage {
        gen: u64,
        page: u32,
        width: u32,
    },
    Image {
        key: String,
        bytes: Vec<u8>,
    },
    /// An image file, opened as a document.
    OpenPicture {
        path: PathBuf,
        gen: u64,
    },
}

/// An image file opened as a document.
pub struct Picture {
    /// Its size in the file, in pixels.
    pub size: (u32, u32),
    /// The picture as in the file (smaller if it has more than `MAX_PIXELS`), then each time half the size, so that
    /// one much reduced on the screen neither shimmers nor takes long to draw.
    pub levels: Vec<Bitmap>,
    /// Parts of it are transparent.
    pub see_through: bool,
}

pub enum Done {
    PdfOpened {
        gen: u64,
        sizes: Vec<(f32, f32)>,
    },
    PdfFailed {
        gen: u64,
        message: String,
    },
    Page {
        gen: u64,
        page: u32,
        width: u32,
        bmp: Bitmap,
    },
    Image {
        key: String,
        bmp: Option<Bitmap>,
    },
    PictureOpened {
        gen: u64,
        picture: Picture,
    },
    PictureFailed {
        gen: u64,
        message: String,
    },
    /// The text of the PDF's pages (empty when it cannot be read).
    PdfText {
        gen: u64,
        pages: Vec<PageText>,
    },
}

type Queue = Arc<(Mutex<VecDeque<Job>>, Condvar)>;
type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Media {
    queue: Queue,
    pub rx: mpsc::Receiver<Done>,
    tx: mpsc::Sender<Done>,
    wake: Wake,
    /// Document whose text is wanted; an older read stops when this changes.
    text_gen: Arc<AtomicU64>,
}

/// Largest bitmap edge produced (larger pages are drawn scaled up).
pub const MAX_EDGE: u32 = 4096;
/// Most pixels kept of an image opened as a document (256 MB); a larger one is reduced to this.
const MAX_PIXELS: f64 = (64u32 << 20) as f64;

/// How much to reduce an image of a document (Markdown, HTML).
fn edge_scale(w: u32, h: u32) -> f64 {
    (MAX_EDGE as f64 / w.max(h).max(1) as f64).min(1.0)
}

/// How much to reduce an image opened as a document.
fn picture_scale(w: u32, h: u32) -> f64 {
    (MAX_PIXELS / (w as f64 * h as f64).max(1.0)).sqrt().min(1.0)
}

/// The picture at half the size, each pixel the average of four.
fn half(b: &Bitmap) -> Bitmap {
    let (sw, sh) = (b.w as usize, b.h as usize);
    let (w, h) = (sw.div_ceil(2), sh.div_ceil(2));
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let top = &b.rgba[y * 2 * sw * 4..][..sw * 4];
        let low = &b.rgba[(y * 2 + 1).min(sh - 1) * sw * 4..][..sw * 4];
        for x in 0..w {
            let (l, r) = (x * 8, (x * 2 + 1).min(sw - 1) * 4);
            for c in 0..4 {
                rgba.push(((top[l + c] as u32 + top[r + c] as u32 + low[l + c] as u32 + low[r + c] as u32 + 2) / 4) as u8);
            }
        }
    }
    Bitmap { w: w as u32, h: h as u32, rgba }
}

impl Picture {
    fn new(bmp: Bitmap, size: (u32, u32)) -> Picture {
        let see_through = bmp.rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 255);
        let mut levels = vec![bmp];
        while let Some(last) = levels.last().filter(|b| b.w.max(b.h) > 128) {
            let next = half(last);
            levels.push(next);
        }
        Picture { size, levels, see_through }
    }

    /// Reads and decodes an image file.
    fn open(path: &std::path::Path) -> Result<Picture, String> {
        let bytes = crate::doc::read(path)?;
        #[cfg(windows)]
        let decoded = winrt::decode_picture(&bytes).map_err(|e| e.message().to_string());
        #[cfg(not(windows))]
        let decoded = native::guard(|| native::decode_image(&bytes, picture_scale))
            .flatten()
            .ok_or_else(|| crate::i18n::tr("The file is damaged or protected."));
        decoded.map(|(bmp, size)| Picture::new(bmp, size)).map_err(|e| tf("This image cannot be opened: {}", &[&e]))
    }
}

impl Media {
    pub fn start(wake: Wake) -> Media {
        let queue: Queue = Arc::new((Mutex::new(VecDeque::new()), Condvar::new()));
        let (tx, rx) = mpsc::channel();
        let q = queue.clone();
        let (worker_tx, worker_wake) = (tx.clone(), wake.clone());
        std::thread::Builder::new().name("media".into()).spawn(move || worker(q, worker_tx, worker_wake)).expect("spawn media thread");
        Media { queue, rx, tx, wake, text_gen: Arc::new(AtomicU64::new(0)) }
    }

    /// Reads the text of a PDF on its own thread, so page rendering never
    /// waits for it. A file the reader cannot handle (even by panicking)
    /// only means that its text cannot be selected.
    pub fn read_pdf_text(&self, path: PathBuf, gen: u64, sizes: Vec<(f32, f32)>) {
        self.text_gen.store(gen, Ordering::Relaxed);
        let (tx, wake, current) = (self.tx.clone(), self.wake.clone(), self.text_gen.clone());
        let work = move || {
            let keep_going = || current.load(Ordering::Relaxed) == gen;
            let pages = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::doc::pdf::extract(&path, &sizes, &keep_going)));
            let pages = pages.ok().flatten().unwrap_or_default();
            if tx.send(Done::PdfText { gen, pages }).is_ok() {
                wake();
            }
        };
        let _ = std::thread::Builder::new().name("pdf-text".into()).stack_size(8 << 20).spawn(work);
    }

    pub fn send(&self, job: Job) {
        let (m, cv) = &*self.queue;
        if let Ok(mut q) = m.lock() {
            if matches!(job, Job::OpenPdf { .. } | Job::OpenPicture { .. }) {
                q.retain(|j| !matches!(j, Job::RenderPage { .. } | Job::OpenPdf { .. } | Job::OpenPicture { .. }));
            }
            q.push_back(job);
            cv.notify_one();
        }
    }

    /// Downloads images from the Internet (only when the user turned that on; the addresses have been vetted by
    /// `view::fetchable`) on up to three threads, and hands each to the worker to decode like a local one. An
    /// image that cannot be had is reported as one that failed.
    pub fn fetch_images(&self, keys: Vec<String>) {
        /// Largest download for one image.
        const LIMIT: usize = 24 << 20;
        let keys = Arc::new(Mutex::new(keys.into_iter().rev().collect::<Vec<_>>()));
        for _ in 0..3 {
            let (keys, queue, tx, wake) = (keys.clone(), self.queue.clone(), self.tx.clone(), self.wake.clone());
            let work = move || {
                while let Some(key) = keys.lock().ok().and_then(|mut k| k.pop()) {
                    let url = if key.starts_with("//") { format!("https:{key}") } else { key.clone() };
                    match rt_sys::net::get(&url, LIMIT, "rview").map(|r| r.body) {
                        Ok(bytes) if !bytes.is_empty() => {
                            let (m, cv) = &*queue;
                            if let Ok(mut q) = m.lock() {
                                q.push_back(Job::Image { key, bytes });
                                cv.notify_one();
                            }
                        }
                        _ => {
                            if tx.send(Done::Image { key, bmp: None }).is_ok() {
                                wake();
                            }
                        }
                    }
                }
            };
            if std::thread::Builder::new().name("images".into()).spawn(work).is_err() {
                break;
            }
        }
    }

    /// Replaces all pending page renders with `pages` (page, width), in order.
    pub fn request_pages(&self, gen: u64, pages: &[(u32, u32)]) {
        let (m, cv) = &*self.queue;
        if let Ok(mut q) = m.lock() {
            q.retain(|j| !matches!(j, Job::RenderPage { .. }));
            for &(page, width) in pages {
                q.push_back(Job::RenderPage { gen, page, width });
            }
            cv.notify_one();
        }
    }
}

/// An image decoded on the calling thread (for the manual printing test).
#[cfg(all(windows, test))]
pub fn decode_here(bytes: &[u8]) -> Option<Bitmap> {
    winrt::init();
    winrt::decode_bytes(bytes).ok()
}

/// A PDF opened for printing on the thread that prints (File › Print), not through the media worker.
#[cfg(windows)]
pub struct PdfSource {
    doc: windows::Data::Pdf::PdfDocument,
    /// Size of each page in device-independent pixels (96 per inch).
    pub sizes: Vec<(f32, f32)>,
}

#[cfg(windows)]
impl PdfSource {
    pub fn open(path: &std::path::Path) -> Result<PdfSource, String> {
        winrt::init();
        winrt::open_pdf(path).map(|(doc, sizes)| PdfSource { doc, sizes }).map_err(|e| e.to_string())
    }

    /// Page `page` (0-based) drawn `width` pixels wide.
    pub fn render(&self, page: u32, width: u32) -> Option<Bitmap> {
        winrt::render_page(&self.doc, page, width.clamp(16, MAX_EDGE)).ok()
    }
}

#[cfg(windows)]
mod winrt {
    use super::{edge_scale, picture_scale, Bitmap};
    use windows::core::{Interface, HSTRING};
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode,
        ExifOrientationMode,
    };
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};

    pub fn init() {
        // SAFETY: initializes COM for this worker thread (multithreaded apartment).
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
    }

    pub fn open_pdf(path: &std::path::Path) -> windows::core::Result<(PdfDocument, Vec<(f32, f32)>)> {
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(abs.as_path()))?.join()?;
        let doc = PdfDocument::LoadFromFileAsync(&file)?.join()?;
        let n = doc.PageCount()?;
        let mut sizes = Vec::with_capacity(n as usize);
        for i in 0..n {
            let s = doc.GetPage(i)?.Size()?;
            sizes.push((s.Width.max(1.0), s.Height.max(1.0)));
        }
        Ok((doc, sizes))
    }

    pub fn render_page(doc: &PdfDocument, page: u32, width: u32) -> windows::core::Result<Bitmap> {
        let p = doc.GetPage(page)?;
        let stream = InMemoryRandomAccessStream::new()?;
        let opts = PdfPageRenderOptions::new()?;
        opts.SetDestinationWidth(width)?;
        opts.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
        p.RenderWithOptionsToStreamAsync(&stream, &opts)?.join()?;
        decode(&stream.cast()?, |_, _| 1.0, ColorManagementMode::DoNotColorManage).map(|d| d.0)
    }

    pub fn decode_bytes(bytes: &[u8]) -> windows::core::Result<Bitmap> {
        decode(&stream_of(bytes)?, edge_scale, ColorManagementMode::DoNotColorManage).map(|d| d.0)
    }

    /// An image file: as many of its pixels as rview keeps, in the screen's colours (sRGB), and its size.
    pub fn decode_picture(bytes: &[u8]) -> windows::core::Result<(Bitmap, (u32, u32))> {
        let stream = stream_of(bytes)?;
        // An embedded profile that Windows cannot use is no reason not to show the picture.
        decode(&stream, picture_scale, ColorManagementMode::ColorManageToSRgb)
            .or_else(|_| decode(&stream, picture_scale, ColorManagementMode::DoNotColorManage))
    }

    fn stream_of(bytes: &[u8]) -> windows::core::Result<IRandomAccessStream> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(bytes)?;
        writer.StoreAsync()?.join()?;
        writer.FlushAsync()?.join()?;
        let _ = writer.DetachStream();
        stream.cast()
    }

    /// Decodes the first image of a file (of an icon, the largest), reduced by what `scale` says for its size;
    /// also that size.
    fn decode(
        stream: &IRandomAccessStream,
        scale: fn(u32, u32) -> f64,
        colors: ColorManagementMode,
    ) -> windows::core::Result<(Bitmap, (u32, u32))> {
        stream.Seek(0)?;
        let file = BitmapDecoder::CreateAsync(stream)?.join()?;
        let mut dec = file.GetFrameAsync(0)?.join()?;
        if file.FrameCount()? > 1 && file.DecoderInformation()?.CodecId()? == BitmapDecoder::IcoDecoderId()? {
            for i in 1..file.FrameCount()? {
                let f = file.GetFrameAsync(i)?.join()?;
                if f.PixelWidth()? > dec.PixelWidth()? {
                    dec = f;
                }
            }
        }
        let size = (dec.OrientedPixelWidth()?, dec.OrientedPixelHeight()?);
        let (mut w, mut h) = size;
        let k = scale(w, h);
        let t = BitmapTransform::new()?;
        if k < 1.0 {
            // The transform scales before orientation; use the raw size.
            let (rw, rh) = (dec.PixelWidth()?, dec.PixelHeight()?);
            t.SetScaledWidth(((rw as f64 * k).round() as u32).max(1))?;
            t.SetScaledHeight(((rh as f64 * k).round() as u32).max(1))?;
            t.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
            w = ((w as f64 * k).round() as u32).max(1);
            h = ((h as f64 * k).round() as u32).max(1);
        }
        let pd = dec
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Rgba8,
                BitmapAlphaMode::Premultiplied,
                &t,
                ExifOrientationMode::RespectExifOrientation,
                colors,
            )?
            .join()?;
        let data = pd.DetachPixelData()?;
        let rgba = data.as_slice().to_vec();
        if rgba.len() as u64 != w as u64 * h as u64 * 4 {
            return Err(windows::core::Error::from(windows::core::HRESULT(0x8007000Du32 as i32)));
        }
        Ok((Bitmap { w, h, rgba }, size))
    }
}

#[cfg(not(windows))]
mod native {
    use super::{Bitmap, MAX_EDGE};
    use hayro::hayro_interpret::font::FontQuery;
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
    use std::sync::Arc;

    /// Page sizes are in DIPs (1/96 in), as `Windows.Data.Pdf` gives them.
    const DIPS_PER_POINT: f32 = 96.0 / 72.0;

    /// Runs code from a library that may panic on a malformed file.
    pub fn guard<T>(f: impl FnOnce() -> T) -> Option<T> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
    }

    pub fn open_pdf(path: &std::path::Path) -> Result<(Pdf, Vec<(f32, f32)>), String> {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let damaged = || crate::i18n::tr("The file is damaged or protected.");
        let pdf = Pdf::new(data).map_err(|_| damaged())?;
        let sizes: Vec<(f32, f32)> = pdf
            .pages()
            .iter()
            .map(|p| p.render_dimensions())
            .map(|(w, h)| ((w * DIPS_PER_POINT).max(1.0), (h * DIPS_PER_POINT).max(1.0)))
            .collect();
        if sizes.is_empty() {
            return Err(damaged());
        }
        Ok((pdf, sizes))
    }

    pub fn render_page(pdf: &Pdf, page: u32, width: u32) -> Option<Bitmap> {
        let pages = pdf.pages();
        let p = pages.get(page as usize)?;
        let (w, h) = p.render_dimensions();
        let scale = (width as f32 / w).min(MAX_EDGE as f32 / h);
        let settings = InterpreterSettings {
            // Fonts that the PDF does not embed use the built-in standard ones.
            font_resolver: Arc::new(|query| match query {
                FontQuery::Standard(s) => Some(s.get_font_data()),
                FontQuery::Fallback(f) => Some(f.pick_standard_font().get_font_data()),
            }),
            ..Default::default()
        };
        let pixmap_settings = PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE };
        let px = render(p, &RenderCache::new(), &settings, &RenderSettings::default(), &pixmap_settings);
        Some(Bitmap { w: px.width() as u32, h: px.height() as u32, rgba: px.data_as_u8_slice().to_vec() })
    }

    /// Decodes an image, reduced by what `scale` says for its size; also that size.
    pub fn decode_image(bytes: &[u8], scale: fn(u32, u32) -> f64) -> Option<(Bitmap, (u32, u32))> {
        use image::{DynamicImage, ImageDecoder, ImageReader};
        let mut decoder = ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?.into_decoder().ok()?;
        let orientation = decoder.orientation().ok();
        let mut img = DynamicImage::from_decoder(decoder).ok()?;
        if let Some(o) = orientation {
            img.apply_orientation(o);
        }
        let size = (img.width(), img.height());
        let k = scale(size.0, size.1);
        if k < 1.0 {
            let to = |n: u32| ((n as f64 * k).round() as u32).max(1);
            img = img.thumbnail(to(size.0), to(size.1));
        }
        let mut rgba = img.into_rgba8();
        let (w, h) = rgba.dimensions();
        for p in rgba.pixels_mut() {
            let a = p[3] as u32;
            for c in &mut p.0[..3] {
                *c = (*c as u32 * a / 255) as u8;
            }
        }
        Some((Bitmap { w, h, rgba: rgba.into_raw() }, size))
    }
}

fn worker(queue: Queue, tx: mpsc::Sender<Done>, wake: Wake) {
    #[cfg(windows)]
    winrt::init();
    #[cfg(windows)]
    let mut pdf: Option<(u64, windows::Data::Pdf::PdfDocument)> = None;
    #[cfg(not(windows))]
    let mut pdf: Option<(u64, hayro::hayro_syntax::Pdf)> = None;
    loop {
        let job = {
            let (m, cv) = &*queue;
            let Ok(mut q) = m.lock() else { return };
            loop {
                if let Some(j) = q.pop_front() {
                    break j;
                }
                q = match cv.wait(q) {
                    Ok(q) => q,
                    Err(_) => return,
                };
            }
        };
        let done = match job {
            #[cfg(windows)]
            Job::OpenPdf { path, gen } => match winrt::open_pdf(&path) {
                Ok((doc, sizes)) => {
                    pdf = Some((gen, doc));
                    Done::PdfOpened { gen, sizes }
                }
                Err(e) => {
                    pdf = None;
                    Done::PdfFailed { gen, message: e.message().to_string() }
                }
            },
            #[cfg(windows)]
            Job::RenderPage { gen, page, width } => match &pdf {
                Some((g, doc)) if *g == gen => match winrt::render_page(doc, page, width.clamp(16, MAX_EDGE)) {
                    Ok(bmp) => Done::Page { gen, page, width, bmp },
                    Err(_) => continue,
                },
                _ => continue,
            },
            #[cfg(windows)]
            Job::Image { key, bytes } => Done::Image { key, bmp: winrt::decode_bytes(&bytes).ok() },
            #[cfg(not(windows))]
            Job::OpenPdf { path, gen } => {
                let opened =
                    native::guard(|| native::open_pdf(&path)).unwrap_or_else(|| Err(crate::i18n::tr("The file is damaged or protected.")));
                match opened {
                    Ok((doc, sizes)) => {
                        pdf = Some((gen, doc));
                        Done::PdfOpened { gen, sizes }
                    }
                    Err(message) => {
                        pdf = None;
                        Done::PdfFailed { gen, message }
                    }
                }
            }
            #[cfg(not(windows))]
            Job::RenderPage { gen, page, width } => match &pdf {
                Some((g, doc)) if *g == gen => match native::guard(|| native::render_page(doc, page, width.clamp(16, MAX_EDGE))) {
                    Some(Some(bmp)) => Done::Page { gen, page, width, bmp },
                    _ => continue,
                },
                _ => continue,
            },
            #[cfg(not(windows))]
            Job::Image { key, bytes } => {
                Done::Image { key, bmp: native::guard(|| native::decode_image(&bytes, edge_scale)).flatten().map(|d| d.0) }
            }
            Job::OpenPicture { path, gen } => match Picture::open(&path) {
                Ok(picture) => Done::PictureOpened { gen, picture },
                Err(message) => Done::PictureFailed { gen, message },
            },
        };
        if tx.send(done).is_err() {
            return;
        }
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn very_large_pictures_are_reduced() {
        assert_eq!(picture_scale(6000, 4000), 1.0);
        let k = picture_scale(30_000, 20_000);
        assert!(k < 0.34 && 30_000.0 * k * 20_000.0 * k <= MAX_PIXELS * 1.001);
        assert!((edge_scale(8192, 10) - 0.5).abs() < 1e-9);
    }

    /// A minimal one-page PDF (200 × 100 pt) with the word "Hello".
    fn tiny_pdf() -> Vec<u8> {
        let content = "BT /F1 36 Tf 20 35 Td (Hello) Tj ET";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_string(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
            "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut offsets = Vec::new();
        for (i, o) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let xref = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).bytes());
        for off in offsets {
            out.extend(format!("{off:010} 00000 n \n").bytes());
        }
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).bytes());
        out
    }

    fn next(m: &Media) -> Done {
        m.rx.recv_timeout(Duration::from_secs(20)).expect("media result")
    }

    #[test]
    fn renders_pdf_pages() {
        let path = std::env::temp_dir().join(format!("rview-test-{}.pdf", std::process::id()));
        std::fs::write(&path, tiny_pdf()).unwrap();
        let m = Media::start(Arc::new(|| {}));
        m.send(Job::OpenPdf { path: path.clone(), gen: 7 });
        match next(&m) {
            Done::PdfOpened { gen, sizes } => {
                assert_eq!(gen, 7);
                assert_eq!(sizes.len(), 1);
                // Points (1/72 in) become DIPs (1/96 in).
                assert!((sizes[0].0 - 266.67).abs() < 1.0 && (sizes[0].1 - 133.33).abs() < 1.0, "{sizes:?}");
            }
            _ => panic!("PDF not opened"),
        }
        m.request_pages(7, &[(0, 400)]);
        match next(&m) {
            Done::Page { page, width, bmp, .. } => {
                assert_eq!((page, width), (0, 400));
                // Scaling may round a pixel down.
                assert!(bmp.w.abs_diff(400) <= 1 && bmp.h.abs_diff(200) <= 1, "{}x{}", bmp.w, bmp.h);
                // White page with dark text pixels.
                let dark = bmp.rgba.chunks(4).filter(|p| p[0] < 100 && p[3] > 200).count();
                assert!(dark > 100, "text drawn ({dark} dark pixels)");
            }
            _ => panic!("page not rendered"),
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn broken_pdf_reports_an_error() {
        let path = std::env::temp_dir().join(format!("rview-bad-{}.pdf", std::process::id()));
        std::fs::write(&path, b"not a pdf").unwrap();
        let m = Media::start(Arc::new(|| {}));
        m.send(Job::OpenPdf { path: path.clone(), gen: 1 });
        assert!(matches!(next(&m), Done::PdfFailed { .. }));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn decodes_images() {
        let mut pm = tiny_skia::Pixmap::new(30, 20).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        let png = pm.encode_png().unwrap();
        let m = Media::start(Arc::new(|| {}));
        m.send(Job::Image { key: "k".into(), bytes: png });
        match next(&m) {
            Done::Image { key, bmp: Some(b) } => {
                assert_eq!((key.as_str(), b.w, b.h), ("k", 30, 20));
                assert_eq!(&b.rgba[..4], &[255, 0, 0, 255]);
            }
            _ => panic!("image not decoded"),
        }
        // The same as a file: all its pixels, then smaller ones.
        let dir = std::env::temp_dir().join(format!("rview-pic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut pm = tiny_skia::Pixmap::new(601, 300).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 255, 255));
        std::fs::write(dir.join("a.png"), pm.encode_png().unwrap()).unwrap();
        m.send(Job::OpenPicture { path: dir.join("a.png"), gen: 3 });
        match next(&m) {
            Done::PictureOpened { gen: 3, picture: p } => {
                assert_eq!((p.size, p.see_through), ((601, 300), false));
                let sizes: Vec<_> = p.levels.iter().map(|b| (b.w, b.h)).collect();
                assert_eq!(sizes, [(601, 300), (301, 150), (151, 75), (76, 38)]);
                assert!(p.levels.iter().all(|b| b.rgba.as_chunks::<4>().0.iter().all(|c| *c == [0, 0, 255, 255])));
            }
            _ => panic!("picture not opened"),
        }
        pm.fill(tiny_skia::Color::from_rgba8(0, 0, 255, 100));
        std::fs::write(dir.join("b.png"), pm.encode_png().unwrap()).unwrap();
        m.send(Job::OpenPicture { path: dir.join("b.png"), gen: 4 });
        assert!(matches!(next(&m), Done::PictureOpened { gen: 4, picture: Picture { see_through: true, .. } }));
        std::fs::write(dir.join("c.png"), b"not a picture").unwrap();
        for name in ["c.png", "missing.png"] {
            m.send(Job::OpenPicture { path: dir.join(name), gen: 5 });
            assert!(matches!(next(&m), Done::PictureFailed { gen: 5, .. }), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
        m.send(Job::Image { key: "bad".into(), bytes: b"<svg/>".to_vec() });
        assert!(matches!(next(&m), Done::Image { bmp: None, .. }));
    }
}
