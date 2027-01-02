//! Windows and controls for our own apps.
//!
//! What a window shows is worked out afresh whenever something has happened. `App::view` draws every
//! control, and learns from it at once what has been done with it since the last time, so there is no
//! second description of the same thing to keep in step. While nothing happens, nothing is drawn.

use crate::anim::Spring;
use crate::ctx::*;
use crate::event::{Btn, Ev};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::accel;
use crate::logic::framing::{button_at, lights, near_buttons, Button, Lights, Order, FIRST, LIGHTS, STRIP};
use crate::sys::win::*;
use crate::ui::field::Field;
use crate::ui::menu::{on_accent, Item, MenuRequest, Place};
use crate::ui::shadow::Shadow;
use crate::ui::veil::Veil;
use crate::ui::window::{set_cursor, set_drag_area, set_headroom, set_largest, set_smallest, Kind, Window};
use std::collections::HashMap;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

// ---- Names for controls ------------------------------------------------------------------------

/// Tells one control in a window from another.
pub type Id = u64;

pub const fn tag(name: &str) -> Id {
    let (b, mut h, mut i) = (name.as_bytes(), 0xcbf2_9ce4_8422_2325u64, 0);
    while i < b.len() {
        h = (h ^ b[i] as u64).wrapping_mul(0x100_0000_01b3);
        i += 1;
    }
    // Nothing at all is 0.
    h | 1
}

/// The same for one of many of a kind.
pub const fn nth(name: &str, n: usize) -> Id {
    tag(name) ^ ((n as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) & !1)
}

// ---- Apps --------------------------------------------------------------------------------------

/// What a window is made of.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Look {
    /// Glass, for a sidebar, with the rest drawn on a sheet that floats on it.
    Glass,
    /// One solid sheet, with what belongs to it.
    Paper,
    /// A solid sheet of one colour, whatever the theme.
    Tinted(u32),
    /// Over everything on a display, and without any frame.
    Cover,
}

#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub size: (f32, f32),
    /// Limits for windows that can be sized. None at all are for one that cannot.
    pub least: (i32, i32),
    pub most: (i32, i32),
    pub look: Look,
    /// Height of the strip along the top that moves the window, and the row its buttons are on.
    pub bar: f32,
    pub row: f32,
    /// How little can be seen through the glass, at the least.
    pub dense: f32,
    /// Without round buttons.
    pub bare: bool,
    /// A panel over everything else, which somebody can write in.
    pub over: bool,
}

impl Spec {
    pub const fn sheet(w: f32, h: f32) -> Spec {
        Spec {
            size: (w, h),
            least: (320, 200),
            most: (0, 0),
            look: Look::Paper,
            bar: 52.0,
            row: 25.0,
            dense: 0.46,
            bare: false,
            over: false,
        }
    }
    pub const fn glass(w: f32, h: f32) -> Spec {
        Spec { look: Look::Glass, ..Spec::sheet(w, h) }
    }
    pub const fn fixed(mut self) -> Spec {
        self.least = (0, 0);
        self
    }
    pub const fn least(mut self, w: i32, h: i32) -> Spec {
        self.least = (w, h);
        self
    }
    fn sizes(&self) -> bool {
        self.least != (0, 0)
    }
}

/// A line of a menu in the bar: what it says, with any shortcut after a tab, and its number.
#[derive(Clone, PartialEq, Debug)]
pub struct Line {
    pub text: String,
    pub cmd: u32,
    pub able: bool,
    pub tick: bool,
}

pub fn line(text: &str, cmd: u32) -> Line {
    Line { text: text.into(), cmd, able: true, tick: false }
}

pub fn gap() -> Line {
    Line { text: String::new(), cmd: 0, able: false, tick: false }
}

impl Line {
    pub fn when(mut self, able: bool) -> Line {
        self.able = able;
        self
    }
    pub fn ticked(mut self, on: bool) -> Line {
        self.tick = on;
        self
    }
}

pub type Menus = Vec<(&'static str, Vec<Line>)>;

/// What goes on in a window. Everything has a default but what it looks like.
pub trait App {
    fn spec(&self) -> Spec;
    fn title(&self) -> String;
    fn view(&mut self, ui: &mut Ui);
    fn menus(&self) -> Menus {
        vec![]
    }
    fn command(&mut self, _: &mut Ctx, _: &mut State, _: u32) {}
    /// A key that no field wanted. Returns whether it was of use.
    fn key(&mut self, _: &mut Ctx, _: &mut State, _: u32) -> bool {
        false
    }
    fn typed(&mut self, _: &mut Ctx, _: &mut State, _: char) -> bool {
        false
    }
    /// The wheel was turned, by this many steps up. Returns whether that was of use here.
    fn wheel(&mut self, _: &mut Ctx, _: &mut State, _: f32) -> bool {
        false
    }
    /// A worker may have answered. Returns whether there is something new to show.
    fn poll(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        false
    }
    fn dropped(&mut self, _: &mut Ctx, _: &mut State, _: Vec<String>) {}
    /// Whether the window may close now. If not, something is being asked first.
    fn leave(&mut self, _: &mut Ctx, _: &mut State) -> bool {
        true
    }
    /// The round buttons are hidden for now.
    fn bald(&self) -> bool {
        false
    }
    /// Everything is being closed. Whether it can go without asking anything, because nothing is lost.
    fn parked(&mut self) -> bool {
        false
    }
    /// Where the window was the last time, in pixels.
    fn placed(&self) -> Option<IRect> {
        None
    }
    fn moved(&mut self, _: IRect) {}
    /// It appears without taking the keyboard from whatever is in use.
    fn quiet(&self) -> bool {
        false
    }
    /// Files were chosen in a dialog it asked for.
    fn chosen(&mut self, _: &mut Ctx, _: &mut State, _: u32, _: Vec<String>) {}
    /// Windows is shutting down. What is not on disk by the end of this is lost.
    fn ending(&mut self) {}
    /// Seconds until it has something new to show by itself.
    fn again(&self) -> Option<f64> {
        None
    }
    /// The file it is about, if there is one, to find the window again.
    fn about(&self) -> Option<&str> {
        None
    }
    /// A new size for a window that cannot be sized by hand, if it wants one.
    fn resized(&mut self) -> Option<(f32, f32)> {
        None
    }
    /// Settings that everything shares have changed.
    fn reloaded(&mut self, _: &mut Ctx) {}
    /// What is in it, or only what is selected there, for the assistant. Nobody can read that from outside,
    /// because these windows are only pictures. A file can be named instead, as `file:` and its path.
    fn told(&self, _selected: bool) -> Option<String> {
        None
    }
    /// Another request for the window that is open already.
    fn asked(&mut self, _: &mut Ctx, _: &mut State, _: &str) {}
}

// ---- What the user is doing --------------------------------------------------------------------

/// What has happened to a control since it was last drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub hover: bool,
    /// Being held down.
    pub down: bool,
    pub pressed: bool,
    pub clicked: bool,
    pub double: bool,
    pub right: bool,
}

struct Hit {
    id: Id,
    r: Rect,
    name: String,
    shape: Option<PCWSTR>,
}

/// Something that scrolls.
struct Roll {
    pos: Spring,
    view: Rect,
    total: f32,
    drawn: bool,
}

