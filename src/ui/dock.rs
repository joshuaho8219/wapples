//! The dock.

use crate::anim::Spring;
use crate::ctx::{draw_icon, Cmd, Ctx};
use crate::event::{Btn, Ev, Tick};
use crate::geom::*;
use crate::gfx::surface::Dib;
use crate::gfx::*;
use crate::logic::docklayout::{layout, max_growth, Params, Slot};
use crate::logic::taskbutton::State;
use crate::logic::tile;
use crate::settings::Pin;
use crate::sys::appbar::{AppBar, Edge};
use crate::sys::apps::{LIBRARY, SETTINGS, TRASH, TRASH_FULL};
use crate::sys::jumplist::Section;
use crate::sys::win::{frame_rect, hw, id, monitor_info, without, Monitor};
use crate::ui::behind::{halvings, Behind};
use crate::ui::menu::{Item, MenuRequest, Place, ROW};
use crate::ui::window::{Kind, Window};
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

pub const TAG: u32 = 1;
const GAP: f32 = 5.0;
const PAD_X: f32 = 9.0;
const PAD_TOP: f32 = 8.0;
const PAD_BOTTOM: f32 = 11.0;
/// Space between the bar and the edge of the screen.
const FLOAT: f32 = 6.0;
const SHADOW: f32 = 34.0;
const LABEL_H: f32 = 28.0;
/// Icons that can be added before the window has to be rebuilt wider.
const SPARE: usize = 6;
const LABEL: Style = Style::new(12.5).medium().center();
/// Time for a frame without the label to reach the screen.
const CLEAR: f64 = 0.035;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Library,
    App,
    Separator,
    Trash,
}

struct Entry {
    what: What,
    key: String,
    pinned: bool,
    windows: usize,
    /// 0..1 while being added or removed.
    grow: Spring,
    leaving: bool,
    bounce_from: Option<f64>,
    bounces: u32,
}

struct Drag {
    index: usize,
    start: (f32, f32),
    live: bool,
    at: (f32, f32),
}

pub struct Dock {
    win: Option<Window>,
    sensor: Option<Window>,
    bar: Option<AppBar>,
    monitor: Option<Monitor>,
    pub plate: Option<Plate>,
    /// What is really there, once the dock has looked. It comes before `plate`.
    back: Option<Behind>,
    stamp: u32,
    entries: Vec<Entry>,
    cursor: Option<(f32, f32)>,
    mag: Spring,
    label: Spring,
    label_x: Spring,
    label_w: Spring,
    label_text: String,
    hover: Option<usize>,
    press: Option<usize>,
    drag: Option<Drag>,
    drop_on: Option<usize>,
    hide: Spring,
    suspended: bool,
    slots: Vec<Slot>,
    span: (f32, f32),
    expanded: bool,
    /// Icons are on their way to where they belong, since some have come or gone.
    moving: bool,
    /// Icon size in use; smaller than the setting when the dock is full.
    size: f32,
    capacity: usize,
    menu: Option<MenuRequest>,
    /// The app whose jump list the menu is waiting for, where it goes in the menu, and since when.
    jump: Option<(String, usize, f64)>,
    /// Badges ready to draw, by window, with the version each was made from.
    badges: HashMap<isize, (u32, ID2D1Bitmap1)>,
    /// Everything that is on the glass, finished, with the colour it was drawn in. Over a wallpaper that
    /// moves, new glass goes under it many times a second.
    face: Option<(Surface, Color)>,
    dirty: bool,
}

impl Default for Dock {
    fn default() -> Self {
        Dock {
            win: None,
            sensor: None,
            bar: None,
            monitor: None,
            plate: None,
            back: None,
            stamp: 0,
            entries: vec![],
            cursor: None,
            mag: Spring::new(0.0, 0.24, 1.0),
            label: Spring::new(0.0, 0.30, 0.80),
            label_x: Spring::new(0.0, 0.20, 0.92).eps(0.05),
            label_w: Spring::new(0.0, 0.22, 0.90).eps(0.05),
            label_text: String::new(),
            hover: None,
            press: None,
            drag: None,
            drop_on: None,
            hide: Spring::new(0.0, 0.34, 0.92),
            suspended: false,
            slots: vec![],
            span: (0.0, 0.0),
            expanded: false,
            moving: false,
            size: 0.0,
            capacity: 0,
            menu: None,
            jump: None,
            badges: HashMap::new(),
            face: None,
            dirty: true,
        }
    }
}

impl Dock {
    pub fn owns(&self, h: isize) -> bool {
        self.sensor.as_ref().is_some_and(|w| w.id() == h) || self.win.as_ref().is_some_and(|w| w.id() == h)
    }

    pub fn appbar_code(&self) -> Option<u32> {
        self.bar.as_ref().map(AppBar::code)
    }

    /// More icons have arrived than the window was made for.
    pub fn outgrown(&self) -> bool {
        self.win.is_some() && self.entries.len() > self.capacity
    }

    pub fn register_bar(&mut self) {
        if let Some(b) = &mut self.bar {
            b.register();
        }
    }

    /// See to it that windows stay out from under the dock. Returns true if it is worth looking again.
    pub fn check_bar(&mut self) -> bool {
        self.bar.as_mut().is_some_and(AppBar::check)
    }

    pub fn reconsider_bar(&mut self) {
        if let Some(b) = &mut self.bar {
            b.reconsider();
        }
    }

    /// The dock's visible bar in screen pixels, for deciding whether anything sits beneath it.
    fn bar_rect(&self) -> Option<IRect> {
        let w = self.win.as_ref()?;
        let (l, r) = self.rest_span();
        let k = w.scale;
        let top = w.size().1 - FLOAT - self.bar_h();
        Some(irect(w.rect.l + (l * k) as i32, w.rect.t + (top * k) as i32, w.rect.l + (r * k) as i32, w.rect.b - (FLOAT * k) as i32))
    }

    pub fn window(&self) -> Option<&Window> {
        self.win.as_ref()
    }

    /// Something may look different behind the dock from now on.
    pub fn look(&mut self, now: f64) {
        if let Some(b) = &mut self.back {
            b.look(now);
        }
    }

