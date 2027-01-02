//! Pictures of the screen itself, through the desktop duplication API.
//!
//! One thread for each display sleeps inside that until the compositor reports a change, and looks where
//! it was. Windows leaves the glass out of these pictures (see `hide_from_duplication`), and out of
//! those of every other program that works this way. Ordinary screenshots show it all the same.

use super::*;
use crate::geom::irect;
use crate::logic::view::{Exposure, Turn};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;

/// Longest wait for a change, after which orders are looked at.
const NAP: u32 = 100;

/// Watch a display until nobody has asked for that in a while.
pub fn run(inbox: &Inbox, mouth: Mouth, device: String) {
    Eye { device, mouth, watched: vec![], blind: false, looks: 0, pictures: 0 }.run(inbox)
}

struct Eye {
    device: String,
    mouth: Mouth,
    watched: Vec<Watched>,
    blind: bool,
    looks: u32,
    pictures: u32,
}

struct Watched {
    spot: Spot,
    shot: Option<Shot>,
    /// It lies where there is nothing to be seen.
    lost: bool,
}

/// What it takes to get a place from the graphics card into memory.
struct Shot {
    /// Where the place is in the picture that Windows hands over.
    source: IRect,
    still: Still,
}

impl Eye {
    fn run(mut self, inbox: &Inbox) {
        let mut lens: Option<Lens> = None;
        // Setbacks since the last frame that worked. A few are normal around mode changes, sign-in
        // screens and elevation prompts.
        let mut fails = 0u32;
        // Changes in a row that were no concern of ours.
        let mut idle = 0u32;
        loop {
            if !self.attend(inbox, &mut lens) {
                break;
            }
            let Some(l) = &mut lens else {
                match Lens::open(&self.device) {
                    Ok(l) => {
                        lens = Some(l);
                        self.watched.iter_mut().for_each(|w| (w.shot, w.lost) = (None, false));
                    }
                    Err(e) => {
                        fails += 1;
                        self.setback(fails, &e);
                        // Some graphics cards never can, and the others cannot for as long as somebody is
                        // asked for a password.
                        let never = e.code() == DXGI_ERROR_UNSUPPORTED;
                        inbox.pause(Duration::from_millis(if never {
                            30_000
                        } else if fails > 20 {
                            5000
                        } else {
                            250
                        }));
                    }
                }
                continue;
            };
            // Changes add up while nobody is looking, so nothing is lost by sleeping until somebody may
            // have a new picture. Windows does the least work if the last one is kept meanwhile.
            let held = button_down();
            let now = Instant::now();
            let first = self.watched.iter().map(|w| w.spot.due(held).unwrap_or(now)).min().unwrap_or(now);
            let gap = l.at + Duration::from_millis(if idle > 10 { 50 } else { 14 });
            let until = first.max(gap);
            if until > now && !self.watched.iter().any(|w| w.shot.is_none() && !w.lost) && inbox.pause(until - now) {
                continue;
            }
            let fresh = l.fresh;
            match l.look(NAP) {
                Ok(true) => {
                    fails = 0;
                    self.looks += 1;
                    let mut any = false;
                    for w in &mut self.watched {
                        if w.shot.is_none() && !w.lost {
                            let p = &w.spot.place;
                            w.shot = l.prepare(p).map_err(|e| crate::log!("{:?} cannot be watched: {e}", p.region)).ok();
                            w.lost = w.shot.is_none();
                        }
                        let Some(s) = &w.shot else { continue };
                        if fresh || l.touched(&s.source) {
                            if let Some(now) = &l.now {
                                s.still.keep(&l.ctx, now, &s.source);
                            }
                            (w.spot.pending, any) = (true, true);
                        }
                    }
                    idle = if any { 0 } else { idle + 1 };
                }
                // Nothing happened, or only the pointer moved.
                Ok(false) => {}
                Err(e) => {
                    fails += 1;
                    lens = None;
                    self.setback(fails, &e);
                    inbox.pause(Duration::from_millis(if fails > 20 { 5000 } else { 50 }));
                    continue;
                }
            }
            if let Err(e) = self.develop(l, held) {
                fails += 1;
                lens = None;
                self.setback(fails, &e);
            }
        }
        if crate::log::verbose() {
            crate::log!("live glass: {} looks at the screen, {} pictures", self.looks, self.pictures);
        }
    }