/// A question over the window, which has to be answered before anything else.
#[derive(Clone, Debug, Default)]
pub struct Alert {
    pub about: u32,
    pub title: String,
    pub text: String,
    /// The first is the suggested one, and the last the harmless one.
    pub buttons: Vec<(String, Tone)>,
    /// A line to write in: which one, what it is for, and whether to hide what is written.
    pub field: Option<(Id, &'static str, bool)>,
}

#[derive(Default)]
struct Fresh {
    pressed: Id,
    clicked: Id,
    double: Id,
    right: Id,
    picked: Option<(Id, usize)>,
    answer: Option<(u32, usize)>,
    entered: Id,
    changed: Id,
    any: bool,
}

#[derive(Default)]
pub struct State {
    pub hwnd: isize,
    hits: Vec<Hit>,
    /// Where the pointer is, and where it went down.
    pub pos: (f32, f32),
    pub from: (f32, f32),
    /// Every place it has been while it was down.
    pub trail: Vec<(f32, f32)>,
    hover: Id,
    held: Id,
    new: Fresh,
    pub focus: Id,
    fields: HashMap<Id, Field>,
    rolls: HashMap<Id, Roll>,
    /// The scroll bar being dragged, and where in it.
    thumb: Option<(Id, f32)>,
    alert: Option<Alert>,
    pub active: bool,
    /// It fills the whole screen.
    pub full: bool,
    /// The pointer over the window, set by whatever it is over.
    shape: Option<PCWSTR>,
}

impl State {
    fn at(&self, x: f32, y: f32) -> Id {
        self.hits.iter().rev().find(|h| h.r.contains(x, y)).map_or(0, |h| h.id)
    }

    /// Ask something. The answer comes with the next view, by `Ui::answer`.
    pub fn ask(&mut self, a: Alert) {
        if let Some((f, _, secret)) = a.field.filter(|_| self.alert.is_none()) {
            self.take_focus(f);
            if let Some(q) = self.fields.get_mut(&f) {
                q.secret = secret;
            }
        }
        self.alert = Some(a);
        self.new.any = true;
    }

    /// Take a question back.
    pub fn dismiss(&mut self) {
        self.alert = None;
        self.new.any = true;
    }

    /// The pointer is holding something.
    pub fn holding(&self) -> bool {
        self.held != 0
    }

    pub fn asking(&self) -> bool {
        self.alert.is_some()
    }

    pub fn text(&self, f: Id) -> &str {
        self.fields.get(&f).map_or("", |f| &f.text)
    }

    pub fn set_text(&mut self, f: Id, s: &str) {
        self.fields.entry(f).or_insert_with(|| Field::new(now())).set(s);
    }

    /// Put the keyboard in a field, with everything in it picked.
    pub fn take_focus(&mut self, f: Id) {
        self.focus = f;
        let q = self.fields.entry(f).or_insert_with(|| Field::new(now()));
        q.blink_from = now();
        let n = q.text.len();
        q.select(0, n);
        self.new.any = true;
    }

    /// Scroll to where `from..to`, in the scrolled contents, can be seen.
    pub fn reveal(&mut self, roll: Id, from: f32, to: f32) {
        if let Some(r) = self.rolls.get_mut(&roll) {
            let t = r.pos.target;
            let most = (r.total - r.view.h).max(0.0);
            if from < t {
                r.pos.to(from.clamp(0.0, most));
            } else if to > t + r.view.h {
                r.pos.to((to - r.view.h).clamp(0.0, most));
            }
        }
    }

    /// The same at once, as while typing.
    pub fn show_now(&mut self, roll: Id, from: f32, to: f32) {
        if let Some(r) = self.rolls.get_mut(&roll) {
            let most = (to.max(r.total) - r.view.h).max(0.0);
            if from < r.pos.target {
                r.pos.snap(from.clamp(0.0, most));
            } else if to > r.pos.target + r.view.h {
                r.pos.snap((to - r.view.h).clamp(0.0, most));
            }
        }
    }

    /// Keep what is on show where it is, though something above it has grown.
    pub fn shift(&mut self, roll: Id, by: f32) {
        if let Some(r) = self.rolls.get_mut(&roll) {
            r.pos.value += by;
            r.pos.target += by;
        }
    }

    pub fn rolled(&self, roll: Id) -> f32 {
        self.rolls.get(&roll).map_or(0.0, |r| r.pos.value)
    }

    pub fn roll_to(&mut self, roll: Id, y: f32) {
        if let Some(r) = self.rolls.get_mut(&roll) {
            r.pos.snap(y);
        }
    }
}

// ---- Colours -----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub dark: bool,
    pub ink: Color,
    /// Under text that is written or read.
    pub paper: Color,
    /// Under groups of settings, and the groups themselves.
    pub page: Color,
    pub card: Color,
    pub knob: Color,
    pub accent: Color,
    /// Text on glass.
    pub side: Color,
}

impl Theme {
    fn new(cx: &Ctx, luma: f32) -> Theme {
        let d = cx.dark;
        Theme {
            dark: d,
            ink: if d { Color::WHITE } else { hex(0x17181c) },
            paper: if d { hex(0x1d1e22) } else { Color::WHITE },
            page: if d { hex(0x1c1d22) } else { hex(0xf6f7fa) },
            card: if d { hex(0x2a2c33) } else { Color::WHITE },
            knob: if d { hex(0x5c606c) } else { Color::WHITE },
            accent: cx.accent,
            side: cx.ink(luma),
        }
    }
    /// Text of less importance, and of hardly any.
    pub fn dim(&self) -> Color {
        self.ink.alpha(if self.dark { 0.62 } else { 0.58 })
    }
    pub fn faint(&self) -> Color {
        self.ink.alpha(0.38)
    }
    pub fn line(&self) -> Color {
        self.ink.alpha(0.09)
    }
    pub fn fill(&self) -> Color {
        self.ink.alpha(if self.dark { 0.12 } else { 0.075 })
    }
}

/// How a button looks.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tone {
    Plain,
    /// The suggested one.
    Main,
    /// Something will be lost.
    Danger,
}

thread_local! {
    /// The window that opened a menu last, and so the one to hear what was chosen from it.
    pub static MENU_OF: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

// ---- Drawing and asking ------------------------------------------------------------------------

/// Everything `App::view` needs: a canvas, what the user has done, and controls.
pub struct Ui<'a> {
    pub c: Canvas<'a>,
    pub cx: &'a mut Ctx,
    pub st: &'a mut State,
    pub th: Theme,
    pub w: f32,
    pub h: f32,
    /// Where the round buttons end, if they are inside this window.
    pub lights: f32,
    hits: Vec<Hit>,
    clips: Vec<Rect>,
    busy: bool,
    screen: (i32, i32),
}

