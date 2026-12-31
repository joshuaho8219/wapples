//! Live backdrop for glass that has something moving beneath it.
//!
//! A thread sleeps inside the desktop duplication API until the compositor reports a change,
//! checks whether the change touches our strip of screen, and if so copies just that strip.
//! It exists only while a window overlaps the glass. The first picture is taken by the caller,
//! because nothing is reported until something changes.

use super::*;
use crate::geom::{irect, IRect};
use crate::sys::work::Reply;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Live {
    stop: Arc<AtomicBool>,
    /// Set by the thread when a frame has been copied, cleared once it has been drawn.
    pending: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    multi: ID3D11Multithread,
}

struct Job {
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    origin: (i32, i32),
    region: IRect,
    dest: ID3D11Texture2D,
}

// The device is put in multithread-protected mode before the thread starts, and the only thing
// the thread does with the shared context is copy between textures, which leaves no state behind.
unsafe impl Send for Job {}

fn find_output(gpu: &Gpu, device: &str) -> Result<(IDXGIOutput1, IRect)> {
    unsafe {
        let ad = gpu.d3d.cast::<IDXGIDevice>()?.GetAdapter()?;
        let mut i = 0;
        loop {
            let o = ad.EnumOutputs(i)?;
            let d = o.GetDesc()?;
            if crate::sys::win::from_wide(&d.DeviceName) == device {
                // A rotated display hands over an unrotated image; not worth the complexity here.
                if d.Rotation != DXGI_MODE_ROTATION_IDENTITY && d.Rotation != DXGI_MODE_ROTATION_UNSPECIFIED {
                    return Err(E_NOTIMPL.into());
                }
                return Ok((o.cast()?, d.DesktopCoordinates.into()));
            }
            i += 1;
        }
    }
}

impl Live {
    pub fn start(gpu: &Gpu, device: &str, plate: &Plate, tx: Sender<Reply>, core: isize) -> Result<Live> {
        let (output, screen) = find_output(gpu, device)?;
        let region = plate.region.intersect(&screen);
        if region != plate.region {
            return Err(E_INVALIDARG.into());
        }
        let multi: ID3D11Multithread = gpu.ctx.cast()?;
        unsafe {
            // Fail here, on the caller's thread, if duplication is not available at all.
            drop(output.DuplicateOutput(&gpu.d3d)?);
            let _ = multi.SetMultithreadProtected(true);
        }
        let job =
            Job { d3d: gpu.d3d.clone(), ctx: gpu.ctx.clone(), output, origin: (screen.l, screen.t), region, dest: plate.sharp.tex.clone() };
        let (stop, pending) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (s, p) = (stop.clone(), pending.clone());
        let thread = std::thread::Builder::new()
            .name("wapples-live".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                let job = job;
                run(&job, &s, &p, &tx, core)
            })
            .map_err(|_| Error::from(E_FAIL))?;
        Ok(Live { stop, pending, thread: Some(thread), multi })
    }

    /// The latest frame has been used; the thread may copy the next.
    pub fn consumed(&self) {
        self.pending.store(false, Release);
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe {
            let _ = self.multi.SetMultithreadProtected(false);
        }
    }
}

fn run(j: &Job, stop: &AtomicBool, pending: &AtomicBool, tx: &Sender<Reply>, core: isize) {
    let local = j.region.offset(-j.origin.0, -j.origin.1);
    let mut rects: Vec<RECT> = vec![RECT::default(); 64];
    // Setbacks since the last frame that worked. A few are normal around mode changes, sign-in
    // screens and elevation prompts.
    let mut fails = 0;
    let mut frames = 0u32;
    while !stop.load(Acquire) {
        if fails > 20 {
            let _ = tx.send(Reply::LiveFailed);
            crate::sys::core::wake(core);
            break;
        }
        let dup = match unsafe { j.output.DuplicateOutput(&j.d3d) } {
            Ok(d) => d,
            Err(_) => {
                fails += 1;
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }
        };
        // Set when a change was seen but could not be copied yet.
        let mut owed = false;
        while !stop.load(Acquire) {
            let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
            let mut res = None;
            match unsafe { dup.AcquireNextFrame(120, &mut info, &mut res) } {
                Ok(()) => {}
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => continue,
                Err(_) => {
                    fails += 1;
                    std::thread::sleep(Duration::from_millis(50));
                    break;
                }
            }
            let began = Instant::now();
            // Without a present time only the pointer moved, and the image may not be filled in at all.
            let drawn = info.LastPresentTime != 0;
            owed |= drawn && touched(&dup, &info, &mut rects, &local);
            let mut sent = false;
            if drawn && owed && !pending.load(Acquire) {
                if let Some(t) = res.and_then(|r| r.cast::<ID3D11Texture2D>().ok()) {
                    let b = D3D11_BOX {
                        left: local.l as u32,
                        top: local.t as u32,
                        front: 0,
                        right: local.r as u32,
                        bottom: local.b as u32,
                        back: 1,
                    };
                    unsafe { j.ctx.CopySubresourceRegion(&j.dest, 0, 0, 0, 0, &t, 0, Some(&b)) };
                    owed = false;
                    sent = true;
                }
            }
            unsafe {
                let _ = dup.ReleaseFrame();
            }
            fails = 0;
            if sent {
                frames += 1;
                pending.store(true, Release);
                if tx.send(Reply::LiveFrame).is_err() {
                    return;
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
