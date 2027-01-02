//! The menu bar.

use crate::ctx::*;
use crate::event::{Btn, Ev, Tick};
use crate::finder::FileCmd;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::files::SortBy;
use crate::logic::text::duration;
use crate::sys::appbar::{AppBar, Edge};
use crate::sys::win::Monitor;
use crate::sys::{clock, menus, tray};
use crate::ui::behind::{halvings, Behind};
use crate::ui::menu::{Item, Kind as MenuKind, MenuRequest, Place};
use crate::ui::window::{Kind, Window};
use std::collections::HashMap;
use std::time::Duration;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub const HEIGHT: f32 = crate::logic::framing::MENU_BAR;
/// Backdrop and menu-owner tags for bars start here.
pub const TAG: u32 = 100;
const TEXT: Style = Style::new(13.0).medium().center();
const BOLD: Style = Style::new(13.0).semi().center();
const CLOCK: Style = Style::new(13.0).medium().center().tabular();
/// Width of the item that holds menus there was no room for.
const MORE: f32 = 26.0;
const FRUIT: f32 = 20.0;
/// Tray icons beyond this many fold behind a chevron.
const TRAY_SHOWN: usize = 5;

#[derive(Clone, Copy, PartialEq, Debug)]
enum What {
    Logo,
    App,
    Native(u32),
    File,
    Edit,
    View,
    Go,
    Window,
    Help,
    More,
    TrayMore,
    Tray(usize),
    Keyboard,
    Battery,
    Volume,
    Network,
    Search,
    Qwen,
    Pods,
    Control,
    Clock,
}

struct Cell {
    what: What,
    rect: Rect,
    text: String,
}

pub struct Bar {
    win: Window,
    edge: Option<AppBar>,
    pub monitor: Monitor,
    tag: u32,
    /// From the wallpaper's file, until the bar has looked for itself.
    plate: Option<Plate>,
    back: Option<Behind>,
    stamp: u32,
    /// Text colours for the left and right halves, which may sit over different parts of the wallpaper.
    ink: (Color, Color),
    cells: Vec<Cell>,
    /// The menus of the program in use, as of the last layout.
    native: Vec<(String, u32)>,
    /// Menus that did not fit, and are listed under one at the end instead.
    folded: Vec<(What, String)>,
    hover: Option<usize>,
    lit: Option<What>,
    tray_open: bool,
    tray_bmps: HashMap<(u32, u32), (u32, ID2D1Bitmap1)>,
    tip: Option<Window>,
    suspended: bool,
    dirty: bool,
}

/// What to call the desktop: on a Mac it belongs to the Finder.
fn ground_name(cx: &Ctx) -> String {
    if cx.cfg.finder && cx.cfg.desktop.icons { "Finder" } else { "Desktop" }.into()
}

