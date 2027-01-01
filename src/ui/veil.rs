//! The glass that our apps' own windows are made of. Whatever is behind such a window shines through,
//! blurred, as on a Mac.
//!
//! Windows' compositor does this best, where there is a graphics card: always in step, and for nothing.
//! It cannot be asked whether it will, so a window looks for itself. For a moment its glass has a hole of
//! a few pixels. What the screen shows there is compared with a picture of what is behind the window.
//! Until the two are found to agree, and where they do not, the glass is drawn from such pictures.

use crate::ctx::Ctx;
use crate::geom::*;
use crate::gfx::frost::Frost;
use crate::gfx::surface::Dib;
use crate::gfx::*;
use crate::logic::pixels::Pixels;
use crate::settings::LiveGlass;
use crate::sys::lens::Lens;
use crate::sys::reg::{read_dword, Root};
use crate::sys::win::*;
use crate::ui::window::Window;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Where the hole is: this far in from the left edge, at half height. In DIPs.
const HOLE: f32 = 4.0;
/// Blur radius of the pictures, in DIPs.
const BLUR: f32 = 34.0;
/// A backdrop has to be this bright somewhere for its absence to show.
const BRIGHT: u8 = 40;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Known {
    /// Whether the compositor shows what is behind has yet to turn out.
    Nothing,
    Works,
    Fails,
}

/// Looking through the hole.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Probe {
    /// Wanted with the next picture of the window.
    Wanted,
    /// Drawn, and somebody is looking.
    Out,
    Done,
}

pub struct Veil {
    frost: Option<Frost>,
    known: Known,
    probe: Probe,
    /// What the screen showed in the hole: a colour, with the top bit set once it is there.
    seen: Arc<AtomicU32>,
    dark: u8,
    plate: Option<Plate>,
    /// What is behind the hole, going by the picture.
    there: Option<u8>,
    lens: Option<Lens>,
    /// Which wallpaper was last used in place of all that.
    stamp: u32,
    /// Live glass is wanted.
    live: bool,
}

