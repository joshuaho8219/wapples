//! Screenshot, in place of Snipping Tool.
//!
//! The screen is taken as it is when this opens, and shown still while the user decides which part of
//! it to keep. That way even a menu that is open can be in the picture.

use super::*;
use crate::geom::*;
use crate::gfx::photo::{self, Format};
use crate::gfx::*;
use crate::logic::pixels::Pixels;
use crate::sys::clock as sys;
use crate::sys::shoot::{self, Shown};
use crate::ui::kit::*;
use crate::ui::menu::Item;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
enum Mode {
    Screen,
    Window,
    Part,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
enum Goes {
    Desktop,
    Documents,
    Pictures,
    Clipboard,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct Prefs {
    mode: Mode,
    goes: Goes,
    /// Seconds to wait.
    wait: u32,
    thumb: bool,
    pointer: bool,
    /// The part that was taken last, in pixels.
    part: Option<(i32, i32, i32, i32)>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { mode: Mode::Part, goes: Goes::Desktop, wait: 0, thumb: true, pointer: false, part: None }
    }
}

fn prefs_path() -> PathBuf {
    config_dir().join("screenshot.json")
}

/// What all of the windows here have in common, one of which covers each display.
struct Shot {
    /// Everything, as it was.
    px: Pixels,
    all: IRect,
    windows: Vec<Shown>,
    prefs: Prefs,
    /// Without the panel: what is marked first is taken at once.
    quick: bool,
    part: Option<IRect>,
    /// What is being done to the part: which edges move, and how it was before.
    drag: Option<(Edges, IRect)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Edges {
    l: bool,
    t: bool,
    r: bool,
    b: bool,
    /// It moves as a whole, or is drawn anew.
    whole: bool,
    new: bool,
}

thread_local! {
    static SHOT: RefCell<Option<Shot>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Shot) -> T) -> Option<T> {
    SHOT.with(|s| s.borrow_mut().as_mut().map(f))
}

/// Look at the screen, and say which windows to open for it: one for each display, in this order.
pub fn begin(cx: &Ctx, what: &str) -> Vec<String> {
    // The dock hides itself from pictures of the screen while it takes some of its own.
    if core::ask_main(crate::app::ipc::CAPTURE, "") {
        std::thread::sleep(std::time::Duration::from_millis(90));
    }
    let mut prefs: Prefs = std::fs::read_to_string(prefs_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    let quick = match what {
        "screen" => Some(Mode::Screen),
        "window" => Some(Mode::Window),
        "part" => Some(Mode::Part),
        _ => None,
    };
    if let Some(m) = quick {
        prefs.mode = m;
    }
    let all = shoot::everything();
    let Some(px) = shoot::screen(all, prefs.pointer) else { return vec![] };
    let part = prefs.part.map(|p| irect(p.0, p.1, p.2, p.3)).filter(|r| all.covers(r) && quick.is_none());
    let s = Shot { px, all, windows: shoot::windows(), prefs, quick: quick.is_some(), part, drag: None };
    SHOT.with(|q| *q.borrow_mut() = Some(s));
    if what == "screen" {
        // Nothing to choose here, other than which display.
        let (x, y) = cursor();
        let r = cx.monitor_at(x, y).rect;
        return take(r, None).into_iter().collect();
    }
    (0..cx.monitors.len()).map(|i| format!("cover:{i}")).collect()
}

/// Cut a part out, keep it the way that was asked for, and say what to show for it.
fn take(r: IRect, window: Option<&Shown>) -> Option<String> {
    let (px, prefs) = with(|s| {
        let cut = || s.px.crop(r.l - s.all.l, r.t - s.all.t, r.w() as u32, r.h() as u32);
        // A window that others lie over is asked to draw itself once more.
        let free = window.is_none_or(|w| !s.windows.iter().take_while(|o| o.h != w.h).any(|o| o.r.intersects(&w.r)));
        let px = if free { cut() } else { window.and_then(shoot::window).unwrap_or_else(cut) };
        (px, s.prefs.clone())
    })?;
    SHOT.with(|s| s.borrow_mut().take());
    let _ = std::fs::create_dir_all(config_dir());
    let _ = std::fs::write(prefs_path(), serde_json::to_string_pretty(&prefs).unwrap_or_default());
    // On the clipboard too, where Windows puts its own.
    let copied = crate::sys::clip::copy(0, &px);
    use windows::Win32::UI::Shell::*;
    let dir = match prefs.goes {
        Goes::Desktop => folder::known(&FOLDERID_Desktop),
        Goes::Documents => folder::known(&FOLDERID_Documents),
        Goes::Pictures => folder::known(&FOLDERID_Screenshots).or(folder::known(&FOLDERID_Pictures)),
        // Somewhere for the thumbnail to lead to.
        Goes::Clipboard => Some(std::env::temp_dir().to_string_lossy().into_owned()),
    }?;
    let t = sys::local();
    let time = sys::time(&t, true).replace([':', '/'], ".");
    let name = format!("Screenshot {}-{:02}-{:02} at {time}", t.wYear, t.wMonth, t.wDay);
    let path = crate::logic::files::free_name(&format!("{name}.png"), |n| Path::new(&dir).join(n).exists());
    let path = Path::new(&dir).join(path);
    let _ = std::fs::create_dir_all(&dir);
    let saved = photo::save(&path, &px, Format::Png);
    if let Err(e) = &saved {
        crate::log!("screenshot: {e}");
    }
    if !prefs.thumb || saved.is_err() && !copied {
        return None;
    }
    LAST.with(|l| *l.borrow_mut() = Some(px));
    Some(format!("thumb:{}", path.to_string_lossy()))
}

thread_local! {
    /// The picture that the next thumbnail is of.
    static LAST: RefCell<Option<Pixels>> = const { RefCell::new(None) };
}

// ---- Over each display -------------------------------------------------------------------------

pub struct Cover {
    key: String,
    r: IRect,
    /// The panel is on this one.
    main: bool,
    bmp: Option<ID2D1Bitmap1>,
}

const PANEL: (f32, f32) = (452.0, 56.0);

impl Cover {
    pub fn new(cx: &mut Ctx, key: &str) -> Option<Cover> {
        let i: usize = key.strip_prefix("cover:")?.parse().ok()?;
        let m = cx.monitors.get(i)?.clone();
        let (x, y) = cursor();
        Some(Cover { key: key.into(), r: m.rect, main: cx.monitor_at(x, y).handle == m.handle, bmp: None })
    }

    /// From the window to the whole screen, in pixels, and back.
    fn out(&self, k: f32, p: (f32, f32)) -> (i32, i32) {
        (self.r.l + (p.0 * k).round() as i32, self.r.t + (p.1 * k).round() as i32)
    }
    fn inside(&self, k: f32, r: IRect) -> Rect {
        rect((r.l - self.r.l) as f32 / k, (r.t - self.r.t) as f32 / k, r.w() as f32 / k, r.h() as f32 / k)
    }

    fn panel(&mut self, ui: &mut Ui) {
        let b = rect((ui.w - PANEL.0) * 0.5, ui.h - 190.0, PANEL.0, PANEL.1);
        ui.touch(tag("panel"), b, "");
        for i in 0..14 {
            let d = i as f32;
            ui.c.fill_round(b.inset(-d, -d).offset(0.0, d * 0.4), 18.0 + d, Color::BLACK.alpha(0.018));
        }
        ui.c.fill_round(b, 18.0, hex(0x2a2c33).alpha(0.94));
        ui.c.stroke_round(b, 18.0, 1.0 / ui.c.scale(), Color::WHITE.alpha(0.22));
        let was = ui.th;
        ui.th.ink = Color::WHITE;
        let y = b.y + 10.0;
        if ui.tool(rect(b.x + 12.0, y, 36.0, 36.0), Sym::Close, "Cancel", false, true).clicked {
            ui.cx.cmd(Cmd::CloseWindow(0));
        }
        let mode = with(|s| s.prefs.mode).unwrap_or(Mode::Part);
        let line = |ui: &Ui, x: f32| ui.c.fill(rect(x, y + 5.0, 1.0, 26.0), Color::WHITE.alpha(0.18));
        line(ui, b.x + 58.0);
        for (i, (m, s, n)) in
            [(Mode::Screen, Sym::Display, "Whole Screen"), (Mode::Window, Sym::Window, "A Window"), (Mode::Part, Sym::Selection, "A Part")]
                .into_iter()
                .enumerate()
        {
            if ui.tool(rect(b.x + 68.0 + i as f32 * 42.0, y, 38.0, 36.0), s, n, mode == m, true).clicked {
                with(|s| s.prefs.mode = m);
                ui.again();
            }
        }
        line(ui, b.x + 202.0);
        let id = tag("options");
        let q = rect(b.x + 212.0, y + 2.0, 104.0, 32.0);
        let t = ui.touch(id, q, "Options");
        if t.hover {
            ui.c.fill_round(q, 16.0, Color::WHITE.alpha(0.10));
        }
        ui.text("Options", rect(q.x + 16.0, q.y, 60.0, q.h), Style::new(13.0).medium(), Color::WHITE);
        ui.c.symbol_w(Sym::Down, rect(q.right() - 25.0, q.cy() - 5.5, 12.0, 12.0), Color::WHITE.alpha(0.7), 1.4);
        let p = with(|s| s.prefs.clone()).unwrap_or_default();
        if t.clicked {
            let go = |n: &str, i: usize, on: bool| Item::new(n, Cmd::Pick(id, i)).checked(on);
            let mut v = vec![
                go("Save to Desktop", 0, p.goes == Goes::Desktop),
                go("Save to Documents", 1, p.goes == Goes::Documents),
                go("Save to Screenshots", 2, p.goes == Goes::Pictures),
                go("Only to the Clipboard", 3, p.goes == Goes::Clipboard),
                Item::separator(),
                go("Take It at Once", 4, p.wait == 0),
                go("Wait 5 Seconds", 5, p.wait == 5),
                go("Wait 10 Seconds", 6, p.wait == 10),
                Item::separator(),
                go("Show a Thumbnail Afterwards", 7, p.thumb),
                go("With the Pointer", 8, p.pointer),
            ];
            if os_build() >= 22621 {
                v.extend([Item::separator(), go("Record the Screen…", 9, false)]);
            }
            ui.menu(q, true, v);
        }
        if let Some(i) = ui.picked(id) {
            with(|s| match i {
                0..=3 => s.prefs.goes = [Goes::Desktop, Goes::Documents, Goes::Pictures, Goes::Clipboard][i],
                4..=6 => s.prefs.wait = [0, 5, 10][i - 4],
                7 => s.prefs.thumb = !s.prefs.thumb,
                8 => s.prefs.pointer = !s.prefs.pointer,
                _ => {}
            });
            if i == 9 {
                // Windows' own does that, and does it well.
                shell::open("ms-screenclip:?type=recording", None, None);
                ui.cx.cmd(Cmd::CloseWindow(0));
            }
            if i == 8 {
                // Only a new look at the screen can have it, or be without it.
                ui.cx.cmd(Cmd::Another("anew".into()));
            }
            ui.again();
        }
        let able = mode != Mode::Part || with(|s| s.part.is_some()).unwrap_or(false);
        if ui.button_if(rect(b.x + 330.0, y + 2.0, 106.0, 32.0), "Capture", Tone::Main, able && mode != Mode::Window) {
            self.capture(ui.cx, None);
        }
        ui.th = was;
    }

    /// Take what is marked, or wait first.
    fn capture(&self, cx: &mut Ctx, window: Option<Shown>) {
        let Some((mode, part, wait)) = with(|s| (s.prefs.mode, s.part, s.prefs.wait)) else { return };
        let r = match (mode, &window) {
            (_, Some(w)) => w.r,
            (Mode::Part, _) => match part {
                Some(p) => p,
                None => return,
            },
            _ => self.r,
        };
        with(|s| s.prefs.part = Some((r.l, r.t, r.r, r.b)).filter(|_| mode == Mode::Part).or(s.prefs.part));
        if wait > 0 {
            return cx.cmd(Cmd::Another(format!("wait:{wait}:{},{},{},{}", r.l, r.t, r.r, r.b)));
        }
        if let Some(t) = take(r, window.as_ref()) {
            cx.cmd(Cmd::Another(t));
        }
        cx.cmd(Cmd::CloseWindow(0));
    }

    fn part(&mut self, ui: &mut Ui, t: Touch) {
        let k = ui.c.scale();
        let (pos, from) = (self.out(k, ui.st.pos), self.out(k, ui.st.from));
        let quick = with(|s| s.quick).unwrap_or(false);
        let reach = (9.0 * k) as i32;
        let edges = |r: IRect, p: (i32, i32)| {
            let inside = p.0 > r.l - reach && p.0 < r.r + reach && p.1 > r.t - reach && p.1 < r.b + reach;
            let near = |a: i32, b: i32| (a - b).abs() <= reach && inside;
            let e = Edges { l: near(p.0, r.l), t: near(p.1, r.t), r: near(p.0, r.r), b: near(p.1, r.b), whole: false, new: false };
            let any = e.l || e.t || e.r || e.b;
            Edges { whole: inside && !any, new: !inside, ..e }
        };
        let cur = with(|s| s.part).flatten();
        ui.shape(match cur.filter(|_| !quick).map(|r| edges(r, pos)) {
            Some(e) if (e.l && e.t) || (e.r && e.b) => IDC_SIZENWSE,
            Some(e) if (e.r && e.t) || (e.l && e.b) => IDC_SIZENESW,
            Some(e) if e.l || e.r => IDC_SIZEWE,
            Some(e) if e.t || e.b => IDC_SIZENS,
            Some(e) if e.whole => IDC_SIZEALL,
            _ => IDC_CROSS,
        });
        if t.pressed {
            let none = irect(from.0, from.1, from.0, from.1);
            let fresh = Edges { l: false, t: false, r: false, b: false, whole: false, new: true };
            with(|s| s.drag = Some((s.part.filter(|_| !quick).map_or(fresh, |r| edges(r, from)), s.part.unwrap_or(none))));
        }
        if t.down || t.clicked {
            with(|s| {
                let Some((e, r)) = s.drag else { return };
                let by = (pos.0 - from.0, pos.1 - from.1);
                let n = if e.new {
                    irect(from.0.min(pos.0), from.1.min(pos.1), from.0.max(pos.0), from.1.max(pos.1))
                } else if e.whole {
                    let (x, y) = (by.0.clamp(s.all.l - r.l, s.all.r - r.r), by.1.clamp(s.all.t - r.t, s.all.b - r.b));
                    r.offset(x, y)
                } else {
                    let m = |on: bool, v: i32, d: i32| if on { v + d } else { v };
                    let q = (m(e.l, r.l, by.0), m(e.t, r.t, by.1), m(e.r, r.r, by.0), m(e.b, r.b, by.1));
                    irect(q.0.min(q.2), q.1.min(q.3), q.0.max(q.2), q.1.max(q.3))
                };
                // A click by itself changes nothing.
                if !e.new || n.w() > 3 && n.h() > 3 {
                    s.part = Some(n);
                }
            });
        }
        if t.clicked {
            let drawn = with(|s| s.drag.take()).flatten().is_some_and(|d| d.0.new);
            if quick && drawn && with(|s| s.part.is_some()).unwrap_or(false) {
                self.capture(ui.cx, None);
            }
        }
        if t.double && !quick && cur.is_some_and(|r| r.contains(pos.0, pos.1)) {
            self.capture(ui.cx, None);
        }
    }
}

impl App for Cover {
    fn spec(&self) -> Spec {
        Spec { look: Look::Cover, bar: 0.0, bare: true, ..Spec::sheet(100.0, 100.0).fixed() }
    }

    fn title(&self) -> String {
        "Screenshot".into()
    }

    fn about(&self) -> Option<&str> {
        Some(&self.key)
    }

    fn placed(&self) -> Option<IRect> {
        Some(self.r)
    }

    fn view(&mut self, ui: &mut Ui) {
        let k = ui.c.scale();
        if self.bmp.is_none() {
            let px = with(|s| s.px.crop(self.r.l - s.all.l, self.r.t - s.all.t, self.r.w() as u32, self.r.h() as u32));
            self.bmp = px.and_then(|px| image::to_bitmap(&px, &ui.cx.gpu).ok());
        }
        let whole = rect(0.0, 0.0, ui.w, ui.h);
        if let Some(b) = &self.bmp {
            ui.c.bitmap(b, whole, 1.0);
        }
        let Some((mode, quick)) = with(|s| (s.prefs.mode, s.quick)) else { return };
        let t = ui.touch(tag("screen"), whole, "Screen");
        ui.shape(IDC_CROSS);
        let pos = self.out(k, ui.st.pos);
        let keep = match mode {
            Mode::Part => {
                self.part(ui, t);
                with(|s| s.part).flatten()
            }
            Mode::Window => {
                let w = with(|s| s.windows.iter().find(|w| w.r.contains(pos.0, pos.1)).cloned()).flatten().filter(|_| t.hover);
                let r = w.as_ref().map(|w| w.r);
                if let Some(w) = w.filter(|_| t.clicked) {
                    self.capture(ui.cx, Some(w));
                }
                r
            }
            Mode::Screen => {
                if t.clicked {
                    self.capture(ui.cx, None);
                }
                t.hover.then_some(self.r)
            }
        };
        // Everything else is dimmed.
        let shade = Color::BLACK.alpha(0.38);
        let r = keep.map(|r| self.inside(k, r)).unwrap_or(rect(0.0, 0.0, 0.0, 0.0));
        let (x, y) = (r.x.clamp(0.0, ui.w), r.y.clamp(0.0, ui.h));
        let r = rect(x, y, r.right().clamp(0.0, ui.w) - x, r.bottom().clamp(0.0, ui.h) - y);
        ui.c.fill(rect(0.0, 0.0, ui.w, r.y), shade);
        ui.c.fill(rect(0.0, r.bottom(), ui.w, ui.h - r.bottom()), shade);
        ui.c.fill(rect(0.0, r.y, r.x, r.h), shade);
        ui.c.fill(rect(r.right(), r.y, ui.w - r.right(), r.h), shade);
        if r.w > 1.0 && mode != Mode::Screen {
            ui.c.stroke_round(r.inset(-1.0, -1.0), 0.0, 1.0, Color::WHITE);
        }
        if let (Mode::Part, Some(p)) = (mode, keep) {
            if !quick {
                for x in [r.x, r.cx(), r.right()] {
                    for y in [r.y, r.cy(), r.bottom()] {
                        if (x, y) != (r.cx(), r.cy()) {
                            ui.c.circle(x, y, 5.0, Color::BLACK.alpha(0.35));
                            ui.c.circle(x, y, 4.0, Color::WHITE);
                        }
                    }
                }
            }
            let s = format!("{} × {}", p.w(), p.h());
            let w = ui.width(&s, Style::new(12.0)) + 18.0;
            let y = if r.bottom() + 30.0 < ui.h { r.bottom() + 8.0 } else { r.bottom() - 30.0 };
            ui.c.fill_round(rect(r.cx() - w * 0.5, y, w, 22.0), 11.0, Color::BLACK.alpha(0.65));
            ui.text(&s, rect(r.cx() - w * 0.5, y, w, 22.0), Style::new(12.0).center().tabular(), Color::WHITE);
        }
        if !quick && self.main && !ui.st.holding() {
            self.panel(ui);
        }
        let hint = match (quick, mode, keep) {
            (true, Mode::Part, None) => "Drag over what you want. Esc ends it.",
            (_, Mode::Window, None) if self.main => "Point at a window and click.",
            _ => "",
        };
        if !hint.is_empty() && self.main {
            let w = ui.width(hint, Style::new(13.0).medium()) + 32.0;
            let b = Rect::from_center(ui.w * 0.5, 84.0, w, 34.0);
            ui.c.fill_round(b, 17.0, hex(0x2a2c33).alpha(0.92));
            ui.text(hint, b, Style::new(13.0).medium().center(), Color::WHITE);
        }
    }

    fn leave(&mut self, cx: &mut Ctx, _: &mut State) -> bool {
        cx.cmd(Cmd::CloseWindow(0));
        true
    }

    fn parked(&mut self) -> bool {
        true
    }

    fn key(&mut self, cx: &mut Ctx, _: &mut State, vk: u32) -> bool {
        match VIRTUAL_KEY(vk as u16) {
            VK_ESCAPE => cx.cmd(Cmd::CloseWindow(0)),
            VK_RETURN => self.capture(cx, None),
            k @ (VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN) => {
                let n = if key_down(VK_SHIFT) { 10 } else { 1 };
                let (x, y) = [(-n, 0), (n, 0), (0, -n), (0, n)][[VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN].iter().position(|q| *q == k).unwrap()];
                with(|s| {
                    if let Some(r) = s.part.map(|r| r.offset(x, y)).filter(|r| s.all.covers(r)) {
                        s.part = Some(r);
                    }
                });
            }
            _ => return false,
        }
        true
    }
}

// ---- Counting down -----------------------------------------------------------------------------

/// A number that gets smaller, while the user brings the screen into shape.
pub struct Wait {
    key: String,
    r: IRect,
    until: f64,
    at: IRect,
}

impl Wait {
    pub fn new(cx: &mut Ctx, what: &str) -> Option<Wait> {
        let mut p = what.split(':').skip(1);
        let secs: f64 = p.next()?.parse().ok()?;
        let n: Vec<i32> = p.next()?.split(',').filter_map(|n| n.parse().ok()).collect();
        let m = cx.primary();
        let px = |v: f32| (v * m.scale) as i32;
        let (x, y) = (m.work.r - px(104.0), m.work.t + px(14.0));
        SHOT.with(|s| {
            // What it looks like by then is what counts.
            if let Some(s) = s.borrow_mut().as_mut() {
                s.px = Pixels::new(1, 1);
            }
        });
        Some(Wait {
            key: what.into(),
            r: irect(*n.first()?, *n.get(1)?, *n.get(2)?, *n.get(3)?),
            until: now() + secs,
            at: irect(x, y, x + px(90.0), y + px(90.0)),
        })
    }
}

impl App for Wait {
    fn spec(&self) -> Spec {
        Spec { bar: 90.0, dense: 0.62, bare: true, ..Spec::glass(90.0, 90.0).fixed() }
    }
    fn title(&self) -> String {
        "Screenshot".into()
    }
    fn about(&self) -> Option<&str> {
        Some(&self.key)
    }
    fn placed(&self) -> Option<IRect> {
        Some(self.at)
    }
    fn quiet(&self) -> bool {
        true
    }
    fn parked(&mut self) -> bool {
        true
    }
    fn view(&mut self, ui: &mut Ui) {
        let left = (self.until - ui.cx.now).ceil().max(0.0);
        ui.text(&format!("{left}"), rect(0.0, 0.0, ui.w, ui.h), Style::new(44.0).semi().center().tabular(), ui.th.side);
        if left <= 0.0 {
            ui.cx.cmd(Cmd::Another(format!("now:{},{},{},{}", self.r.l, self.r.t, self.r.r, self.r.b)));
        }
    }
    fn again(&self) -> Option<f64> {
        Some(((self.until - now()).rem_euclid(1.0) + 0.01).min((self.until - now()).max(0.01)))
    }
}

/// The time is up: look at the screen now. Returns what to show for it.
pub fn take_now(what: &str) -> Option<String> {
    let n: Vec<i32> = what.strip_prefix("now:")?.split(',').filter_map(|n| n.parse().ok()).collect();
    let r = irect(*n.first()?, *n.get(1)?, *n.get(2)?, *n.get(3)?);
    core::ask_main(crate::app::ipc::CAPTURE, "");
    std::thread::sleep(std::time::Duration::from_millis(120));
    let all = shoot::everything();
    let px = shoot::screen(all, with(|s| s.prefs.pointer).unwrap_or(false))?;
    with(|s| (s.px, s.all) = (px, all));
    take(r, None)
}

// ---- Afterwards --------------------------------------------------------------------------------

/// A small copy in the corner, which leads to the picture.
pub struct Thumb {
    key: String,
    path: String,
    px: Option<Pixels>,
    bmp: Option<ID2D1Bitmap1>,
    size: (f32, f32),
    at: IRect,
    until: f64,
}

impl Thumb {
    pub fn new(cx: &mut Ctx, what: &str) -> Option<Thumb> {
        let path = what.strip_prefix("thumb:")?.to_string();
        let px = LAST.with(|l| l.borrow_mut().take())?;
        let m = cx.primary();
        let k = (200.0 / px.w as f32).min(150.0 / px.h as f32);
        let size = ((px.w as f32 * k).max(60.0), (px.h as f32 * k).max(40.0));
        let q = |v: f32| (v * m.scale) as i32;
        let (x, y) = (m.work.r - q(size.0 + 22.0), m.work.b - q(size.1 + 22.0));
        let at = irect(x, y, x + q(size.0), y + q(size.1));
        let small = if px.w > 800 { px.resized(800, (800 * px.h / px.w).max(1)) } else { px };
        Some(Thumb { key: what.into(), path, px: Some(small), bmp: None, size, at, until: now() + 5.0 })
    }
}

impl App for Thumb {
    fn spec(&self) -> Spec {
        Spec { bar: 0.0, bare: true, ..Spec::sheet(self.size.0, self.size.1).fixed() }
    }
    fn title(&self) -> String {
        "Screenshot".into()
    }
    fn about(&self) -> Option<&str> {
        Some(&self.key)
    }
    fn placed(&self) -> Option<IRect> {
        Some(self.at)
    }
    fn quiet(&self) -> bool {
        true
    }
    fn parked(&mut self) -> bool {
        true
    }

    fn view(&mut self, ui: &mut Ui) {
        if let Some(px) = self.px.take() {
            self.bmp = image::to_bitmap(&px, &ui.cx.gpu).ok();
        }
        let whole = rect(0.0, 0.0, ui.w, ui.h);
        let t = ui.touch(tag("thumb"), whole, "Thumbnail");
        if let Some(b) = &self.bmp {
            ui.c.bitmap_round(b, whole, RADIUS, 1.0);
        }
        ui.c.stroke_round(whole, RADIUS, 2.0, Color::WHITE.alpha(0.85));
        let id = tag("thumb menu");
        if t.hover || ui.st.holding() {
            // Nobody takes it away from under the pointer.
            self.until = self.until.max(ui.cx.now + 1.5);
            let x = ui.tool(rect(6.0, 6.0, 24.0, 24.0), Sym::Close, "Close", false, true);
            ui.c.circle(18.0, 18.0, 11.0, Color::BLACK.alpha(0.55));
            ui.c.symbol(Sym::Close, rect(12.0, 12.0, 12.0, 12.0), Color::WHITE);
            if x.clicked {
                return ui.cx.cmd(Cmd::CloseWindow(ui.st.hwnd));
            }
        }
        if t.right {
            let go = |n: &str, i: usize| Item::new(n, Cmd::Pick(id, i));
            let (x, y) = ui.st.pos;
            ui.menu(rect(x, y, 1.0, 1.0), false, vec![go("Open", 0), go("Show in Finder", 1), Item::separator(), go("Move to Trash", 2)]);
            self.until = ui.cx.now + 20.0;
        }
        let pick = ui.picked(id);
        if t.clicked || pick == Some(0) {
            show("preview", &self.path);
        }
        match pick {
            Some(1) => ui.cx.cmd(Cmd::Reveal(self.path.clone())),
            Some(2) => shell::move_to_trash(vec![self.path.clone()]),
            _ => {}
        }
        if t.clicked || pick.is_some() || ui.cx.now >= self.until {
            ui.cx.cmd(Cmd::CloseWindow(ui.st.hwnd));
        }
    }

    fn again(&self) -> Option<f64> {
        Some((self.until - now()).max(0.02))
    }
}
