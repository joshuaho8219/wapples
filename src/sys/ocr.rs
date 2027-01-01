//! Words in pictures, read by Windows itself. Nothing leaves this PC.

use crate::geom::{rect, Rect};
use crate::logic::pixels::Pixels;
use windows::core::*;
use windows::Graphics::Imaging::*;
use windows::Media::Ocr::*;
use windows::Storage::Streams::DataWriter;

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub text: String,
    /// In pixels of the picture.
    pub r: Rect,
    pub line: usize,
}

pub fn read(px: &Pixels) -> Result<Vec<Word>> {
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    // Small letters are read far better when they are larger, and there is a limit to how large.
    let most = OcrEngine::MaxImageDimension()? as f32;
    let k = if px.w.max(px.h) < 1400 { 2.0f32 } else { 1.0 }.min(most / px.w.max(px.h) as f32);
    let scaled = if k == 1.0 { None } else { Some(px.resized((px.w as f32 * k) as u32, (px.h as f32 * k) as u32)) };
    let p = scaled.as_ref().unwrap_or(px);
    let w = DataWriter::new()?;
    w.WriteBytes(&p.data)?;
    let b = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, p.w as i32, p.h as i32)?;
    let mut out = vec![];
    for (i, l) in engine.RecognizeAsync(&b)?.join()?.Lines()?.into_iter().enumerate() {
        for q in l.Words()? {
            let r = q.BoundingRect()?;
            out.push(Word { text: q.Text()?.to_string(), r: rect(r.X / k, r.Y / k, r.Width / k, r.Height / k), line: i });
        }
    }
    Ok(out)
}
