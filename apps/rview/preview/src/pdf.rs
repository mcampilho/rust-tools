//! PDF pages through `Windows.Data.Pdf`, as rview's `media.rs` draws them, from bytes in memory (the host
//! gives a stream, not always a file).

use windows::core::Interface;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode,
};
use windows::Storage::Streams::{DataWriter, IRandomAccessStream, InMemoryRandomAccessStream};

/// A page drawn: `w` × `h` pixels, BGRA, top row first (as GDI takes them, upside down in its header).
pub struct Page {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

pub struct Pdf {
    doc: PdfDocument,
    /// Each page's size in DIPs (1/96 in).
    pub sizes: Vec<(f32, f32)>,
}

impl Pdf {
    pub fn load(bytes: &[u8]) -> windows::core::Result<Pdf> {
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream.GetOutputStreamAt(0)?)?;
        writer.WriteBytes(bytes)?;
        writer.StoreAsync()?.join()?;
        writer.FlushAsync()?.join()?;
        let _ = writer.DetachStream();
        stream.Seek(0)?;
        let doc = PdfDocument::LoadFromStreamAsync(&stream.cast::<IRandomAccessStream>()?)?.join()?;
        let n = doc.PageCount()?;
        let mut sizes = Vec::with_capacity(n as usize);
        for i in 0..n {
            let s = doc.GetPage(i)?.Size()?;
            sizes.push((s.Width.max(1.0), s.Height.max(1.0)));
        }
        Ok(Pdf { doc, sizes })
    }

    /// Page `page` (0-based) drawn `width` pixels wide.
    pub fn render(&self, page: u32, width: u32) -> windows::core::Result<Page> {
        let p = self.doc.GetPage(page)?;
        let stream = InMemoryRandomAccessStream::new()?;
        let opts = PdfPageRenderOptions::new()?;
        opts.SetDestinationWidth(width.clamp(16, 8192))?;
        opts.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId()?)?;
        p.RenderWithOptionsToStreamAsync(&stream, &opts)?.join()?;
        stream.Seek(0)?;
        let dec = BitmapDecoder::CreateAsync(&stream.cast::<IRandomAccessStream>()?)?.join()?;
        let (w, h) = (dec.PixelWidth()?, dec.PixelHeight()?);
        let pd = dec
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Ignore,
                &BitmapTransform::new()?,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .join()?;
        let bgra = pd.DetachPixelData()?.as_slice().to_vec();
        if bgra.len() as u64 != w as u64 * h as u64 * 4 {
            return Err(windows::core::Error::from(windows::core::HRESULT(0x8007000Du32 as i32)));
        }
        Ok(Page { w, h, bgra })
    }
}
