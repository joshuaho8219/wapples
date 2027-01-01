//! The Settings window.

use crate::ctx::*;
use crate::event::{Btn, Ev};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::framing::{button_at, lights, near_buttons, Button, Lights, FIRST, LIGHTS};
use crate::logic::icons;
use crate::settings::*;
use crate::sys::{autostart, reg};
use crate::ui::menu::{on_accent, Item, MenuRequest, Place};
use crate::ui::window::{set_drag_regions, Kind, Window};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: f32 = 800.0;
/// Preferred height; shorter displays get a shorter window and the page scrolls.
const TALL: f32 = 640.0;
const EDGE: f32 = 34.0;
const SIDE: f32 = 208.0;
const HEAD: f32 = 54.0;
/// The round buttons sit on this row, and the name below them.
const ROW: f32 = 22.0;
const NAME: f32 = 40.0;
const LABEL: Style = Style::new(13.0).medium();

type S = Settings;

enum Ctl {
    Toggle(fn(&S) -> bool, fn(&mut S, bool)),
    Slider {
        get: fn(&S) -> f32,
        set: fn(&mut S, f32),
        lo: f32,
        hi: f32,
        ends: (&'static str, &'static str),
    },
    Segment {
        names: &'static [&'static str],
        get: fn(&S) -> usize,
        set: fn(&mut S, usize),
    },
    Popup {
        names: Vec<&'static str>,
        get: fn(&S, usize) -> usize,
        set: fn(&mut S, usize),
        slot: usize,
    },
    Button(&'static str, Cmd),
    Login,
    Accent,
    Walls,
    Hotkey(fn(&mut S) -> &mut Hotkey),
    Info(String),
    /// Icon and text only.
    Point(Sym),
}

struct Row {
    name: String,
    note: &'static str,
    ctl: Ctl,
}

struct Group {
    title: &'static str,
    rows: Vec<Row>,
}

fn row(name: &str, note: &'static str, ctl: Ctl) -> Row {
    Row { name: name.into(), note, ctl }
}

pub const PAGES: [(&str, Sym, u32); 8] = [
    ("Glass", Sym::Droplet, 0x4f8df5),
    ("Wallpaper", Sym::Picture, 0x2fb6a8),
    ("Dock", Sym::DockBar, 0x7a6ff0),
    ("Menu Bar", Sym::TopBar, 0x5a6272),
    ("Windows", Sym::Window, 0xf08a4b),
    ("Search", Sym::Search, 0xe5618a),
    ("Shortcuts", Sym::Keyboard, 0x59626f),
    ("General", Sym::Gear, 0x8a93a3),
];

const ACCENTS: [u32; 8] = [0x3b82f6, 0x7c5cf0, 0xd1559b, 0xe5535f, 0xee8a3a, 0xe2b230, 0x35a96b, 0x7b8494];