impl Ui<'_> {
    // ---- Input ----

    /// Make a place on the window something that can be pointed at.
    pub fn touch(&mut self, id: Id, r: Rect, name: &str) -> Touch {
        let seen = match self.clips.last() {
            Some(c) => overlap(c, &r),
            None => r,
        };
        if seen.w > 0.0 && seen.h > 0.0 {
            self.hits.push(Hit { id, r: seen, name: name.into(), shape: None });
        }
        let (s, n) = (&self.st, &self.st.new);
        Touch {
            hover: s.hover == id && (s.held == 0 || s.held == id),
            down: s.held == id,
            pressed: n.pressed == id,
            clicked: n.clicked == id,
            double: n.double == id,
            right: n.right == id,
        }
    }

    /// The pointer's shape over the last thing that `touch` was called for.
    pub fn shape(&mut self, s: PCWSTR) {
        if let Some(h) = self.hits.last_mut() {
            h.shape = Some(s);
        }
    }

    /// Keep drawing, because something is moving.
    pub fn animate(&mut self) {
        self.busy = true;
    }

    pub fn push_clip(&mut self, r: Rect) {
        let c = self.clips.last().map_or(r, |c| overlap(c, &r));
        self.clips.push(c);
        self.c.push_clip(c);
    }

    pub fn pop_clip(&mut self) {
        self.clips.pop();
        self.c.pop_clip();
    }

    /// Where something is on the screen, in pixels.
    /// Where the window is, in pixels.
    pub fn screen_at(&self) -> (i32, i32) {
        self.screen
    }

    pub fn on_screen(&self, r: Rect) -> IRect {
        let (k, o) = (self.c.scale(), self.screen);
        irect(
            o.0 + (r.x * k).round() as i32,
            o.1 + (r.y * k).round() as i32,
            o.0 + (r.right() * k).round() as i32,
            o.1 + (r.bottom() * k).round() as i32,
        )
    }

    /// Open a menu of `Cmd::Pick`s. Which was chosen comes back from `picked`.
    pub fn menu(&mut self, at: Rect, below: bool, items: Vec<Item>) {
        MENU_OF.set(self.st.hwnd);
        let anchor = self.on_screen(at);
        self.cx.cmd(Cmd::Menu(MenuRequest { items, anchor, place: if below { Place::Below } else { Place::At }, owner: 9 }));
    }

    pub fn picked(&self, id: Id) -> Option<usize> {
        self.st.new.picked.filter(|p| p.0 == id).map(|p| p.1)
    }

    pub fn answer(&self, about: u32) -> Option<usize> {
        self.st.new.answer.filter(|p| p.0 == about).map(|p| p.1)
    }

    // ---- Words ----

    pub fn text(&self, s: &str, r: Rect, st: Style, ink: Color) {
        self.c.text(s, r, st, ink);
    }

    pub fn width(&self, s: &str, st: Style) -> f32 {
        self.c.measure(s, st, 10000.0).0
    }

    // ---- Controls ----

    pub fn button(&mut self, r: Rect, label: &str, tone: Tone) -> bool {
        self.button_if(r, label, tone, true)
    }

    pub fn button_if(&mut self, r: Rect, label: &str, tone: Tone, able: bool) -> bool {
        self.button_as(tag(label), r, label, tone, able)
    }

    /// For when there are several with the same label.
    pub fn button_as(&mut self, id: Id, r: Rect, label: &str, tone: Tone, able: bool) -> bool {
        let t = if able { self.touch(id, r, label) } else { Touch::default() };
        let th = self.th;
        let (bg, ink) = match tone {
            Tone::Main => (th.accent, on_accent(th.accent)),
            Tone::Danger => (th.fill(), hex(0xf04438)),
            Tone::Plain => (th.fill(), th.ink),
        };
        let bg = match (t.down && t.hover, t.hover, tone) {
            (true, _, Tone::Main) => bg.mix(Color::BLACK, 0.16),
            (_, true, Tone::Main) => bg.mix(Color::WHITE, 0.10),
            (true, ..) => th.ink.alpha(0.20),
            (_, true, _) => th.ink.alpha(0.13),
            _ => bg,
        };
        self.c.fill_round(r, r.h * 0.5, if able { bg } else { bg.fade(0.5) });
        self.c.text(label, r, Style::new(13.0).medium().center(), if able { ink } else { ink.fade(0.4) });
        t.clicked
    }

    /// Room a button needs for its label.
    pub fn button_width(&self, label: &str) -> f32 {
        (self.width(label, Style::new(13.0).medium()) + 30.0).max(74.0).ceil()
    }

    /// A symbol in a toolbar.
    pub fn tool(&mut self, r: Rect, s: Sym, name: &str, on: bool, able: bool) -> Touch {
        let t = if able { self.touch(tag(name), r, name) } else { Touch::default() };
        let th = self.th;
        if on || t.hover {
            self.c.fill_round(
                r,
                r.w.min(r.h) * 0.5,
                th.ink.alpha(if t.down {
                    0.16
                } else if on {
                    0.11
                } else {
                    0.07
                }),
            );
        }
        let n = (r.h * 0.56).min(18.0);
        self.c.symbol(s, Rect::from_center(r.cx(), r.cy(), n, n), th.ink.alpha(if able { 0.88 } else { 0.28 }));
        t
    }

    /// The soft capsule that tools sit in together.
    pub fn pill(&self, r: Rect) {
        self.c.fill_round(r, r.h * 0.5, if self.th.dark { Color::WHITE.alpha(0.09) } else { hex(0xf1f2f4) });
        self.c.stroke_round(r, r.h * 0.5, 1.0 / self.c.scale(), self.th.ink.alpha(0.05));
    }

    pub fn toggle(&mut self, id: Id, r: Rect, name: &str, on: bool) -> bool {
        let t = self.touch(id, r.inset(-6.0, -6.0), name);
        let th = self.th;
        self.c.fill_round(r, r.h * 0.5, if on { th.accent } else { th.ink.alpha(if t.hover { 0.24 } else { 0.18 }) });
        let kw = r.w * 0.57;
        let x = if on { r.right() - kw - 2.0 } else { r.x + 2.0 };
        self.c.fill_round(rect(x, r.y + 2.0, kw, r.h - 4.0), (r.h - 4.0) * 0.5, Color::WHITE);
        t.clicked
    }

    /// A box to tick, with its label beside it.
    pub fn tick(&mut self, r: Rect, label: &str, on: bool) -> bool {
        let t = self.touch(tag(label), r, label);
        let th = self.th;
        let b = rect(r.x, r.cy() - 8.0, 16.0, 16.0);
        if on {
            self.c.fill_round(b, 5.0, th.accent);
            self.c.symbol_w(Sym::Check, b.inset(2.5, 2.5), on_accent(th.accent), 1.5);
        } else {
            self.c.fill_round(b, 5.0, th.ink.alpha(if t.hover { 0.10 } else { 0.05 }));
            self.c.stroke_round(b, 5.0, 1.0, th.ink.alpha(0.22));
        }
        self.c.text(label, rect(b.right() + 8.0, r.y, r.w - 24.0, r.h), Style::new(13.0), th.ink);
        t.clicked
    }

    /// Returns where the knob has been moved to.
    pub fn slider(&mut self, id: Id, r: Rect, name: &str, v: f32) -> Option<f32> {
        let t = self.touch(id, r, name);
        let th = self.th;
        let l = rect(r.x + 10.0, r.cy() - 2.5, r.w - 20.0, 5.0);
        // A short tap can be over before anything is drawn.
        let moved = (t.down || t.clicked).then(|| clamp01((self.st.pos.0 - l.x) / l.w));
        let v = clamp01(moved.unwrap_or(v));
        self.c.fill_round(l, 2.5, th.fill());
        self.c.fill_round(rect(l.x, l.y, l.w * v, l.h), 2.5, th.accent);
        let (kx, kw) = (l.x + l.w * v, if t.down { 26.0 } else { 22.0 });
        self.c.fill_round(Rect::from_center(kx, l.cy() + 0.8, kw + 1.5, 16.5), 8.2, Color::BLACK.alpha(0.16));
        self.c.fill_round(Rect::from_center(kx, l.cy(), kw, 15.0), 7.5, Color::WHITE);
        moved
    }

    pub fn segment(&mut self, id: Id, r: Rect, names: &[&str], cur: usize) -> Option<usize> {
        let th = self.th;
        self.c.fill_round(r, r.h * 0.5, th.fill());
        let w = r.w / names.len().max(1) as f32;
        let mut out = None;
        for (i, n) in names.iter().enumerate() {
            let q = rect(r.x + i as f32 * w, r.y, w, r.h);
            let t = self.touch(id ^ ((i as u64 + 1) << 32), q, n);
            if i == cur {
                self.c.fill_round(q.inset(2.0, 2.0), q.h * 0.5 - 2.0, th.knob);
                self.c.stroke_round(q.inset(2.0, 2.0), q.h * 0.5 - 2.0, 1.0 / self.c.scale(), Color::BLACK.alpha(0.08));
            }
            let a = if i == cur {
                1.0
            } else if t.hover {
                0.85
            } else {
                0.62
            };
            self.c.text(n, q, Style::new(12.5).medium().center(), th.ink.alpha(a));
            if t.clicked && i != cur {
                out = Some(i);
            }
        }
        out
    }

    /// A choice from a list that opens on a click.
    pub fn popup(&mut self, id: Id, r: Rect, name: &str, names: &[String], cur: usize) -> Option<usize> {
        let t = self.touch(id, r, name);
        let th = self.th;
        self.c.fill_round(r, r.h * 0.5, if t.hover { th.ink.alpha(0.13) } else { th.fill() });
        let now = names.get(cur).map_or("", |s| s);
        self.c.text(now, rect(r.x + 13.0, r.y, r.w - 38.0, r.h), Style::new(12.5).medium(), th.ink);
        self.c.symbol_w(Sym::Down, rect(r.right() - 23.0, r.cy() - 5.5, 12.0, 12.0), th.ink.alpha(0.55), 1.4);
        if t.clicked && !names.is_empty() {
            let items = names.iter().enumerate().map(|(i, n)| Item::new(n.clone(), Cmd::Pick(id, i)).checked(i == cur)).collect();
            self.menu(r, true, items);
        }
        self.picked(id)
    }

    /// A line to type in. What is in it stays with the window, under its name.
    pub fn field(&mut self, id: Id, r: Rect, name: &str, hint: &str, st: Style) -> Edit {
        let t = self.touch(id, r, name);
        self.shape(IDC_IBEAM);
        let th = self.th;
        let on = self.st.focus == id;
        let now = self.cx.now;
        let mut f = self.st.fields.remove(&id).unwrap_or_else(|| Field::new(now));
        if t.pressed || t.down {
            let x = self.st.pos.0 - r.x;
            f.point(&self.c, r.w, st, x, !t.pressed);
            if t.pressed {
                f.blink_from = now;
                self.st.focus = id;
            }
        }
        if t.double {
            f.word();
        }
        if on && self.st.active {
            f.draw(self.cx, &mut self.c, r, st, th.ink, hint);
            self.caret(f.caret_x(&self.c, r.w, st) + r.x, r.cy() - st.size * 0.7, st.size * 1.4);
        } else if f.text.is_empty() {
            self.c.text(hint, r, st, th.ink.alpha(0.42));
        } else {
            self.push_clip(r);
            self.c.text(&f.text, r, st, th.ink);
            self.pop_clip();
        }
        self.st.fields.insert(id, f);
        Edit { changed: self.st.new.changed == id, entered: self.st.new.entered == id, focused: on }
    }

    /// The same in a box of its own.
    pub fn boxed(&mut self, id: Id, r: Rect, name: &str, hint: &str) -> Edit {
        let th = self.th;
        let on = self.st.focus == id && self.st.active;
        if on {
            self.c.stroke_round(r.inset(-3.0, -3.0), 9.0, 3.0, th.accent.alpha(0.38));
        }
        self.c.fill_round(r, 6.5, if th.dark { Color::WHITE.alpha(0.07) } else { Color::WHITE });
        self.c.stroke_round(r, 6.5, 1.0, th.ink.alpha(0.16));
        self.field(id, r.inset(8.0, 0.0), name, hint, Style::new(13.0))
    }

    /// A capsule to search with.
    pub fn search(&mut self, id: Id, r: Rect, hint: &str) -> Edit {
        let th = self.th;
        self.c.fill_round(r, r.h * 0.5, th.fill());
        if self.st.focus == id && self.st.active {
            self.c.stroke_round(r, r.h * 0.5, 2.0, th.accent.alpha(0.55));
        }
        self.c.symbol(Sym::Search, rect(r.x + 8.0, r.cy() - 7.0, 14.0, 14.0), th.dim());
        let some = !self.st.text(id).is_empty();
        let mut e = self.field(id, rect(r.x + 27.0, r.y, r.w - if some { 50.0 } else { 36.0 }, r.h), hint, hint, Style::new(13.0));
        if some {
            let b = rect(r.right() - 22.0, r.cy() - 7.0, 14.0, 14.0);
            let t = self.touch(id ^ 0x55aa_0000, b.inset(-3.0, -3.0), "Clear");
            self.c.circle(b.cx(), b.cy(), 7.0, th.ink.alpha(if t.hover { 0.5 } else { 0.34 }));
            self.c.symbol_w(Sym::Close, b.inset(2.5, 2.5), th.card, 1.9);
            if t.clicked {
                self.st.set_text(id, "");
                e.changed = true;
                self.again();
            }
        }
        e
    }

    /// Draw once more right after this, because something above has changed by what came below it.
    pub fn again(&mut self) {
        self.st.new.any = true;
    }

    /// Where text is being typed, for the windows in which other scripts are composed.
    pub fn caret(&self, x: f32, y: f32, h: f32) {
        let k = self.c.scale();
        ime_at(self.st.hwnd, (x * k) as i32, (y * k) as i32, (h * k) as i32);
    }

    // ---- Scrolling ----

    /// Begin something that scrolls within `view`. Returns how far it has been scrolled.
    pub fn roll(&mut self, id: Id, view: Rect) -> f32 {
        let r =
            self.st.rolls.entry(id).or_insert_with(|| Roll { pos: Spring::new(0.0, 0.20, 1.0).eps(0.3), view, total: 0.0, drawn: true });
        (r.view, r.drawn) = (view, true);
        let most = (r.total - view.h).max(0.0);
        if r.pos.target > most && r.total > 0.0 {
            r.pos.to(most);
        }
        let v = r.pos.value.max(0.0);
        self.push_clip(view);
        (v * self.c.scale()).round() / self.c.scale()
    }

    /// End it, now that its whole height is known.
    pub fn end_roll(&mut self, id: Id, total: f32) {
        self.pop_clip();
        let th = self.th;
        let Some(r) = self.st.rolls.get_mut(&id) else { return };
        if (r.total - total).abs() > 0.5 && r.pos.target > (total - r.view.h).max(0.0) {
            r.pos.to((total - r.view.h).max(0.0));
            self.busy = true;
        }
        r.total = total;
        let (view, v) = (r.view, r.pos.value);
        let most = total - view.h;
        if most <= 0.5 {
            return;
        }
        let h = (view.h * view.h / total).max(32.0);
        let y = view.y + 2.0 + (view.h - h - 4.0) * (v / most).clamp(0.0, 1.0);
        let bar = rect(view.right() - 11.0, y, 11.0, h);
        let t = self.touch(id ^ 0x7000_0000_0000, bar, "");
        if t.pressed {
            self.st.thumb = Some((id, self.st.pos.1 - y));
        }
        let wide = t.hover || t.down;
        let w = if wide { 7.0 } else { 5.0 };
        self.c.fill_round(rect(view.right() - w - 2.5, y, w, h), w * 0.5, th.ink.alpha(if wide { 0.36 } else { 0.22 }));
    }
}

