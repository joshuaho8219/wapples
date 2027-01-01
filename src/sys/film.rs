//! Films and music, played by Windows' own media engine into a picture that we draw.

use super::core::wake;
use crate::gfx::Gpu;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::*;

// The editions of Windows for Europe and Korea that come without a player do not have these.
crate::late! { "mfplat.dll"
    fn MFStartup(version: u32, flags: u32) -> HRESULT = E_NOTIMPL;
    fn MFCreateAttributes(a: *mut Option<IMFAttributes>, n: u32) -> HRESULT = E_NOTIMPL;
    fn MFCreateDXGIDeviceManager(token: *mut u32, m: *mut Option<IMFDXGIDeviceManager>) -> HRESULT = E_NOTIMPL;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    /// It is known how long and how large it is.
    Known,
    /// It plays, rests or has come to its end.
    Changed,
    Ended,
    Failed(u32),
}

#[implement(IMFMediaEngineNotify)]
struct Ear(Sender<Said>, isize, f64);

impl IMFMediaEngineNotify_Impl for Ear_Impl {
    fn EventNotify(&self, event: u32, a: usize, _: u32) -> Result<()> {
        let s = match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA => Said::Known,
            MF_MEDIA_ENGINE_EVENT_ENDED => Said::Ended,
            MF_MEDIA_ENGINE_EVENT_ERROR => Said::Failed(a as u32),
            MF_MEDIA_ENGINE_EVENT_PLAYING
            | MF_MEDIA_ENGINE_EVENT_PAUSE
            | MF_MEDIA_ENGINE_EVENT_SEEKED
            | MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY
            | MF_MEDIA_ENGINE_EVENT_DURATIONCHANGE => Said::Changed,
            _ => return Ok(()),
        };
        if crate::log::verbose() {
            crate::log!("film: {s:?} ({event}) after {:.0} ms", (super::win::now() - self.2) * 1000.0);
        }
        let _ = self.0.send(s);
        wake(self.1);
        Ok(())
    }
}

enum Frame {
    /// It stays on the graphics card all the way.
    Card(ID3D11Texture2D),
    Memory(IWICBitmap),
}

pub struct Film {
    e: IMFMediaEngine,
    _card: Option<IMFDXGIDeviceManager>,
    frame: Option<(Frame, ID2D1Bitmap1, (u32, u32))>,
    pub rx: Receiver<Said>,
}

/// Why a file cannot be played, in words.
pub fn why(n: u32) -> (String, String) {
    if super::pc::sound::ports(false).is_empty() {
        return ("There is nothing to play sound with".into(), "Plug in speakers or headphones, and try again.".into());
    }
    let more = "If it is in a rare format, an extension from the Microsoft Store may help.";
    (format!("Windows cannot play this file ({n})"), more.into())
}