fn pages(page: &str, cfg: &S) -> Vec<Group> {
    let g = |title, rows| Group { title, rows };
    match page {
        "Welcome" => vec![
            g(
                "",
                vec![
                    row("Dock", "Your apps, along the bottom. Right-click any icon for more.", Ctl::Point(Sym::DockBar)),
                    row("Menu bar", "The active app's menus, your tray icons and the clock.", Ctl::Point(Sym::TopBar)),
                    row("Search", "Press Alt + Space for apps, files, sums and settings.", Ctl::Point(Sym::Search)),
                    row("Finder", "For your files. Press Space on one for a quick look.", Ctl::Point(Sym::Folder)),
                    row(
                        "Everything Windows",
                        "The Windows key, Snap, Task View and notifications work as before.",
                        Ctl::Point(Sym::Window),
                    ),
                ],
            ),
            g("Wallpaper", vec![row("", "", Ctl::Walls)]),
            g(
                "",
                vec![
                    row("Open at login", "", Ctl::Login),
                    row(
                        "To go back",
                        "Choose Quit Wapples from the menu at the top left. Windows returns to exactly how it was.",
                        Ctl::Button("Get Started", Cmd::CloseSettings),
                    ),
                ],
            ),
        ],
        "Glass" => vec![
            g(
                "Material",
                vec![
                    row(
                        "Clarity",
                        "Applies to every glass surface at once.",
                        Ctl::Slider { get: |s| s.glass.tint, set: |s, v| s.glass.tint = v, lo: 0.0, hi: 1.0, ends: ("Clear", "Tinted") },
                    ),
                    row(
                        "Refraction",
                        "How strongly edges bend what is behind them.",
                        Ctl::Slider {
                            get: |s| s.glass.refraction,
                            set: |s, v| s.glass.refraction = v,
                            lo: 0.0,
                            hi: 1.0,
                            ends: ("None", "Strong"),
                        },
                    ),
                    row(
                        "Refract moving windows",
                        "Captures the strip behind the dock, only while a window is under it.",
                        Ctl::Toggle(
                            |s| s.glass.live == LiveGlass::Auto,
                            |s, v| s.glass.live = if v { LiveGlass::Auto } else { LiveGlass::Off },
                        ),
                    ),
                ],
            ),
            g(
                "Appearance",
                vec![
                    row(
                        "Theme",
                        "",
                        Ctl::Segment {
                            names: &["Auto", "Light", "Dark"],
                            get: |s| s.appearance as usize,
                            set: |s, i| s.appearance = [Appearance::Auto, Appearance::Light, Appearance::Dark][i],
                        },
                    ),
                    row("Accent color", "", Ctl::Accent),
                    row(
                        "Typeface",
                        "",
                        Ctl::Segment {
                            names: &["Inter", "Segoe"],
                            get: |s| s.font as usize,
                            set: |s, i| s.font = [FontChoice::Inter, FontChoice::System][i],
                        },
                    ),
                    row(
                        "Reduce motion",
                        "Panels appear at once instead of flowing into place.",
                        Ctl::Toggle(|s| s.glass.reduce_motion, |s, v| s.glass.reduce_motion = v),
                    ),
                ],
            ),
        ],
        "Wallpaper" => {
            let kind = reg::read_dword(reg::Root::User, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers", "BackgroundType")
                .unwrap_or(0);
            let mut v = vec![g("Built in", vec![row("", "", Ctl::Walls)])];
            v.push(g(
                "",
                vec![
                    row(
                        "Your own picture",
                        "Choosing a built-in wallpaper remembers yours and puts it back when you quit.",
                        Ctl::Button("Restore Mine", Cmd::SetWallpaper(String::new())),
                    ),
                    row(
                        "Windows background settings",
                        // Everything else is put back; Windows offers no way to switch this one on.
                        if kind == 3 { "Windows Spotlight picks yours. Turn it back on there after trying a built-in one." } else { "" },
                        Ctl::Button("Open", Cmd::Open("ms-settings:personalization-background".into())),
                    ),
                ],
            ));
            v
        }
        "Dock" => vec![
            g(
                "Size",
                vec![
                    row(
                        "Icon size",
                        "",
                        Ctl::Slider {
                            get: |s| s.dock.icon_size,
                            set: |s, v| s.dock.icon_size = v.round(),
                            lo: 32.0,
                            hi: 84.0,
                            ends: ("Small", "Large"),
                        },
                    ),
                    row("Magnify on hover", "", Ctl::Toggle(|s| s.dock.magnify, |s, v| s.dock.magnify = v)),
                    row(
                        "Magnification",
                        "",
                        Ctl::Slider {
                            get: |s| s.dock.magnification,
                            set: |s, v| s.dock.magnification = v,
                            lo: 1.1,
                            hi: 2.0,
                            ends: ("Less", "More"),
                        },
                    ),
                ],
            ),
            g(
                "Icons",
                vec![row(
                    "Style",
                    "",
                    Ctl::Segment {
                        names: &["Tiles", "Dark", "Clear", "Original"],
                        get: |s| s.dock.icons as usize,
                        set: |s, i| s.dock.icons = [IconStyle::Tiles, IconStyle::Dark, IconStyle::Clear, IconStyle::Original][i],
                    },
                )],
            ),
            g(
                "Behavior",
                vec![
                    row("Show the dock", "", Ctl::Toggle(|s| s.dock.enabled, |s, v| s.dock.enabled = v)),
                    row(
                        "Hide until needed",
                        "Slides away, and returns when you touch the bottom edge.",
                        Ctl::Toggle(|s| s.dock.autohide, |s, v| s.dock.autohide = v),
                    ),
                    row("Window previews on hover", "", Ctl::Toggle(|s| s.dock.previews, |s, v| s.dock.previews = v)),
                    row(
                        "Click the active app to minimize it",
                        "As the Windows taskbar does.",
                        Ctl::Toggle(|s| s.dock.click_minimizes, |s, v| s.dock.click_minimizes = v),
                    ),
                    row("Show Launchpad", "", Ctl::Toggle(|s| s.dock.show_library, |s, v| s.dock.show_library = v)),
                    row("Show Trash", "", Ctl::Toggle(|s| s.dock.show_trash, |s, v| s.dock.show_trash = v)),
                ],
            ),
        ],
        "Menu Bar" => vec![
            g(
                "",
                vec![
                    row("Show the menu bar", "", Ctl::Toggle(|s| s.bar.enabled, |s, v| s.bar.enabled = v)),
                    row("On every display", "", Ctl::Toggle(|s| s.bar.all_monitors, |s, v| s.bar.all_monitors = v)),
                    row(
                        "Glass background",
                        "Otherwise the bar is clear and shows the wallpaper.",
                        Ctl::Toggle(|s| s.bar.background, |s, v| s.bar.background = v),
                    ),
                    row(
                        "App menus",
                        "Menus for whichever app you are using.",
                        Ctl::Toggle(|s| s.bar.app_menus, |s, v| s.bar.app_menus = v),
                    ),
                    row(
                        "Tray icons",
                        "Show notification-area icons in the bar.",
                        Ctl::Toggle(|s| s.bar.tray_icons, |s, v| s.bar.tray_icons = v),
                    ),
                ],
            ),
            g(
                "Clock and battery",
                vec![
                    row("Date", "", Ctl::Toggle(|s| s.bar.date, |s, v| s.bar.date = v)),
                    row("Seconds", "Redraws the bar once a second.", Ctl::Toggle(|s| s.bar.seconds, |s, v| s.bar.seconds = v)),
                    row("Battery percentage", "", Ctl::Toggle(|s| s.bar.battery_percent, |s, v| s.bar.battery_percent = v)),
                ],
            ),
        ],
        "Windows" => {
            let names: Vec<&'static str> = CornerAction::ALL.iter().map(|c| c.1).collect();
            const SET: [fn(&mut S, usize); 4] = [
                |s, v| s.corners[0] = CornerAction::ALL[v].0,
                |s, v| s.corners[1] = CornerAction::ALL[v].0,
                |s, v| s.corners[2] = CornerAction::ALL[v].0,
                |s, v| s.corners[3] = CornerAction::ALL[v].0,
            ];
            let corner = |name: &str, i: usize| {
                row(
                    name,
                    "",
                    Ctl::Popup {
                        names: names.clone(),
                        get: |s, i| CornerAction::ALL.iter().position(|c| c.0 == s.corners[i]).unwrap_or(0),
                        set: SET[i],
                        slot: i,
                    },
                )
            };
            vec![
                g(
                    "Title bars",
                    vec![row(
                        "Mac-style window frames",
                        "Round buttons on the left and rounder corners, for every app. Rest on the green one to tile.",
                        Ctl::Toggle(|s| s.windows.frames, |s, v| s.windows.frames = v),
                    )],
                ),
                g(
                    "Desktop",
                    vec![
                        row(
                            "Mac-style icons",
                            "From the top right down, without arrows. Explorer's own come back when this is off.",
                            Ctl::Toggle(|s| s.desktop.icons, |s, v| s.desktop.icons = v),
                        ),
                        row(
                            "Icon size",
                            "",
                            Ctl::Slider {
                                get: |s| (s.desktop.size - 40.0) / 72.0,
                                set: |s, v| s.desktop.size = (40.0 + v * 72.0).round(),
                                lo: 0.0,
                                hi: 1.0,
                                ends: ("Small", "Large"),
                            },
                        ),
                    ],
                ),
                g(
                    "Files",
                    vec![
                        row(
                            "Open folders in Finder",
                            "From the dock, the menu bar, Search and Win+E. File Explorer stays available.",
                            Ctl::Toggle(|s| s.finder, |s, v| s.finder = v),
                        ),
                        row("Peek with Space", "Preview the selected file in File Explorer.", Ctl::Toggle(|s| s.peek, |s, v| s.peek = v)),
                    ],
                ),
                g("Hot corners", vec![corner("Top left", 0), corner("Top right", 1), corner("Bottom left", 2), corner("Bottom right", 3)]),
            ]
        }
        "Search" => vec![g(
            "",
            vec![
                row(
                    "Find files",
                    "Uses the index Windows already keeps. Nothing leaves this PC.",
                    Ctl::Toggle(|s| s.search_files, |s, v| s.search_files = v),
                ),
                row(
                    "Web searches go to",
                    "Only when you choose the web result.",
                    Ctl::Popup {
                        names: WebEngine::ALL.iter().map(|e| e.1).collect(),
                        get: |s, _| s.web_engine as usize,
                        set: |s, i| s.web_engine = WebEngine::ALL[i].0,
                        slot: 0,
                    },
                ),
                row(
                    "What gets searched",
                    "Apps, open windows, Windows settings, actions, sums and unit conversions.",
                    Ctl::Info(String::new()),
                ),
            ],
        )],
        "Shortcuts" => vec![g(
            "Click one, then press the new keys. Backspace turns it off.",
            vec![
                row("Search", "", Ctl::Hotkey(|s| &mut s.shortcuts.search)),
                row("Overview", "", Ctl::Hotkey(|s| &mut s.shortcuts.overview)),
                row("Launchpad", "", Ctl::Hotkey(|s| &mut s.shortcuts.library)),
                row("Control Center", "", Ctl::Hotkey(|s| &mut s.shortcuts.control_center)),
                row("Next window of this app", "", Ctl::Hotkey(|s| &mut s.shortcuts.next_window)),
            ],
        )],
        _ => vec![
            g(
                "",
                vec![
                    row("Open at login", "", Ctl::Login),
                    row(
                        "Hide the Windows taskbar",
                        "It comes back whenever Wapples is not running.",
                        Ctl::Toggle(|s| s.hide_taskbar, |s, v| s.hide_taskbar = v),
                    ),
                ],
            ),
            g(
                "",
                vec![
                    row("Quit Wapples", "Puts the taskbar, title bars and wallpaper back.", Ctl::Button("Quit", Cmd::Quit)),
                    row("Reset all settings", "Keeps your dock.", Ctl::Button("Reset", Cmd::ResetSettings)),
                ],
            ),
            g(
                "About",
                vec![
                    row("Version", "", Ctl::Info(env!("CARGO_PKG_VERSION").into())),
                    row("Running on", "", Ctl::Info(crate::sys::status::os_name())),
                    row("Typeface", "Inter, by The Inter Project Authors, under the SIL Open Font License 1.1.", Ctl::Info(String::new())),
                    row("Independent project", "Not made by, or connected with, Apple or Microsoft.", Ctl::Info(String::new())),
                ],
            ),
        ],
    }
    .into_iter()
    .map(|mut x: Group| {
        // Hide a control whose parent switch is off.
        if !cfg.dock.magnify {
            x.rows.retain(|r| r.name != "Magnification");
        }
        x
    })
    .collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Close,
    Minimize,
    Page(usize),
    /// (group, row, part within the control)
    Ctl(usize, usize, usize),
}

pub struct Prefs {
    win: Window,
    h: f32,
    plate: Option<Plate>,
    stamp: u32,
    page: String,
    groups: Vec<Group>,
    /// Hit areas from the last draw.
    hits: Vec<(Hit, Rect)>,
    hover: Option<Hit>,
    /// The pointer is over the round buttons.
    near: bool,
    press: Option<Hit>,
    rebinding: Option<(usize, usize)>,
    scroll: f32,
    total: f32,
    thumbs: Vec<ID2D1Bitmap1>,
    fruit: Option<(u32, ID2D1Bitmap1)>,
    /// The round buttons, and what they were drawn for.
    lights: Option<(Lights, ID2D1Bitmap1)>,
    active: bool,
    dirty: bool,
}

impl Prefs {
    pub fn new(cx: &mut Ctx, page: &str) -> Option<Prefs> {
        let m = cx.focus_monitor();
        let k = m.scale;
        let e = (EDGE * k) as i32;
        let h = TALL.min(m.work.h() as f32 / k - 24.0).max(320.0);
        let (pw, ph) = ((W * k) as i32 + e * 2, (h * k) as i32 + e * 2);
        let (x, y) = (m.work.l + (m.work.w() - pw) / 2, m.work.t + (m.work.h() - ph) / 2);
        let win = Window::new(&cx.gpu, Kind::App, "Wapples Settings", irect(x, y, x + pw, y + ph), k).ok()?;
        let mut p = Prefs {
            win,
            h,
            plate: None,
            stamp: u32::MAX,
            page: String::new(),
            groups: vec![],
            hits: vec![],
            hover: None,
            near: false,
            press: None,
            rebinding: None,
            scroll: 0.0,
            total: 0.0,
            thumbs: vec![],
            fruit: None,
            lights: None,
            active: true,
            dirty: true,
        };
        p.goto(cx, page);
        p.set_drag();
        p.frame(cx);
        p.win.show();
        p.front();
        Some(p)
    }

    /// Drag by the header, leaving the window buttons clickable.
    fn set_drag(&self) {
        let s = |v: f32| (v * self.win.scale) as i32;
        let strips = [(FIRST + LIGHTS.0, 0.0, W, 42.0), (0.0, 42.0, W, HEAD - 6.0)];
        set_drag_regions(self.win.hwnd, strips.iter().map(|r| irect(s(EDGE + r.0), s(EDGE + r.1), s(EDGE + r.2), s(EDGE + r.3))).collect());
    }

    pub fn front(&self) {
        crate::sys::win::activate(self.win.hwnd);
    }

    pub fn owns(&self, h: isize) -> bool {
        self.win.id() == h
    }

    pub fn redraw(&mut self) {
        self.dirty = true;
    }

    pub fn goto(&mut self, cx: &Ctx, page: &str) {
        self.page = page.to_string();
        self.groups = pages(page, &cx.cfg);
        self.scroll = 0.0;
        self.rebinding = None;
        self.dirty = true;
        if self.thumbs.is_empty() && matches!(page, "Wallpaper" | "Welcome") {
            for t in &wallpaper::THEMES {
                let px = wallpaper::render(&cx.gpu, t, cx.dark, 208, 130).and_then(|x| x.read(&cx.gpu)).ok();
                if let Some(b) = px.and_then(|d| image::to_bitmap(&image::Pixels { w: 208, h: 130, data: d }, &cx.gpu).ok()) {
                    self.thumbs.push(b);
                }
            }
        }
    }

    /// Settings changed from elsewhere; show current values.
    pub fn refresh(&mut self, cx: &Ctx) {
        self.groups = pages(&self.page, &cx.cfg);
        self.dirty = true;
    }

    pub fn theme_changed(&mut self) {
        self.thumbs.clear();
        self.lights = None;
        self.stamp = u32::MAX;
        self.dirty = true;
    }

    fn at(&self, x: f32, y: f32) -> Option<Hit> {
        match button_at(x - EDGE, y - EDGE - ROW) {
            Some(Button::Close) => return Some(Hit::Close),
            Some(Button::Minimize) => return Some(Hit::Minimize),
            _ => {}
        }
        self.hits.iter().rev().find(|h| h.1.contains(x, y)).map(|h| h.0)
    }

    /// Returns true when the window should close.
    pub fn event(&mut self, cx: &mut Ctx, ev: &Ev) -> bool {
        match *ev {
            Ev::Move(x, y) => {
                let (x, y) = self.win.dip(x, y);
                if let Some(Hit::Ctl(g, r, _)) = self.press {
                    if self.slide(cx, g, r, x) {
                        return false;
                    }
                }
                let (h, near) = (self.at(x, y), near_buttons(x - EDGE, y - EDGE - ROW));
                if h != self.hover || near != self.near {
                    (self.hover, self.near) = (h, near);
                    self.dirty = true;
                }
            }
            Ev::Leave => {
                self.hover = None;
                self.near = false;
                self.dirty = true;
            }
            Ev::Down(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                self.press = self.at(x, y);
                self.rebinding = None;
                self.dirty = true;
                if let Some(Hit::Ctl(g, r, _)) = self.press {
                    self.slide(cx, g, r, x);
                }
            }
            Ev::Up(Btn::Left, x, y) => {
                let (x, y) = self.win.dip(x, y);
                let p = self.press.take();
                self.dirty = true;
                if p.is_some() && p == self.at(x, y) {
                    return self.click(cx, p.unwrap());
                }
            }
            Ev::Wheel(d, ..) => {
                self.scroll = (self.scroll - d * 64.0).clamp(0.0, (self.total - (self.h - HEAD - 8.0)).max(0.0));
                self.dirty = true;
            }
            Ev::Key { vk, down: true } => {
                if let Some((g, r)) = self.rebinding {
                    self.bind(cx, g, r, vk);
                } else if vk == VK_ESCAPE.0 as u32 {
                    return true;
                }
            }
            Ev::Active(on) => {
                self.active = on;
                self.dirty = true;
            }
            Ev::Moved(x, y) => {
                self.win.rect = irect(x, y, x + self.win.rect.w(), y + self.win.rect.h());
                self.dirty = true;
            }
            Ev::Dpi(d) => {
                // Dragged onto a display with a different scale.
                let k = d as f32 / 96.0;
                let o = self.win.rect;
                let (w, h) = (((W + EDGE * 2.0) * k) as i32, ((self.h + EDGE * 2.0) * k) as i32);
                if let Err(e) = self.win.move_to(&cx.gpu, irect(o.l, o.t, o.l + w, o.t + h), k) {
                    crate::log!("settings resize: {e}");
                }
                self.lights = None;
                self.set_drag();
                self.dirty = true;
            }
            Ev::Paint => self.dirty = true,
            Ev::Close => return true,
            _ => {}
        }
        false
    }

    fn slide(&mut self, cx: &mut Ctx, g: usize, r: usize, x: f32) -> bool {
        let Some(Ctl::Slider { set, lo, hi, .. }) = self.groups.get(g).and_then(|q| q.rows.get(r)).map(|q| &q.ctl) else { return false };
        let Some(t) = self.hits.iter().find(|h| matches!(h.0, Hit::Ctl(a, b, _) if a == g && b == r)).map(|h| h.1) else { return false };
        let v = clamp01((x - t.x - 10.0) / (t.w - 20.0));
        set(&mut cx.cfg, lerp(*lo, *hi, v));
        self.dirty = true;
        cx.cmd(Cmd::Apply);
        true
    }

    fn bind(&mut self, cx: &mut Ctx, g: usize, r: usize, vk: u32) {
        let Ctl::Hotkey(f) = self.groups[g].rows[r].ctl else { return };
        let k = VIRTUAL_KEY(vk as u16);
        if matches!(
            k,
            VK_CONTROL | VK_SHIFT | VK_MENU | VK_LWIN | VK_RWIN | VK_LCONTROL | VK_RCONTROL | VK_LMENU | VK_RMENU | VK_LSHIFT | VK_RSHIFT
        ) {
            return;
        }
        self.rebinding = None;
        self.dirty = true;
        if k == VK_ESCAPE {
            return;
        }
        use crate::sys::win::key_down;
        let mods = key_down(VK_MENU) as u32
            | (key_down(VK_CONTROL) as u32) << 1
            | (key_down(VK_SHIFT) as u32) << 2
            | ((key_down(VK_LWIN) || key_down(VK_RWIN)) as u32) << 3;
        let off = matches!(k, VK_BACK | VK_DELETE) && mods == 0;
        // A bare letter would swallow normal typing everywhere.
        if !off && mods & !4 == 0 && !(VK_F1.0..=VK_F24.0).contains(&k.0) {
            return;
        }
        *f(&mut cx.cfg) = if off { Hotkey::OFF } else { Hotkey { mods, key: vk } };
        cx.cmd(Cmd::Apply);
    }

    fn click(&mut self, cx: &mut Ctx, h: Hit) -> bool {
        match h {
            Hit::Close => return true,
            Hit::Minimize => unsafe {
                let _ = ShowWindow(self.win.hwnd, SW_MINIMIZE);
            },
            Hit::Page(i) => self.goto(cx, PAGES[i].0),
            Hit::Ctl(g, r, part) => {
                let mut changed = true;
                match &self.groups[g].rows[r].ctl {
                    Ctl::Toggle(get, set) => {
                        let v = !get(&cx.cfg);
                        set(&mut cx.cfg, v);
                    }
                    Ctl::Segment { set, .. } => set(&mut cx.cfg, part),
                    Ctl::Popup { names, get, set, slot } => {
                        let cur = get(&cx.cfg, *slot);
                        let items = names.iter().enumerate().map(|(i, n)| Item::new(*n, Cmd::Edit(*set, i)).checked(i == cur)).collect();
                        let rc = self.hits.iter().find(|q| q.0 == h).map(|q| q.1).unwrap_or_default();
                        let k = self.win.scale;
                        let o = self.win.rect;
                        let a = irect(
                            o.l + (rc.x * k) as i32,
                            o.t + (rc.y * k) as i32,
                            o.l + (rc.right() * k) as i32,
                            o.t + (rc.bottom() * k) as i32,
                        );
                        cx.cmd(Cmd::Menu(MenuRequest { items, anchor: a, place: Place::Below, owner: 4 }));
                        changed = false;
                    }
                    Ctl::Button(_, c) => {
                        cx.cmd(c.clone());
                        changed = false;
                    }
                    Ctl::Login => {
                        autostart::set(!autostart::enabled());
                        changed = false;
                    }
                    Ctl::Accent => cx.cfg.accent = if part == 0 { None } else { Some(ACCENTS[part - 1]) },
                    Ctl::Walls => {
                        cx.cmd(Cmd::SetWallpaper(wallpaper::THEMES[part].id.into()));
                        changed = false;
                    }
                    Ctl::Hotkey(_) => {
                        self.rebinding = Some((g, r));
                        changed = false;
                    }
                    Ctl::Slider { .. } | Ctl::Info(_) | Ctl::Point(_) => changed = false,
                }
                if changed {
                    self.groups = pages(&self.page, &cx.cfg);
                    cx.cmd(Cmd::Apply);
                }
            }
        }
        self.dirty = true;
        false
    }

    pub fn frame(&mut self, cx: &mut Ctx) {
        if self.stamp != cx.back.stamp {
            self.stamp = cx.back.stamp;
            self.plate = None;
            self.dirty = true;
        }
        if self.dirty {
            self.dirty = false;
            self.draw(cx);
        }
    }

    fn draw(&mut self, cx: &mut Ctx) {
        let m = cx.monitor_at(self.win.rect.l + self.win.rect.w() / 2, self.win.rect.t + self.win.rect.h() / 2);
        if self.plate.as_ref().is_none_or(|p| p.region != m.rect) {
            // A quarter-size copy of the wallpaper is plenty once frosted, and it stays valid as the window moves.
            self.plate = cx.back.small.get(&m.handle).and_then(|px| {
                let p = Plate::scaled(&cx.gpu, m.rect, px.w, px.h, 7.0 * self.win.scale).ok()?;
                p.upload(&cx.gpu, &px.data);
                Some(p)
            });
        }
        let all = rect(EDGE, EDGE, W, self.h);
        cx.glass(&self.win, self.plate.as_ref(), &[Shape::new(all, 24.0)], |l| {
            l.amount = l.amount.max(0.40);
            l.frost = 1.0;
            if !self.active {
                l.shadow *= 0.55;
            }
        });
        let Some(s) = &self.win.surface else { return };
        let gpu = cx.gpu.clone();
        let luma = self.plate.as_ref().map_or(if cx.dark { 0.15 } else { 0.85 }, |p| p.luma.get());
        let side_ink = cx.ink(luma);
        let (page_bg, card, ink) =
            if cx.dark { (hex(0x1c1d22), hex(0x2a2c33), Color::WHITE) } else { (hex(0xf6f7fa), Color::WHITE, hex(0x17181c)) };
        let mut hits = vec![];
        let k = self.win.scale;
        let mut c = s.canvas(&gpu);

        // Sidebar runs edge to edge; the page floats over it as one solid sheet.
        for (i, (name, sym, col)) in PAGES.iter().enumerate() {
            let r = rect(EDGE + 10.0, EDGE + NAME + 44.0 + i as f32 * 36.0, SIDE - 20.0, 33.0);
            let on = *name == self.page;
            if on || self.hover == Some(Hit::Page(i)) {
                c.fill_round(r, 11.0, if on { cx.accent } else { side_ink.alpha(0.08) });
            }
            let b = rect(r.x + 8.0, r.cy() - 11.0, 22.0, 22.0);
            c.fill_round(b, 6.5, hex(*col));
            c.symbol(*sym, b.inset(4.0, 4.0), Color::WHITE);
            c.text(
                name,
                rect(r.x + 40.0, r.y, r.w - 46.0, r.h),
                Style::new(13.0).medium(),
                if on { on_accent(cx.accent) } else { side_ink },
            );
            hits.push((Hit::Page(i), r));
        }
        let px = (30.0 * k).round() as u32;
        if self.fruit.as_ref().is_none_or(|f| f.0 != px) {
            self.fruit = image::to_bitmap(&icons::orange(px), &gpu).ok().map(|b| (px, b));
        }
        if let Some((_, b)) = &self.fruit {
            c.bitmap(b, rect(EDGE + 15.0, EDGE + NAME, 30.0, 30.0).snap(k), 1.0);
        }
        c.text("Wapples", rect(EDGE + 52.0, EDGE + NAME + 2.0, 120.0, 28.0), Style::new(15.0).semi(), side_ink);

        let sheet = rect(EDGE + SIDE, EDGE + 7.0, W - SIDE - 7.0, self.h - 14.0);
        c.fill_round(sheet, 18.0, page_bg);
        let title = if self.page == "Welcome" { "Welcome to Wapples" } else { &self.page };
        c.text(title, rect(sheet.x + 24.0, sheet.y, 340.0, HEAD - 4.0), Style::new(18.0).semi(), ink);

        // Window buttons, matching the ones on every other window.
        let look = Lights {
            active: self.active,
            hover: self.near,
            pressed: match self.press {
                Some(Hit::Close) => Some(Button::Close),
                Some(Hit::Minimize) => Some(Button::Minimize),
                _ => None,
            },
            able: [true, true, false],
            dark: cx.dark,
        };
        if self.lights.as_ref().is_none_or(|l| l.0 != look) {
            self.lights = image::to_bitmap(&lights(&look, k), &gpu).ok().map(|b| (look, b));
        }
        if let Some((_, b)) = &self.lights {
            c.bitmap(b, rect(EDGE + FIRST - LIGHTS.1 * 0.5, EDGE + ROW - LIGHTS.1 * 0.5, LIGHTS.0, LIGHTS.1).snap(k), 1.0);
        }

        let view = rect(sheet.x, sheet.y + HEAD - 6.0, sheet.w, sheet.h - HEAD + 6.0);
        c.push_clip(rect(view.x, view.y, view.w, view.h - 4.0));
        let x = sheet.x + 22.0;
        let w = sheet.w - 44.0;
        let mut y = view.y + 6.0 - self.scroll;
        for (gi, g) in self.groups.iter().enumerate() {
            if !g.title.is_empty() {
                c.text(g.title, rect(x + 12.0, y, w - 24.0, 24.0), Style::new(12.0).semi(), ink.alpha(0.55));
                y += 26.0;
            }
            let hs: Vec<f32> = g.rows.iter().map(|r| row_height(&gpu, r, w)).collect();
            let box_h: f32 = hs.iter().sum();
            c.fill_round(rect(x, y, w, box_h), 15.0, card);
            c.stroke_round(rect(x, y, w, box_h), 15.0, 1.0 / k, ink.alpha(0.08));
            for (ri, (r, h)) in g.rows.iter().zip(&hs).enumerate() {
                if ri > 0 {
                    c.fill(rect(x + 16.0, y, w - 32.0, 1.0).snap(k), ink.alpha(0.07));
                }
                self.draw_row(cx, &c, rect(x, y, w, *h), r, gi, ri, ink, &mut hits, view);
                y += h;
            }
            y += 18.0;
        }
        c.pop_clip();
        self.total = y + self.scroll - view.y + 10.0;
        let max = (self.total - view.h).max(0.0);
        if max > 0.0 {
            let th = (view.h * view.h / self.total).max(30.0);
            c.fill_round(
                rect(sheet.right() - 9.0, view.y + (view.h - th - 8.0) * (self.scroll / max).min(1.0), 4.0, th),
                2.0,
                ink.alpha(0.20),
            );
        }
        self.scroll = self.scroll.min(max);
        let _ = c.end();
        let _ = s.present(&gpu);
        self.hits = hits;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_row(&self, cx: &Ctx, c: &Canvas, r: Rect, row: &Row, g: usize, i: usize, ink: Color, hits: &mut Vec<(Hit, Rect)>, view: Rect) {
        // Rows scrolled out of sight must not catch clicks.
        let mut hit = |h: Hit, r: Rect| {
            if r.cy() > view.y && r.cy() < view.bottom() {
                hits.push((h, r));
            }
        };
        let hot = |p: usize| self.hover == Some(Hit::Ctl(g, i, p));
        let fill = ink.alpha(0.09);
        let right = r.right() - 16.0;
        let mut text_x = r.x + 16.0;
        let ctl_w = control_width(&row.ctl);
        if let Ctl::Point(sym) = &row.ctl {
            let b = rect(r.x + 14.0, r.cy() - 15.0, 30.0, 30.0);
            c.fill_round(b, 9.0, cx.accent);
            c.symbol(*sym, b.inset(5.5, 5.5), on_accent(cx.accent));
            text_x = b.right() + 14.0;
        }
        if !row.name.is_empty() {
            let tw = right - ctl_w - text_x - 12.0;
            if row.note.is_empty() {
                c.text(&row.name, rect(text_x, r.y, tw, r.h), LABEL, ink);
            } else {
                let nh = r.h - 20.0 - 18.0;
                c.text(&row.name, rect(text_x, r.y + 9.0, tw, 19.0), LABEL, ink);
                c.text(row.note, rect(text_x, r.y + 28.0, tw, nh), Style::new(11.5).wrapped(), ink.alpha(0.55));
            }
        }
        match &row.ctl {
            Ctl::Toggle(get, _) => {
                toggle(c, cx, rect(right - 42.0, r.cy() - 12.0, 42.0, 24.0), get(&cx.cfg), hot(0), ink, &mut |q| hit(Hit::Ctl(g, i, 0), q))
            }
            Ctl::Login => toggle(c, cx, rect(right - 42.0, r.cy() - 12.0, 42.0, 24.0), autostart::enabled(), hot(0), ink, &mut |q| {
                hit(Hit::Ctl(g, i, 0), q)
            }),
            Ctl::Slider { get, lo, hi, ends, .. } => {
                let t = rect(right - 196.0, r.cy() - 13.0, 196.0, 26.0);
                let v = clamp01((get(&cx.cfg) - lo) / (hi - lo));
                let line = rect(t.x + 10.0, r.cy() - 6.0, t.w - 20.0, 5.0);
                c.fill_round(line, 2.5, fill);
                c.fill_round(rect(line.x, line.y, line.w * v, 5.0), 2.5, cx.accent);
                let kx = line.x + line.w * v;
                let live = self.press.is_some_and(|p| matches!(p, Hit::Ctl(a, b, _) if a == g && b == i));
                let kw = if live { 26.0 } else { 22.0 };
                c.fill_round(Rect::from_center(kx, line.cy() + 0.8, kw + 1.5, 16.5), 8.2, Color::BLACK.alpha(0.16));
                c.fill_round(Rect::from_center(kx, line.cy(), kw, 15.0), 7.5, Color::WHITE);
                c.text(ends.0, rect(line.x, r.cy() + 7.0, 90.0, 13.0), Style::new(10.0), ink.alpha(0.45));
                c.text(ends.1, rect(line.right() - 90.0, r.cy() + 7.0, 90.0, 13.0), Style::new(10.0).right(), ink.alpha(0.45));
                hit(Hit::Ctl(g, i, 0), t);
            }
            Ctl::Segment { names, get, .. } => {
                let cell = 62.0;
                let t = rect(right - cell * names.len() as f32, r.cy() - 14.0, cell * names.len() as f32, 28.0);
                c.fill_round(t, 14.0, fill);
                let cur = get(&cx.cfg);
                for (n, name) in names.iter().enumerate() {
                    let q = rect(t.x + n as f32 * cell, t.y, cell, t.h);
                    if n == cur {
                        c.fill_round(q.inset(2.0, 2.0), 12.0, if cx.dark { hex(0x5c606c) } else { Color::WHITE });
                    }
                    c.text(
                        name,
                        q,
                        Style::new(12.0).medium().center(),
                        ink.alpha(if n == cur {
                            1.0
                        } else if hot(n) {
                            0.85
                        } else {
                            0.62
                        }),
                    );
                    hit(Hit::Ctl(g, i, n), q);
                }
            }
            Ctl::Popup { names, get, slot, .. } => {
                let t = rect(right - 150.0, r.cy() - 14.0, 150.0, 28.0);
                c.fill_round(t, 14.0, ink.alpha(if hot(0) { 0.14 } else { 0.09 }));
                c.text(
                    names[get(&cx.cfg, *slot).min(names.len() - 1)],
                    rect(t.x + 14.0, t.y, t.w - 40.0, t.h),
                    Style::new(12.5).medium(),
                    ink,
                );
                c.symbol_w(Sym::Down, rect(t.right() - 24.0, t.cy() - 6.0, 12.0, 12.0), ink.alpha(0.6), 1.3);
                hit(Hit::Ctl(g, i, 0), t);
            }
            Ctl::Button(name, _) => {
                let t = rect(right - 116.0, r.cy() - 14.0, 116.0, 28.0);
                let main = *name == "Get Started";
                c.fill_round(t, 14.0, if main { cx.accent } else { ink.alpha(if hot(0) { 0.15 } else { 0.09 }) });
                c.text(name, t, Style::new(12.5).medium().center(), if main { on_accent(cx.accent) } else { ink });
                hit(Hit::Ctl(g, i, 0), t);
            }
            Ctl::Accent => {
                for n in 0..=ACCENTS.len() {
                    let q = Rect::from_center(right - 11.0 - (ACCENTS.len() - n) as f32 * 27.0, r.cy(), 20.0, 20.0);
                    let col = if n == 0 { crate::sys::status::system_accent().unwrap_or(ACCENTS[0]) } else { ACCENTS[n - 1] };
                    let on = if n == 0 { cx.cfg.accent.is_none() } else { cx.cfg.accent == Some(col) };
                    if on {
                        c.circle(q.cx(), q.cy(), 12.5, ink.alpha(0.30));
                        c.circle(q.cx(), q.cy(), 11.0, if cx.dark { hex(0x2a2c33) } else { Color::WHITE });
                    }
                    c.circle(q.cx(), q.cy(), if on { 9.0 } else { 9.5 }, hex(col));
                    if n == 0 {
                        // "A" for automatic: follow Windows.
                        c.text("A", q, Style::new(10.0).semi().center(), on_accent(hex(col)));
                    }
                    hit(Hit::Ctl(g, i, n), q.inset(-3.0, -3.0));
                }
            }
            Ctl::Walls => {
                let n = wallpaper::THEMES.len() as f32;
                let tw = (r.w - 28.0 - (n - 1.0) * 10.0) / n;
                for (j, t) in wallpaper::THEMES.iter().enumerate() {
                    let q = rect(r.x + 14.0 + j as f32 * (tw + 10.0), r.y + 14.0, tw, tw * 0.625);
                    let on = cx.cfg.wallpaper.theme == t.id;
                    if on || hot(j) {
                        c.fill_round(q.inset(-3.5, -3.5), 14.0, if on { cx.accent } else { ink.alpha(0.18) });
                    }
                    match self.thumbs.get(j) {
                        Some(b) => c.bitmap_round(b, q, 11.0, 1.0),
                        None => c.fill_round(q, 11.0, fill),
                    }
                    c.text(t.name, rect(q.x, q.bottom() + 5.0, q.w, 18.0), Style::new(11.5).medium().center(), ink.alpha(0.75));
                    hit(Hit::Ctl(g, i, j), q);
                }
            }
            Ctl::Hotkey(f) => {
                let t = rect(right - 176.0, r.cy() - 14.0, 176.0, 28.0);
                let wait = self.rebinding == Some((g, i));
                let mut tmp = cx.cfg.clone();
                let label = if wait { "Press the new keys…".to_string() } else { f(&mut tmp).label() };
                c.fill_round(t, 14.0, if wait { cx.accent.alpha(0.22) } else { ink.alpha(if hot(0) { 0.14 } else { 0.09 }) });
                c.text(&label, t, Style::new(12.5).medium().center(), if wait { cx.accent } else { ink });
                hit(Hit::Ctl(g, i, 0), t);
            }
            Ctl::Info(s) => c.text(s, rect(right - 220.0, r.y, 220.0, r.h), LABEL.right(), ink.alpha(0.6)),
            Ctl::Point(_) => {}
        }
    }
}

fn control_width(c: &Ctl) -> f32 {
    match c {
        Ctl::Toggle(..) | Ctl::Login => 42.0,
        Ctl::Slider { .. } => 196.0,
        Ctl::Segment { names, .. } => names.len() as f32 * 62.0,
        Ctl::Popup { .. } => 150.0,
        Ctl::Button(..) => 116.0,
        Ctl::Accent => 250.0,
        Ctl::Hotkey(_) => 176.0,
        Ctl::Info(s) if !s.is_empty() => 200.0,
        _ => 0.0,
    }
}

fn row_height(gpu: &Gpu, r: &Row, w: f32) -> f32 {
    match &r.ctl {
        Ctl::Walls => {
            let n = wallpaper::THEMES.len() as f32;
            (w - 28.0 - (n - 1.0) * 10.0) / n * 0.625 + 44.0
        }
        c if !r.note.is_empty() => {
            let lead = if matches!(c, Ctl::Point(_)) { 58.0 } else { 16.0 };
            let nw = w - 16.0 - control_width(c) - lead - 12.0;
            (canvas::text_height(gpu, r.note, Style::new(11.5).wrapped(), nw).max(15.0) + 40.0).max(54.0)
        }
        Ctl::Slider { .. } => 52.0,
        _ => 45.0,
    }
}

fn toggle(c: &Canvas, cx: &Ctx, r: Rect, on: bool, hot: bool, ink: Color, hit: &mut dyn FnMut(Rect)) {
    c.fill_round(r, 12.0, if on { cx.accent } else { ink.alpha(if hot { 0.24 } else { 0.18 }) });
    let kw = 24.0;
    let x = if on { r.right() - kw - 2.0 } else { r.x + 2.0 };
    c.fill_round(rect(x, r.y + 2.0, kw, 20.0), 10.0, Color::WHITE);
    hit(r.inset(-6.0, -6.0));
}
