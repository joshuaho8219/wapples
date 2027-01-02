//! Pictures in their full size, the right way up, with every frame of those that move.

use super::image::wic_factory;
use super::*;
use crate::logic::pixels::Pixels;
use std::path::Path;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::*;

pub struct Photo {
    /// One after the other, with how many milliseconds each is shown.
    pub frames: Vec<(Pixels, u32)>,
    /// Width and height in the file. What is here may be smaller.
    pub full: (u32, u32),
    /// How many it says there are.
    pub pages: u32,
}

fn open(wic: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapDecoder> {
    unsafe { wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand) }
}

fn number(r: &IWICMetadataQueryReader, name: &str) -> Option<u32> {
    unsafe {
        let mut v = PROPVARIANT::default();
        r.GetMetadataByName(&HSTRING::from(name), &mut v).ok()?;
        PropVariantToUInt32(&v).ok()
    }
}

/// What to do to a picture that was taken with the camera held another way.
fn turned(d: &IWICBitmapDecoder, f: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    const HEIF: GUID = GUID::from_u128(0xe1e62521_6787_405b_a339_500715b5763f);
    unsafe {
        // These come the right way up already, whatever else they say.
        if d.GetContainerFormat() == Ok(HEIF) {
            return WICBitmapTransformRotate0;
        }
        let n = f.GetMetadataQueryReader().ok().and_then(|r| number(&r, "System.Photo.Orientation")).unwrap_or(1);
        let both = |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| WICBitmapTransformOptions(a.0 | b.0);
        match n {
            2 => WICBitmapTransformFlipHorizontal,
            3 => WICBitmapTransformRotate180,
            4 => WICBitmapTransformFlipVertical,
            5 => both(WICBitmapTransformRotate270, WICBitmapTransformFlipHorizontal),
            6 => WICBitmapTransformRotate90,
            7 => both(WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal),
            8 => WICBitmapTransformRotate270,
            _ => WICBitmapTransformRotate0,
        }
    }
}

/// How large a picture is, as it is seen. Only the beginning of the file is read.
pub fn size(path: &Path) -> Option<(u32, u32)> {
    unsafe {
        let wic = wic_factory().ok()?;
        let d = open(&wic, path).ok()?;
        let f = d.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        f.GetSize(&mut w, &mut h).ok()?;
        let side = turned(&d, &f).0 & 3;
        Some(if side == 1 || side == 3 { (h, w) } else { (w, h) })
    }
}

