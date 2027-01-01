//! Decoding, encoding and pixel conversion. Pixels are premultiplied BGRA throughout.

use super::*;
use std::path::Path;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub use crate::logic::pixels::Pixels;

pub fn to_bitmap(px: &Pixels, gpu: &Gpu) -> Result<ID2D1Bitmap1> {
    if px.w == 0 || px.h == 0 {
        return Err(E_INVALIDARG.into());
    }
    let props = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
        ..Default::default()
    };
    unsafe { gpu.dc.CreateBitmap(D2D_SIZE_U { width: px.w, height: px.h }, Some(px.data.as_ptr() as _), px.w * 4, &props) }
}

/// The same as an icon for a window.
pub fn to_hicon(px: &Pixels) -> Option<HICON> {
    let (w, h) = (px.w as i32, px.h as i32);
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(px.data.as_ptr(), bits as *mut u8, px.data.len());
        let mask = CreateBitmap(w, h, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() }).ok();
        let _ = DeleteObject(color.into());
        let _ = DeleteObject(mask.into());
        icon
    }
}

pub fn wic_factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

fn first_frame(wic: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapFrameDecode> {
    unsafe {
        let d = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        d.GetFrame(0)
    }
}

pub fn image_size(wic: &IWICImagingFactory, path: &Path) -> Result<(u32, u32)> {
    let f = first_frame(wic, path)?;
    let (mut w, mut h) = (0, 0);
    unsafe { f.GetSize(&mut w, &mut h)? };
    Ok((w, h))
}

/// Decode an image, scaling it down during decoding so that it fits within `max_w` x `max_h`.
pub fn load_fit(wic: &IWICImagingFactory, path: &Path, max_w: u32, max_h: u32) -> Result<Pixels> {
    let f = first_frame(wic, path)?;
    let (mut w, mut h) = (0, 0);
    unsafe { f.GetSize(&mut w, &mut h)? };
    let k = (max_w as f32 / w as f32).min(max_h as f32 / h as f32).min(1.0);
    decode(wic, &f, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1))
}

pub fn load_exact(wic: &IWICImagingFactory, path: &Path, w: u32, h: u32) -> Result<Pixels> {
    decode(wic, &first_frame(wic, path)?, w, h)
}

fn decode(wic: &IWICImagingFactory, f: &IWICBitmapFrameDecode, w: u32, h: u32) -> Result<Pixels> {
    unsafe {
        let src: IWICBitmapSource = f.cast()?;
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&src, w, h, WICBitmapInterpolationModeFant)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut px = Pixels::new(w, h);
        conv.CopyPixels(std::ptr::null(), w * 4, &mut px.data)?;
        Ok(px)
    }
}

/// Decode an image held in memory.
pub fn load_memory(data: &[u8], max_w: u32, max_h: u32) -> Result<Pixels> {
    unsafe {
        let wic = wic_factory()?;
        let st = wic.CreateStream()?;
        st.InitializeFromMemory(data)?;
        let f = wic.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        f.GetSize(&mut w, &mut h)?;
        let k = (max_w as f32 / w as f32).min(max_h as f32 / h as f32).min(1.0);
        decode(&wic, &f, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1))
    }
}

/// Encode straight-alpha or opaque BGRA pixels as PNG.
pub fn save_png(wic: &IWICImagingFactory, path: &Path, w: u32, h: u32, bgra: &[u8]) -> Result<()> {
    unsafe {
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        let mut opts = None;
        enc.CreateNewFrame(&mut frame, &mut opts)?;
        let frame = frame.ok_or_else(|| Error::from(E_FAIL))?;
        frame.Initialize(None)?;
        frame.SetSize(w, h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WritePixels(h, w * 4, &bgra[..(w * h * 4) as usize])?;
        frame.Commit()?;
        enc.Commit()
    }
}

/// Read a bitmap handle. Icons drawn without an alpha channel come back opaque.
pub fn from_hbitmap(bmp: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut info = BITMAP::default();
        if GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as _)) == 0 {
            return None;
        }
        let (w, h) = (info.bmWidth, info.bmHeight.abs());
        if w <= 0 || h <= 0 || w > 4096 || h > 4096 {
            return None;
        }
        let mut px = Pixels::new(w as u32, h as u32);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = GetDC(None);
        let n = GetDIBits(dc, bmp, 0, h as u32, Some(px.data.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        (n == h).then_some(px)
    }
}

/// Convert an icon to premultiplied pixels, handling both alpha icons and old mask-only ones.
pub fn from_hicon(icon: HICON) -> Option<Pixels> {
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(icon, &mut info).ok()?;
        let color = (!info.hbmColor.is_invalid()).then(|| from_hbitmap(info.hbmColor)).flatten();
        let mask = (!info.hbmMask.is_invalid()).then(|| from_hbitmap(info.hbmMask)).flatten();
        for b in [info.hbmColor, info.hbmMask] {
            if !b.is_invalid() {
                let _ = DeleteObject(b.into());
            }
        }
        let mut c = color?;
        if !c.has_alpha() {
            if let Some(m) = mask {
                for (i, p) in c.data.chunks_exact_mut(4).enumerate() {
                    let opaque = m.data.get(i * 4).is_none_or(|v| *v == 0);
                    if opaque {
                        p[3] = 255;
                    } else {
                        p.fill(0);
                    }
                }
            }
        }
        premultiply(&mut c.data);
        Some(c)
    }
}

/// Premultiply straight-alpha pixels. Leaves already-premultiplied data untouched.
pub fn premultiply(d: &mut [u8]) {
    if d.chunks_exact(4).all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]) {
        return;
    }
    for p in d.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
}
