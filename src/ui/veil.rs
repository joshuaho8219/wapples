//! The glass that our apps' own windows are made of. Whatever is behind such a window shines through,
//! blurred, as on a Mac.
//!
//! Windows' compositor does this best, where there is a graphics card: always in step, and for nothing.
//! It cannot be asked whether it will, so a window looks for itself. For a moment its glass has a hole of
//! a few pixels, and what the screen shows there is compared with what is behind the window.
//!
//! Until that has turned out well, and where it does not, the glass is drawn from a still picture of
//! everything else on the screen. That one is taken anew whenever something happens to the window. The
//! next window gives the compositor another chance.

use crate::ctx::Ctx;
use crate::geom::*;
use crate::gfx::frost::Frost;
use crate::gfx::surface::Dib;
use crate::gfx::*;
use crate::logic::pixels::Pixels;
use crate::settings::LiveGlass;
use crate::sys::reg::{read_dword, Root};
use crate::sys::win::*;
use crate::ui::window::Window;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Where the hole is, in DIPs from the top left corner. It stays put when the window changes its size, and
/// there is nothing but glass that close to the edge.
const HOLE: (f32, f32) = (4.0, 100.0);
/// Blur radius of the pictures, in DIPs. It goes by doublings, and this is as soft as the compositor's.
const BLUR: f32 = 80.0;
/// A backdrop has to be this bright somewhere for its absence to show.
const BRIGHT: u8 = 48;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Known {
    /// Whether the compositor shows what is behind has yet to turn out.
    Nothing,
    Works,
    Fails,
}

/// What came of a look at the screen.
#[derive(Default)]
struct Seen {
    /// There was something of the window to be seen.
    open: bool,
    /// Brightness of what shows in the hole, if the window has one.
    hole: Option<u8>,
    /// The display without the window, unless the hole has already told everything.
    rest: Option<Picture>,
}

/// A part of the screen, and the smaller picture of it.
type Picture = (IRect, Pixels);