unsafe fn pixels(wic: &IWICImagingFactory, src: &IWICBitmapSource, turn: WICBitmapTransformOptions, most: u32) -> Result<Pixels> {
    let (mut w, mut h) = (0, 0);
    src.GetSize(&mut w, &mut h)?;
    let mut src = src.clone();
    // No graphics card takes pictures larger than this.
    if w.max(h) > most {
        let k = most as f64 / w.max(h) as f64;
        (w, h) = (((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1));
        let s = wic.CreateBitmapScaler()?;
        s.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
        src = s.cast()?;
    }
    let conv = wic.CreateFormatConverter()?;
    conv.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    src = conv.cast()?;
    if turn != WICBitmapTransformRotate0 {
        // Without this, the file would be read from the start for every single column.
        let all = wic.CreateBitmapFromSource(&src, WICBitmapCacheOnLoad)?;
        let r = wic.CreateBitmapFlipRotator()?;
        r.Initialize(&all, turn)?;
        r.GetSize(&mut w, &mut h)?;
        src = r.cast()?;
    }
    let mut px = Pixels::new(w, h);
    src.CopyPixels(std::ptr::null(), w * 4, &mut px.data)?;
    Ok(px)
}

pub fn load(path: &Path, most: u32) -> Result<Photo> {
    unsafe {
        let wic = wic_factory()?;
        let d = open(&wic, path)?;
        let pages = d.GetFrameCount()?;
        let f = d.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        f.GetSize(&mut w, &mut h)?;
        if pages > 1 && d.GetContainerFormat() == Ok(GUID_ContainerFormatGif) {
            if let Ok(frames) = film(&wic, &d, pages) {
                let full = (frames[0].0.w, frames[0].0.h);
                return Ok(Photo { frames, full, pages });
            }
        }
        let turn = turned(&d, &f);
        let px = pixels(&wic, &f.cast()?, turn, most)?;
        let full = if matches!(turn.0 & 3, 1 | 3) { (h, w) } else { (w, h) };
        Ok(Photo { frames: vec![(px, 0)], full, pages })
    }
}

/// Every frame of a GIF, put together the way the file says.
unsafe fn film(wic: &IWICImagingFactory, d: &IWICBitmapDecoder, pages: u32) -> Result<Vec<(Pixels, u32)>> {
    let whole = d.GetMetadataQueryReader()?;
    let size = |n: &str| number(&whole, n).ok_or(Error::from(E_FAIL));
    let (w, h) = (size("/logscrdesc/Width")?, size("/logscrdesc/Height")?);
    // A long one would take up more memory than it is worth.
    let pages = pages.min((400 << 20) / (w * h * 4).max(1)).max(1);
    let mut canvas = Pixels::new(w, h);
    let mut out = vec![];
    for i in 0..pages {
        let f = d.GetFrame(i)?;
        let m = f.GetMetadataQueryReader()?;
        let n = |s: &str| number(&m, s).unwrap_or(0);
        let (x, y) = (n("/imgdesc/Left"), n("/imgdesc/Top"));
        let (delay, after) = (n("/grctlext/Delay") * 10, n("/grctlext/Disposal"));
        let px = pixels(wic, &f.cast()?, WICBitmapTransformRotate0, 16384)?;
        let before = (after == 3).then(|| canvas.data.clone());
        over(&mut canvas, &px, x, y);
        // Every program shows those that want to be faster than this at ten a second.
        out.push((canvas.clone(), if delay < 20 { 100 } else { delay }));
        match (after, before) {
            (2, _) => wipe(&mut canvas, x, y, px.w, px.h),
            (3, Some(b)) => canvas.data = b,
            _ => {}
        }
    }
    Ok(out)
}

/// Lay one picture over another, wherever it is not see-through.
fn over(to: &mut Pixels, px: &Pixels, x: u32, y: u32) {
    for row in 0..px.h.min(to.h.saturating_sub(y)) {
        for col in 0..px.w.min(to.w.saturating_sub(x)) {
            let s = ((row * px.w + col) * 4) as usize;
            if px.data[s + 3] > 127 {
                let d = (((row + y) * to.w + col + x) * 4) as usize;
                to.data[d..d + 4].copy_from_slice(&px.data[s..s + 4]);
            }
        }
    }
}

fn wipe(p: &mut Pixels, x: u32, y: u32, w: u32, h: u32) {
    for row in y..(y + h).min(p.h) {
        let a = ((row * p.w + x.min(p.w)) * 4) as usize;
        let b = ((row * p.w + (x + w).min(p.w)) * 4) as usize;
        p.data[a..b].fill(0);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Bmp,
    Tiff,
}

impl Format {
    /// The kind that a file is to be, by how its name ends.
    pub fn of(path: &str) -> Option<Format> {
        Some(match crate::logic::files::ending(path).as_str() {
            "png" => Format::Png,
            "jpg" | "jpeg" | "jfif" | "jpe" => Format::Jpeg,
            "bmp" | "dib" => Format::Bmp,
            "tif" | "tiff" => Format::Tiff,
            _ => return None,
        })
    }
}

/// Write a picture into a stream. Its pixels are multiplied by how solid they are, as everywhere here.
unsafe fn encode(wic: &IWICImagingFactory, to: &IStream, px: &Pixels, f: Format) -> Result<()> {
    let kind = match f {
        Format::Png => GUID_ContainerFormatPng,
        Format::Jpeg => GUID_ContainerFormatJpeg,
        Format::Bmp => GUID_ContainerFormatBmp,
        Format::Tiff => GUID_ContainerFormatTiff,
    };
    let enc = wic.CreateEncoder(&kind, std::ptr::null())?;
    enc.Initialize(to, WICBitmapEncoderNoCache)?;
    let (mut frame, mut opts) = (None, None);
    enc.CreateNewFrame(&mut frame, &mut opts)?;
    let frame = frame.ok_or_else(|| Error::from(E_FAIL))?;
    if let (Format::Jpeg, Some(o)) = (f, &opts) {
        let name = HSTRING::from("ImageQuality");
        let p = PROPBAG2 { pstrName: PWSTR(name.as_ptr() as *mut _), ..Default::default() };
        let mut v = VARIANT::default();
        // A little above what is usual, since it has been through this once already.
        (*v.Anonymous.Anonymous).vt = VT_R4;
        (*v.Anonymous.Anonymous).Anonymous.fltVal = 0.95;
        let _ = o.Write(1, &p, &v);
    }
    frame.Initialize(opts.as_ref())?;
    frame.SetSize(px.w, px.h)?;
    let solid = matches!(f, Format::Jpeg | Format::Bmp);
    let mut data = px.data.clone();
    for p in data.chunks_exact_mut(4) {
        let a = p[3] as u32;
        match (solid, a) {
            // Paper shows through where there is nothing.
            (true, a) if a < 255 => p[..3].iter_mut().for_each(|c| *c = (*c as u32 + 255 - a).min(255) as u8),
            (false, 1..=254) => p[..3].iter_mut().for_each(|c| *c = (*c as u32 * 255 / a).min(255) as u8),
            _ => {}
        }
    }
    let src = wic.CreateBitmapFromMemory(px.w, px.h, &GUID_WICPixelFormat32bppBGRA, px.w * 4, &data)?;
    frame.WriteSource(&src, std::ptr::null())?;
    frame.Commit()?;
    enc.Commit()
}

pub fn save(path: &Path, px: &Pixels, f: Format) -> Result<()> {
    unsafe {
        let wic = wic_factory()?;
        let st = wic.CreateStream()?;
        st.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        encode(&wic, &st.cast()?, px, f)
    }
}

/// The same as bytes, for the clipboard.
pub fn png(px: &Pixels) -> Result<Vec<u8>> {
    bytes(px, Format::Png)
}

/// The same for the assistant to look at.
pub fn jpeg(px: &Pixels) -> Result<Vec<u8>> {
    bytes(px, Format::Jpeg)
}

fn bytes(px: &Pixels, f: Format) -> Result<Vec<u8>> {
    unsafe {
        let st = windows::Win32::UI::Shell::SHCreateMemStream(None).ok_or_else(|| Error::from(E_OUTOFMEMORY))?;
        encode(&wic_factory()?, &st, px, f)?;
        let mut stat = STATSTG::default();
        st.Stat(&mut stat, STATFLAG_NONAME)?;
        st.Seek(0, STREAM_SEEK_SET, None)?;
        let mut b = vec![0u8; stat.cbSize as usize];
        let mut n = 0;
        st.Read(b.as_mut_ptr() as _, b.len() as u32, Some(&mut n)).ok()?;
        b.truncate(n as usize);
        Ok(b)
    }
}