impl Bar {
    pub fn new(cx: &mut Ctx, m: &Monitor, index: u32) -> Option<Bar> {
        let k = m.scale;
        let h = (HEIGHT * k).round() as i32;
        let r = irect(m.rect.l, m.rect.t, m.rect.r, m.rect.t + h);
        let win = Window::new(&cx.gpu, Kind::Panel, "Menu Bar", r, k).map_err(|e| crate::log!("menu bar: {e}")).ok()?;
        // Windows may have bars of their own just below this one.
        let band = (cx.cfg.windows.headroom() * k).round() as i32;
        let edge = AppBar::new(Edge::Top, m.rect, h + band).map_err(|e| crate::log!("menu bar edge: {e}")).ok();
        let tag = TAG + index;
        cx.want_backdrop(tag, m.handle, glass::plate_region(r, (24.0 * k) as i32, m.rect));
        let mut b = Bar {
            win,
            edge,
            monitor: m.clone(),
            tag,
            plate: None,
            back: None,
            stamp: u32::MAX,
            ink: (Color::WHITE, Color::WHITE),
            cells: vec![],
            native: vec![],
            folded: vec![],
            hover: None,
            lit: None,
            tray_open: false,
            tray_bmps: HashMap::new(),
            tip: None,
            suspended: false,
            dirty: true,
        };
        b.settle(cx);
        b.relayout(cx);
        b.win.show();
        Some(b)
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    pub fn window(&self) -> &Window {
        &self.win
    }

    pub fn tag(&self) -> u32 {
        self.tag
    }

    pub fn appbar_code(&self) -> Option<u32> {
        self.edge.as_ref().map(AppBar::code)
    }

    pub fn register(&mut self) {
        if let Some(e) = &mut self.edge {
            e.register();
        }
    }

    /// See to it that windows stay out from under the bar. Returns true if it is worth looking again.
    pub fn check_edge(&mut self) -> bool {
        self.edge.as_mut().is_some_and(AppBar::check)
    }

    /// Move to where the shell put the bar, below anything that was at the top already.
    pub fn settle(&mut self, cx: &mut Ctx) {
        let top = self.edge.as_ref().map_or(self.monitor.rect.t, |e| e.granted().t);
        let r = self.win.rect;
        if r.t != top {
            let r = irect(r.l, top, r.r, top + r.h());
            if let Err(e) = self.win.move_to(&cx.gpu, r, self.win.scale) {
                crate::log!("menu bar move: {e}");
            }
            cx.want_backdrop(self.tag, self.monitor.handle, glass::plate_region(r, (24.0 * self.win.scale) as i32, self.monitor.rect));
            self.relayout(cx);
            self.stamp = u32::MAX;
        }
    }

    pub fn reconsider(&mut self) {
        if let Some(e) = &mut self.edge {
            e.reconsider();
        }
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    pub fn suspend(&mut self, on: bool) {
        if on != self.suspended {
            self.suspended = on;
            if on {
                self.win.hide();
                self.tip = None;
            } else {
                self.win.show();
                self.win.raise();
                self.dirty = true;
            }
        }
    }

    // ---- Layout ----

    /// Rebuild the row of items after anything they show has changed.
    pub fn relayout(&mut self, cx: &mut Ctx) {
        let (w, _) = self.win.size();
        let gpu = cx.gpu.clone();
        let mut cells = vec![];
        let mut x = 6.0;
        let mut put = |x: &mut f32, what: What, text: String, st: Style, pad: f32, fixed: f32| {
            let tw = if fixed > 0.0 { fixed } else { canvas::text_width(&gpu, &text, st).ceil().min(240.0) + pad * 2.0 };
            cells.push(Cell { what, rect: rect(*x, 0.0, tw, HEIGHT), text });
            *x += tw;
        };
        put(&mut x, What::Logo, String::new(), TEXT, 0.0, 38.0);
        let active = cx.desk.active_win().cloned();
        let name = active.as_ref().map_or_else(|| ground_name(cx), |a| cx.apps.name(&a.key));
        put(&mut x, What::App, name.clone(), BOLD, 10.0, 0.0);
        if cx.cfg.bar.app_menus {
            let native = active.as_ref().map(|a| menus::titles(a.hwnd)).unwrap_or_default();
            let explorer = active.as_ref().is_none_or(|a| a.key.ends_with(r"\explorer.exe"));
            let ours = active.as_ref().is_some_and(|a| a.key == crate::sys::apps::SETTINGS);
            if native.is_empty() && !ours {
                put(&mut x, What::File, "File".into(), TEXT, 10.0, 0.0);
                put(&mut x, What::Edit, "Edit".into(), TEXT, 10.0, 0.0);
                if explorer {
                    if active.is_none() && cx.cfg.desktop.icons {
                        put(&mut x, What::View, "View".into(), TEXT, 10.0, 0.0);
                    }
                    put(&mut x, What::Go, "Go".into(), TEXT, 10.0, 0.0);
                } else {
                    put(&mut x, What::View, "View".into(), TEXT, 10.0, 0.0);
                }
            }
            let has = |n: &[(String, u32)], t: &str| n.iter().any(|(s, _)| s.eq_ignore_ascii_case(t));
            let mut window_done = has(&native, "Window") || has(&native, "Windows");
            for (t, i) in &native {
                // Keep Help last, as people expect.
                if t.eq_ignore_ascii_case("Help") && !window_done {
                    put(&mut x, What::Window, "Window".into(), TEXT, 10.0, 0.0);
                    window_done = true;
                }
                put(&mut x, What::Native(*i), t.clone(), TEXT, 10.0, 0.0);
            }
            if !window_done {
                put(&mut x, What::Window, "Window".into(), TEXT, 10.0, 0.0);
            }
            if native.is_empty() && !ours {
                put(&mut x, What::Help, "Help".into(), TEXT, 10.0, 0.0);
            }
            self.native = native;
        }
        let mut left_end = x;

        // Right side, from the edge inwards.
        let mut right: Vec<(What, String, f32)> = vec![];
        let st = clock::local();
        let time = clock::time(&st, cx.cfg.bar.seconds);
        let text = if cx.cfg.bar.date { format!("{}   {time}", clock::date(&st, "ddd MMM d")) } else { time };
        let tw = canvas::text_width(&gpu, &text, CLOCK).ceil() + 20.0;
        right.push((What::Clock, text, tw));
        right.push((What::Control, String::new(), 34.0));
        if cx.cfg.assistant.icon && crate::apps::stands_in(&cx.cfg, "qwen") {
            right.push((What::Qwen, String::new(), 32.0));
        }
        right.push((What::Search, String::new(), 32.0));
        let s = &cx.status;
        if s.battery.present {
            let t = if cx.cfg.bar.battery_percent { format!("{}%", s.battery.percent) } else { String::new() };
            let tw = if t.is_empty() { 0.0 } else { canvas::text_width(&gpu, &t, CLOCK).ceil() + 5.0 };
            right.push((What::Battery, t, 40.0 + tw));
        }
        right.push((What::Network, String::new(), 32.0));
        if s.volume.is_some() {
            right.push((What::Volume, String::new(), 32.0));
        }
        if cx.cfg.airpods.icon && s.pods.connected().is_some() {
            right.push((What::Pods, String::new(), 32.0));
        }
        if let Some(k) = clock::keyboard_layout() {
            let tw = canvas::text_width(&gpu, &k, Style::new(11.0).semi()).ceil() + 22.0;
            right.push((What::Keyboard, k, tw));
        }
        if let Some(t) = cx.tray.as_ref().filter(|_| cx.cfg.bar.tray_icons) {
            let n = t.visible().count();
            if n > TRAY_SHOWN {
                right.push((What::TrayMore, String::new(), 24.0));
            }
            if n <= TRAY_SHOWN || self.tray_open {
                for i in (0..n).rev() {
                    right.push((What::Tray(i), String::new(), 28.0));
                }
            }
        }
        // On a narrow display the app's menus win over tray icons, but not over the clock and status.
        let optional = |w: What| matches!(w, What::Tray(_) | What::TrayMore | What::Keyboard);
        let room = w - 14.0 - right.iter().filter(|r| !optional(r.0)).map(|r| r.2).sum::<f32>();
        self.folded.clear();
        if left_end > room {
            while cells.len() > 2 && cells[cells.len() - 1].rect.right() > room - MORE {
                let c = cells.pop().unwrap();
                self.folded.insert(0, (c.what, c.text));
            }
            let x = cells[cells.len() - 1].rect.right();
            cells.push(Cell { what: What::More, rect: rect(x, 0.0, MORE, HEIGHT), text: "»".into() });
            left_end = x + MORE;
        }
        let mut x = w - 6.0;
        for (what, text, cw) in right {
            x -= cw;
            if x < left_end + 8.0 && optional(what) {
                break;
            }
            cells.push(Cell { what, rect: rect(x, 0.0, cw, HEIGHT), text });
        }
        if self.tag == TAG && std::env::var_os("WAPPLES_VERBOSE").is_some() {
            let v: Vec<String> = cells
                .iter()
                .filter(|c| !c.text.is_empty())
                .map(|c| format!("{}={}", c.text, (c.rect.cx() * self.win.scale) as i32))
                .collect();
            crate::log!("bar cells: {}", v.join("; "));
        }
        let under = self.hover.and_then(|i| self.cells.get(i)).map(|c| c.what);
        self.cells = cells;
        self.hover = under.and_then(|w| self.cells.iter().position(|c| c.what == w));
        self.dirty = true;
        self.sync_tray_images(cx);
    }

    /// Whether the program in use has other menus by now.
    pub fn outdated(&self, cx: &Ctx) -> bool {
        cx.cfg.bar.app_menus && cx.desk.active_win().is_some_and(|a| menus::titles(a.hwnd) != self.native)
    }

    /// Some of the other programs' icons look different, but they are all where they were.
    pub fn repaint_tray(&mut self, cx: &Ctx) {
        if self.cells.iter().any(|c| matches!(c.what, What::Tray(_))) {
            self.sync_tray_images(cx);
            self.dirty = true;
        }
    }

    fn sync_tray_images(&mut self, cx: &Ctx) {
        let Some(t) = &cx.tray else {
            self.tray_bmps.clear();
            return;
        };
        self.tray_bmps.retain(|k, _| t.icons.iter().any(|i| (i.hwnd, i.id) == *k));
        for i in t.visible() {
            let k = (i.hwnd, i.id);
            if self.tray_bmps.get(&k).is_none_or(|b| b.0 != i.stamp) {
                if let Some(b) = i.image.as_ref().and_then(|p| image::to_bitmap(p, &cx.gpu).ok()) {
                    self.tray_bmps.insert(k, (i.stamp, b));
                }
            }
        }
        // Programs may ask where their icon is, to place their own flyouts.
        if self.tag == TAG {
            let v = self.cells.iter().filter_map(|c| match c.what {
                What::Tray(n) => t.visible().nth(n).map(|i| (i.hwnd, i.id, i.guid.unwrap_or_default(), self.screen(c.rect))),
                _ => None,
            });
            tray::set_rects(v.collect());
            tray::set_bar(self.win.rect);
        }
    }

    fn screen(&self, r: Rect) -> IRect {
        let (k, o) = (self.win.scale, self.win.rect);
        irect(o.l + (r.x * k) as i32, o.t + (r.y * k) as i32, o.l + (r.right() * k) as i32, o.t + (r.bottom() * k) as i32)
    }

    fn at(&self, x: f32) -> Option<usize> {
        self.cells.iter().position(|c| x >= c.rect.x && x < c.rect.right())
    }

    /// Where Control Center or the calendar should hang from when opened by keyboard.
    pub fn anchor_control(&self) -> IRect {
        self.cells.iter().find(|c| c.what == What::Control).map_or(self.win.rect, |c| self.screen(c.rect))
    }

    // ---- Events ----

    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev, menu_owner: u32) {
        match *ev {
            Ev::Move(x, _) => {
                let hit = self.at(x as f32 / self.win.scale);
                if hit != self.hover {
                    self.hover = hit;
                    self.dirty = true;
                    self.tip = None;
                    cx.timers.cancel(Tick::BarTip);
                    if let Some(i) = hit {
                        let what = self.cells[i].what;
                        // With a menu open, sliding along the bar opens its neighbours.
                        if menu_owner == self.tag && self.lit != Some(what) && self.has_menu(what) {
                            self.open_menu(cx, i);
                        } else if menu_owner == 0 && !self.has_menu(what) {
                            cx.after(Tick::BarTip, 0.55);
                        }
                    }
                }
            }
            Ev::Leave => {
                self.hover = None;
                self.tip = None;
                cx.timers.cancel(Tick::BarTip);
                self.dirty = true;
            }
            Ev::Down(b, x, _) => {
                self.tip = None;
                cx.timers.cancel(Tick::BarTip);
                let Some(i) = self.at(x as f32 / self.win.scale) else { return };
                self.press(cx, i, b, menu_owner);
            }
            Ev::Double(x, _) => {
                if let Some(What::Tray(n)) = self.at(x as f32 / self.win.scale).map(|i| self.cells[i].what) {
                    if let Some(ic) = cx.tray.as_ref().and_then(|t| t.visible().nth(n)) {
                        tray::double_click(ic, crate::sys::win::cursor());
                    }
                }
            }
            Ev::Wheel(d, x, _) => {
                if self.at(x as f32 / self.win.scale).map(|i| self.cells[i].what) == Some(What::Volume) {
                    if let Some((v, _)) = cx.status.volume {
                        cx.cmd(Cmd::SetVolume((v + d * 0.02).clamp(0.0, 1.0)));
                    }
                }
            }
            Ev::Paint => self.dirty = true,
            _ => {}
        }
    }

    fn has_menu(&self, w: What) -> bool {
        matches!(
            w,
            What::Logo
                | What::App
                | What::Native(_)
                | What::File
                | What::Edit
                | What::View
                | What::Go
                | What::Window
                | What::Help
                | What::More
                | What::Battery
                | What::Network
        )
    }

    fn press(&mut self, cx: &mut Ctx, i: usize, b: Btn, menu_owner: u32) {
        let (what, r) = (self.cells[i].what, self.screen(self.cells[i].rect));
        match what {
            What::Tray(n) => {
                cx.cmd(Cmd::CloseMenu);
                if let Some(ic) = cx.tray.as_ref().and_then(|t| t.visible().nth(n)) {
                    let at = (r.l + r.w() / 2, r.b);
                    match b {
                        Btn::Left => tray::left_click(ic, at),
                        Btn::Right => tray::right_click(ic, at),
                        _ => {}
                    }
                }
            }
            What::TrayMore => {
                self.tray_open = !self.tray_open;
                self.relayout(cx);
            }
            What::Volume if b != Btn::Left => cx.cmd(Cmd::ToggleMute),
            What::Volume | What::Control => cx.cmd(Cmd::Control(self.anchor_control())),
            What::Pods => cx.cmd(Cmd::Airpods(r)),
            What::Search => cx.cmd(Cmd::Search),
            What::Qwen => cx.cmd(Cmd::Assistant("toggle".into())),
            What::Clock => cx.cmd(Cmd::Calendar(r)),
            What::Keyboard => cx.cmd(Cmd::Keys(vec![VK_LWIN, VK_SPACE])),
            _ if menu_owner == self.tag && self.lit == Some(what) => cx.cmd(Cmd::CloseMenu),
            _ => self.open_menu(cx, i),
        }
    }

    fn open_menu(&mut self, cx: &mut Ctx, i: usize) {
        let what = self.cells[i].what;
        let anchor = self.screen(self.cells[i].rect);
        let items = self.menu_for(cx, what);
        self.lit = Some(what);
        self.dirty = true;
        cx.cmd(Cmd::Menu(MenuRequest { items, anchor, place: Place::Below, owner: self.tag }));
    }

    /// Called whenever the open menu changes hands or closes.
    pub fn menu_changed(&mut self, owner: u32) {
        if owner != self.tag && self.lit.is_some() {
            self.lit = None;
            self.dirty = true;
        }
    }

    pub fn show_tip(&mut self, cx: &mut Ctx) {
        let Some(c) = self.hover.map(|i| &self.cells[i]) else { return };
        let s = &cx.status;
        let text = match c.what {
            What::Tray(n) => cx
                .tray
                .as_ref()
                .and_then(|t| t.visible().nth(n))
                .map(|i| i.tip.lines().next().unwrap_or("").to_string())
                .unwrap_or_default(),
            What::Volume => s.volume.map(|(v, m)| if m { "Muted".into() } else { format!("Volume {:.0}%", v * 100.0) }).unwrap_or_default(),
            What::Search => format!("Search  ({})", cx.cfg.shortcuts.search.label()),
            What::Qwen => format!("Qwen  ({})", cx.cfg.shortcuts.assistant.label()),
            What::Control => "Control Center".into(),
            What::Pods => s.pods.connected().map(|p| format!("{}  {}", p.name, p.charge())).unwrap_or_default(),
            What::Clock => clock::date(&clock::local(), "dddd, MMMM d, yyyy"),
            What::TrayMore => if self.tray_open { "Show Fewer" } else { "Show More" }.into(),
            _ => String::new(),
        };
        if text.is_empty() {
            return;
        }
        let st = Style::new(12.0).medium().center();
        let k = self.win.scale;
        let (tw, th) = (canvas::text_width(&cx.gpu, &text, st).min(320.0) + 24.0, 26.0);
        let e = 22.0;
        let a = self.screen(c.rect);
        let (pw, ph) = (((tw + e * 2.0) * k) as i32, ((th + e * 2.0) * k) as i32);
        let gap = (4.0 * k) as i32 - (e * k) as i32;
        let x = (a.l + a.w() / 2 - pw / 2).clamp(self.win.rect.l - (e * k) as i32 + 4, self.win.rect.r - pw + (e * k) as i32 - 4);
        let y = self.win.rect.b + gap;
        let Ok(mut w) = Window::new(&cx.gpu, Kind::Overlay, "Tip", irect(x, y, x + pw, y + ph), k) else { return };
        let back = cx.behind(&w);
        let r = rect(e, e, tw, th);
        cx.glass(&w, back.plate(), &[Shape::new(r, th * 0.5)], |l| {
            l.amount = l.amount.max(0.45);
            l.shadow *= 0.8;
            l.shadow_sigma *= 0.6;
        });
        if let Some(sf) = &w.surface {
            let gpu = cx.gpu.clone();
            let c = sf.canvas(&gpu);
            c.text(&text, r.inset(10.0, 0.0), st, cx.ink(back.luma));
            let _ = c.end();
            let _ = sf.present(&gpu);
        }
        w.show();
        self.tip = Some(w);
    }

    // ---- Menus ----

    fn menu_for(&self, cx: &Ctx, what: What) -> Vec<Item> {
        let win = cx.desk.active_win();
        let hwnd = win.map_or(0, |w| w.hwnd);
        let key = win.map(|w| w.key.clone()).unwrap_or_default();
        let name = if key.is_empty() { ground_name(cx) } else { cx.apps.name(&key) };
        let ours = |id: &str| crate::apps::stands_in(&cx.cfg, id);
        let keys = |label: &str, hint: &str, k: &[VIRTUAL_KEY]| Item::new(label, Cmd::Keys(k.to_vec())).key(hint);
        let ctrl = |label: &str, hint: &str, k: VIRTUAL_KEY| keys(label, hint, &[VK_LCONTROL, k]);
        let any = hwnd != 0;
        // On the desktop, these are about the icons that are there.
        let f = |n: &str, c: FileCmd| Item::new(n, Cmd::File(c));
        match what {
            What::File if !any && cx.cfg.desktop.icons => vec![
                Item::new("New Window", Cmd::Open("shell:UsersFilesFolder".into())).key("Win+E"),
                f("New Folder", FileCmd::NewFolder).key("Ctrl+Shift+N"),
                Item::separator(),
                f("Open", FileCmd::Open).key("Enter"),
                f("Get Info", FileCmd::Info).key("Alt+Enter"),
                f("Rename", FileCmd::Rename).key("F2"),
                f("Duplicate", FileCmd::Duplicate).key("Ctrl+D"),
                f("Compress", FileCmd::Compress),
                f("Make Shortcut", FileCmd::Shortcut),
                f("Quick Look", FileCmd::Look).key("Space"),
                Item::separator(),
                f("Move to Trash", FileCmd::Trash).key("Del"),
            ],
            What::Edit if !any && cx.cfg.desktop.icons => vec![
                f("Undo", FileCmd::Undo).key("Ctrl+Z"),
                Item::separator(),
                f("Cut", FileCmd::Cut).key("Ctrl+X"),
                f("Copy", FileCmd::Copy).key("Ctrl+C"),
                f("Paste", FileCmd::Paste).key("Ctrl+V"),
                f("Copy as Path", FileCmd::CopyPath).key("Ctrl+Shift+C"),
                f("Select All", FileCmd::SelectAll).key("Ctrl+A"),
                Item::separator(),
                keys("Clipboard History", "Win+V", &[VK_LWIN, VK_V]),
            ],
            What::View if !any && cx.cfg.desktop.icons => vec![
                f("Clean Up", FileCmd::Tidy),
                f("Sort by Name", FileCmd::Sort(SortBy::Name)),
                f("Sort by Date", FileCmd::Sort(SortBy::Date)),
                f("Sort by Size", FileCmd::Sort(SortBy::Size)),
                f("Sort by Kind", FileCmd::Sort(SortBy::Kind)),
                Item::separator(),
                f("Refresh", FileCmd::Refresh).key("F5"),
                Item::new("Icon Size…", Cmd::Settings("desktop")),
            ],
            What::Logo => vec![
                Item::new("About This PC", Cmd::Open("ms-settings:about".into())),
                Item::separator(),
                if ours("settings") {
                    Item::new("System Settings…", Cmd::Settings("general")).key("Win+I")
                } else {
                    Item::new("Windows Settings…", Cmd::Open("ms-settings:".into())).key("Win+I")
                },
                Item::new("Wapples Settings…", Cmd::Settings("wapples")),
                Item::new("Microsoft Store", Cmd::Open("ms-windows-store:".into())),
                Item::separator(),
                keys("Start Menu", "Win", &[VK_LWIN]),
                keys("Virtual Desktops", "Win+Tab", &[VK_LWIN, VK_TAB]),
                Item::new(if ours("activity") { "Activity Monitor…" } else { "Task Manager…" }, Cmd::Open("taskmgr.exe".into()))
                    .key("Ctrl+Shift+Esc"),
                Item::new("Show Windows Taskbar", Cmd::ShowTaskbar(cx.cfg.hide_taskbar)).checked(!cx.cfg.hide_taskbar),
                Item::separator(),
                Item::new("Sleep", Cmd::Sleep),
                // One extra step, so a slip of the hand cannot end the session.
                Item::sub("Restart", vec![Item::new("Restart Now", Cmd::Restart)]),
                Item::sub("Shut Down", vec![Item::new("Shut Down Now", Cmd::ShutDown)]),
                Item::separator(),
                Item::new("Lock Screen", Cmd::Lock).key("Win+L"),
                Item::sub("Log Out", vec![Item::new("Log Out Now", Cmd::LogOut)]),
                Item::separator(),
                Item::new("Quit Wapples", Cmd::Quit),
            ],
            What::App => {
                if !any {
                    return vec![
                        Item::new("Show Desktop", Cmd::ShowDesktop).key("Win+D"),
                        Item::new("Personalize…", Cmd::Open("ms-settings:personalization".into())),
                        Item::new("Display Settings…", Cmd::Open("ms-settings:display".into())),
                    ];
                }
                let mut v = vec![
                    Item::new(format!("Hide {name}"), Cmd::HideApp(key.clone())),
                    Item::new("Hide Others", Cmd::HideOthers(key.clone())),
                    Item::separator(),
                ];
                let pinned = cx
                    .cfg
                    .dock
                    .pins
                    .iter()
                    .flatten()
                    .any(|p| key.ends_with(&p.path.to_lowercase()) && !p.path.is_empty() || key == crate::sys::apps::id_key(&p.aumid));
                v.push(if pinned {
                    Item::new("Remove from Dock", Cmd::Unpin(key.clone()))
                } else {
                    Item::new("Keep in Dock", Cmd::Pin(key.clone()))
                });
                if let Some(a) = cx.apps.get(&key).filter(|a| !a.path.is_empty() && !a.aumid.contains('!')) {
                    v.push(Item::new("Show in Finder", Cmd::Reveal(a.path.clone())));
                }
                v.push(Item::separator());
                v.push(Item::new(format!("Quit {name}"), Cmd::QuitApp(key)));
                v
            }
            What::Native(i) => menus::read(hwnd, menus::bar(hwnd), i),
            What::More => {
                let sub = |(w, t): &(What, String)| match *w {
                    What::Native(index) => {
                        Item { kind: MenuKind::Native { hwnd, menu: menus::bar(hwnd), index }, ..Item::sub(t, vec![Item::separator()]) }
                    }
                    w => Item::sub(t, self.menu_for(cx, w)),
                };
                self.folded.iter().map(sub).collect()
            }
            What::File => {
                let explorer = !any || key.ends_with(r"\explorer.exe");
                let mut v = if explorer {
                    vec![
                        Item::new("New Window", Cmd::Open("shell:UsersFilesFolder".into())).key("Win+E"),
                        keys("New Folder", "Ctrl+Shift+N", &[VK_LCONTROL, VK_LSHIFT, VK_N]),
                    ]
                } else {
                    vec![Item::new("New Window", Cmd::NewWindow(key.clone())), ctrl("New", "Ctrl+N", VK_N), ctrl("Open…", "Ctrl+O", VK_O)]
                };
                if any {
                    v.push(Item::separator());
                    if !explorer {
                        v.push(ctrl("Save", "Ctrl+S", VK_S));
                        v.push(ctrl("Print…", "Ctrl+P", VK_P));
                    }
                    v.push(ctrl("Close Tab", "Ctrl+W", VK_W));
                    v.push(Item::new("Close Window", Cmd::CloseWindow(hwnd)).key("Alt+F4"));
                }
                v
            }
            What::Edit => vec![
                ctrl("Undo", "Ctrl+Z", VK_Z),
                ctrl("Redo", "Ctrl+Y", VK_Y),
                Item::separator(),
                ctrl("Cut", "Ctrl+X", VK_X),
                ctrl("Copy", "Ctrl+C", VK_C),
                ctrl("Paste", "Ctrl+V", VK_V),
                ctrl("Select All", "Ctrl+A", VK_A),
                Item::separator(),
                ctrl("Find…", "Ctrl+F", VK_F),
                keys("Clipboard History", "Win+V", &[VK_LWIN, VK_V]),
                keys("Emoji & Symbols", "Win+.", &[VK_LWIN, VK_OEM_PERIOD]),
                keys("Start Dictation", "Win+H", &[VK_LWIN, VK_H]),
            ],
            What::View => vec![
                ctrl("Zoom In", "Ctrl++", VK_OEM_PLUS),
                ctrl("Zoom Out", "Ctrl+-", VK_OEM_MINUS),
                ctrl("Actual Size", "Ctrl+0", VK_0),
                Item::separator(),
                keys("Reload", "F5", &[VK_F5]),
                keys("Full Screen", "F11", &[VK_F11]),
            ],
            What::Go => {
                let mut v: Vec<Item> = [
                    ("Home", "shell:::{f874310e-b6b7-47dc-bc84-b9e6b38f5903}"),
                    ("Desktop", "shell:Desktop"),
                    ("Documents", "shell:Personal"),
                    ("Downloads", "shell:Downloads"),
                    ("Pictures", "shell:My Pictures"),
                    ("Music", "shell:My Music"),
                    ("Videos", "shell:My Video"),
                ]
                .into_iter()
                .map(|(n, t)| Item::new(n, Cmd::Open(t.into())))
                .collect();
                v.push(Item::separator());
                v.push(Item::new("This PC", Cmd::Open("shell:MyComputerFolder".into())));
                v.push(Item::new("Network", Cmd::Open("shell:NetworkPlacesFolder".into())));
                v.push(Item::new("Trash", Cmd::Open("shell:RecycleBinFolder".into())));
                v
            }
            What::Window => {
                let r = |n: &str, r: Region| Item::new(n, Cmd::Arrange(hwnd, r)).enabled(any);
                let mut v = vec![
                    Item::new("Minimize", Cmd::Minimize(hwnd)).key("Win+Down").enabled(any),
                    Item::new("Zoom", Cmd::ZoomWindow(hwnd)).key("Win+Up").enabled(any),
                    r("Fill", Region::Fill),
                    r("Center", Region::Center),
                    Item::separator(),
                    r("Left Half", Region::Left).key("Win+Left"),
                    r("Right Half", Region::Right).key("Win+Right"),
                    Item::sub(
                        "Halves & Quarters",
                        vec![
                            r("Top Half", Region::Top),
                            r("Bottom Half", Region::Bottom),
                            Item::separator(),
                            r("Top Left", Region::TopLeft),
                            r("Top Right", Region::TopRight),
                            r("Bottom Left", Region::BottomLeft),
                            r("Bottom Right", Region::BottomRight),
                        ],
                    ),
                    keys("Snap Layouts", "Win+Z", &[VK_LWIN, VK_Z]).enabled(any),
                    Item::separator(),
                    Item::new("Overview", Cmd::Overview).key(cx.cfg.shortcuts.overview.label().replace(" + ", "+")),
                ];
                if crate::sys::win::os_build() < 22000 {
                    v.retain(|i| i.label != "Snap Layouts");
                }
                let wins = cx.desk.of(&key);
                if any && !wins.is_empty() {
                    v.push(Item::separator());
                    v.extend(wins.iter().take(10).map(|w| Item::new(w.title.clone(), Cmd::Activate(w.hwnd)).checked(w.hwnd == hwnd)));
                }
                v
            }
            What::Help => vec![
                keys(&format!("{name} Help"), "F1", &[VK_F1]).enabled(any),
                Item::new(format!("Search the Web for “{name}”"), Cmd::WebSearch(format!("{name} help"))),
                Item::separator(),
                Item::new("Get Help from Microsoft", Cmd::Open("ms-contact-support:".into())),
            ],
            What::Battery => {
                let b = &cx.status.battery;
                let state = if b.charging {
                    "Charging".to_string()
                } else if b.plugged {
                    "Plugged in".into()
                } else {
                    b.seconds_left.map_or("On battery".into(), |s| format!("{} left", duration(s)))
                };
                let mut v = vec![Item::header(format!("{}%  ·  {state}", b.percent)), Item::separator()];
                v.push(Item::new("Energy Saver…", Cmd::Open("ms-settings:batterysaver".into())).checked(b.saver));
                v.push(Item::new("Show Percentage", Cmd::Settings("menubar")).checked(cx.cfg.bar.battery_percent));
                v.push(Item::new("Power Settings…", Cmd::Open("ms-settings:powersleep".into())));
                v
            }
            What::Network => {
                let n = &cx.status.network;
                let head = match (n.online, n.name.is_empty()) {
                    (false, _) => "Not connected".to_string(),
                    (true, true) => "Connected".into(),
                    (true, false) => n.name.clone(),
                };
                vec![
                    Item::header(head),
                    Item::separator(),
                    Item::new("Available Networks…", Cmd::Open("ms-availablenetworks:".into())),
                    Item::new("Network Settings…", Cmd::Open("ms-settings:network".into())),
                ]
            }
            _ => vec![Item { label: "Nothing here".into(), key: String::new(), enabled: false, checked: false, kind: MenuKind::Header }],
        }
    }

    // ---- Drawing ----

    pub fn frame(&mut self, cx: &mut Ctx) {
        if self.suspended {
            return;
        }
        let news = self.back.as_mut().is_some_and(|b| b.fresh(&cx.gpu, cx.now));
        if let Some(b) = self.back.as_ref().filter(|b| b.seen && (news || self.stamp != cx.back.stamp)) {
            self.stamp = cx.back.stamp;
            let ink = self.inks(cx, b.sides);
            // Without a background of its own, nothing but the colour of its text depends on this.
            self.dirty |= ink != self.ink || cx.cfg.bar.background;
            self.ink = ink;
        }
        if self.stamp != cx.back.stamp {
            self.stamp = cx.back.stamp;
            let region = glass::plate_region(self.win.rect, (24.0 * self.win.scale) as i32, self.monitor.rect);
            if let Some(px) = cx.back.crop(self.tag, region) {
                let half = px.w / 2;
                let l = glass::mean_luma(&px.crop(0, 0, half.max(1), px.h).data);
                let r = glass::mean_luma(&px.crop(half as i32, 0, half.max(1), px.h).data);
                self.ink = self.inks(cx, (l, r));
                self.dirty = true;
            }
            self.plate = if cx.cfg.bar.background { cx.wall_plate(self.tag, region, self.win.scale) } else { None };
        }
        if self.dirty {
            self.dirty = false;
            self.draw(cx);
        }
    }

    /// Colours for the text on the left half and on the right, over a background this bright.
    fn inks(&self, cx: &Ctx, (l, r): (f32, f32)) -> (Color, Color) {
        if cx.cfg.bar.background {
            (cx.ink(l), cx.ink(r))
        } else {
            (clear_ink(l, self.ink.0), clear_ink(r, self.ink.1))
        }
    }

    /// Something may look different behind the bar from now on.
    pub fn look(&mut self, now: f64) {
        if let Some(b) = &mut self.back {
            b.look(now);
        }
    }

    /// Have the bar follow what is behind it for as long as there is a reason to, and a little longer.
    /// Returns true if it is worth asking again.
    pub fn mind(&mut self, cx: &Ctx) -> bool {
        let (k, glass) = (self.win.scale, cx.cfg.bar.background);
        let r = if glass { glass::plate_region(self.win.rect, (24.0 * k) as i32, self.monitor.rect) } else { self.win.rect };
        let on = cx.may_look() && !self.suspended;
        if self.back.as_ref().is_none_or(|b| b.region != r) {
            let mut b = Behind::new(None, r, 22.0 * k);
            b.look(cx.now);
            self.back = Some(b);
        }
        let Some(b) = &mut self.back else { return false };
        let reason = on && cx.stirs(self.win.rect);
        if !on {
            cx.live.let_in(self.win.hwnd);
        }
        if !on || !b.needed(cx.now, reason) {
            b.rest();
            return false;
        }
        // For nothing but the colour of the text, a rough idea now and then will do.
        let (halve, every) = if glass { (halvings(k, cx.look(1.0).frost), cx.pace()) } else { (3, Duration::from_millis(400)) };
        b.follow(cx, self.win.hwnd, halve, None, every);
        b.following() && !reason
    }

    /// Stop watching, until asked again.
    pub fn rest(&mut self) {
        if let Some(b) = &mut self.back {
            b.rest();
        }
    }

    pub fn theme_changed(&mut self) {
        self.stamp = u32::MAX;
        self.dirty = true;
    }

    fn draw(&mut self, cx: &mut Ctx) {
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let (w, h) = self.win.size();
        let k = self.win.scale;
        if cx.cfg.bar.background {
            // Only the lower edge of the strip is visible, so the lens runs along it.
            let plate = self.back.as_ref().and_then(Behind::plate).or(self.plate.as_ref());
            cx.glass(&self.win, plate, &[Shape::new(rect(-40.0, -40.0, w + 80.0, h + 40.0), 10.0)], |l| {
                l.shadow = 0.0;
                l.bezel *= 0.5;
            });
        } else {
            s.clear(&gpu);
        }
        let c = s.canvas(&gpu);
        if !cx.cfg.bar.background {
            // A whisper of contrast behind the text; barely visible, but it keeps thin type legible.
            let soft = |i: Color| if i.luma() > 0.5 { Color::BLACK.alpha(0.16) } else { Color::WHITE.alpha(0.20) };
            c.fade_down(rect(0.0, 0.0, w * 0.5, h), soft(self.ink.0), soft(self.ink.0).alpha(0.0));
            c.fade_down(rect(w * 0.5, 0.0, w * 0.5, h), soft(self.ink.1), soft(self.ink.1).alpha(0.0));
        }
        for (i, cell) in self.cells.iter().enumerate() {
            let ink = if cell.rect.cx() < w * 0.5 { self.ink.0 } else { self.ink.1 };
            let r = cell.rect;
            let open = self.lit == Some(cell.what);
            if open || self.hover == Some(i) {
                c.fill_round(rect(r.x + 1.0, 3.0, r.w - 2.0, h - 6.0), 8.0, ink.alpha(if open { 0.20 } else { 0.10 }));
            }
            let mid = |s: f32| Rect::from_center(r.cx(), h * 0.5, s, s).snap(k);
            match cell.what {
                What::Logo => c.symbol(if k < 1.25 { Sym::OrangeSmall } else { Sym::Orange }, mid(FRUIT), ink),
                What::App => c.text(&cell.text, r, BOLD, ink),
                What::Clock => c.text(&cell.text, r, CLOCK, ink),
                What::Search => c.symbol(Sym::Search, mid(16.5), ink),
                What::Qwen => c.symbol(Sym::Qwen, mid(17.5), ink),
                What::Control => c.symbol(Sym::Controls, mid(17.5), ink),
                What::Pods => {
                    let sym = cx.status.pods.connected().map_or(Sym::Pods, crate::ui::pods::symbol);
                    c.symbol(sym, mid(18.0), ink);
                }
                What::TrayMore => c.symbol(if self.tray_open { Sym::Right } else { Sym::Left }, mid(12.0), ink.alpha(0.8)),
                What::Keyboard => {
                    let b = Rect::from_center(r.cx(), h * 0.5, r.w - 8.0, 16.0);
                    c.stroke_round(b, 4.0, 1.2, ink.alpha(0.85));
                    c.text(&cell.text, b, Style::new(10.5).semi().center(), ink);
                }
                What::Volume => c.symbol(volume_symbol(cx.status.volume), mid(18.5), ink),
                What::Network => draw_network(&c, &cx.status.network, mid(18.5), ink),
                What::Battery => {
                    let tw = if cell.text.is_empty() { 0.0 } else { r.w - 40.0 };
                    if tw > 0.0 {
                        c.text(&cell.text, rect(r.x + 5.0, 0.0, tw, h), CLOCK, ink);
                    }
                    draw_battery(&c, &cx.status.battery, Rect::from_center(r.right() - 20.0, h * 0.5, 25.0, 12.0), ink);
                }
                What::Tray(n) => {
                    if let Some((_, b)) =
                        cx.tray.as_ref().and_then(|t| t.visible().nth(n)).and_then(|i| self.tray_bmps.get(&(i.hwnd, i.id)))
                    {
                        c.bitmap(b, mid(16.0), 1.0);
                    }
                }
                _ => c.text(&cell.text, r, TEXT, ink.alpha(0.95)),
            }
        }
        let _ = c.end();
        let _ = s.present(&gpu);
    }
}

/// Text straight on the wallpaper: white unless the wallpaper is properly bright. Where that changes all
/// the time, it takes a little more to change the text as well.
fn clear_ink(luma: f32, was: Color) -> Color {
    if luma > if was.luma() < 0.5 { 0.54 } else { 0.62 } {
        hex(0x111217)
    } else {
        Color::WHITE
    }
}

pub fn volume_symbol(v: Option<(f32, bool)>) -> Sym {
    match v {
        None | Some((_, true)) => Sym::Mute,
        Some((l, _)) if l < 0.005 => Sym::Volume0,
        Some((l, _)) if l < 0.5 => Sym::Volume1,
        _ => Sym::Volume2,
    }
}

pub fn draw_network(c: &Canvas, n: &crate::sys::status::Network, r: Rect, ink: Color) {
    if !n.online {
        c.symbol(Sym::WifiOff, r, ink.alpha(0.6));
    } else if !n.wifi {
        c.symbol(Sym::Ethernet, r, ink);
    } else {
        for (s, need) in [(Sym::WifiDot, 0), (Sym::WifiNear, 2), (Sym::WifiMid, 3), (Sym::WifiFar, 4)] {
            c.symbol(s, r, ink.alpha(if n.bars >= need { 1.0 } else { 0.30 }));
        }
    }
}

pub fn draw_battery(c: &Canvas, b: &crate::sys::status::Battery, r: Rect, ink: Color) {
    let body = rect(r.x, r.y, r.w - 3.0, r.h);
    c.stroke_round(body, 3.8, 1.1, ink.alpha(0.55));
    c.fill_round(rect(r.right() - 2.2, r.cy() - 2.2, 1.8, 4.4), 0.9, ink.alpha(0.55));
    let inner = body.inset(2.0, 2.0);
    let level = (b.percent as f32 / 100.0).clamp(0.06, 1.0);
    let col = if b.charging || b.plugged {
        hex(0x34c77b)
    } else if b.saver {
        hex(0xf5b83d)
    } else if b.percent <= 15 {
        hex(0xf2545b)
    } else {
        ink
    };
    c.fill_round(rect(inner.x, inner.y, inner.w * level, inner.h), 2.2, col);
    if b.charging {
        c.symbol(
            Sym::Bolt,
            Rect::from_center(body.cx(), body.cy(), 11.0, 11.0),
            if ink.luma() > 0.5 { Color::WHITE } else { hex(0x111217) },
        );
    }
}