pub struct Veil {
    frost: Option<Frost>,
    known: Known,
    /// The glass has a hole, or gets one when it is drawn next.
    probing: bool,
    /// Somebody has to look at the screen once the window has been drawn.
    due: bool,
    /// Somebody is doing so.
    out: bool,
    seen: Arc<Mutex<Option<Seen>>>,
    /// Another window has found it to work.
    told: bool,
    plate: Option<Plate>,
    /// No picture of the screen can be had, or is wanted. The wallpaper has to do.
    blind: bool,
    /// Which wallpaper was last used for that.
    stamp: u32,
    /// Live glass is wanted.
    live: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Verdict {
    Works,
    /// There should be something, and there is nothing.
    Missing,
    /// All is dark there, which proves nothing either way.
    Unclear,
}

/// Judge by how bright the hole is, and how bright what is behind it. `told` if it has worked before.
fn weigh(told: bool, hole: u8, there: Option<u8>) -> Verdict {
    match there {
        // Where the compositor does not do it, there is next to no light: none at all, or a very dark grey.
        _ if hole >= BRIGHT => Verdict::Works,
        Some(t) if t >= BRIGHT => {
            if hole as u32 * 3 < t as u32 {
                Verdict::Missing
            } else {
                Verdict::Works
            }
        }
        _ if told => Verdict::Works,
        _ => Verdict::Unclear,
    }
}

/// Whether the compositor could show what is behind a window, going by what Windows says.
fn hopeful(gpu: &Gpu) -> bool {
    let wanted = read_dword(Root::User, r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency") != Some(0);
    // The tests run without a graphics card, and want to see what a window makes of it.
    let card = !gpu.software || std::env::var_os("WAPPLES_TRY_COMPOSITOR").is_some();
    wanted && card && os_build() >= 19041 && unsafe { GetSystemMetrics(SM_REMOTESESSION) } == 0
}

/// A note that one window leaves for the next once it has found it to work.
fn note(gpu: &Gpu) -> (std::path::PathBuf, String) {
    (crate::settings::cache_dir().join("frost"), format!("{} {}", os_build(), gpu.adapter))
}

impl Veil {
    /// Make the glass for a window, best before it is on screen.
    pub fn new(cx: &Ctx, win: &Window) -> Veil {
        let live = cx.cfg.glass.live == LiveGlass::Auto;
        let frost = (live && hopeful(&cx.gpu))
            .then(|| Frost::new(win.hwnd, win.scale).map_err(|e| crate::log!("no live backdrop: {e}")).ok())
            .flatten();
        let (path, this) = note(&cx.gpu);
        let told = frost.is_some() && std::fs::read_to_string(path).is_ok_and(|s| s == this);
        let mut v = Veil {
            known: match &frost {
                None => Known::Fails,
                Some(_) if told => Known::Works,
                Some(_) => Known::Nothing,
            },
            probing: frost.is_some(),
            due: live,
            out: false,
            seen: Default::default(),
            told,
            plate: None,
            blind: !live,
            stamp: 0,
            live,
            frost,
        };
        if v.live && v.known != Known::Works && !win.visible() {
            // There is nothing of the window on the screen yet, so a picture can be had at once.
            let r = display(cx, win);
            if let Some(px) = shot(r) {
                v.show(cx, win, &(r, px));
                v.due = v.probing;
            }
        }
        v
    }

    fn show(&mut self, cx: &Ctx, win: &Window, (r, px): &Picture) {
        if self.plate.as_ref().is_none_or(|p| p.region != *r || (p.sharp.w, p.sharp.h) != (px.w, px.h)) {
            self.plate = Plate::scaled(&cx.gpu, *r, px.w, px.h, soften(win, *r, px)).ok();
        }
        if let Some(p) = &self.plate {
            p.upload(&cx.gpu, &px.data);
        }
    }

    /// Take in whatever is new. Returns true if the window has to be drawn again.
    pub fn fresh(&mut self, cx: &mut Ctx, win: &Window) -> bool {
        let seen = self.seen.lock().ok().and_then(|mut s| s.take());
        let news = seen.as_ref().is_some_and(|s| s.open);
        if let Some(s) = seen {
            self.out = false;
            if s.open {
                self.probing = false;
                self.judge(cx, win, s);
            } else {
                // There was nothing of the window to be seen. Something will happen to it before there is.
                self.due = true;
            }
        }
        if self.blind && self.stamp != cx.back.stamp + 1 {
            if cx.back.small.is_empty() {
                cx.reload_backdrops();
            }
            (self.stamp, self.plate) = (cx.back.stamp + 1, None);
            return true;
        }
        news
    }

    fn judge(&mut self, cx: &Ctx, win: &Window, s: Seen) {
        let there = s.rest.as_ref().map(|p| brightness(p, win));
        if let Some(hole) = s.hole {
            if crate::log::verbose() {
                crate::log!("light through the glass in the end: {hole}, and behind the window: {there:?}");
            }
            let verdict = weigh(self.told, hole, there);
            let (path, this) = note(&cx.gpu);
            if verdict == Verdict::Works {
                if !self.told {
                    crate::log!("the compositor shows what is behind windows");
                    let _ = std::fs::create_dir_all(crate::settings::cache_dir());
                    let _ = std::fs::write(path, this);
                }
                (self.known, self.told, self.plate) = (Known::Works, true, None);
                return;
            }
            if verdict == Verdict::Missing {
                crate::log!("the compositor does not show what is behind windows, so the glass takes pictures instead");
                let _ = std::fs::remove_file(path);
            }
            (self.known, self.frost) = (Known::Fails, None);
        }
        if let Some(p) = &s.rest {
            self.show(cx, win, p);
        }
        self.blind = s.rest.is_none();
    }

    /// The compositor does it all, and the window need not be drawn again when it moves.
    pub fn through(&self) -> bool {
        self.known == Known::Works
    }

    /// The window has been moved, sized, or brought forward, so what is behind it may be something else.
    pub fn moved(&mut self) {
        self.due |= self.live && self.known != Known::Works;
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
            f.fit(win.inset, w * k, h * k, radius * k);
        }
        if self.blind {
            let m = cx.monitor_at(win.rect.l + win.rect.w() / 2, win.rect.t + win.rect.h() / 2);
            if self.plate.as_ref().is_none_or(|p| p.region != m.rect) {
                self.plate = cx.back.small.get(&m.handle).and_then(|px| {
                    let p = Plate::scaled(&cx.gpu, m.rect, px.w, px.h, soften(win, m.rect, px)).ok()?;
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
    pub fn hole(&self) -> Option<Rect> {
        self.probing.then(|| rect(HOLE.0 - 1.5, HOLE.1 - 1.5, 3.0, 3.0))
    }

    /// The window has been drawn. Have somebody look at the screen if there is a reason to.
    pub fn drawn(&mut self, cx: &Ctx, win: &Window) {
        if !self.due || self.out {
            return;
        }
        (self.due, self.out) = (false, true);
        let (to, h, core, k, r) = (self.seen.clone(), id(win.hwnd), id(cx.core), win.scale, display(cx, win));
        let hole = self.probing.then(|| ((HOLE.0 * k) as i32, (HOLE.1 * k) as i32));
        std::thread::spawn(move || {
            let s = look(hw(h), hole, r);
            if let Ok(mut to) = to.lock() {
                *to = Some(s);
            }
            crate::sys::core::wake(core);
        });
    }
}

/// How much to blur a picture of a part of the screen, in pixels of its own.
fn soften(win: &Window, r: IRect, px: &Pixels) -> f32 {
    BLUR * win.scale * px.w as f32 / r.w().max(1) as f32
}

/// The display that a window is on.
fn display(cx: &Ctx, win: &Window) -> IRect {
    cx.monitor_at(win.rect.l + win.rect.w() / 2, win.rect.t + win.rect.h() / 2).rect
}

/// How bright a picture is around the hole in a window, as far as the blur brings it in there.
fn brightness((r, px): &Picture, win: &Window) -> u8 {
    let (x, y) = (win.rect.l - r.l + (HOLE.0 * win.scale) as i32, win.rect.t - r.t + (HOLE.1 * win.scale) as i32);
    let (z, d) = (px.w as f32 / r.w() as f32, 20.0 * win.scale);
    let at = |v: i32, o: f32, n: u32| (((v as f32 + o) * z) as i32).clamp(0, n as i32 - 1) as u32;
    let (mut sums, mut n) = ([0u32; 3], 0);
    for yy in at(y, -d, px.h)..=at(y, d, px.h) {
        for xx in at(x, 0.0, px.w)..=at(x, d, px.w) {
            let c = px.at(xx, yy);
            (0..3).for_each(|i| sums[i] += c[i] as u32);
            n += 1;
        }
    }
    sums.iter().map(|s| (s / n.max(1)) as u8).max().unwrap_or(0)
}

/// A part of the screen at a quarter of its size. It is going to be blurred anyway.
fn shot(r: IRect) -> Option<Pixels> {
    let d = Dib::new(r.w(), r.h()).ok()?;
    d.grab_screen(r).ok()?;
    let (w, h) = (r.w() as u32, r.h() as u32);
    Some(Pixels { w, h, data: d.pixels().to_vec() }.resized(w / 4, h / 4))
}

/// Look through the hole in a window, if it has one, and at everything else on its display. Waits until the
/// window is there, and nothing covers the hole.
fn look(h: HWND, hole: Option<(i32, i32)>, screen: IRect) -> Seen {
    // Windows fades a new window in, and all the while what is behind it can be seen in any case.
    const FADE: u32 = 4;
    // Light has to last a little, and darkness longer. And since leaving the window out of a picture can
    // upset the compositor, the hole is not looked at again after that.
    const LIGHT: u32 = 2;
    const DARK: u32 = 4;
    let (mut there, mut lit, mut dark) = (0, 0, 0);
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(180));
        // Not in the middle of a drag.
        while unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) | GetAsyncKeyState(VK_RBUTTON.0 as i32) } < 0 {
            std::thread::sleep(Duration::from_millis(100));
        }
        unsafe {
            let _ = DwmFlush();
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                (there, lit, dark) = (0, 0, 0);
                continue;
            }
        }
        let mut light = None;
        if let Some((x, y)) = hole {
            there += 1;
            let r = client_rect(h);
            let p = POINT { x: r.l + x, y: r.t + y };
            if there < FADE || unsafe { GetAncestor(WindowFromPoint(p), GA_ROOT) } != h {
                continue;
            }
            let d = Dib::new(1, 1).ok().filter(|d| d.grab_screen(irect(p.x, p.y, p.x + 1, p.y + 1)).is_ok());
            light = d.and_then(|d| d.pixels()[..3].iter().copied().max());
            if crate::log::verbose() {
                crate::log!("light through the glass: {light:?}");
            }
            let bright = light.is_some_and(|l| l >= BRIGHT);
            (lit, dark) = if bright { (lit + 1, 0) } else { (0, dark + 1) };
            if lit == LIGHT {
                return Seen { open: true, hole: light, rest: None };
            }
            if dark < DARK {
                continue;
            }
        }
        let rest = without(h, &shadow(h), || shot(screen)).flatten().map(|px| (screen, px));
        return Seen { open: true, hole: light, rest };
    }
    Seen::default()
}

/// The pieces of a window's shadow, which lie right beneath it.
fn shadow(h: HWND) -> Vec<HWND> {
    let (mut v, mut p, me) = (vec![], h, std::process::id());
    while v.len() < 4 {
        match unsafe { GetWindow(p, GW_HWNDNEXT) } {
            Ok(n) if window_pid(n).0 == me && window_text(n) == "Shadow" => p = n,
            _ => break,
        }
        v.push(p);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_darkness_where_there_is_light_counts_against_the_compositor() {
        // Something shines through, and that settles it.
        assert_eq!(weigh(false, 90, None), Verdict::Works);
        assert_eq!(weigh(true, 90, Some(150)), Verdict::Works);
        assert_eq!(weigh(false, 40, Some(60)), Verdict::Works);
        // Nothing does, although it should, or so little that it cannot be what is there.
        assert_eq!(weigh(false, 0, Some(150)), Verdict::Missing);
        assert_eq!(weigh(true, 0, Some(150)), Verdict::Missing);
        assert_eq!(weigh(false, 10, Some(190)), Verdict::Missing);
        // It is as dark behind the window, or nobody knows.
        assert_eq!(weigh(false, 0, Some(5)), Verdict::Unclear);
        assert_eq!(weigh(false, 0, None), Verdict::Unclear);
        assert_eq!(weigh(true, 0, Some(5)), Verdict::Works);
    }
}
