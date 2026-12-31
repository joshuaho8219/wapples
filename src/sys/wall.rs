//! Reading the desktop wallpaper, so glass can refract it without capturing the screen.

use super::win::*;
use crate::geom::{irect, IRect};
use crate::gfx::image;
use crate::logic::pixels::Pixels;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug)]
pub struct WallJob {
    pub monitor: Monitor,
    /// Screen regions wanted at full resolution, tagged for the caller.
    pub crops: Vec<(u32, IRect)>,
}

pub struct WallResult {
    pub monitor: isize,
    pub crops: Vec<(u32, IRect, Pixels)>,
    /// The whole wallpaper at a quarter of the display's resolution.
    pub small: Pixels,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fit {
    Center,
    Tile,
    Stretch,
    Contain,
    Cover,
    Span,
}

struct Source {
    path: Option<PathBuf>,
    fit: Fit,
    color: [u8; 4],
}

fn source(m: &Monitor) -> Source {
    unsafe {
        let from_shell = || -> Result<Source> {
            let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
            let fit = match dw.GetPosition()? {
                DWPOS_CENTER => Fit::Center,
                DWPOS_TILE => Fit::Tile,
                DWPOS_STRETCH => Fit::Stretch,
                DWPOS_FIT => Fit::Contain,
                DWPOS_SPAN => Fit::Span,
                _ => Fit::Cover,
            };
            let c = dw.GetBackgroundColor()?.0;
            let color = [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255];
            let take = |p: PWSTR| {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                s
            };
            for i in 0..dw.GetMonitorDevicePathCount()? {
                let idp = dw.GetMonitorDevicePathAt(i)?;
                let hit = dw.GetMonitorRECT(PCWSTR(idp.0)).is_ok_and(|r| IRect::from(r) == m.rect);
                let path = if hit { dw.GetWallpaper(PCWSTR(idp.0)).ok().map(take) } else { None };
                CoTaskMemFree(Some(idp.0 as _));
                if hit {
                    let path = path.filter(|p| !p.is_empty()).map(PathBuf::from).filter(|p| p.exists());
                    return Ok(Source { path, fit, color });
                }
            }
            Err(E_FAIL.into())
        };
        if let Ok(s) = from_shell() {
            return s;
        }
        let c = windows::Win32::Graphics::Gdi::GetSysColor(windows::Win32::Graphics::Gdi::COLOR_BACKGROUND);
        Source {
            path: Some(current_wallpaper()).filter(|p| !p.is_empty()).map(PathBuf::from).filter(|p| p.exists()),
            fit: Fit::Cover,
            color: [(c >> 16) as u8, (c >> 8) as u8, c as u8, 255],
        }
    }
}

pub fn current_wallpaper() -> String {
    let mut b = [0u16; 1024];
    unsafe {
        let _ =
            SystemParametersInfoW(SPI_GETDESKWALLPAPER, b.len() as u32, Some(b.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    from_wide(&b)
}

pub fn set_wallpaper(path: &Path) -> bool {
    let w = HSTRING::from(path);
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(w.as_ptr() as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE).is_ok() }
}

/// Where a fitted image lands: its size, and the offset of its top-left inside the monitor.
fn place(fit: Fit, iw: u32, ih: u32, mw: i32, mh: i32) -> (u32, u32, i32, i32) {
    let (fw, fh) = (iw.max(1) as f32, ih.max(1) as f32);
    let k = match fit {
        Fit::Stretch => return (mw as u32, mh as u32, 0, 0),
        Fit::Tile => return (iw, ih, 0, 0),
        Fit::Center => 1.0,
        Fit::Contain => (mw as f32 / fw).min(mh as f32 / fh),
        Fit::Cover | Fit::Span => (mw as f32 / fw).max(mh as f32 / fh),
    };
    let (w, h) = ((fw * k).round().max(1.0) as i32, (fh * k).round().max(1.0) as i32);
    (w as u32, h as u32, (mw - w) / 2, (mh - h) / 2)
}

pub fn load(job: &WallJob) -> Result<WallResult> {
    let src = source(&job.monitor);
    let m = job.monitor.rect;
    // A spanned image is laid out across every display at once.
    let frame = if src.fit == Fit::Span {
        monitors().iter().fold(m, |a, x| irect(a.l.min(x.rect.l), a.t.min(x.rect.t), a.r.max(x.rect.r), a.b.max(x.rect.b)))
    } else {
        m
    };
    let loaded = src.path.as_ref().and_then(|p| {
        let wic = image::wic_factory().ok()?;
        let (iw, ih) = image::image_size(&wic, p).ok()?;
        let (w, h, ox, oy) = place(src.fit, iw, ih, frame.w(), frame.h());
        // Refuse absurd sizes rather than exhausting memory.
        if w as u64 * h as u64 > 120_000_000 {
            return None;
        }
        Some((image::load_exact(&wic, p, w, h).ok()?, ox, oy))
    });
    let grab = |r: IRect, step: i32| -> Pixels {
        let (w, h) = ((r.w() / step).max(1), (r.h() / step).max(1));
        let mut out = Pixels::new(w as u32, h as u32);
        for y in 0..h {
            for x in 0..w {
                let mut c = src.color;
                if let Some((px, ox, oy)) = &loaded {
                    let (mut ix, mut iy) = (r.l - frame.l - ox + x * step + step / 2, r.t - frame.t - oy + y * step + step / 2);
                    if src.fit == Fit::Tile {
                        ix = ix.rem_euclid(px.w as i32);
                        iy = iy.rem_euclid(px.h as i32);
                    }
                    if ix >= 0 && iy >= 0 && ix < px.w as i32 && iy < px.h as i32 {
                        c = px.at(ix as u32, iy as u32);
                    }
                }
                let i = ((y * w + x) * 4) as usize;
                out.data[i..i + 3].copy_from_slice(&c[..3]);
                out.data[i + 3] = 255;
            }
        }
        out
    };
    Ok(WallResult { monitor: job.monitor.handle, crops: job.crops.iter().map(|(t, r)| (*t, *r, grab(*r, 1))).collect(), small: grab(m, 4) })
}