/// What was done with a field.
#[derive(Clone, Copy, Debug, Default)]
pub struct Edit {
    pub changed: bool,
    pub entered: bool,
    pub focused: bool,
}

fn overlap(a: &Rect, b: &Rect) -> Rect {
    let (l, t) = (a.x.max(b.x), a.y.max(b.y));
    rect(l, t, (a.right().min(b.right()) - l).max(0.0), (a.bottom().min(b.bottom()) - t).max(0.0))
}

/// Tell Windows where text is being typed, so that what is being composed appears there.
pub fn ime_at(h: isize, x: i32, y: i32, tall: i32) {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::Input::Ime::*;
    thread_local!(static LAST: std::cell::Cell<(isize, i32, i32)> = const { std::cell::Cell::new((0, 0, 0)) });
    if LAST.replace((h, x, y)) == (h, x, y) {
        return;
    }
    unsafe {
        let c = ImmGetContext(hw(h));
        if c.is_invalid() {
            return;
        }
        let p = POINT { x, y };
        let _ = ImmSetCompositionWindow(c, &COMPOSITIONFORM { dwStyle: CFS_POINT, ptCurrentPos: p, ..Default::default() });
        let below = CANDIDATEFORM { dwStyle: CFS_CANDIDATEPOS, ptCurrentPos: POINT { x, y: y + tall }, ..Default::default() };
        let _ = ImmSetCandidateWindow(c, &below);
        let _ = ImmReleaseContext(hw(h), c);
    }
}

