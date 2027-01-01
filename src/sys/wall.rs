//! Reading the desktop wallpaper, so glass can refract it without capturing the screen.

use super::shell::take;
use super::win::*;
use crate::geom::{irect, IRect};
use crate::gfx::image;
use crate::logic::pixels::Pixels;
use crate::settings::{cache_dir, OwnWallpaper, Wallpaper};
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
            for i in 0..dw.GetMonitorDevicePathCount()? {
                let idp = dw.GetMonitorDevicePathAt(i)?;
                let hit = dw.GetMonitorRECT(PCWSTR(idp.0)).is_ok_and(|r| IRect::from(r) == m.rect);
                let path = if hit { dw.GetWallpaper(PCWSTR(idp.0)).ok().map(|p| take(p)) } else { None };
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

fn set_wallpaper(path: &Path) -> bool {
    let w = HSTRING::from(path);
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(w.as_ptr() as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE).is_ok() }
}

// ---- Built-in wallpapers, and putting the user's own back ----

pub fn built_in_dir() -> PathBuf {
    cache_dir().join("wallpapers")
}

/// Explorer answers most questions about the desktop background. If it hangs, so would the asker;
/// this gives up after a while instead.
fn limited<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let _ = tx.send(f());
        unsafe { CoUninitialize() };
    });
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok()
}

/// Whether one of the built-in wallpapers is on the desktop, if that can be told.
pub fn is_built_in() -> Option<bool> {
    let ours = |p: &str| Path::new(p).starts_with(built_in_dir());
    if ours(&current_wallpaper()) {
        return Some(true);
    }
    // Losing track of the user's own picture is the one mistake to avoid, so ask twice.
    let from_shell = limited(|| unsafe {
        let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL).ok()?;
        dw.GetWallpaper(None).ok().map(|p| take(p))
    });
    from_shell.map(|p| p.is_some_and(|p| ours(&p)))
}

pub fn show_built_in(path: &Path) {
    set_wallpaper(path);
    unsafe {
        if let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL) {
            // A slide show that has only just begun may go on all the same, unless whoever runs it is told.
            if dw.GetStatus().is_ok_and(|s| s.contains(DSS_SLIDESHOW)) {
                let _ = dw.SetWallpaper(None, &HSTRING::from(path));
            }
            // It is made to fill the main display, whatever the user's own picture was set to do.
            if dw.GetPosition().is_ok_and(|p| p != DWPOS_FILL) {
                let _ = dw.SetPosition(DWPOS_FILL);
            }
        }
    }
}

/// A picture of the user's own, on every display.
pub fn show_picture(path: &str) {
    let p = path.to_string();
    let all = limited(move || unsafe {
        let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        dw.SetWallpaper(None, &HSTRING::from(p))
    });
    if !all.is_some_and(|r| r.is_ok()) {
        set_wallpaper(Path::new(path));
    }
}

/// How pictures fit, as Windows counts the ways.
pub fn fit() -> i32 {
    let f = limited(|| unsafe { CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)?.GetPosition() });
    f.and_then(|r| r.ok()).unwrap_or(DWPOS_FILL).0
}

pub fn set_fit(n: i32) {
    limited(move || unsafe {
        CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL)?.SetPosition(DESKTOP_WALLPAPER_POSITION(n))
    });
}

/// A path to this picture that stays good once another wallpaper has been set.
///
/// After "Set as desktop background", and during a slide show, the path Windows reports is a cache
/// file of its own, which it overwrites with whatever comes next. Those are copied.
fn keep(path: &str, n: usize) -> String {
    if path.is_empty() {
        return String::new();
    }
    let lower = path.to_lowercase();
    let cached = ["APPDATA", "LOCALAPPDATA"].iter().filter_map(|v| std::env::var(v).ok()).any(|d| lower.starts_with(&d.to_lowercase()));
    let there = Path::new(path).exists();
    if there && !cached {
        return path.into();
    }
    let transcoded =
        || PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    let from = if there { path.into() } else { transcoded() };
    let dir = cache_dir().join("your-wallpaper");
    let to = dir.join(format!("{n}.jpg"));
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(from, &to)) {
        Ok(_) => to.to_string_lossy().into_owned(),
        Err(_) => path.into(),
    }
}