    /// Take in new orders. Returns false once nobody has been watching for a while.
    fn attend(&mut self, inbox: &Inbox, lens: &mut Option<Lens>) -> bool {
        if lock(&inbox.orders).end {
            inbox.dismiss(self.watched.iter().map(|w| &w.spot), &self.mouth);
            return false;
        }
        let take = || {
            let mut o = lock(&inbox.orders);
            (std::mem::take(&mut o.come), std::mem::take(&mut o.go))
        };
        let (mut come, mut go) = take();
        self.watched.retain(|w| !go.contains(&w.spot.id));
        if come.iter().all(|c| go.contains(&c.0)) && self.watched.is_empty() {
            // Windows composes the screen more cheaply while nobody has a copy made of it.
            *lens = None;
            inbox.pause(LINGER);
            let mut o = lock(&inbox.orders);
            if o.come.is_empty() {
                o.closed = true;
                return false;
            }
            (come, go) = (std::mem::take(&mut o.come), std::mem::take(&mut o.go));
        }
        for c in come.into_iter().filter(|c| !go.contains(&c.0)) {
            c.2.blind.store(self.blind, Release);
            self.watched.push(Watched { spot: Spot::new(c), shot: None, lost: false });
            if let Some(l) = lens {
                // Nothing is reported until something changes, so the first picture takes a fresh start.
                l.restart();
            }
        }
        true
    }

    /// Hand over the pictures whose turn it is, and that show something new.
    fn develop(&mut self, l: &Lens, held: bool) -> Result<()> {
        let now = Instant::now();
        let mut news = false;
        for w in &mut self.watched {
            if !w.spot.pending || w.spot.due(held).is_some_and(|t| t > now) {
                continue;
            }
            let Some(s) = &w.shot else { continue };
            w.spot.pending = false;
            let (pw, ph, px) = l.read(&s.still)?;
            if w.spot.offer(pw, ph, px, now) {
                news = true;
                self.pictures += 1;
            }
        }
        if std::mem::take(&mut self.blind) {
            self.watched.iter().for_each(|w| w.spot.strip.blind.store(false, Release));
            news = true;
        }
        if news {
            self.mouth.tell();
        }
        Ok(())
    }

    fn setback(&mut self, fails: u32, e: &Error) {
        // Not being able to for a moment is nothing to speak of.
        if self.blind || (fails < 6 && e.code() != DXGI_ERROR_UNSUPPORTED) {
            return;
        }
        crate::log!("{} cannot be watched for now, so its glass is renewed after each move instead: {e}", self.device);
        self.blind = true;
        self.watched.iter().for_each(|w| w.spot.strip.blind.store(true, Release));
        self.mouth.tell();
    }
}

// ---- One display ----------------------------------------------------------------------------------

struct Lens {
    d3d: ID3D11Device,
    ctx: ID3D11DeviceContext,
    output: IDXGIOutput1,
    dup: IDXGIOutputDuplication,
    screen: IRect,
    turn: Turn,
    hdr: Option<Exposure>,
    /// The latest picture, which is ours until the next one is asked for.
    now: Option<ID3D11Texture2D>,
    held: bool,
    /// Nothing has been seen since the duplication began, so everything counts as changed.
    fresh: bool,
    info: DXGI_OUTDUPL_FRAME_INFO,
    at: Instant,
    dirty: Vec<RECT>,
    moves: Vec<DXGI_OUTDUPL_MOVE_RECT>,
}