    /// Have the glass follow what is behind it for as long as there is a reason to, and a little longer.
    /// `moved` when a window has just come to rest after moving. Returns true if it is worth asking again.
    pub fn mind(&mut self, cx: &Ctx, moved: bool) -> bool {
        let (Some(r), Some(bar), Some(w)) = (self.region(), self.bar_rect(), &self.win) else { return false };
        // A dock that has hidden itself shows nothing.
        let on = cx.may_look() && !self.suspended && (self.hide.target < 0.5 || self.hide.value < 0.98);
        if self.back.as_ref().is_none_or(|b| b.region != r) {
            // Until there is a new picture, the last one is closer to the truth than the wallpaper's file.
            let mut b = Behind::new(self.back.take().and_then(Behind::leave), r, 22.0 * w.scale);
            b.look(cx.now);
            self.back = Some(b);
        }
        let Some(b) = &mut self.back else { return false };
        let reason = on && cx.stirs(bar);
        if !on {
            cx.live.let_in(w.hwnd);
        }
        if !on || !b.needed(cx.now, reason) {
            b.rest();
            return false;
        }
        b.follow(cx, w.hwnd, halvings(w.scale, cx.look(1.0).frost), None, cx.pace());
        if b.blind() && (moved || !b.seen) {
            // Without word of changes, taking a picture now and then is the only way to see any.
            let d = Dib::new(r.w(), r.h()).ok().filter(|d| without(w.hwnd, &[], || d.grab_screen(r).is_ok()) == Some(true));
            if let Some(d) = d {
                b.take(&cx.gpu, r.w() as u32, r.h() as u32, d.pixels());
                self.dirty = true;
            }
        }
        b.following() && !reason
    }

    /// Changes behind the dock cannot be watched.
    pub fn blind(&self) -> bool {
        self.back.as_ref().is_some_and(Behind::blind)
    }