// ---- Windows -----------------------------------------------------------------------------------

/// A window with an app in it.
pub struct Pane {
    pub win: Window,
    pub st: State,
    pub app: Box<dyn App>,
    spec: Spec,
    shadow: Option<Shadow>,
    veil: Option<Veil>,
    menu: HMENU,
    lines: Menus,
    titled: String,
    near: bool,
    pressing: Option<Button>,
    zoomed: bool,
    /// Its round buttons are on a bar above the window instead of inside.
    capped: bool,
    /// How and where it was before it filled the screen.
    before: Option<(u32, IRect, bool)>,
    lights: Option<(Lights, ID2D1Bitmap1)>,
    pub dirty: bool,
    pub closing: bool,
    /// It has been drawn since what is on it was last put in the log, for the tests to go by.
    unsaid: bool,
    told: String,
    radius: f32,
}

pub const RADIUS: f32 = 18.0;

impl Pane {
    pub fn new(cx: &mut Ctx, app: Box<dyn App>, near: Option<IRect>, who: &'static str) -> Option<Pane> {
        let spec = app.spec();
        let m = cx.focus_monitor();
        let k = m.scale;
        set_smallest(spec.least.0, spec.least.1);
        set_headroom(cx.cfg.windows.headroom());
        set_largest(spec.most.0, spec.most.1);
        let px = |v: f32| (v * k).round() as i32;
        let (w, h) = (px(spec.size.0).min(m.work.w() - px(20.0)), px(spec.size.1).min(m.work.h() - px(20.0)));
        // A new window opens a step away from the last one.
        let (x, y) = match near.filter(|r| m.work.intersects(r)) {
            Some(r) => (r.l + px(26.0), r.t + px(26.0)),
            None => (m.work.l + (m.work.w() - w) / 2, m.work.t + (m.work.h() - h) * 2 / 5),
        };
        let (x, y) = if x + w > m.work.r || y + h > m.work.b { (m.work.l + px(40.0), m.work.t + px(16.0)) } else { (x, y) };
        let kind = match spec.look {
            _ if app.quiet() => Kind::Panel,
            _ if spec.over => Kind::Focus,
            Look::Cover => Kind::Focus,
            _ if spec.sizes() => Kind::Frame,
            _ => Kind::Fixed,
        };
        let title = app.title();
        // Displays may have gone since.
        let there = |r: &IRect| cx.monitors.iter().any(|m| m.work.contains(r.l + r.w() / 2, r.t + px(8.0)));
        let was = app.placed().filter(|r| spec.look == Look::Cover || there(r));
        let at = was.unwrap_or(irect(x, y, x + w, y + h));
        let win = Window::new(&cx.gpu, kind, &title, at, k).map_err(|e| crate::log!("{who} window: {e}")).ok()?;
        crate::sys::drop::accept(win.hwnd);
        let st = State { hwnd: win.id(), active: true, ..Default::default() };
        let mut p = Pane {
            win,
            st,
            app,
            spec,
            shadow: Shadow::new(),
            veil: None,
            menu: Default::default(),
            lines: vec![],
            titled: title,
            near: false,
            pressing: None,
            zoomed: false,
            capped: false,
            before: None,
            lights: None,
            dirty: true,
            closing: false,
            unsaid: false,
            told: String::new(),
            radius: RADIUS,
        };
        if spec.look != Look::Cover && !p.app.quiet() {
            p.win.place(at);
        }
        let _ = p.win.fit(&cx.gpu, k);
        p.draw(cx);
        p.sync_menu();
        if p.app.quiet() {
            p.st.active = false;
            unsafe {
                let _ = ShowWindow(p.win.hwnd, SW_SHOWNOACTIVATE);
            }
        } else {
            p.win.show();
            activate(p.win.hwnd);
        }
        p.placed();
        p.app.moved(p.win.rect);
        Some(p)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    /// Change a window that cannot be sized by hand.
    pub fn resize(&mut self, w: f32, h: f32) {
        let (k, r) = (self.win.scale, client_rect(self.win.hwnd));
        self.win.place(irect(r.l, r.t, r.l + (w * k).round() as i32, r.t + (h * k).round() as i32));
    }

    /// Take on the size that the app would like, if it has a wish.
    fn fit_app(&mut self, cx: &mut Ctx) {
        if let Some((w, h)) = self.app.resized() {
            self.resize(w, h);
            let _ = self.win.fit(&cx.gpu, self.win.scale);
            self.dirty = true;
        }
    }

    /// Fill the whole screen, or go back to how it was.
    pub fn toggle_full(&mut self) {
        let h = self.win.hwnd;
        unsafe {
            if let Some((was, r, zoomed)) = self.before.take() {
                self.st.full = false;
                SetWindowLongPtrW(h, GWL_STYLE, was as isize);
                let _ = SetWindowPos(h, Some(HWND_NOTOPMOST), r.l, r.t, r.w(), r.h(), SWP_FRAMECHANGED | SWP_NOACTIVATE);
                if zoomed {
                    let _ = ShowWindow(h, SW_MAXIMIZE);
                }
            } else {
                let zoomed = IsZoomed(h).as_bool();
                if zoomed {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let was = style(h);
                self.before = Some((was, window_rect(h), zoomed));
                self.st.full = true;
                let m = monitor_rect(h);
                SetWindowLongPtrW(h, GWL_STYLE, (was & !(WS_THICKFRAME.0 | WS_CAPTION.0 | WS_MAXIMIZEBOX.0) | WS_POPUP.0) as isize);
                let _ = SetWindowPos(h, Some(HWND_TOP), m.l, m.t, m.w(), m.h(), SWP_FRAMECHANGED);
            }
        }
        self.dirty = true;
    }

    /// Like any other maximised window, this one may then have a bar above it, which has the buttons.
    fn see_cap(&mut self, cx: &Ctx) {
        let room = self.zoomed && has_headroom(self.win.hwnd, STRIP);
        let capped = room && cx.cfg.windows.headroom() > 0.0 && crate::sys::core::running();
        self.dirty |= capped != self.capped;
        self.capped = capped;
    }

    /// Settings have changed.
    pub fn reset(&mut self, cx: &Ctx) {
        set_headroom(cx.cfg.windows.headroom());
        self.see_cap(cx);
        self.reconsider(cx);
        self.dirty = true;
    }

    // ---- Events ----

    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) {
        let row = self.spec.row;
        match *ev {
            Ev::Paint => self.dirty = true,
            Ev::Resized | Ev::Dpi(_) => {
                let k = unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(self.win.hwnd) } as f32 / 96.0;
                self.zoomed = unsafe { IsZoomed(self.win.hwnd).as_bool() };
                self.see_cap(cx);
                if let Err(e) = self.win.fit(&cx.gpu, k) {
                    crate::log!("window resize: {e}");
                }
                self.lights = None;
                self.placed();
                self.app.moved(self.win.rect);
                if let Some(v) = &mut self.veil {
                    v.moved();
                }
                self.dirty = true;
            }
            Ev::Moved(..) => {
                let _ = self.win.fit(&cx.gpu, self.win.scale);
                self.placed();
                self.app.moved(self.win.rect);
                if let Some(v) = &mut self.veil {
                    v.moved();
                }
                self.dirty |= !self.veil.as_ref().is_some_and(Veil::through);
                self.unsaid = true;
            }
            Ev::Active(on) => {
                self.st.active = on;
                if let Some(v) = &mut self.veil {
                    v.moved();
                }
                if !on {
                    self.st.held = 0;
                    self.pressing = None;
                }
                self.placed();
                self.dirty = true;
            }
            Ev::Move(x, y) => {
                let (x, y) = self.win.dip(x, y);
                self.st.pos = (x, y);
                if self.st.held != 0 {
                    self.st.trail.push((x, y));
                }
                if let Some((id, grip)) = self.st.thumb {
                    if let Some(r) = self.st.rolls.get_mut(&id) {
                        let h = (r.view.h * r.view.h / r.total).max(32.0);
                        let t = clamp01((y - grip - r.view.y - 2.0) / (r.view.h - h - 4.0).max(1.0));
                        r.pos.snap(t * (r.total - r.view.h));
                    }
                    self.dirty = true;
                    return;
                }
                let near = !self.capped && !self.spec.bare && near_buttons(x, y - row);
                let over = if near && button_at(x, y - row).is_some() { 0 } else { self.st.at(x, y) };
                if over != self.st.hover || near != self.near || self.st.held != 0 {
                    (self.st.hover, self.near) = (over, near);
                    self.dirty = true;
                }
                let shape = self.st.hits.iter().rev().find(|h| h.id == over).and_then(|h| h.shape);
                let shape = if self.st.held != 0 { self.st.shape } else { shape };
                self.st.shape = shape;
                set_cursor(self.win.hwnd, shape.unwrap_or(IDC_ARROW));
            }
            Ev::Leave => {
                (self.st.hover, self.near) = (0, false);
                self.dirty = true;
            }
            Ev::Down(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                (self.st.pos, self.st.from) = ((x, y), (x, y));
                self.st.trail = vec![(x, y)];
                self.dirty = true;
                if let Some(b) = button_at(x, y - row).filter(|_| !self.capped && !self.spec.bare) {
                    self.pressing = Some(b);
                    return;
                }
                let over = self.st.at(x, y);
                (self.st.hover, self.st.held) = (over, over);
                (self.st.new.pressed, self.st.new.any) = (over, true);
                if self.st.focus != over && self.st.alert.is_none() {
                    self.st.focus = 0;
                }
            }
            Ev::Up(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                self.st.pos = (x, y);
                self.dirty = true;
                self.st.thumb = None;
                if let Some(b) = self.pressing.take() {
                    if button_at(x, y - row) == Some(b) {
                        self.press(cx, b);
                    }
                    return;
                }
                let held = std::mem::take(&mut self.st.held);
                if held != 0 && held == self.st.at(x, y) {
                    self.st.new.clicked = held;
                }
                self.st.new.any = true;
                self.st.hover = self.st.at(x, y);
            }
            Ev::Double(x, y) => {
                let (x, y) = self.win.dip(x, y);
                (self.st.new.double, self.st.new.any, self.dirty) = (self.st.at(x, y), true, true);
            }
            Ev::Down(Btn::Right, ..) => {}
            Ev::Up(Btn::Right, x, y) => {
                let (x, y) = self.win.dip(x, y);
                self.st.pos = (x, y);
                (self.st.new.right, self.st.new.any, self.dirty) = (self.st.at(x, y), true, true);
            }
            Ev::Wheel(d, x, y) => {
                let (x, y) = self.win.dip(x, y);
                self.st.pos = (x, y);
                if self.st.alert.is_none() && self.app.wheel(cx, &mut self.st, d) {
                    self.dirty = true;
                    return;
                }
                // The innermost one under the pointer is the smallest.
                let most = |r: &Roll| (r.total - r.view.h).max(0.0);
                let under = self.st.rolls.values_mut().filter(|r| r.drawn && r.view.contains(x, y) && most(r) > 0.0);
                if let Some(r) = under.min_by(|a, b| (a.view.w * a.view.h).total_cmp(&(b.view.w * b.view.h))) {
                    let to = (r.pos.target - d * 84.0).clamp(0.0, most(r));
                    r.pos.go(to, cx.calm);
                    self.dirty = true;
                }
            }
            Ev::Key { vk, down: true } => self.key(cx, vk),
            Ev::Char(c) => {
                let asking = self.st.alert.as_ref().is_some_and(|a| a.field.is_none_or(|f| f.0 != self.st.focus));
                if asking || key_down(VK_CONTROL) && !key_down(VK_MENU) {
                    return;
                }
                self.dirty = true;
                let id = self.st.focus;
                if let Some(f) = self.st.fields.get_mut(&id) {
                    f.insert(c);
                    f.blink_from = cx.now;
                    (self.st.new.changed, self.st.new.any) = (id, true);
                } else {
                    self.app.typed(cx, &mut self.st, c);
                }
            }
            Ev::Command(n) => {
                if self.st.alert.is_none() {
                    self.app.command(cx, &mut self.st, n);
                    self.dirty = true;
                }
            }
            Ev::Drop(_, _, ref v) => {
                self.app.dropped(cx, &mut self.st, v.clone());
                self.dirty = true;
            }
            Ev::Close => self.close(cx),
            _ => {}
        }
    }

