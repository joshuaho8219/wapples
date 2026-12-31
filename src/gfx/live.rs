//! Live backdrop for glass that has something moving beneath it.
//!
//! A thread sleeps inside the desktop duplication API until the compositor reports a change,
//! checks whether the change touches our strip of screen, and if so copies just that strip.
//! It exists only while a window overlaps the glass. The first picture is taken by the caller,
//! because nothing is reported until something changes.
//!
//! The thread has a graphics device of its own. Waiting for a change holds the device's lock, so
//! sharing the one we draw with would stall every animation. The strip travels through ordinary
//! memory, which also allows for displays wired to a different graphics card.

use super::*;
use crate::geom::{irect, IRect};
use crate::sys::work::Reply;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;

pub struct Live {
    stop: Arc<AtomicBool>,
    strip: Arc<Strip>,
}

/// The latest picture, on its way from the thread to the main loop.
#[derive(Default)]
struct Strip {
    pixels: Mutex<Vec<u8>>,
    /// Set once `pixels` is complete, and cleared when it has been used.
    full: AtomicBool,
}

impl Live {
    /// Watch `region` of a display, given in screen pixels. Failure is reported as `Reply::LiveFailed`.
    pub fn start(device: String, region: IRect, tx: Sender<Reply>, core: isize) -> Option<Live> {
        let (stop, strip) = (Arc::new(AtomicBool::new(false)), Arc::new(Strip::default()));
        let (s, p) = (stop.clone(), strip.clone());
        let body = move || {
            if let Err(e) = watch(&device, region, &s, &p, &tx, core) {
                if !s.load(Acquire) {
                    crate::log!("no change notifications here, so live glass updates after each move instead: {e}");
                    let _ = tx.send(Reply::LiveFailed);
                    crate::sys::core::wake(core);
                }
            }
        };
        std::thread::Builder::new().name("wapples-live".into()).stack_size(512 * 1024).spawn(body).ok()?;
        Some(Live { stop, strip })
    }

    /// Hand over the newest picture, if there is one, as tightly packed BGRA.
    pub fn take(&self, f: impl FnOnce(&[u8])) {
        if self.strip.full.load(Acquire) {
            f(&self.strip.pixels.lock().unwrap_or_else(|e| e.into_inner()));
            self.strip.full.store(false, Release);
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        // It notices within a tenth of a second. Everything it uses is its own, so nobody has to wait.
        self.stop.store(true, Release);
    }
}

struct Source {
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    /// The strip, relative to the display.
    local: IRect,
    staging: ID3D11Texture2D,
}

fn open(device: &str, region: IRect) -> Result<Source> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for a in 0.. {
            // Ends with an error once there are no more adapters.
            let adapter = factory.EnumAdapters1(a)?;
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else { break };
                let d = output.GetDesc()?;
                if crate::sys::win::from_wide(&d.DeviceName) != device {
                    continue;
                }
                let screen = IRect::from(d.DesktopCoordinates);
                // A rotated display hands over an unrotated image; not worth the complexity here.
                let upright = d.Rotation == DXGI_MODE_ROTATION_IDENTITY || d.Rotation == DXGI_MODE_ROTATION_UNSPECIFIED;
                if !upright || region.intersect(&screen) != region {
                    return Err(E_NOTIMPL.into());
                }
                let (mut d3d, mut ctx) = (None, None);
                D3D11CreateDevice(
                    &adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_FLAG(0),
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut d3d),
                    None,
                    Some(&mut ctx),
                )?;
                let (d3d, ctx) = (d3d.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
                let staging = staging(&d3d, region.w() as u32, region.h() as u32)?;
                return Ok(Source { d3d, ctx, output: output.cast()?, local: region.offset(-screen.l, -screen.t), staging });
            }
        }
        Err(E_FAIL.into())
    }
}