    /// Stop watching, until asked again.
    pub fn rest(&mut self) {
        if let Some(b) = &mut self.back {
            b.rest();
        }
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    /// A program changed its badge or progress.
    pub fn buttons_changed(&mut self, cx: &mut Ctx) {
        self.dirty = true;
        // Not while a menu is about to open in the label's place.
        if self.hover.is_some() && self.label.target > 0.5 {
            self.update_label(cx);
        }
    }

    fn icon(&self) -> f32 {
        self.size
    }

    fn bar_h(&self) -> f32 {
        self.icon() + PAD_TOP + PAD_BOTTOM
    }

    pub fn close(&mut self, cx: &mut Ctx) {
        if let Some(s) = &self.sensor {
            crate::sys::drop::revoke(s.hwnd);
        }
        *self = Dock { entries: std::mem::take(&mut self.entries), ..Default::default() };
        cx.back.forget(TAG);
    }

    /// Match windows, reserved space and scale to the current settings and display.
    pub fn setup(&mut self, cx: &mut Ctx) {
        if !cx.cfg.dock.enabled {
            self.close(cx);
            return;
        }
        let m = cx.primary();
        self.monitor = Some(m.clone());
        self.size = cx.cfg.dock.icon_size;
        self.sync(cx);
        self.capacity = self.entries.len() + SPARE;
        let k = m.scale;
        // Reserve the strip the dock covers, unless it hides itself.
        let thick = ((self.bar_h() + FLOAT * 2.0) * k).round() as i32;
        if cx.cfg.dock.autohide {
            self.bar = None;
        } else if let Some(b) = &mut self.bar {
            b.update(m.rect, thick);
        } else {
            self.bar = AppBar::new(Edge::Bottom, m.rect, thick).map_err(|e| crate::log!("dock app bar: {e}")).ok();
        }
        let floor = self.floor();
        let (w, h) = self.wanted_size(cx, &m);
        let (pw, ph) = ((w * k).round() as i32, (h * k).round() as i32);
        let r = irect(m.rect.l + (m.rect.w() - pw) / 2, floor - ph, m.rect.l + (m.rect.w() - pw) / 2 + pw, floor);
        let fresh = self.win.is_none();
        if let Some(win) = &mut self.win {
            if let Err(e) = win.move_to(&cx.gpu, r, k) {
                crate::log!("dock resize: {e}");
            }
        } else {
            match (Window::new(&cx.gpu, Kind::Overlay, "Dock", r, k), Window::new(&cx.gpu, Kind::Sensor, "Dock Sensor", r, k)) {
                (Ok(a), Ok(b)) => {
                    crate::sys::drop::accept(b.hwnd);
                    self.win = Some(a);
                    self.sensor = Some(b);
                }
                (a, b) => {
                    crate::log!("dock window: {:?} {:?}", a.err(), b.err());
                    return;
                }
            }
        }
        self.plate = None;
        self.dirty = true;
        self.hide.go(if cx.cfg.dock.autohide { 1.0 } else { 0.0 }, cx.calm);
        if fresh {
            self.hide.snap(1.0);
            self.hide.go(if cx.cfg.dock.autohide { 1.0 } else { 0.0 }, cx.calm);
        }
        self.arrange(cx);
        self.place_sensor();
        let region = self.region().unwrap();
        cx.want_backdrop(TAG, m.handle, region);
        if !self.suspended {
            self.show();
        }
    }

    /// What the dock stands on: the edge of the screen, or a taskbar that is there already.
    fn floor(&self) -> i32 {
        let edge = self.monitor.as_ref().map_or(0, |m| m.rect.b);
        self.bar.as_ref().map_or(edge, |b| b.granted().b)
    }

    /// The shell has since given the dock a different place.
    pub fn misplaced(&self) -> bool {
        self.win.as_ref().is_some_and(|w| w.rect.b != self.floor())
    }

    pub fn raise(&self) {
        if let (Some(w), Some(s)) = (&self.win, &self.sensor) {
            w.raise();
            s.place_under(w.hwnd);
        }
    }

    fn show(&mut self) {
        if let (Some(w), Some(s)) = (&mut self.win, &mut self.sensor) {
            s.show();
            w.show();
            w.raise();
            s.place_under(w.hwnd);
        }
    }

    fn region(&self) -> Option<IRect> {
        let (w, m) = (self.win.as_ref()?, self.monitor.as_ref()?);
        Some(glass::plate_region(w.rect, (24.0 * w.scale) as i32, m.rect))
    }

    fn params(&self, cx: &Ctx) -> Params {
        Params {
            size: self.icon(),
            gap: GAP,
            peak: if cx.cfg.dock.magnify { cx.cfg.dock.magnification } else { 1.0 },
            amount: self.mag.value.clamp(0.0, 1.0),
        }
    }

    fn wanted_size(&self, cx: &Ctx, m: &Monitor) -> (f32, f32) {
        let p = self.params(cx);
        // Leave room for a few more apps so opening one does not resize the window.
        let n = self.entries.len() + SPARE;
        let rest = n as f32 * (p.size + GAP) + PAD_X * 2.0;
        let w = rest + 2.0 * (max_growth(&p, n) + SHADOW);
        let h = FLOAT + self.bar_h() + p.size * (p.peak - 1.0) + LABEL_H + 14.0 + SHADOW * 0.6;
        (w.min(m.rect.w() as f32 / m.scale), h)
    }

    /// Icons shrink before the dock would outgrow the screen.
    fn fit(&mut self, cx: &Ctx) {
        let Some(m) = &self.monitor else { return };
        let room = m.rect.w() as f32 / m.scale - 2.0 * (PAD_X + 24.0);
        let units: f32 = self.entries.iter().map(|e| if e.what == What::Separator { 0.16 } else { 1.0 }).sum();
        let gaps = GAP * self.entries.len() as f32;
        self.size = cx.cfg.dock.icon_size.min(((room - gaps) / units.max(1.0)).floor()).max(20.0);
    }

    fn rest_span(&self) -> (f32, f32) {
        let Some(w) = &self.win else { return (0.0, 0.0) };
        let widths = self.widths();
        let total = widths.iter().sum::<f32>() * self.icon() + GAP * (widths.len() as f32 - 1.0).max(0.0) + PAD_X * 2.0;
        let l = (w.size().0 - total) * 0.5;
        (l, l + total)
    }

    fn widths(&self) -> Vec<f32> {
        self.entries.iter().map(|e| if e.what == What::Separator { 0.16 } else { 1.0 } * e.grow.value.max(0.0)).collect()
    }

    fn arrange(&mut self, cx: &Ctx) {
        let (l, _) = self.rest_span();
        let cur = self.cursor.map(|c| c.0);
        let p = self.params(cx);
        let widths = self.widths();
        // Items that are still growing do not magnify, so mark them thin.
        let (slots, a, b) = layout(&widths, l + PAD_X, cur.or(Some(self.label_x.value)).filter(|_| p.amount > 0.0), &p);
        self.slots = slots;
        self.span = (a - PAD_X, b + PAD_X);
    }

    /// The input window covers the bar, plus the room magnified icons take up while they are up.
    fn place_sensor(&mut self) {
        let Some(w) = &self.win else { return };
        let k = w.scale;
        let hidden = self.hide.target > 0.5;
        let (l, r) = self.rest_span();
        let rect = if hidden {
            irect(w.rect.l, w.rect.b - (3.0 * k).ceil() as i32, w.rect.r, w.rect.b)
        } else {
            let grow = if self.expanded { (self.span.0 - l).abs().max((self.span.1 - r).abs()) + 24.0 } else { 0.0 };
            let up = if self.expanded { self.icon() * 0.75 } else { 0.0 };
            let top = w.size().1 - FLOAT - self.bar_h() - up;
            irect(w.rect.l + ((l - grow) * k) as i32, w.rect.t + (top * k) as i32, w.rect.l + ((r + grow) * k) as i32, w.rect.b)
        };
        if let Some(s) = &mut self.sensor {
            if s.rect != rect {
                s.rect = rect;
                use windows::Win32::UI::WindowsAndMessaging::*;
                unsafe {
                    let _ = SetWindowPos(
                        s.hwnd,
                        None,
                        rect.l,
                        rect.t,
                        rect.w(),
                        rect.h(),
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOREDRAW,
                    );
                }
            }
        }
    }

    /// Hide completely while something is full screen.
    pub fn suspend(&mut self, on: bool) {
        if on != self.suspended {
            self.suspended = on;
            if on {
                if let (Some(w), Some(s)) = (&mut self.win, &mut self.sensor) {
                    w.hide();
                    s.hide();
                }
            } else if self.win.is_some() {
                self.show();
                self.dirty = true;
            }
        }
    }

    /// Bring entries in line with pins and open windows, animating the difference.
    pub fn sync(&mut self, cx: &mut Ctx) {
        self.size = if self.size == 0.0 { cx.cfg.dock.icon_size } else { self.size };
        let mut want: Vec<(What, String, bool, usize)> = vec![];
        if cx.cfg.dock.show_library {
            want.push((What::Library, LIBRARY.into(), true, 0));
        }
        let pins = cx.cfg.dock.pins.clone().unwrap_or_default();
        for p in &pins {
            let key = cx.apps.register_pin(p);
            if !want.iter().any(|w| w.1 == key) {
                let n = cx.desk.of(&key).len();
                want.push((What::App, key, true, n));
            }
        }
        // Unpinned running apps keep the order in which they first appeared.
        let mut running: Vec<String> = self.entries.iter().filter(|e| e.what == What::App && !e.leaving).map(|e| e.key.clone()).collect();
        for w in cx.desk.wins.iter().rev() {
            if !running.contains(&w.key) {
                running.push(w.key.clone());
            }
        }
        for key in running {
            let n = cx.desk.of(&key).len();
            if n > 0 && key != SETTINGS && !want.iter().any(|w| w.1 == key) {
                want.push((What::App, key, false, n));
            }
        }
        if cx.cfg.dock.show_trash {
            want.push((What::Separator, "|".into(), true, 0));
            want.push((What::Trash, TRASH.into(), true, 0));
        }

        let first = self.entries.is_empty();
        let mut old: Vec<Entry> = std::mem::take(&mut self.entries);
        for (what, key, pinned, windows) in want {
            if let Some(i) = old.iter().position(|e| e.key == key) {
                // Anything skipped over on the way has gone; let it shrink in place.
                for mut gone in old.drain(..i).collect::<Vec<_>>() {
                    if self.entries.iter().any(|e| e.key == gone.key) {
                        continue;
                    }
                    gone.leaving = true;
                    gone.grow.go(0.0, cx.calm);
                    self.entries.push(gone);
                }
                let mut e = old.remove(0);
                if windows > e.windows {
                    e.bounces = 0;
                }
                e.pinned = pinned;
                e.windows = windows;
                e.leaving = false;
                e.grow.go(1.0, cx.calm);
                self.entries.push(e);
            } else {
                let mut grow = Spring::new(if first || cx.calm { 1.0 } else { 0.0 }, 0.34, 0.86);
                grow.to(1.0);
                self.entries.push(Entry { what, key, pinned, windows, grow, leaving: false, bounce_from: None, bounces: 0 });
            }
        }
        for mut gone in old {
            gone.leaving = true;
            gone.grow.go(0.0, cx.calm);
            self.entries.push(gone);
        }
        // An entry that moved position leaves a stale twin behind.
        let mut seen: Vec<String> = vec![];
        self.entries.retain(|e| {
            if e.leaving {
                return true;
            }
            let dup = seen.contains(&e.key);
            seen.push(e.key.clone());
            !dup
        });
        let live: Vec<String> = self.entries.iter().filter(|e| !e.leaving).map(|e| e.key.clone()).collect();
        self.entries.retain(|e| !(e.leaving && live.contains(&e.key)));
        self.fit(cx);
        (self.dirty, self.moving) = (true, true);
        self.publish_min_rects(cx);
    }

    /// Tell the shell where each window's icon is, so minimising flies into the dock.
    fn publish_min_rects(&self, cx: &Ctx) {
        let Some(w) = &self.win else { return };
        let mut m = HashMap::new();
        for (e, s) in self.entries.iter().zip(&self.slots) {
            if e.what == What::App {
                for win in cx.desk.of(&e.key) {
                    m.insert(win.hwnd, self.slot_screen(w, s));
                }
            }
        }
        if std::env::var_os("WAPPLES_VERBOSE").is_some() {
            // Lets the desktop test find icons without guessing at the layout.
            let at = |s: &Slot| (self.slot_screen(w, s).l + self.slot_screen(w, s).r) / 2;
            let v: Vec<String> = self.entries.iter().zip(&self.slots).map(|(e, s)| format!("{}={}", cx.apps.name(&e.key), at(s))).collect();
            crate::log!("dock slots: {}", v.join("; "));
        }
        crate::sys::core::set_min_rects(m);
    }

    fn slot_screen(&self, w: &Window, s: &Slot) -> IRect {
        let k = w.scale;
        let b = w.size().1 - FLOAT - PAD_BOTTOM;
        irect(
            w.rect.l + (s.x * k) as i32,
            w.rect.t + ((b - s.size) * k) as i32,
            w.rect.l + ((s.x + s.size) * k) as i32,
            w.rect.t + (b * k) as i32,
        )
    }

    pub fn bounce(&mut self, cx: &Ctx, key: &str, times: u32) {
        if cx.calm {
            return;
        }
        if let Some(e) = self.entries.iter_mut().find(|e| e.key == key && !e.leaving) {
            e.bounce_from.get_or_insert(cx.now);
            e.bounces = times;
        }
    }

    fn at(&self, x: f32) -> Option<usize> {
        self.slots
            .iter()
            .zip(&self.entries)
            .position(|(s, e)| x >= s.x - GAP * 0.5 && x < s.x + s.size + GAP * 0.5 && e.what != What::Separator && !e.leaving)
    }

    pub fn event(&mut self, cx: &mut Ctx, h: isize, ev: &Ev) {
        let (Some(w), Some(s)) = (&self.win, &self.sensor) else { return };
        if s.id() != h {
            if matches!(ev, Ev::Paint) {
                self.dirty = true;
            }
            return;
        }
        let k = w.scale;
        let to = |x: i32, y: i32| ((s.rect.l + x - w.rect.l) as f32 / k, (s.rect.t + y - w.rect.t) as f32 / k);
        match ev {
            Ev::Move(x, y) => {
                let p = to(*x, *y);
                self.pointer(cx, p);
            }
            Ev::Leave => {
                if self.drag.as_ref().is_some_and(|d| d.live) {
                    return;
                }
                self.leave(cx);
            }
            Ev::Down(Btn::Left, x, y) => {
                let p = to(*x, *y);
                self.press = self.at(p.0);
                if let Some(i) = self.press {
                    self.drag = Some(Drag { index: i, start: p, live: false, at: p });
                }
                cx.timers.cancel(Tick::PreviewOpen);
                self.dirty = true;
            }
            Ev::Up(Btn::Left, x, y) => {
                let p = to(*x, *y);
                let drag = self.drag.take();
                let press = self.press.take();
                self.dirty = true;
                if let Some(d) = drag.filter(|d| d.live) {
                    self.finish_drag(cx, d);
                } else if let (Some(a), Some(b)) = (press, self.at(p.0)) {
                    if a == b {
                        self.click(cx, a);
                    }
                }
            }
            Ev::Up(Btn::Middle, x, y) => {
                if let Some(i) = self.at(to(*x, *y).0) {
                    if self.entries[i].what == What::App {
                        let key = self.entries[i].key.clone();
                        self.bounce(cx, &key, 2);
                        cx.cmd(Cmd::NewWindow(key));
                    }
                }
            }
            Ev::Up(Btn::Right, x, y) => {
                let p = to(*x, *y);
                self.context_menu(cx, p);
            }
            Ev::Wheel(d, x, y) => {
                if let Some(i) = self.at(to(*x, *y).0) {
                    if self.entries[i].what == What::App {
                        cx.cmd(Cmd::CycleApp(self.entries[i].key.clone(), if *d > 0.0 { -1 } else { 1 }));
                    }
                }
            }
            Ev::DragOver(x, y) => {
                let p = to(*x, *y);
                self.pointer(cx, p);
                self.drop_on = self.at(p.0);
                self.dirty = true;
            }
            Ev::DragLeave => {
                self.drop_on = None;
                self.leave(cx);
            }
            Ev::Drop(x, y, files) => {
                let p = to(*x, *y);
                self.drop_files(cx, p.0, files);
                self.drop_on = None;
                self.leave(cx);
            }
            _ => {}
        }
    }

    fn pointer(&mut self, cx: &mut Ctx, p: (f32, f32)) {
        self.cursor = Some(p);
        self.dirty = true;
        cx.timers.cancel(Tick::DockHide);
        if self.hide.target > 0.5 {
            self.hide.go(0.0, cx.calm);
            self.place_sensor();
        }
        if let Some(d) = &mut self.drag {
            d.at = p;
            let moved = ((p.0 - d.start.0).powi(2) + (p.1 - d.start.1).powi(2)).sqrt();
            if !d.live && moved > 7.0 && self.entries[d.index].what == What::App {
                d.live = true;
                self.press = None;
                self.label.go(0.0, cx.calm);
                cx.cmd(Cmd::ClosePreviews);
            }
            if d.live {
                self.reorder_live();
                return;
            }
        }
        self.mag.go(1.0, cx.calm);
        if !self.expanded {
            self.expanded = true;
            self.arrange(cx);
            self.place_sensor();
        }
        self.arrange(cx);
        let hit = self.at(p.0);
        if hit != self.hover {
            self.hover = hit;
            self.update_label(cx);
            cx.timers.cancel(Tick::PreviewOpen);
            if let Some(i) = hit {
                cx.timers.cancel(Tick::PreviewClose);
                if self.entries[i].what == What::App && self.entries[i].windows > 0 && cx.cfg.dock.previews {
                    cx.after(Tick::PreviewOpen, 0.45);
                } else {
                    cx.cmd(Cmd::ClosePreviews);
                }
            }
        }
    }

    fn update_label(&mut self, cx: &mut Ctx) {
        match self.hover {
            Some(i) => {
                let e = &self.entries[i];
                let name = cx.apps.name(&e.key);
                self.label_text = match (e.what, cx.buttons.progress(&cx.desk.handles(&e.key))) {
                    (What::Trash, _) if cx.status.trash_items > 0 => format!("{name}  ·  {}", cx.status.trash_items),
                    (_, Some((s, v))) if s != State::Busy => format!("{name}  ·  {:.0}%", v * 100.0),
                    _ => name,
                };
                let w = canvas::text_width(&cx.gpu, &self.label_text, LABEL).min(260.0) + 26.0;
                let x = self.slots[i].x + self.slots[i].size * 0.5;
                if self.label.value < 0.05 {
                    self.label_x.snap(x);
                    self.label_w.snap(w);
                }
                self.label_w.go(w, cx.calm);
                self.label.go(1.0, cx.calm);
            }
            None => self.label.go(0.0, cx.calm),
        }
    }

    pub fn hide_label(&mut self, calm: bool) {
        self.label.go(0.0, calm);
        self.dirty = true;
    }

    fn leave(&mut self, cx: &mut Ctx) {
        if let Some(c) = self.cursor {
            self.label_x.snap(self.label_x.value);
            // Keep the last position while the icons settle, so they shrink in place.
            self.cursor = Some(c);
        }
        self.mag.go(0.0, cx.calm);
        self.label.go(0.0, cx.calm);
        self.hover = None;
        self.press = None;
        self.dirty = true;
        cx.timers.cancel(Tick::PreviewOpen);
        cx.after(Tick::PreviewClose, 0.30);
        if cx.cfg.dock.autohide {
            cx.after(Tick::DockHide, 0.45);
        }
    }

    pub fn timer_menu(&mut self, cx: &mut Ctx) {
        self.jump = None;
        if let Some(m) = self.menu.take() {
            cx.cmd(Cmd::Menu(m));
        }
    }

    /// An app's own tasks and recent files have been read: add them to the menu about to open.
    pub fn jump_list(&mut self, cx: &mut Ctx, key: &str, mut sections: Vec<Section>) {
        if std::env::var_os("WAPPLES_VERBOSE").is_some() {
            let v: Vec<String> = sections
                .iter()
                .map(|s| format!("{}: {}", s.title, s.entries.iter().map(|e| e.title.as_str()).collect::<Vec<_>>().join(", ")))
                .collect();
            crate::log!("jump list of {key}: {}", v.join("; "));
        }
        let (Some(m), Some((_, at, since))) = (&mut self.menu, self.jump.take_if(|j| j.0 == key)) else { return };
        // On a small display, shorten the longest list until the menu fits without scrolling.
        let rows = self.monitor.as_ref().map_or(40.0, |m| (m.rect.h() as f32 / m.scale - self.size - 90.0) / ROW) as usize;
        let room = rows.saturating_sub(m.items.len() + sections.len() * 2);
        while sections.iter().map(|s| s.entries.len()).sum::<usize>() > room {
            match sections.iter_mut().max_by_key(|s| s.entries.len()).filter(|s| s.entries.len() > 1) {
                Some(s) => s.entries.pop(),
                None => break,
            };
        }
        let mut v = vec![];
        for s in sections {
            v.push(Item::header(s.title));
            v.extend(s.entries.into_iter().map(|e| Item::new(e.title.clone(), Cmd::Jump(key.to_string(), e))));
            v.push(Item::separator());
        }
        m.items.splice(at..at, v);
        cx.after(Tick::DockLabel, (since + CLEAR - cx.now).max(0.0));
    }

    pub fn timer_hide(&mut self, cx: &Ctx) {
        if cx.cfg.dock.autohide && self.hover.is_none() && self.drag.is_none() {
            self.hide.go(1.0, cx.calm);
            if cx.calm {
                self.place_sensor();
            }
            self.dirty = true;
        }
    }

    /// The hover timer fired: ask for window previews of the icon under the pointer.
    pub fn timer_preview(&mut self, cx: &mut Ctx) {
        let (Some(i), Some(w)) = (self.hover, &self.win) else { return };
        if self.drag.is_none() {
            let r = self.slot_screen(w, &self.slots[i]);
            cx.cmd(Cmd::Previews(self.entries[i].key.clone(), r));
        }
    }

    fn click(&mut self, cx: &mut Ctx, i: usize) {
        cx.cmd(Cmd::ClosePreviews);
        let key = self.entries[i].key.clone();
        match self.entries[i].what {
            What::Library => cx.cmd(Cmd::Library),
            What::Trash => cx.cmd(Cmd::Open("shell:RecycleBinFolder".into())),
            What::Separator => {}
            What::App => {
                if self.entries[i].windows == 0 {
                    self.bounce(cx, &key, 10);
                    cx.cmd(Cmd::Launch(key));
                } else {
                    cx.cmd(Cmd::ActivateApp(key));
                }
            }
        }
    }

    fn context_menu(&mut self, cx: &mut Ctx, p: (f32, f32)) {
        let Some(w) = &self.win else { return };
        cx.cmd(Cmd::ClosePreviews);
        let mut v = vec![];
        let mut jump = None;
        let hit = self.at(p.0);
        let mut anchor = irect(
            w.rect.l + (p.0 * w.scale) as i32,
            w.rect.t + ((w.size().1 - FLOAT - self.bar_h()) * w.scale) as i32,
            w.rect.l + (p.0 * w.scale) as i32 + 1,
            w.rect.b,
        );
        match hit.map(|i| &self.entries[i]) {
            Some(e) if e.what == What::App => {
                anchor = self.slot_screen(w, &self.slots[hit.unwrap()]);
                let key = e.key.clone();
                let wins = cx.desk.of(&key);
                for x in wins.iter().take(12) {
                    v.push(
                        Item::new(if x.title.is_empty() { "Untitled".into() } else { x.title.clone() }, Cmd::Activate(x.hwnd))
                            .checked(x.hwnd == cx.desk.active),
                    );
                }
                if !v.is_empty() {
                    v.push(Item::separator());
                }
                jump = Some((key.clone(), v.len(), cx.now));
                let ours = crate::logic::ours::by_key(&key);
                if e.windows == 0 || ours.is_none_or(|o| o.many) {
                    v.push(Item::new(if e.windows > 0 { "New Window" } else { "Open" }, Cmd::NewWindow(key.clone())));
                }
                if let Some(o) = ours {
                    if let Some(k) = cx.apps.original(&key) {
                        v.push(Item::new(format!("Open Windows’ {}", o.of), Cmd::Launch(k)));
                    }
                } else if let Some(a) = cx.apps.get(&key).filter(|a| !a.path.is_empty() && !a.aumid.contains('!')) {
                    v.push(Item::new("Run as Administrator", Cmd::OpenWith(format!("runas:{}", a.path), vec![])));
                    v.push(Item::new("Show in Finder", Cmd::Reveal(a.path.clone())));
                }
                v.push(Item::separator());
                v.push(if e.pinned {
                    Item::new("Remove from Dock", Cmd::Unpin(key.clone()))
                } else {
                    Item::new("Keep in Dock", Cmd::Pin(key.clone()))
                });
                if e.windows > 0 {
                    v.push(Item::separator());
                    v.push(Item::new("Hide", Cmd::HideApp(key.clone())));
                    v.push(Item::new("Quit", Cmd::QuitApp(key)));
                }
            }
            Some(e) if e.what == What::Trash => {
                anchor = self.slot_screen(w, &self.slots[hit.unwrap()]);
                v.push(Item::new("Open", Cmd::Open("shell:RecycleBinFolder".into())));
                v.push(Item::new("Empty Trash…", Cmd::EmptyTrash).enabled(cx.status.trash_items > 0));
            }
            Some(e) if e.what == What::Library => {
                anchor = self.slot_screen(w, &self.slots[hit.unwrap()]);
                v.push(Item::new("Open Launchpad", Cmd::Library));
                v.push(Item::new("Search", Cmd::Search));
                v.push(Item::separator());
                v.push(Item::new("Dock Settings…", Cmd::Settings("desktop")));
            }
            _ => {
                v.push(Item::new("Dock Settings…", Cmd::Settings("desktop")));
                v.push(Item::new("Overview", Cmd::Overview));
                let ours = crate::apps::stands_in(&cx.cfg, "activity");
                v.push(Item::new(if ours { "Activity Monitor" } else { "Task Manager" }, Cmd::Open("taskmgr.exe".into())));
            }
        }
        // Let a frame without the label reach the screen first: the menu's glass samples it.
        self.label.snap(0.0);
        self.dirty = true;
        self.menu = Some(MenuRequest { items: v, anchor, place: Place::Above, owner: TAG });
        if let Some((key, ..)) = &jump {
            crate::sys::jumplist::request(key.clone(), cx.apps.identities(key), cx.work.tx.clone(), id(cx.core));
        }
        // Usually ready within a few hundredths of a second; the menu does not wait long for it.
        cx.after(Tick::DockLabel, if jump.is_some() { 0.30 } else { CLEAR });
        self.jump = jump;
    }

    // ---- Rearranging ----

    fn reorder_live(&mut self) {
        let Some(d) = &mut self.drag else { return };
        let first = self.entries.iter().position(|e| e.what == What::App).unwrap_or(0);
        let last = self.entries.iter().rposition(|e| e.what == What::App).unwrap_or(0);
        while d.index > first && d.at.0 < self.slots[d.index - 1].x + self.slots[d.index - 1].size * 0.5 {
            self.entries.swap(d.index, d.index - 1);
            d.index -= 1;
        }
        while d.index < last && d.at.0 > self.slots[d.index + 1].x + self.slots[d.index + 1].size * 0.5 {
            self.entries.swap(d.index, d.index + 1);
            d.index += 1;
        }
    }

    fn pulled_off(&self, d: &Drag) -> bool {
        self.win.as_ref().is_some_and(|w| d.at.1 < w.size().1 - FLOAT - self.bar_h() - self.icon() * 0.6)
    }

    fn finish_drag(&mut self, cx: &mut Ctx, d: Drag) {
        let off = self.pulled_off(&d);
        if off {
            self.entries[d.index].pinned = false;
        } else {
            self.entries[d.index].pinned = true;
        }
        let pins: Vec<Pin> =
            self.entries.iter().filter(|e| e.what == What::App && e.pinned && !e.leaving).filter_map(|e| cx.apps.pin_for(&e.key)).collect();
        cx.cfg.dock.pins = Some(pins);
        cx.save_soon();
        self.sync(cx);
        self.leave(cx);
    }

    fn drop_files(&mut self, cx: &mut Ctx, x: f32, files: &[String]) {
        match self.at(x).map(|i| (self.entries[i].what, self.entries[i].key.clone(), i)) {
            Some((What::Trash, ..)) => cx.cmd(Cmd::TrashFiles(files.to_vec())),
            Some((What::App, key, i)) => {
                let can_pin = |f: &String| f.to_lowercase().ends_with(".exe") || f.to_lowercase().ends_with(".lnk");
                if files.iter().all(can_pin) {
                    let first = self.entries.iter().position(|e| e.what == What::App).unwrap_or(0);
                    for f in files {
                        cx.cmd(Cmd::PinPath(f.clone(), Some(i - first)));
                    }
                } else {
                    self.bounce(cx, &key, 2);
                    cx.cmd(Cmd::OpenWith(key, files.to_vec()));
                }
            }
            _ => {
                for f in files.iter().filter(|f| f.to_lowercase().ends_with(".exe") || f.to_lowercase().ends_with(".lnk")) {
                    cx.cmd(Cmd::PinPath(f.clone(), None));
                }
            }
        }
    }

    // ---- Drawing ----

    /// Advance animation and draw if anything changed. Returns true while still moving.
    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        if self.win.is_none() || self.suspended {
            return false;
        }
        if self.plate.is_none() || self.stamp != cx.back.stamp {
            if let Some(r) = self.region() {
                let k = self.win.as_ref().unwrap().scale;
                if let Some(p) = cx.wall_plate(TAG, r, k) {
                    self.plate = Some(p);
                    self.dirty = true;
                }
                self.stamp = cx.back.stamp;
            }
        }
        let stirred = self.back.as_mut().is_some_and(|b| b.fresh(&cx.gpu, cx.now));
        let mut busy = self.mag.step(dt);
        let was_hiding = self.hide.value;
        busy |= self.hide.step(dt);
        for e in &mut self.entries {
            self.moving |= e.grow.step(dt);
        }
        busy |= self.moving;
        let before = self.entries.len();
        self.entries.retain(|e| !(e.leaving && e.grow.value <= 0.02));
        if before != self.entries.len() {
            self.fit(cx);
            (self.dirty, self.moving) = (true, true);
        }
        if self.mag.value <= 0.001 && self.mag.target == 0.0 {
            self.cursor = None;
            if self.expanded {
                self.expanded = false;
                self.arrange(cx);
                self.place_sensor();
                self.publish_min_rects(cx);
            }
        }
        if was_hiding != self.hide.value && self.hide.settled() {
            self.place_sensor();
        }
        for e in &mut self.entries {
            if let Some(t) = e.bounce_from {
                let n = ((cx.now - t) / BOUNCE as f64) as u32;
                if n >= e.bounces.max(1) {
                    e.bounce_from = None;
                    e.bounces = 0;
                }
                busy = true;
                self.dirty = true;
            }
        }
        if self.moving && self.entries.iter().all(|e| e.grow.settled()) && !self.expanded {
            // At rest again, and elsewhere than before.
            self.moving = false;
            self.arrange(cx);
            self.publish_min_rects(cx);
        }
        if !busy && !self.dirty && self.label.settled() && self.label_x.settled() && self.label_w.settled() {
            if stirred {
                self.draw_glass(cx);
            }
            return false;
        }
        self.arrange(cx);
        if let Some(i) = self.hover.filter(|i| *i < self.slots.len()) {
            self.label_x.go(self.slots[i].x + self.slots[i].size * 0.5, cx.calm);
        }
        busy |= self.label.step(dt);
        busy |= self.label_x.step(dt);
        busy |= self.label_w.step(dt);
        if busy && self.expanded {
            self.place_sensor();
        }
        self.dirty = false;
        self.draw(cx);
        busy
    }