    pub fn close(&mut self, cx: &mut Ctx) {
        if self.st.alert.is_none() && self.app.leave(cx, &mut self.st) {
            self.closing = true;
        }
        self.dirty = true;
    }

    fn press(&mut self, cx: &mut Ctx, b: Button) {
        let how = match b {
            Button::Close => return self.close(cx),
            Button::Minimize => SW_MINIMIZE,
            Button::Zoom if !self.spec.sizes() => return,
            Button::Zoom if self.zoomed => SW_RESTORE,
            Button::Zoom => SW_MAXIMIZE,
        };
        unsafe {
            let _ = ShowWindow(self.win.hwnd, how);
        }
    }

    fn key(&mut self, cx: &mut Ctx, vk: u32) {
        self.dirty = true;
        let k = VIRTUAL_KEY(vk as u16);
        if let Some(a) = &self.st.alert {
            let pick = match k {
                VK_RETURN => 0,
                VK_ESCAPE => a.buttons.len() - 1,
                _ => {
                    if let Some(f) = a.field.and_then(|f| self.st.fields.get_mut(&f.0)) {
                        f.blink_from = cx.now;
                        f.key(vk, self.win.hwnd);
                    }
                    return;
                }
            };
            return self.settle(pick);
        }
        let mods =
            key_down(VK_MENU) as u32 * accel::ALT | key_down(VK_CONTROL) as u32 * accel::CTRL | key_down(VK_SHIFT) as u32 * accel::SHIFT;
        // Leaving something open matters more than what is written in it.
        if k == VK_ESCAPE && self.app.key(cx, &mut self.st, vk) {
            return;
        }
        let id = self.st.focus;
        if let Some(f) = self.st.fields.get_mut(&id).filter(|_| mods & accel::ALT == 0) {
            if k == VK_RETURN {
                (self.st.new.entered, self.st.new.any) = (id, true);
                return;
            }
            if k == VK_ESCAPE && !f.is_empty() {
                f.set("");
                (self.st.new.changed, self.st.new.any) = (id, true);
                return;
            }
            f.blink_from = cx.now;
            if let Some(changed) = f.key(vk, self.win.hwnd) {
                if changed {
                    (self.st.new.changed, self.st.new.any) = (id, true);
                }
                return;
            }
        }
        if k != VK_ESCAPE && self.app.key(cx, &mut self.st, vk) {
            return;
        }
        // The numbers and signs on the right of the keyboard do for the others.
        let same = match k {
            VK_ADD => 0xBB,
            VK_SUBTRACT => 0xBD,
            k if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&k.0) => (k.0 - VK_NUMPAD0.0) as u32 + 0x30,
            _ => vk,
        };
        let hit = self.app.menus().into_iter().flat_map(|m| m.1).find(|l| {
            let want = accel::split(&l.text).1.and_then(accel::parse);
            // A plus sign may need Shift, and is asked for without.
            l.able && want.is_some_and(|w| w == (mods, same) || same == 0xBB && w == (mods & !accel::SHIFT, same))
        });
        if let Some(l) = hit {
            self.app.command(cx, &mut self.st, l.cmd);
        } else if k == VK_ESCAPE {
            self.st.focus = 0;
        }
    }

    fn settle(&mut self, pick: usize) {
        if let Some(a) = self.st.alert.take() {
            (self.st.new.answer, self.st.new.any, self.dirty) = (Some((a.about, pick)), true, true);
        }
    }

    pub fn pick(&mut self, id: Id, n: usize) {
        (self.st.new.picked, self.st.new.any, self.dirty) = (Some((id, n)), true, true);
    }

    pub fn answered(&mut self, cx: &mut Ctx) {
        self.dirty |= self.app.poll(cx, &mut self.st);
    }

    /// Something in the window has a blinking caret.
    pub fn typing(&self) -> bool {
        self.st.active && self.st.focus != 0
    }

    // ---- Drawing ----

    pub fn frame(&mut self, cx: &mut Ctx, dt: f32) -> bool {
        let mut busy = false;
        for r in self.st.rolls.values_mut() {
            busy |= r.pos.step(dt);
        }
        if let Some(v) = &mut self.veil {
            self.dirty |= v.fresh(cx, &self.win);
        }
        self.fit_app(cx);
        if busy || self.dirty {
            self.dirty = false;
            // Much of what is shown follows from what was just clicked, so that takes a second pass.
            // What moves by itself is drawn again and again, until it says no more that it does.
            self.dirty |= self.draw(cx);
            self.fit_app(cx);
            self.sync_menu();
            self.placed();
            self.unsaid = true;
        }
        if self.unsaid && !busy && !self.dirty {
            self.unsaid = false;
            if crate::log::verbose() {
                self.report();
            }
        }
        busy || self.dirty
    }

    fn draw(&mut self, cx: &mut Ctx) -> bool {
        let spec = self.app.spec();
        self.spec = spec;
        let (w, h) = self.win.size();
        let radius = if self.zoomed || self.st.full || spec.look == Look::Cover { 0.1 } else { self.radius };
        let luma = if spec.look == Look::Glass {
            let v = self.veil.get_or_insert_with(|| Veil::new(cx, &self.win));
            v.draw(cx, &self.win, radius, spec.dense);
            v.luma(cx)
        } else {
            0.5
        };
        let Some(s) = &self.win.surface else { return false };
        let gpu = cx.gpu.clone();
        let mut th = Theme::new(cx, luma);
        if let Look::Tinted(v) = spec.look {
            th.paper = hex(v);
            th.dark = th.paper.luma() < 0.5;
            th.ink = if th.dark { Color::WHITE } else { hex(0x17181c) };
        }
        if spec.look != Look::Glass {
            s.clear(&gpu);
        }
        let c = s.canvas(&gpu);
        let hair = 1.0 / c.scale();
        if spec.look != Look::Glass {
            c.fill_round(rect(0.0, 0.0, w, h), radius, th.paper);
        }
        for r in self.st.rolls.values_mut() {
            r.drawn = false;
        }
        let capped = self.capped;
        let mut ui = Ui {
            c,
            cx,
            st: &mut self.st,
            th,
            w,
            h,
            lights: if capped { 12.0 } else { FIRST + LIGHTS.0 - LIGHTS.1 * 0.5 + 12.0 },
            hits: vec![],
            clips: vec![],
            busy: false,
            screen: (self.win.rect.l, self.win.rect.t),
        };
        // What is being asked comes before anything the app does with an answer.
        let asked = ui.st.alert.clone();
        self.app.view(&mut ui);
        if let Some(a) = &asked {
            ui.hits.clear();
            if let Some(i) = draw_alert(&mut ui, a) {
                ui.st.alert = None;
                (ui.st.new.answer, ui.st.new.clicked) = (Some((a.about, i)), 0);
                // It is for the app to see, with everything else that is new.
                let keep = std::mem::take(&mut ui.st.new);
                let Ui { c, busy, hits, .. } = ui;
                let _ = c.end();
                (self.st.hits, self.st.new, self.dirty) = (hits, keep, true);
                return busy;
            }
        }
        let bald = self.app.bald();
        if !capped && !spec.bare && !bald {
            let able = [true, true, spec.sizes()];
            let look = Lights { order: Order::Usual, active: ui.st.active, hover: self.near, pressed: self.pressing, able, dark: th.dark };
            let k = ui.c.scale();
            if self.lights.as_ref().is_none_or(|l| l.0 != look) {
                self.lights = image::to_bitmap(&lights(&look, k), &gpu).ok().map(|b| (look, b));
            }
            if let Some((_, b)) = &self.lights {
                let at = rect(FIRST - LIGHTS.1 * 0.5, spec.row - LIGHTS.1 * 0.5, LIGHTS.0, LIGHTS.1).snap(k);
                ui.c.bitmap(b, at, 1.0);
            }
        }
        if !matches!(spec.look, Look::Glass | Look::Cover) && !self.zoomed && !ui.st.full {
            // Whatever was drawn up to the edge.
            ui.c.cut_corners(rect(0.0, 0.0, w, h), radius);
            ui.c.stroke_round(
                rect(0.0, 0.0, w, h),
                radius,
                hair,
                if th.dark { Color::WHITE.alpha(0.16) } else { Color::BLACK.alpha(0.14) },
            );
        }
        let Ui { c, busy, hits, .. } = ui;
        let veil = self.veil.as_mut().filter(|_| spec.look == Look::Glass);
        if let Some(r) = veil.as_ref().and_then(|v| v.hole()) {
            c.punch(r);
        }
        let _ = c.end();
        let _ = s.present(&gpu);
        if let Some(v) = veil {
            v.drawn(cx, &self.win);
        }
        self.st.hits = hits;
        self.st.rolls.retain(|_, r| r.drawn);
        let new = std::mem::take(&mut self.st.new);
        self.dirty |= new.any;
        busy
    }

    /// Bring the menu in the bar, and the title, up to date.
    fn sync_menu(&mut self) {
        let title = self.app.title();
        if title != self.titled {
            unsafe {
                let _ = SetWindowTextW(self.win.hwnd, &HSTRING::from(title.as_str()));
            }
            self.titled = title;
        }
        let lines = self.app.menus();
        if lines == self.lines || self.spec.look == Look::Cover {
            return;
        }
        unsafe {
            let bar = CreateMenu().unwrap_or_default();
            for (title, items) in &lines {
                let m = CreatePopupMenu().unwrap_or_default();
                for l in items {
                    let _ = if l.text.is_empty() {
                        AppendMenuW(m, MF_SEPARATOR, 0, None)
                    } else {
                        let flags =
                            MF_STRING | if l.able { MF_ENABLED } else { MF_GRAYED } | if l.tick { MF_CHECKED } else { MF_UNCHECKED };
                        AppendMenuW(m, flags, l.cmd as usize, &HSTRING::from(l.text.as_str()))
                    };
                }
                let _ = AppendMenuW(bar, MF_POPUP, m.0 as usize, &HSTRING::from(*title));
            }
            let _ = SetMenu(self.win.hwnd, Some(bar));
            if !self.menu.is_invalid() {
                let _ = DestroyMenu(self.menu);
            }
            self.menu = bar;
        }
        self.lines = lines;
    }

    /// Put the shadow where it belongs, and note what moves the window.
    pub fn placed(&mut self) {
        let hidden = self.spec.look == Look::Cover
            || self.zoomed
            || self.st.full
            || unsafe { IsIconic(self.win.hwnd).as_bool() || !IsWindowVisible(self.win.hwnd).as_bool() };
        if let Some(s) = &mut self.shadow {
            if hidden {
                s.hide();
            } else {
                s.place(self.win.hwnd, self.win.rect, self.radius, self.win.scale, self.st.active);
            }
        }
        let k = self.win.scale;
        let px = |r: Rect| irect((r.x * k) as i32, (r.y * k) as i32, (r.right() * k).ceil() as i32, (r.bottom() * k).ceil() as i32);
        let band = rect(0.0, 0.0, self.win.size().0, self.spec.bar);
        let mut but: Vec<IRect> = self.st.hits.iter().filter(|h| h.r.y < band.h).map(|h| px(h.r)).collect();
        if !self.capped && !self.spec.bare {
            but.push(px(rect(0.0, self.spec.row - 11.0, FIRST + LIGHTS.0 - 8.0, 22.0)));
        }
        if self.st.alert.is_some() {
            but.push(px(band));
        }
        set_drag_area(self.win.hwnd, vec![px(band)], but);
    }

    /// Something about Windows changed that its glass may depend on.
    pub fn reconsider(&mut self, cx: &Ctx) {
        if let Some(v) = &mut self.veil {
            v.reconsider(cx, &self.win);
        }
    }

    /// Say where everything is, for the tests to find it.
    fn report(&mut self) {
        let k = self.win.scale;
        let at = |h: &Hit| {
            let (x, y) = (self.win.rect.l as f32 + h.r.cx() * k, self.win.rect.t as f32 + h.r.cy() * k);
            format!("{}={},{}", h.name, x as i32, y as i32)
        };
        let v: Vec<String> = self.st.hits.iter().filter(|h| !h.name.is_empty()).map(at).collect();
        let now = format!("window {}: {}", self.titled, v.join("; "));
        if now != self.told {
            crate::log!("{now}");
            self.told = now;
        }
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        crate::sys::drop::revoke(self.win.hwnd);
        unsafe {
            if !self.menu.is_invalid() {
                let _ = SetMenu(self.win.hwnd, None);
                let _ = DestroyMenu(self.menu);
            }
        }
    }
}