impl Film {
    pub fn open(gpu: &Gpu, path: &str, window: isize) -> Result<Film> {
        unsafe {
            MFStartup(MF_VERSION, 0).ok()?;
            let (tx, rx) = channel();
            let card = manager(gpu);
            let mut a = None;
            MFCreateAttributes(&mut a, 3).ok()?;
            let a = a.ok_or_else(|| Error::from(E_FAIL))?;
            let ear: IMFMediaEngineNotify = Ear(tx, window, super::win::now()).into();
            a.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &ear)?;
            if let Some(m) = &card {
                a.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, m)?;
            }
            a.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let f: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            // Without this, it looks for speakers for seconds where there are none.
            let mute = if super::pc::sound::ports(false).is_empty() { MF_MEDIA_ENGINE_FORCEMUTE.0 as u32 } else { 0 };
            let e = f.CreateInstance(mute, &a)?;
            e.SetSource(&BSTR::from(path))?;
            e.Play()?;
            Ok(Film { e, _card: card, frame: None, rx })
        }
    }

    pub fn length(&self) -> f64 {
        let d = unsafe { self.e.GetDuration() };
        if d.is_finite() {
            d
        } else {
            0.0
        }
    }
    pub fn at(&self) -> f64 {
        unsafe { self.e.GetCurrentTime() }
    }
    pub fn seek(&self, t: f64) {
        let _ = unsafe { self.e.SetCurrentTime(t.clamp(0.0, (self.length() - 0.05).max(0.0))) };
    }
    pub fn playing(&self) -> bool {
        unsafe { !self.e.IsPaused().as_bool() && !self.e.IsEnded().as_bool() }
    }
    pub fn play(&self, on: bool) {
        unsafe {
            if !on {
                let _ = self.e.Pause();
                return;
            }
            if self.e.IsEnded().as_bool() {
                let _ = self.e.SetCurrentTime(0.0);
            }
            let _ = self.e.Play();
        }
    }
    pub fn volume(&self, v: f32, muted: bool) {
        unsafe {
            let _ = self.e.SetVolume(v.clamp(0.0, 1.0) as f64);
            let _ = self.e.SetMuted(muted);
        }
    }
    pub fn speed(&self, v: f64) {
        unsafe {
            // The one it goes back to after a rest, and the one right now.
            let _ = self.e.SetDefaultPlaybackRate(v);
            let _ = self.e.SetPlaybackRate(v);
        }
    }
    pub fn repeat(&self, on: bool) {
        let _ = unsafe { self.e.SetLoop(on) };
    }

    /// Width and height as they are to be seen, or nothing for music.
    pub fn size(&self) -> Option<(f32, f32)> {
        unsafe {
            if !self.e.HasVideo().as_bool() {
                return None;
            }
            let (mut w, mut h, mut ax, mut ay) = (0, 0, 0, 0);
            self.e.GetNativeVideoSize(Some(&mut w), Some(&mut h)).ok()?;
            let _ = self.e.GetVideoAspectRatio(Some(&mut ax), Some(&mut ay));
            if w == 0 || h == 0 {
                return None;
            }
            // Pixels are not always square.
            let wide = if ax > 0 && ay > 0 { h as f32 * ax as f32 / ay as f32 } else { w as f32 };
            Some((wide, h as f32))
        }
    }

    /// The picture to show now.
    pub fn picture(&mut self, gpu: &Gpu) -> Option<ID2D1Bitmap1> {
        unsafe {
            let (mut w, mut h) = (0, 0);
            self.e.GetNativeVideoSize(Some(&mut w), Some(&mut h)).ok()?;
            if w == 0 || h == 0 || !self.e.HasVideo().as_bool() {
                return None;
            }
            let mut t = 0i64;
            // It says "false", which is no error, while there is no new one.
            let new = (Interface::vtable(&self.e).OnVideoStreamTick)(self.e.as_raw(), &mut t) == S_OK;
            if self.frame.as_ref().is_none_or(|f| f.2 != (w, h)) {
                self.frame = self.make(gpu, w, h).inspect_err(|e| crate::log!("film: {e}")).ok().map(|f| (f.0, f.1, (w, h)));
            } else if !new {
                return self.frame.as_ref().map(|f| f.1.clone());
            }
            let (f, b, _) = self.frame.as_ref()?;
            let to = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            match f {
                Frame::Card(t) => {
                    if let Err(e) = self.e.TransferVideoFrame(t, None, &to, None) {
                        crate::log!("film on the card: {e}");
                    }
                }
                Frame::Memory(m) => {
                    if self.e.TransferVideoFrame(m, None, &to, None).inspect_err(|e| crate::log!("film: {e}")).is_ok() {
                        let l = m.Lock(&WICRect { X: 0, Y: 0, Width: w as i32, Height: h as i32 }, WICBitmapLockRead.0 as u32).ok()?;
                        let (mut n, mut p) = (0, std::ptr::null_mut());
                        l.GetDataPointer(&mut n, &mut p).ok()?;
                        let _ = b.CopyFromMemory(None, p as _, l.GetStride().ok()?);
                    }
                }
            }
            Some(b.clone())
        }
    }

    unsafe fn make(&self, gpu: &Gpu, w: u32, h: u32) -> Result<(Frame, ID2D1Bitmap1)> {
        // What is see-through does not count in a film.
        let pf = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE };
        let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: pf, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        if self._card.is_some() {
            let d = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
                ..Default::default()
            };
            let mut t = None;
            gpu.d3d.CreateTexture2D(&d, None, Some(&mut t))?;
            let t = t.ok_or_else(|| Error::from(E_FAIL))?;
            let b = gpu.dc.CreateBitmapFromDxgiSurface(&t.cast::<IDXGISurface>()?, Some(&p))?;
            return Ok((Frame::Card(t), b));
        }
        let m = crate::gfx::image::wic_factory()?.CreateBitmap(w, h, &GUID_WICPixelFormat32bppBGRA, WICBitmapCacheOnDemand)?;
        let b = gpu.dc.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &p)?;
        Ok((Frame::Memory(m), b))
    }
}

impl Drop for Film {
    fn drop(&mut self) {
        let _ = unsafe { self.e.Shutdown() };
    }
}

/// Let the engine decode on the graphics card, if it can do so at all.
unsafe fn manager(gpu: &Gpu) -> Option<IMFDXGIDeviceManager> {
    // The tests can ask for it where there is only a processor.
    let asked = std::env::var_os("WAPPLES_FILM").is_some_and(|v| v == "card");
    if !asked && (gpu.software || gpu.d3d.cast::<ID3D11VideoDevice>().is_err()) {
        return None;
    }
    // It works on threads of its own.
    let _ = gpu.d3d.cast::<ID3D11Multithread>().ok()?.SetMultithreadProtected(true);
    let (mut token, mut m) = (0, None);
    MFCreateDXGIDeviceManager(&mut token, &mut m).ok().ok()?;
    let m = m?;
    m.ResetDevice(&gpu.d3d, token).ok()?;
    Some(m)
}
