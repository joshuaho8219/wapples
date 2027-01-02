//! Printing text away from the graphics card, for the threads that draw title strips and desktop icons.

use crate::gfx::image;
use crate::logic::pixels::Pixels;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Imaging::*;
use windows_numerics::Vector2;

/// A typeface to print with. DirectWrite's objects may be used from any thread.
pub struct Caption {
    pub dwrite: IDWriteFactory,
    pub family: HSTRING,
    pub fonts: Option<IDWriteFontCollection>,
}

unsafe impl Send for Caption {}

thread_local! {
    static D2D: Option<ID2D1Factory> = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok() };
}

impl Caption {
    fn layout(&self, text: &str, size: f32, room: f32, weight: i32) -> Option<IDWriteTextLayout> {
        unsafe {
            let (style, stretch) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let f = self
                .dwrite
                .CreateTextFormat(&self.family, self.fonts.as_ref(), DWRITE_FONT_WEIGHT(weight), style, stretch, size, w!(""))
                .ok()?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            let dots = self.dwrite.CreateEllipsisTrimmingSign(&f).ok()?;
            let cut = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            f.SetTrimming(&cut, &dots).ok()?;
            let u: Vec<u16> = text.encode_utf16().take(400).collect();
            self.dwrite.CreateTextLayout(&u, &f, room, size * 2.0).ok()
        }
    }

    /// How wide a line of text would be.
    pub fn width(&self, text: &str, size: f32, weight: i32) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.layout(text, size, 4000.0, weight) {
            Some(l) if unsafe { l.GetMetrics(&mut m) }.is_ok() => m.widthIncludingTrailingWhitespace,
            _ => 0.0,
        }
    }

    /// One line of text `size` pixels tall as an opacity mask, cut with an ellipsis at `room`.
    pub fn print(&self, text: &str, size: f32, room: f32, weight: i32) -> Option<Pixels> {
        if text.trim().is_empty() {
            return None;
        }
        let l = self.layout(text, size, room, weight)?;
        unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m).ok()?;
            let (w, h) = ((m.width.min(room).ceil() as u32 + 2).max(1), (m.height.ceil() as u32).max(1));
            let wic = image::wic_factory().ok()?;
            let bmp = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnDemand).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = D2D.with(|f| f.as_ref()?.CreateWicBitmapRenderTarget(&bmp, &props).ok())?;
            let ink = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None).ok()?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.BeginDraw();
            rt.Clear(None);
            rt.DrawTextLayout(Vector2 { X: 0.0, Y: 0.0 }, &l, &ink, D2D1_DRAW_TEXT_OPTIONS_NONE);
            rt.EndDraw(None, None).ok()?;
            let mut px = Pixels::new(w, h);
            bmp.CopyPixels(std::ptr::null(), w * 4, &mut px.data).ok()?;
            Some(px)
        }
    }
}