fn watch(device: &str, region: IRect, stop: &AtomicBool, strip: &Strip, tx: &Sender<Reply>, core: isize) -> Result<()> {
    let src = open(device, region)?;
    let (w, h) = (region.w() as u32, region.h() as u32);
    let mut rects: Vec<RECT> = vec![RECT::default(); 64];
    let (mut now, mut before) = (Vec::with_capacity((w * h * 4) as usize), Vec::new());
    // Setbacks since the last frame that worked. A few are normal around mode changes, sign-in
    // screens and elevation prompts.
    let mut fails = 0;
    let mut frames = 0u32;
    while !stop.load(Acquire) {
        let dup = match unsafe { src.output.DuplicateOutput(&src.d3d) } {
            Ok(d) => d,
            Err(e) if fails > 20 || e.code() == DXGI_ERROR_UNSUPPORTED => return Err(e),
            Err(_) => {
                fails += 1;
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
        };
        // The first picture may differ from the caller's, whatever is said to have changed in it.
        let mut fresh = true;
        while !stop.load(Acquire) {
            // Changes add up while nobody is looking, so nothing is lost by letting the last picture be
            // drawn before asking for the next.
            if strip.full.load(Acquire) {
                std::thread::sleep(Duration::from_millis(2));
                continue;
            }
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            match unsafe { dup.AcquireNextFrame(120, &mut info, &mut res) } {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                Err(e) if fails > 20 => return Err(e),
                Err(_) => {
                    fails += 1;
                    std::thread::sleep(Duration::from_millis(50));
                    break;
                }
            }
            let began = Instant::now();
            now.clear();
            // Without a present time only the pointer moved, and the image may not be filled in at all.
            if info.LastPresentTime != 0 && (fresh || touched(&dup, &info, &mut rects, &src.local)) {
                if let Some(t) = res.and_then(|r| r.cast::<ID3D11Texture2D>().ok()) {
                    let l = &src.local;
                    let b = D3D11_BOX { left: l.l as u32, top: l.t as u32, front: 0, right: l.r as u32, bottom: l.b as u32, back: 1 };
                    unsafe { src.ctx.CopySubresourceRegion(&src.staging, 0, 0, 0, 0, &t, 0, Some(&b)) };
                    map_rows(&src.ctx, &src.staging, w, h, |_, row| now.extend_from_slice(row))?;
                    fresh = false;
                }
            }
            unsafe {
                let _ = dup.ReleaseFrame();
            }
            fails = 0;
            // Redrawing the glass is itself a change to the screen, though the glass is not in the picture.
            // Without this comparison it would keep itself awake for ever.
            if !now.is_empty() && now != before {
                frames += 1;
                strip.pixels.lock().unwrap_or_else(|e| e.into_inner()).clone_from(&now);
                std::mem::swap(&mut now, &mut before);
                strip.full.store(true, Release);
                if tx.send(Reply::LiveFrame).is_err() {
                    break;
                }
                crate::sys::core::wake(core);
                // About sixty updates a second is all the eye needs here.
                std::thread::sleep(Duration::from_millis(15).saturating_sub(began.elapsed()));
            }
        }
    }
    if std::env::var_os("WAPPLES_VERBOSE").is_some() {
        crate::log!("live glass: {frames} captured updates");
    }
    Ok(())
}

/// Whether anything within `area` changed in this frame.
fn touched(dup: &IDXGIOutputDuplication, info: &DXGI_OUTDUPL_FRAME_INFO, buf: &mut Vec<RECT>, area: &IRect) -> bool {
    let size = std::mem::size_of::<RECT>();
    let need = info.TotalMetadataBufferSize as usize;
    if need == 0 {
        return true;
    }
    if buf.len() * size < need {
        buf.resize(need / size + 1, RECT::default());
    }
    let cap = (buf.len() * size) as u32;
    unsafe {
        let mut used = 0;
        let mut moves: Vec<DXGI_OUTDUPL_MOVE_RECT> = vec![Default::default(); need / std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>() + 1];
        let mcap = (moves.len() * std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>()) as u32;
        if dup.GetFrameMoveRects(mcap, moves.as_mut_ptr(), &mut used).is_err() {
            return true;
        }
        if moves[..used as usize / std::mem::size_of::<DXGI_OUTDUPL_MOVE_RECT>()]
            .iter()
            .any(|m| IRect::from(m.DestinationRect).intersects(area))
        {
            return true;
        }
        if dup.GetFrameDirtyRects(cap, buf.as_mut_ptr(), &mut used).is_err() {
            return true;
        }
        buf[..used as usize / size].iter().any(|r| irect(r.left, r.top, r.right, r.bottom).intersects(area))
    }
}
