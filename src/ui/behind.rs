//! What a piece of glass sees: the screen behind it, as it is at every moment.
//!
//! A panel opens with a still picture, which is there at once. If anything behind it can move, such as
//! another window or a wallpaper that is alive, newer pictures keep arriving for as long as it is open.
//! The dock and the menu bar are always there, so they only watch while there is a reason to.

use crate::ctx::Ctx;
use crate::geom::IRect;
use crate::gfx::glass::mean_luma;
use crate::gfx::live::{Feed, Place};
use crate::gfx::{Gpu, Plate};
use std::time::Duration;
use windows::Win32::Foundation::HWND;

/// How long glass keeps watching after the last reason to has gone, in seconds. Whatever moves for
/// reasons that nobody knows of gives itself away in that time.
const LINGER: f64 = 3.0;

pub struct Behind {
    plate: Option<Plate>,
    /// Brightness of what is there, from 0 to 1, for choosing legible colours.
    pub luma: f32,
    /// The same for the left half and the right half.
    pub sides: (f32, f32),
    pub region: IRect,
    /// Blur radius in screen pixels.
    blur: f32,
    feed: Option<Feed>,
    /// Until when to watch without a reason.
    until: f64,
    /// It has been looked at, as opposed to guessed from the wallpaper's file.
    pub seen: bool,
}

impl Behind {
    /// Start with a still picture, or with nothing until there is one.
    pub fn new(still: Option<Plate>, region: IRect, blur: f32) -> Behind {
        let luma = still.as_ref().map_or(0.5, |p| p.luma.get());
        Behind { plate: still, luma, sides: (luma, luma), region, blur, feed: None, until: 0.0, seen: false }
    }

    /// Keep it up to date from here on. `have` is the average colour of the still picture, if that will do
    /// until something changes. Returns false where it cannot be done.
    pub fn follow(&mut self, cx: &Ctx, glass: HWND, halve: u32, have: Option<[u8; 3]>, every: Duration) -> bool {
        // One way of watching may have turned out not to work, which leaves the other.
        if self.feed.as_ref().is_none_or(Feed::over) {
            let (x, y) = (self.region.l + self.region.w() / 2, self.region.t + self.region.h() / 2);
            self.feed = cx.live.watch(glass, &cx.monitor_at(x, y).device, Place { region: self.region, halve, have, every });
        }
        self.feed.is_some()
    }

    /// Stay with the last picture.
    pub fn rest(&mut self) {
        self.feed = None;
    }

    pub fn following(&self) -> bool {
        self.feed.is_some()
    }

    /// Changes cannot be watched here, so somebody has to look.
    pub fn blind(&self) -> bool {
        self.feed.as_ref().is_some_and(Feed::blind)
    }

    /// Whether to go on watching: for as long as there is a reason, and a little longer.
    pub fn needed(&mut self, now: f64, reason: bool) -> bool {
        if reason {
            self.until = self.until.max(now + LINGER);
        }
        now < self.until
    }

    /// Something may look different from now on, so watch for a while.
    pub fn look(&mut self, now: f64) {
        self.until = self.until.max(now + LINGER);
    }

    pub fn plate(&self) -> Option<&Plate> {
        self.plate.as_ref()
    }

    /// Give up the last picture, for somebody else to begin with.
    pub fn leave(self) -> Option<Plate> {
        self.plate
    }

    /// Take in the newest picture, if there is one. Returns true if the glass has to be drawn again.
    pub fn fresh(&mut self, gpu: &Gpu, now: f64) -> bool {
        let Some(f) = self.feed.take() else { return false };
        let news = f.take(|w, h, px| self.take(gpu, w, h, px));
        self.feed = Some(f);
        if news {
            // What keeps moving keeps being watched.
            self.until = self.until.max(now + LINGER);
        }
        news
    }

    /// Use these pixels, which show the whole region in whatever size.
    pub fn take(&mut self, gpu: &Gpu, w: u32, h: u32, px: &[u8]) {
        if self.plate.as_ref().is_none_or(|p| (p.sharp.w, p.sharp.h) != (w, h)) {
            // Smaller than the still picture was, so the same blur takes fewer pixels.
            self.plate = Plate::scaled(gpu, self.region, w, h, self.blur * w as f32 / self.region.w() as f32).ok();
        }
        self.sides = sides(px, w as usize);
        if let Some(p) = &self.plate {
            p.upload(gpu, px);
            // Text changes colour when what is behind it does, but not with every flicker.
            let l = p.luma.get();
            if (l - self.luma).abs() > 0.08 || !self.seen {
                self.luma = l;
            }
        }
        self.seen = true;
    }
}

/// Brightness of the two halves of a picture.
fn sides(px: &[u8], w: usize) -> (f32, f32) {
    let (mut l, mut r) = (0.0, 0.0);
    let rows = px.chunks_exact(w * 4);
    let n = rows.len().max(1) as f32;
    for row in rows {
        let (a, b) = row.split_at(w / 2 * 4);
        l += mean_luma(a) / n;
        r += mean_luma(b) / n;
    }
    (l, r)
}

/// How often to halve pictures for glass that blurs this much, on a display with this scale.
pub fn halvings(scale: f32, frost: f32) -> u32 {
    (scale.log2().round().max(0.0) as u32 + (frost >= 0.5) as u32).min(2)
}