/// Whether the compositor could show what is behind a window, going by what Windows says.
fn hopeful(gpu: &Gpu) -> bool {
    let wanted = read_dword(Root::User, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency") != Some(0);
    wanted && !gpu.software && os_build() >= 17763 && unsafe { GetSystemMetrics(SM_REMOTESESSION) } == 0
}

/// A note that one window leaves for the next once it has found it to work.
fn note(gpu: &Gpu) -> (std::path::PathBuf, String) {
    (crate::settings::cache_dir().join("frost"), format!("{} {}", os_build(), gpu.adapter))
}

impl Veil {
    /// Make the glass for a window, best before it is on screen.
    pub fn new(cx: &Ctx, win: &Window) -> Veil {
        let mut v = Veil {
            frost: None,
            known: Known::Fails,
            probe: Probe::Done,
            seen: Default::default(),
            dark: 0,
            plate: None,
            there: None,
            lens: None,
            stamp: 0,
            live: cx.cfg.glass.live == LiveGlass::Auto,
        };
        if v.live && hopeful(&cx.gpu) {
            v.frost = Frost::new(win.hwnd, win.scale).map_err(|e| crate::log!("no live backdrop: {e}")).ok();
        }
        if v.frost.is_some() {
            let (path, this) = note(&cx.gpu);
            v.known = if std::fs::read_to_string(path).is_ok_and(|s| s == this) { Known::Works } else { Known::Nothing };
            v.probe = Probe::Wanted;
        }
        if v.live && v.known != Known::Works {
            // A still picture is there at once, and others follow.
            let r = region(cx, win);
            if let Some(d) = Dib::new(r.w(), r.h()).ok().filter(|d| !win.visible() && d.grab_screen(r).is_ok()) {
                v.show(cx, win, r, r.w() as u32, r.h() as u32, d.pixels());
            }
            v.lens = Lens::new(win.hwnd, cx.core);
        }
        v
    }

    fn show(&mut self, cx: &Ctx, win: &Window, r: IRect, w: u32, h: u32, px: &[u8]) {
        if self.plate.as_ref().is_none_or(|p| p.region != r || (p.sharp.w, p.sharp.h) != (w, h)) {
            self.plate = Plate::scaled(&cx.gpu, r, w, h, BLUR * win.scale * w as f32 / r.w() as f32).ok();
        }
        if let Some(p) = &self.plate {
            p.upload(&cx.gpu, px);
        }
        // The neighbourhood of the hole, as far as the blur brings it in.
        let (x, y) = (win.rect.l - r.l + (HOLE * win.scale) as i32, win.rect.t - r.t + win.rect.h() / 2);
        let (z, d) = (w as f32 / r.w() as f32, 20.0 * win.scale);
        let at = |v: i32, o: f32, n: u32| (((v as f32 + o) * z) as i32).clamp(0, n as i32 - 1);
        let (mut sums, mut n) = ([0u32; 3], 0);
        for yy in at(y, -d, h)..=at(y, d, h) {
            for xx in at(x, 0.0, w)..=at(x, d, w) {
                let i = ((yy as u32 * w + xx as u32) * 4) as usize;
                (0..3).for_each(|c| sums[c] += px[i + c] as u32);
                n += 1;
            }
        }
        self.there = sums.iter().map(|s| (s / n.max(1)) as u8).max();
    }

    /// Take in whatever is new. Returns true if the window has to be drawn again.
    pub fn fresh(&mut self, cx: &mut Ctx, win: &Window) -> bool {
        let mut news = false;
        if self.blind() && self.stamp != cx.back.stamp + 1 {
            // The wallpaper has to do where nothing better is to be had.
            if cx.back.small.is_empty() {
                cx.reload_backdrops();
            }
            (self.stamp, self.plate, news) = (cx.back.stamp + 1, None, true);
        }
        if let Some(l) = &self.lens {
            l.aim(Some(region(cx, win)));
            if let Some((r, Pixels { w, h, data })) = l.take() {
                self.show(cx, win, r, w, h, &data);
                news = true;
            }
        }
        let seen = self.seen.swap(0, AcqRel);
        if seen != 0 {
            news = true;
            self.probe = Probe::Done;
            self.judge(cx, win, seen.to_le_bytes()[..3].iter().copied().max().unwrap_or(0));
        }
        news
    }

    /// The hole was this bright.
    fn judge(&mut self, cx: &Ctx, win: &Window, seen: u8) {
        let black = seen <= 2;
        let (path, this) = note(&cx.gpu);
        match (self.known, self.there.filter(|t| *t >= BRIGHT)) {
            (Known::Works, _) if !black => {}
            // It did once, or so the note says. Compare it with a picture after all.
            (Known::Works, _) => {
                (self.known, self.probe) = (Known::Nothing, Probe::Wanted);
                self.lens = Lens::new(win.hwnd, cx.core);
            }
            (Known::Nothing, Some(_)) if !black => {
                crate::log!("the compositor shows what is behind windows");
                let _ = std::fs::create_dir_all(crate::settings::cache_dir());
                let _ = std::fs::write(path, this);
                self.known = Known::Works;
                (self.lens, self.plate, self.there) = (None, None, None);
            }
            (Known::Nothing, Some(_)) => {
                self.dark += 1;
                self.probe = Probe::Wanted;
                if self.dark >= 3 {
                    crate::log!("the compositor does not show what is behind windows, so the glass takes pictures instead");
                    let _ = std::fs::remove_file(path);
                    (self.known, self.probe, self.frost) = (Known::Fails, Probe::Done, None);
                }
            }
            // All is dark behind it, which proves nothing either way. It is tried again elsewhere.
            _ => {}
        }
    }

    /// Nothing can be found out about what is behind, or nobody wants to know.
    fn blind(&self) -> bool {
        self.known == Known::Fails && self.lens.as_ref().is_none_or(Lens::blind)
    }

    /// The compositor does it all, and the window need not be drawn again when it moves.
    pub fn through(&self) -> bool {
        self.known == Known::Works
    }

    /// The window has been moved somewhere else, where there may be more to tell by.
    pub fn moved(&mut self) {
        if self.known == Known::Nothing && self.probe == Probe::Done {
            self.probe = Probe::Wanted;
        }
    }

    /// Something about Windows changed that the answer may depend on.
    pub fn reconsider(&mut self, cx: &Ctx, win: &Window) {
        let live = cx.cfg.glass.live == LiveGlass::Auto;
        if live != self.live || live && hopeful(&cx.gpu) != (self.known != Known::Fails) {
            *self = Veil { plate: self.plate.take(), ..Veil::new(cx, win) };
        }
    }

    /// Fill a window with glass, replacing everything in it. `dense` is the least there is of the glass's
    /// own colour.
    pub fn draw(&mut self, cx: &Ctx, win: &Window, radius: f32, dense: f32) {
        let (w, h) = win.size();
        let through = self.known == Known::Works;
        if let Some(f) = &self.frost {
            let k = win.scale;
            f.fit(w * k, h * k, radius * k);
        }
        if self.blind() {
            let m = cx.monitor_at(win.rect.l + win.rect.w() / 2, win.rect.t + win.rect.h() / 2);
            if self.plate.as_ref().is_none_or(|p| p.region != m.rect) {
                self.plate = cx.back.small.get(&m.handle).and_then(|px| {
                    let p = Plate::scaled(&cx.gpu, m.rect, px.w, px.h, 7.0 * win.scale).ok()?;
                    p.upload(&cx.gpu, &px.data);
                    Some(p)
                });
            }
        }
        cx.glass(win, self.plate.as_ref().filter(|_| !through), &[Shape::new(rect(0.0, 0.0, w, h), radius)], |l| {
            // Anything can be behind it, and it has to stay readable.
            l.amount = l.amount.max(dense).max(if l.tint.luma() > 0.5 { 0.66 } else { 0.56 });
            l.frost = 1.0;
            l.through = through;
            // The shadow is a window of its own.
            (l.shadow, l.outline) = (0.0, 0.0);
        });
    }

    /// Brightness of what is behind, as far as it is known.
    pub fn luma(&self, cx: &Ctx) -> f32 {
        self.plate.as_ref().map_or(if cx.dark { 0.15 } else { 0.85 }, |p| p.luma.get())
    }

    /// Where to leave a hole in everything that is drawn, in DIPs.
    pub fn hole(&self, win: &Window) -> Option<Rect> {
        let y = (win.size().1 * 0.5).round();
        (self.probe != Probe::Done).then(|| rect(HOLE - 1.5, y - 1.5, 3.0, 3.0))
    }

    /// The window has been drawn. If that was with a hole, have somebody look at it.
    pub fn drawn(&mut self, cx: &Ctx, win: &Window) {
        if self.probe != Probe::Wanted {
            return;
        }
        self.probe = Probe::Out;
        let (to, h, core, k) = (self.seen.clone(), id(win.hwnd), id(cx.core), win.scale);
        let (x, y) = ((HOLE * k) as i32, ((win.size().1 * 0.5).round() * k) as i32);
        std::thread::spawn(move || {
            to.store(look(hw(h), x, y) | 1 << 31, Release);
            crate::sys::core::wake(core);
        });
    }
}

/// What is behind a window, and a little around it.
fn region(cx: &Ctx, win: &Window) -> IRect {
    let r = win.rect;
    let m = cx.monitor_at(r.l + r.w() / 2, r.t + r.h() / 2);
    glass::plate_region(r, (24.0 * win.scale) as i32, m.rect)
}

/// The colour that the screen shows at a point of a window, once the window is there and nothing covers
/// it. Black if that does not come to pass.
fn look(h: HWND, x: i32, y: i32) -> u32 {
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(180));
        unsafe {
            let _ = DwmFlush();
        }
        let r = client_rect(h);
        let p = POINT { x: r.l + x, y: r.t + y };
        let open = unsafe { IsWindowVisible(h).as_bool() && GetAncestor(WindowFromPoint(p), GA_ROOT) == h };
        if open {
            let d = Dib::new(1, 1).ok().filter(|d| d.grab_screen(irect(p.x, p.y, p.x + 1, p.y + 1)).is_ok());
            if let Some(d) = d {
                let c = d.pixels();
                return u32::from_le_bytes([c[0], c[1], c[2], 0]);
            }
        }
    }
    0
}