/// Returns the button that was clicked.
fn draw_alert(ui: &mut Ui, a: &Alert) -> Option<usize> {
    let th = ui.th;
    let whole = rect(0.0, 0.0, ui.w, ui.h);
    ui.c.fill_round(whole, RADIUS, Color::BLACK.alpha(if th.dark { 0.34 } else { 0.16 }));
    ui.touch(tag("behind a question"), whole, "");
    let w = 300f32.min(ui.w - 24.0);
    let tw = w - 44.0;
    let (ts, bs) = (Style::new(14.0).semi().wrapped(), Style::new(12.5).wrapped());
    let (th1, th2) = (ui.c.measure(&a.title, ts, tw).1, if a.text.is_empty() { 0.0 } else { ui.c.measure(&a.text, bs, tw).1 + 8.0 });
    let two = a.buttons.len() == 2;
    let rows = if two { 1.0 } else { a.buttons.len() as f32 };
    let line = if a.field.is_some() { 40.0 } else { 0.0 };
    let h = 22.0 + th1 + th2 + line + 18.0 + rows * 38.0 + 8.0;
    let b = Rect::from_center(ui.w * 0.5, (ui.h * 0.46).max(h * 0.5 + 8.0).min(ui.h - h * 0.5 - 8.0).max(h * 0.5), w, h);
    // Many faint layers look like a soft shadow.
    for i in 0..20 {
        let d = i as f32 * 1.3;
        ui.c.fill_round(b.inset(-d, -d).offset(0.0, d * 0.45), 22.0 + d, Color::BLACK.alpha(0.016));
    }
    ui.c.fill_round(b, 22.0, if th.dark { hex(0x303239) } else { hex(0xfcfcfd) });
    ui.c.stroke_round(b, 22.0, 1.0 / ui.c.scale(), th.ink.alpha(0.12));
    ui.c.text(&a.title, rect(b.x + 22.0, b.y + 22.0, tw, th1), ts, th.ink);
    ui.c.text(&a.text, rect(b.x + 22.0, b.y + 30.0 + th1, tw, th2), bs, th.dim());
    let mut y = b.y + 22.0 + th1 + th2 + 18.0;
    if let Some((f, hint, _)) = a.field {
        ui.boxed(f, rect(b.x + 22.0, y - 4.0, tw, 30.0), hint, hint);
        y += line;
    }
    let mut out = None;
    for (i, (name, tone)) in a.buttons.iter().enumerate() {
        // Side by side, the suggested one is on the right.
        let r = match (two, i) {
            (true, 0) => rect(b.cx() + 4.0, y, w * 0.5 - 20.0, 32.0),
            (true, _) => rect(b.x + 16.0, y, w * 0.5 - 20.0, 32.0),
            _ => rect(b.x + 16.0, y, w - 32.0, 32.0),
        };
        // The window behind may well have one of the same name.
        if ui.button_as(nth("answer", i), r, name, *tone, true) {
            out = Some(i);
        }
        if !two {
            y += 38.0;
        }
    }
    out
}
