//! State shared by every component, and the commands they use to ask for things.

use crate::event::{Tick, Timers};
use crate::finder::FileCmd;
use crate::geom::*;
use crate::gfx::live::{self, Hub};
use crate::gfx::surface::Dib;
use crate::gfx::*;
use crate::logic::pixels::Pixels;
use crate::logic::pods::state::{Order, Pods};
use crate::logic::taskbutton::Buttons;
use crate::settings::*;
use crate::sys::apps::Apps;
use crate::sys::desk::Desk;
use crate::sys::jumplist::Entry;
use crate::sys::services::{Media, Radios};
use crate::sys::status::{self, Audio, Battery, Network};
use crate::sys::tray::TrayHost;
use crate::sys::wall::{WallJob, WallResult};
use crate::sys::win::{Monitor, *};
use crate::sys::work::{Job, Workers};
use crate::ui::behind::{halvings, Behind};
use crate::ui::menu::MenuRequest;
use crate::ui::window::Window;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY;

#[derive(Clone, Debug)]
pub enum Cmd {
    // Apps and windows
    Launch(String),
    NewWindow(String),
    ActivateApp(String),
    CycleApp(String, i32),
    Activate(isize),
    Minimize(isize),
    ZoomWindow(isize),
    CloseWindow(isize),
    Arrange(isize, Region),
    SnapLayouts(isize),
    HideApp(String),
    HideOthers(String),
    QuitApp(String),
    Pin(String),
    PinPath(String, Option<usize>),
    Unpin(String),
    NextWindow,
    // Files and links
    Open(String),
    OpenWith(String, Vec<String>),
    /// Something from an app's jump list.
    Jump(String, Entry),
    /// Something to do in the Finder.
    File(FileCmd),
    Reveal(String),
    /// Preview a file. True to open or close the preview, false to follow along if one is open.
    Peek(String, bool),
    WebSearch(String),
    TrashFiles(Vec<String>),
    EmptyTrash,
    // Panels
    Menu(MenuRequest),
    CloseMenu,
    Search,
    Library,
    Overview,
    Control(IRect),
    Calendar(IRect),
    /// The panel about AirPods, or something to do with them.
    Airpods(IRect),
    Pods(Order),
    Settings(&'static str),
    /// One of our own apps.
    App(&'static str),
    /// Something for the assistant, or only its panel.
    Assistant(String),
    About,
    Previews(String, IRect),
    ClosePreviews,
    // System
    Keys(Vec<VIRTUAL_KEY>),
    NativeMenu(isize, u32),
    SysCommand(isize, u32),
    Lock,
    Sleep,
    DisplaySleep,
    Restart,
    ShutDown,
    LogOut,
    ShowDesktop,
    ToggleDark,
    SetVolume(f32),
    ToggleMute,
    ShowTaskbar(bool),
    SetWallpaper(String),
    /// Settings were edited; apply and save them.
    Apply,
    /// How large the icons on the desktop are to be, in DIPs.
    DesktopSize(usize),
    /// A choice from a menu that one of our apps opened: which menu, and which line of it.
    Pick(u64, usize),
    /// Another window of the same app, for a file or for nothing in particular.
    Another(String),
    /// Close the app's window in use.
    Shut,
    /// Let one of an app's windows fill the whole screen, or end that.
    Full(isize),
    /// Let the user choose a file, for the window that asks.
    Choose(crate::sys::dialogs::Ask),
    ResetSettings,
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
    Fill,
}

#[derive(Default)]
pub struct Status {
    pub battery: Battery,
    pub network: Network,
    pub audio: Option<Audio>,
    /// (level, muted)
    pub volume: Option<(f32, bool)>,
    pub brightness: Option<f32>,
    pub radios: Radios,
    pub media: Option<Media>,
    pub trash_items: i64,
    pub pods: Pods,
}

/// Wallpaper samples used as the resting backdrop for glass.
#[derive(Default)]
pub struct Backdrops {
    wanted: HashMap<u32, (isize, IRect)>,
    crops: HashMap<u32, (IRect, Pixels)>,
    pub small: HashMap<isize, Pixels>,
    /// Bumped whenever new samples arrive.
    pub stamp: u32,
}

impl Backdrops {
    pub fn crop(&self, tag: u32, region: IRect) -> Option<&Pixels> {
        self.crops.get(&tag).filter(|c| c.0 == region).map(|c| &c.1)
    }

    pub fn forget(&mut self, tag: u32) {
        self.wanted.remove(&tag);
        self.crops.remove(&tag);
    }

    pub fn jobs(&self, monitors: &[Monitor]) -> Vec<WallJob> {
        monitors
            .iter()
            .map(|m| WallJob {
                monitor: m.clone(),
                crops: self.wanted.iter().filter(|(_, w)| w.0 == m.handle).map(|(t, w)| (*t, w.1)).collect(),
            })
            .collect()
    }

    pub fn arrived(&mut self, v: Vec<WallResult>) {
        for r in v {
            for (t, region, px) in r.crops {
                self.crops.insert(t, (region, px));
            }
            self.small.insert(r.monitor, r.small);
        }
        self.stamp += 1;
    }
}

pub struct Ctx {
    pub gpu: Rc<Gpu>,
    pub cfg: Settings,
    pub core: HWND,
    pub now: f64,
    pub timers: Timers,
    pub cmds: Vec<Cmd>,
    pub work: Workers,
    pub monitors: Vec<Monitor>,
    pub apps: Apps,
    pub desk: Desk,
    pub buttons: Buttons,
    pub status: Status,
    pub back: Backdrops,
    pub live: Hub,
    pub tray: Option<TrayHost>,
    pub dark: bool,
    pub accent: Color,
    pub calm: bool,
}

impl Ctx {
    pub fn new(gpu: Rc<Gpu>, cfg: Settings, core: HWND) -> Ctx {
        let work = Workers::new(id(core));
        Ctx {
            live: Hub::new(work.tx.clone(), id(core)),
            work,
            gpu,
            cfg,
            core,
            now: now(),
            timers: Timers::default(),
            cmds: vec![],
            monitors: monitors(),
            apps: Default::default(),
            desk: Default::default(),
            buttons: Default::default(),
            status: Default::default(),
            back: Default::default(),
            tray: None,
            dark: false,
            accent: hex(0x3b82f6),
            calm: false,
        }
    }

    /// Work out light or dark, the accent colour and whether to move. Returns true if any changed.
    pub fn read_theme(&mut self) -> bool {
        let dark = match self.cfg.appearance {
            Appearance::Auto => status::system_dark(),
            Appearance::Light => false,
            Appearance::Dark => true,
        };
        let accent = self.cfg.accent.or_else(status::system_accent).map_or(hex(0x3b82f6), hex);
        // Without a graphics card, each frame of an animation is work for the processor.
        let slow = self.gpu.software && std::env::var_os("WAPPLES_MOTION").is_none();
        let calm = self.cfg.glass.reduce_motion || status::wants_less_motion() || slow;
        let changed = (dark, accent, calm) != (self.dark, self.accent, self.calm);
        if dark != self.dark {
            self.apps.drop_icons();
        }
        (self.dark, self.accent, self.calm) = (dark, accent, calm);
        changed
    }

    pub fn cmd(&mut self, c: Cmd) {
        self.cmds.push(c);
    }

    pub fn after(&mut self, t: Tick, secs: f64) {
        self.timers.set(t, self.now + secs);
    }

    pub fn primary(&self) -> Monitor {
        self.monitors[0].clone()
    }

    pub fn monitor_at(&self, x: i32, y: i32) -> Monitor {
        self.monitors.iter().find(|m| m.rect.contains(x, y)).unwrap_or(&self.monitors[0]).clone()
    }

    pub fn monitor_of(&self, h: isize) -> Monitor {
        let r = window_rect(hw(h));
        self.monitors.iter().max_by_key(|m| m.rect.intersect(&r).area()).unwrap_or(&self.monitors[0]).clone()
    }

    /// The monitor the user is working on.
    pub fn focus_monitor(&self) -> Monitor {
        if self.desk.active != 0 {
            self.monitor_of(self.desk.active)
        } else {
            let (x, y) = cursor();
            self.monitor_at(x, y)
        }
    }

    /// Ask for wallpaper pixels behind a region that rarely moves.
    pub fn want_backdrop(&mut self, tag: u32, monitor: isize, region: IRect) {
        if self.back.wanted.insert(tag, (monitor, region)) != Some((monitor, region)) {
            self.after(Tick::Backdrop, 0.02);
        }
    }

    pub fn reload_backdrops(&mut self) {
        let jobs = self.back.jobs(&self.monitors);
        self.work.send(Job::Wallpaper(jobs));
    }

    pub fn look(&self, scale: f32) -> GlassLook {
        GlassLook::new(self.cfg.glass.tint, self.cfg.glass.refraction, self.dark, scale)
    }

    /// Text colour for glass over a backdrop of the given brightness. Follows the theme except
    /// where the glass is clear enough for the backdrop to win.
    pub fn ink(&self, luma: f32) -> Color {
        let l = self.look(1.0);
        let seen = lerp(luma, l.tint.luma(), l.amount);
        if seen > if self.dark { 0.60 } else { 0.42 } {
            hex(0x14151a)
        } else {
            Color::WHITE
        }
    }

    /// What the glass of a panel sees, which is about to open over whatever is there.
    pub fn behind(&self, win: &Window) -> Behind {
        let m = self.monitor_at(win.rect.l + win.rect.w() / 2, win.rect.t + win.rect.h() / 2);
        let region = glass::plate_region(win.rect, (32.0 * win.scale) as i32, m.rect);
        // Panels carry text over arbitrary windows, so they blur more than the dock does.
        let blur = 36.0 * win.scale;
        let still = || {
            let dib = Dib::new(region.w(), region.h()).ok()?;
            dib.grab_screen(region).ok()?;
            let plate = Plate::new(&self.gpu, region, blur).ok()?;
            plate.upload(&self.gpu, dib.pixels());
            Some((plate, live::mean(dib.pixels())))
        };
        let (plate, have) = still().unzip();
        let mut b = Behind::new(plate, region, blur);
        if self.may_look() && self.stirs(region) {
            b.follow(self, win.hwnd, halvings(win.scale, 1.0), have, self.pace());
        }
        b
    }

    /// Whether glass may look at the screen at all.
    pub fn may_look(&self) -> bool {
        self.cfg.glass.live == LiveGlass::Auto && !self.status.battery.saver
    }

    /// Whether anything that can move lies within an area of the screen. Only the dock keeps account of
    /// that; the menus of our other apps open over a window that can.
    pub fn stirs(&self, r: IRect) -> bool {
        !self.desk.kept || self.desk.alive || self.desk.others.iter().any(|o| o.1.intersects(&r)) || crate::ui::dock::covered(self, r)
    }

    /// The least time between two pictures of what is behind glass. About sixty a second is all the eye
    /// needs, and fewer will do where drawing glass is work for the processor.
    pub fn pace(&self) -> Duration {
        Duration::from_millis(if self.gpu.software { 90 } else { 15 })
    }

    /// Glass sampled from the wallpaper.
    pub fn wall_plate(&self, tag: u32, region: IRect, scale: f32) -> Option<Plate> {
        let px = self.back.crop(tag, region)?;
        let plate = Plate::new(&self.gpu, region, 22.0 * scale).ok()?;
        plate.upload(&self.gpu, &px.data);
        Some(plate)
    }

    /// Draw glass shapes given in DIPs, replacing the window's previous contents.
    pub fn glass(&self, win: &Window, plate: Option<&Plate>, shapes: &[Shape], tweak: impl FnOnce(&mut GlassLook)) {
        let Some(s) = &win.surface else { return };
        let k = win.scale;
        let px: Vec<Shape> = shapes.iter().map(|q| Shape { rect: q.rect.scale(k), radius: q.radius * k, presence: q.presence }).collect();
        let mut look = self.look(k);
        tweak(&mut look);
        look.merge *= k;
        self.gpu.glass.draw(&self.gpu, &s.rtv, s.w, s.h, (win.rect.l, win.rect.t), plate, &px, &look);
    }

    pub fn icon(&mut self, key: &str, sizes: &[u32], want: u32) -> Option<&crate::sys::apps::Icon> {
        let (style, dark) = (self.cfg.dock.icons, self.dark);
        self.apps.icon(key, sizes, want, style, dark, &self.work)
    }

    pub fn save_soon(&mut self) {
        self.after(Tick::SaveSettings, 0.6);
    }
}

/// Draw a tile icon so that its visible edge lands exactly on `r`.
pub fn draw_icon(c: &Canvas, icon: &crate::sys::apps::Icon, r: Rect, opacity: f32) {
    let full = crate::logic::tile::canvas_size(icon.size) as f32;
    let m = (full / icon.size as f32 - 1.0) * 0.5 * r.w;
    c.bitmap(&icon.bmp, r.inset(-m, -m), opacity);
}