    /// Draw everything afresh.
    fn draw(&mut self, cx: &mut Ctx) {
        self.face = None;
        let Some((l, ink)) = self.lay_glass(cx) else { return };
        let gpu = cx.gpu.clone();
        let Some(c) = self.win.as_ref().and_then(|w| w.surface.as_ref()).map(|s| s.canvas(&gpu)) else { return };
        self.draw_face(cx, &c, &l, ink);
        self.show_drawn(&gpu, c);
    }

    /// Only what is behind the dock has changed: new glass, and the rest as it was.
    fn draw_glass(&mut self, cx: &mut Ctx) {
        let Some((l, ink)) = self.lay_glass(cx) else { return };
        let gpu = cx.gpu.clone();
        let Some((w, h, k)) = self.win.as_ref().and_then(|w| w.surface.as_ref()).map(|s| (s.w, s.h, s.scale)) else { return };
        if self.face.as_ref().is_none_or(|f| f.1 != ink) {
            let Ok(s) = Surface::offscreen(&gpu, w, h, k) else { return };
            s.clear(&gpu);
            let c = s.canvas(&gpu);
            self.draw_face(cx, &c, &l, ink);
            let _ = c.end();
            self.face = Some((s, ink));
        }
        let Some(c) = self.win.as_ref().and_then(|w| w.surface.as_ref()).map(|s| s.canvas(&gpu)) else { return };
        if let Some((f, _)) = &self.face {
            c.bitmap(&f.bmp, rect(0.0, 0.0, w as f32 / k, h as f32 / k), 1.0);
        }
        self.show_drawn(&gpu, c);
    }