/// Describe the user's desktop background before it is replaced.
pub fn remember() -> OwnWallpaper {
    limited(|| describe().ok()).flatten().filter(|o| !o.displays.is_empty()).unwrap_or_else(|| OwnWallpaper {
        displays: vec![(String::new(), keep(&current_wallpaper(), 0))],
        fit: DWPOS_FILL.0,
        ..Default::default()
    })
}

/// What a slide show is made of, or nothing if there is none.
fn slides(dw: &IDesktopWallpaper) -> Result<Vec<String>> {
    let mut all = vec![];
    unsafe {
        if dw.GetStatus()?.contains(DSS_SLIDESHOW) {
            if let Ok(items) = dw.GetSlideshow() {
                for i in 0..items.GetCount()? {
                    all.push(take(items.GetItemAt(i)?.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?));
                }
            }
        }
    }
    Ok(all)
}

fn describe() -> Result<OwnWallpaper> {
    unsafe {
        let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        let mut o = OwnWallpaper { fit: dw.GetPosition()?.0, ..Default::default() };
        o.slides = slides(&dw)?;
        if !o.slides.is_empty() {
            let mut options = DESKTOP_SLIDESHOW_OPTIONS::default();
            let _ = dw.GetSlideshowOptions(&mut options, &mut o.slide_ms);
            o.slide_options = options.0;
        }
        for i in 0..dw.GetMonitorDevicePathCount()? {
            let device = take(dw.GetMonitorDevicePathAt(i)?);
            let idp = HSTRING::from(&device);
            // Displays that were connected once are listed too, without a position.
            if dw.GetMonitorRECT(&idp).is_ok_and(|r| r.right > r.left) {
                let path = dw.GetWallpaper(&idp).map(|p| take(p)).unwrap_or_default();
                o.displays.push((device, keep(&path, i as usize)));
            }
        }
        Ok(o)
    }
}

fn put_back(o: &OwnWallpaper) -> Result<()> {
    unsafe {
        let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        if dw.GetPosition()?.0 != o.fit {
            dw.SetPosition(DESKTOP_WALLPAPER_POSITION(o.fit))?;
        }
        if !o.slides.is_empty() {
            let mut ids = vec![];
            for s in &o.slides {
                let mut p = std::ptr::null_mut();
                SHParseDisplayName(&HSTRING::from(s), None, &mut p, 0, None)?;
                ids.push(p as *const _);
            }
            let set = SHCreateShellItemArrayFromIDLists(&ids).and_then(|a| dw.SetSlideshow(&a));
            ids.iter().for_each(|p| CoTaskMemFree(Some(*p as _)));
            set?;
            return dw.SetSlideshowOptions(DESKTOP_SLIDESHOW_OPTIONS(o.slide_options), o.slide_ms);
        }
        let same = o.displays.iter().all(|d| d.1 == o.displays[0].1);
        if !same {
            for (device, path) in &o.displays {
                dw.SetWallpaper(&HSTRING::from(device), &HSTRING::from(path))?;
            }
            return Ok(());
        }
    }
    Err(E_NOTIMPL.into())
}

/// A slide show that has come back by itself is the user's own, but not the way its pictures fit.
fn refit(o: &OwnWallpaper) -> Result<()> {
    unsafe {
        let dw: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        if o.fit != DWPOS_FILL.0 && dw.GetPosition()? == DWPOS_FILL && slides(&dw)? == o.slides {
            dw.SetPosition(DESKTOP_WALLPAPER_POSITION(o.fit))?;
        }
    }
    Ok(())
}

/// Put the user's own wallpaper back, unless they have since picked another themselves.
pub fn restore(w: &Wallpaper) {
    if is_built_in() == Some(false) {
        if let Some(o) = w.own.clone().filter(|o| !o.slides.is_empty()) {
            limited(move || refit(&o));
        }
        return;
    }
    if let Some(o) = w.own.clone() {
        let first = o.displays.first().map_or(String::new(), |d| d.1.clone());
        // One picture everywhere, or no way to be more precise.
        if limited(move || put_back(&o).is_ok()) != Some(true) {
            set_wallpaper(Path::new(&first));
        }
    } else if let Some(p) = &w.previous {
        set_wallpaper(Path::new(p));
    }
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