impl Lens {
    fn open(device: &str) -> Result<Lens> {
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
                    let (mut d3d, mut ctx) = (None, None);
                    let none = D3D11_CREATE_DEVICE_FLAG(0);
                    let (unknown, me) = (D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default());
                    D3D11CreateDevice(&adapter, unknown, me, none, None, D3D11_SDK_VERSION, Some(&mut d3d), None, Some(&mut ctx))?;
                    let (d3d, ctx) = (d3d.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
                    let bright = output
                        .cast::<IDXGIOutput6>()
                        .and_then(|o| o.GetDesc1())
                        .is_ok_and(|d| d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020);
                    let hdr = bright.then(|| Exposure::new(crate::sys::win::sdr_white(device)));
                    let output: IDXGIOutput1 = output.cast()?;
                    let dup = duplicate(&output, &d3d, hdr.is_some())?;
                    return Ok(Lens {
                        d3d,
                        ctx,
                        output,
                        dup,
                        screen: IRect::from(d.DesktopCoordinates),
                        turn: match d.Rotation {
                            DXGI_MODE_ROTATION_ROTATE90 => Turn::Quarter,
                            DXGI_MODE_ROTATION_ROTATE180 => Turn::Half,
                            DXGI_MODE_ROTATION_ROTATE270 => Turn::ThreeQuarters,
                            _ => Turn::None,
                        },
                        hdr,
                        now: None,
                        held: false,
                        fresh: true,
                        info: Default::default(),
                        at: Instant::now(),
                        dirty: vec![RECT::default(); 64],
                        moves: vec![Default::default(); 16],
                    });
                }
            }
            Err(E_FAIL.into())
        }
    }

    fn let_go(&mut self) {
        self.now = None;
        if std::mem::take(&mut self.held) {
            unsafe {
                let _ = self.dup.ReleaseFrame();
            }
        }
    }

    /// Have the next picture be the whole screen, whether anything changes or not.
    fn restart(&mut self) {
        if !self.fresh {
            self.let_go();
            // An error comes back with the next look.
            if let Ok(d) = duplicate(&self.output, &self.d3d, self.hdr.is_some()) {
                self.dup = d;
            }
            self.fresh = true;
        }
    }

    /// Wait for a change. True if there is a new picture.
    fn look(&mut self, ms: u32) -> Result<bool> {
        self.let_go();
        let mut res = None;
        match unsafe { self.dup.AcquireNextFrame(ms, &mut self.info, &mut res) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(false),
            Err(e) => return Err(e),
        }
        (self.held, self.at) = (true, Instant::now());
        // Without a present time only the pointer moved, and the image may not be filled in at all.
        if self.info.LastPresentTime == 0 {
            return Ok(false);
        }
        self.now = res.and_then(|r| r.cast().ok());
        self.fresh &= self.now.is_none();
        Ok(self.now.is_some())
    }

    /// Whether anything within an area of the picture has changed.
    fn touched(&mut self, area: &IRect) -> bool {
        let need = self.info.TotalMetadataBufferSize as usize;
        if need == 0 {
            return true;
        }
        let (r, m) = (size_of::<RECT>(), size_of::<DXGI_OUTDUPL_MOVE_RECT>());
        if self.dirty.len() * r < need {
            self.dirty.resize(need / r + 1, RECT::default());
        }
        if self.moves.len() * m < need {
            self.moves.resize(need / m + 1, Default::default());
        }
        unsafe {
            let mut used = 0;
            if self.dup.GetFrameMoveRects((self.moves.len() * m) as u32, self.moves.as_mut_ptr(), &mut used).is_err() {
                return true;
            }
            if self.moves[..used as usize / m].iter().any(|m| IRect::from(m.DestinationRect).intersects(area)) {
                return true;
            }
            if self.dup.GetFrameDirtyRects((self.dirty.len() * r) as u32, self.dirty.as_mut_ptr(), &mut used).is_err() {
                return true;
            }
            self.dirty[..used as usize / r].iter().any(|d| irect(d.left, d.top, d.right, d.bottom).intersects(area))
        }
    }

    /// Make ready for pictures of a place.
    fn prepare(&self, p: &Place) -> Result<Shot> {
        let now = self.now.as_ref().ok_or(E_FAIL)?;
        if p.region.is_empty() || p.region.intersect(&self.screen) != p.region {
            return Err(E_INVALIDARG.into());
        }
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { now.GetDesc(&mut d) };
        let source = self.turn.source(p.region.offset(-self.screen.l, -self.screen.t), self.screen.w(), self.screen.h());
        let still = Still::new(&self.d3d, source.w() as u32, source.h() as u32, p.halve, d.Format)?;
        Ok(Shot { source, still })
    }

    /// Get what was kept into memory: its size, and pixels as an ordinary picture has them.
    fn read(&self, s: &Still) -> Result<(u32, u32, Vec<u8>)> {
        let mut px = Vec::with_capacity((s.w * s.h * 4) as usize);
        match &self.hdr {
            Some(e) if s.light => s.read(&self.ctx, |_, row| e.develop(row, &mut px))?,
            _ => s.read(&self.ctx, |_, row| px.extend_from_slice(row))?,
        }
        let (w, h) = self.turn.seen(s.w, s.h);
        Ok((w, h, if self.turn == Turn::None { px } else { self.turn.upright(&px, s.w, s.h) }))
    }
}

impl Drop for Lens {
    fn drop(&mut self) {
        self.let_go();
    }
}

fn duplicate(output: &IDXGIOutput1, d3d: &ID3D11Device, hdr: bool) -> Result<IDXGIOutputDuplication> {
    unsafe {
        if hdr {
            // Otherwise everything brighter than a dim white would come back as white.
            let formats = [DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_FORMAT_B8G8R8A8_UNORM];
            if let Ok(d) = output.cast::<IDXGIOutput5>().and_then(|o| o.DuplicateOutput1(d3d, 0, &formats)) {
                return Ok(d);
            }
        }
        output.DuplicateOutput(d3d)
    }
}