    fn show_drawn(&self, gpu: &Gpu, c: Canvas) {
        let _ = c.end();
        if let Some(s) = self.win.as_ref().and_then(|w| w.surface.as_ref()) {
            let _ = s.present(gpu);
        }
    }

    /// Fill the window with the glass and nothing else. Returns where things go on it, and in which colour.
    fn lay_glass(&self, cx: &Ctx) -> Option<(Laid, Color)> {
        let win = self.win.as_ref()?;
        let (_, wh) = win.size();
        let slide = self.hide.value * (self.bar_h() + FLOAT + 12.0);
        let bar = rect(self.span.0, wh - FLOAT - self.bar_h() + slide, self.span.1 - self.span.0, self.bar_h());
        let radius = self.icon() * tile::RADIUS * 1.18 + PAD_TOP;
        let mut shapes = vec![Shape::new(bar, radius)];

        // The label rises out of the bar like a droplet, joined until it is clear of it.
        let lv = self.label.value;
        let mut label = None;
        if lv > 0.01 && self.hide.value < 0.5 {
            let top = self.hover.or(Some(0)).and_then(|i| self.slots.get(i)).map_or(self.icon(), |s| s.size.max(self.icon()));
            let up = bar.bottom() - PAD_BOTTOM - top - 9.0 - LABEL_H;
            let y = lerp(bar.y + 8.0, up, lv);
            let w = lerp(self.label_w.value * 0.5, self.label_w.value, clamp01(lv));
            let r = rect((self.label_x.value - w * 0.5).clamp(4.0, win.size().0 - w - 4.0), y, w, LABEL_H);
            shapes.push(Shape { rect: r, radius: LABEL_H * 0.5, presence: clamp01(lv * 2.5) });
            label = Some(r);
        }
        let plate = self.back.as_ref().and_then(Behind::plate).or(self.plate.as_ref());
        cx.glass(win, plate, &shapes, |l| {
            l.merge = 26.0 * clamp01(1.0 - lv) + 0.01;
        });
        Some((Laid { bar, label }, cx.ink(plate.map_or(0.5, |p| p.luma.get()))))
    }

    /// Icons, dots and the label.
    fn draw_face(&mut self, cx: &mut Ctx, c: &Canvas, l: &Laid, ink: Color) {
        let (bar, label, lv, k) = (l.bar, l.label, self.label.value, c.scale());
        let rest_px = (self.icon() * k).round() as u32;
        let peak = if cx.cfg.dock.magnify { cx.cfg.dock.magnification } else { 1.0 };
        let sizes = if peak > 1.05 { vec![rest_px, (self.icon() * peak * k).round() as u32] } else { vec![rest_px] };
        let base = bar.bottom() - PAD_BOTTOM;
        let dragging = self.drag.as_ref().filter(|d| d.live);
        let mut badges = std::mem::take(&mut self.badges);
        badges.retain(|h, _| cx.desk.find(*h).is_some());
        for (i, (e, s)) in self.entries.iter().zip(&self.slots).enumerate() {
            if e.what == What::Separator {
                let h = self.icon() * 0.72;
                c.fill(rect(s.x + s.size * 0.5 - 0.5, base - self.icon() * 0.5 - h * 0.5, 1.0, h).snap(k), ink.alpha(0.20));
                continue;
            }
            let lifted = dragging.filter(|d| d.index == i);
            let mut r = rect(s.x, base - s.size, s.size, s.size);
            if let Some(t) = e.bounce_from {
                let p = ((cx.now - t) / BOUNCE as f64).fract() as f32;
                r.y -= 4.0 * p * (1.0 - p) * self.icon() * 0.52;
            }
            let mut op = clamp01(e.grow.value * 1.4);
            if let Some(d) = lifted {
                let size = self.icon() * 1.12;
                r = Rect::from_center(d.at.0, d.at.1.min(base - self.icon() * 0.4), size, size);
                if self.pulled_off(d) {
                    op *= 0.55;
                }
            } else if self.mag.value < 0.001 {
                r = r.snap(k);
            }
            self.draw_entry(cx, c, e, r, op, &sizes, ink);
            if e.what == What::App && e.windows > 0 {
                draw_button_extras(cx, c, &cx.desk.handles(&e.key), r, op, &mut badges);
            }
            if self.press == Some(i) || self.drop_on == Some(i) {
                c.fill_round(r, r.w * tile::RADIUS, if self.drop_on == Some(i) { cx.accent.alpha(0.38) } else { Color::BLACK.alpha(0.24) });
            }
            // A dot for running apps.
            if e.what == What::App && e.windows > 0 && lifted.is_none() {
                c.circle(s.x + s.size * 0.5, bar.bottom() - 5.0, 2.0, ink.alpha(0.80 * op));
            }
        }
        if let Some(r) = label {
            c.text(&self.label_text, r.inset(8.0, 0.0), LABEL, ink.alpha(clamp01((lv - 0.5) * 2.4)));
        }
        self.badges = badges;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_entry(&self, cx: &mut Ctx, c: &Canvas, e: &Entry, r: Rect, op: f32, sizes: &[u32], ink: Color) {
        let want = (r.w * c.scale()).round() as u32;
        let key = if e.what == What::Trash && cx.status.trash_items > 0 { TRASH_FULL } else { &e.key };
        match cx.icon(key, sizes, want) {
            Some(ic) => draw_icon(c, ic, r, op),
            None => c.fill_round(r.inset(1.0, 1.0), r.w * tile::RADIUS, ink.alpha(0.10 * op)),
        }
    }
}

/// The badge and progress bar a program has put on its taskbar button.
fn draw_button_extras(cx: &Ctx, c: &Canvas, wins: &[isize], r: Rect, op: f32, cache: &mut HashMap<isize, (u32, ID2D1Bitmap1)>) {
    if let Some((state, v)) = cx.buttons.progress(wins) {
        let track = rect(r.x + r.w * 0.12, r.bottom() - r.h * 0.25, r.w * 0.76, (r.h * 0.11).max(4.0));
        let round = track.h * 0.5;
        c.fill_round(track.inset(-1.0, -1.0), round + 1.0, Color::WHITE.alpha(0.55 * op));
        c.fill_round(track, round, hex(0x1c1d22).alpha(0.86 * op));
        let inner = track.inset(1.0, 1.0);
        let (from, to) = if state == State::Busy { (0.32, 0.68) } else { (0.0, v) };
        let w = (inner.w * (to - from)).max(inner.h);
        let col = match state {
            State::Failed => hex(0xff5a5f),
            State::Paused => hex(0xf5b83d),
            _ => Color::WHITE,
        };
        c.fill_round(rect(inner.x + inner.w * from, inner.y, w, inner.h), inner.h * 0.5, col.alpha(op));
    }
    if let Some((h, stamp, px)) = cx.buttons.badge(wins) {
        if cache.get(&h).is_none_or(|b| b.0 != stamp) {
            if let Ok(b) = image::to_bitmap(px, &cx.gpu) {
                cache.insert(h, (stamp, b));
            }
        }
        if let Some((_, b)) = cache.get(&h) {
            let s = (r.w * 0.42).max(14.0);
            c.bitmap(b, Rect::from_center(r.right() - s * 0.30, r.y + s * 0.30, s, s), op);
        }
    }
}

const BOUNCE: f32 = 0.52;

/// Where the parts of the dock are, in DIPs.
struct Laid {
    bar: Rect,
    label: Option<Rect>,
}

/// Whether any visible app window reaches under `r`.
pub fn covered(cx: &Ctx, r: IRect) -> bool {
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    let under = |h| {
        let f = frame_rect(h);
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsZoomed(h).as_bool() } {
            return f.intersects(&r);
        }
        // A maximised window hangs over the edges of its work area, but nothing of it shows there.
        let m = monitor_info(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) });
        m.is_none_or(|m| irect(f.l.max(m.work.l), f.t, f.r.min(m.work.r), f.b.min(m.work.b)).intersects(&r))
    };
    cx.desk.wins.iter().any(|w| !w.minimized && under(hw(w.hwnd)))
}
