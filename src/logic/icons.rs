//! The built-in icon set: original artwork in the style of a Mac's dock, drawn by `art`.
//!
//! Each app icon fills its tile edge to edge; `tile` adds the outline, glass rim and shadow that
//! every other app's icon gets too. Folders, documents and the bin stand free, without a tile.

use super::art::{down, Art, Mask, Paint};
use super::ours;
use super::pixels::Pixels;
use super::symbols::Sym;
use super::tile;
use crate::geom::{hex, Color};
use crate::settings::IconStyle;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    Finder,
    Launchpad,
    Settings,
    Orange,
    Notes,
    Terminal,
    Calculator,
    Activity,
    Paint,
    Capture,
    Photos,
    Camera,
    Clock,
    Weather,
    Calendar,
    Mail,
    Maps,
    Store,
    Music,
    Movies,
    Voice,
    Stickies,
    Registry,
    Panel,
    Characters,
    Magnifier,
    Keyboard,
    Remote,
    Help,
    Preview,
    Player,
    Qwen,
}

impl Icon {
    pub const ALL: [Icon; 32] = [
        Icon::Qwen,
        Icon::Finder,
        Icon::Launchpad,
        Icon::Settings,
        Icon::Orange,
        Icon::Notes,
        Icon::Terminal,
        Icon::Calculator,
        Icon::Activity,
        Icon::Paint,
        Icon::Capture,
        Icon::Photos,
        Icon::Camera,
        Icon::Clock,
        Icon::Weather,
        Icon::Calendar,
        Icon::Mail,
        Icon::Maps,
        Icon::Store,
        Icon::Music,
        Icon::Movies,
        Icon::Voice,
        Icon::Stickies,
        Icon::Registry,
        Icon::Panel,
        Icon::Characters,
        Icon::Magnifier,
        Icon::Keyboard,
        Icon::Remote,
        Icon::Help,
        Icon::Preview,
        Icon::Player,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Light,
    Dark,
    /// The foreground alone, for icons etched into clear glass.
    Bare,
}

/// Something in the dock that Wapples draws itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drawn {
    App(Icon),
    Bin { full: bool },
}

pub const LIBRARY: &str = "wapples:library";
pub const TRASH: &str = "wapples:trash";
pub const TRASH_FULL: &str = "wapples:trash-full";
pub const SETTINGS: &str = "wapples:settings";
pub const FILES: &str = "wapples:files";

/// The artwork for an app, from the key it is known by. `None` when it should keep its own icon:
/// other companies' logos are theirs, so only the tools that come with Windows are redrawn.
pub fn drawn(key: &str, style: IconStyle) -> Option<Drawn> {
    Some(Drawn::App(match key {
        LIBRARY => Icon::Launchpad,
        SETTINGS => Icon::Orange,
        FILES => Icon::Finder,
        TRASH => return Some(Drawn::Bin { full: false }),
        TRASH_FULL => return Some(Drawn::Bin { full: true }),
        _ if ours::by_key(key).is_some() => ours::by_key(key)?.icon,
        _ if style == IconStyle::Original => return None,
        _ => stand_in(key)?,
    }))
}

fn stand_in(key: &str) -> Option<Icon> {
    let file = key.rsplit('\\').next().unwrap_or(key);
    // A program in the Windows folder, or listed in the Start menu by a known system folder.
    let system = key.contains(r"\windows\") || key.starts_with("id:{");
    let tool = match file {
        "explorer.exe" => Icon::Finder,
        "notepad.exe" => Icon::Notes,
        "cmd.exe" | "powershell.exe" | "powershell_ise.exe" => Icon::Terminal,
        "calc.exe" => Icon::Calculator,
        "taskmgr.exe" | "perfmon.exe" | "resmon.exe" => Icon::Activity,
        "mspaint.exe" => Icon::Paint,
        "snippingtool.exe" => Icon::Capture,
        "regedit.exe" => Icon::Registry,
        "control.exe" => Icon::Panel,
        "charmap.exe" => Icon::Characters,
        "magnify.exe" => Icon::Magnifier,
        "osk.exe" => Icon::Keyboard,
        "mstsc.exe" => Icon::Remote,
        "quickassist.exe" => Icon::Help,
        _ => Icon::Orange,
    };
    if system && tool != Icon::Orange {
        return Some(tool);
    }
    const PACKAGES: [(&str, Icon); 27] = [
        ("windows.immersivecontrolpanel_", Icon::Settings),
        ("microsoft.windowsnotepad_", Icon::Notes),
        ("microsoft.windowsterminal", Icon::Terminal),
        ("microsoft.powershell_", Icon::Terminal),
        ("microsoft.windowscalculator_", Icon::Calculator),
        ("microsoft.paint_", Icon::Paint),
        ("microsoft.mspaint_", Icon::Paint),
        ("microsoft.screensketch_", Icon::Capture),
        ("microsoft.windows.photos_", Icon::Photos),
        ("microsoft.windowscamera_", Icon::Camera),
        ("microsoft.windowsalarms_", Icon::Clock),
        ("microsoft.bingweather_", Icon::Weather),
        ("microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.calendar", Icon::Calendar),
        ("microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.mail", Icon::Mail),
        ("microsoft.windowsmaps_", Icon::Maps),
        ("microsoft.windowsstore_", Icon::Store),
        ("microsoft.zunemusic_", Icon::Music),
        ("microsoft.zunevideo_", Icon::Movies),
        ("microsoft.windowssoundrecorder_", Icon::Voice),
        ("microsoft.microsoftstickynotes_", Icon::Stickies),
        ("microsoft.windows.controlpanel", Icon::Panel),
        ("microsoft.windows.remotedesktop", Icon::Remote),
        ("microsoft.windows.explorer", Icon::Finder),
        ("microsoft.gethelp_", Icon::Help),
        ("microsoft.getstarted_", Icon::Help),
        ("microsoftcorporationii.quickassist_", Icon::Help),
        ("microsoft.windows.shell.rundialog", Icon::Launchpad),
    ];
    let id = key.strip_prefix("id:");
    // PowerShell 7 and Terminal also come as ordinary programs.
    if matches!(file, "pwsh.exe" | "wt.exe" | "windowsterminal.exe") {
        return Some(Icon::Terminal);
    }
    PACKAGES.iter().find(|p| id.is_some_and(|i| i.starts_with(p.0))).map(|p| p.1)
}

/// The names a Mac uses for the parts of the shell that Wapples provides.
pub fn nickname(key: &str) -> Option<&'static str> {
    Some(match key {
        LIBRARY => "Launchpad",
        TRASH | TRASH_FULL => "Trash",
        SETTINGS => "Wapples Settings",
        FILES => "Finder",
        _ if ours::by_key(key).is_some() => ours::by_key(key)?.name,
        _ => match stand_in(key)? {
            Icon::Finder => "Finder",
            Icon::Settings => "System Settings",
            _ => return None,
        },
    })
}

/// A finished dock icon, with the margin `tile` leaves around every icon for its shadow.
pub fn finished(d: Drawn, size: u32, style: IconStyle, dark: bool) -> Pixels {
    match d {
        Drawn::App(i) => {
            let look = match style {
                IconStyle::Dark => Look::Dark,
                IconStyle::Clear => Look::Bare,
                _ => Look::Light,
            };
            tile::art(&app(i, size, look), size, style, dark)
        }
        Drawn::Bin { full } => bin(size, (tile::canvas_size(size) - size) / 2, full),
    }
}

const WHITE: Color = Color::WHITE;
const BLACK: Color = Color::BLACK;

/// An app's artwork, `size` pixels square and filling the tile.
pub fn app(icon: Icon, size: u32, look: Look) -> Pixels {
    let mut a = Art::new(size, 0);
    let dark = look == Look::Dark;
    let bare = look == Look::Bare;
    match icon {
        Icon::Finder => finder(&mut a, look),
        Icon::Launchpad => launchpad(&mut a, look),
        Icon::Settings => settings(&mut a, look),
        Icon::Orange => {
            ground(&mut a, look, 0xfffaf2, 0xffe3bf, 0x3b3028, 0x1f1a17);
            fruit(&mut a, 50.0, 54.0, 31.0);
        }
        Icon::Notes => notes(&mut a, look),
        Icon::Preview => preview(&mut a, look),
        Icon::Player => player(&mut a, look),
        Icon::Terminal => {
            ground(&mut a, look, 0x3d4049, 0x16171b, 0x34363e, 0x111215);
            if !bare {
                let screen = a.round(7.0, 7.0, 86.0, 86.0, 18.0);
                a.fill(&screen, down(7.0, hex(0x1d1f25), 93.0, hex(0x0b0c0f)));
                a.inner(&screen, 0.0, 1.5, 1.2, BLACK.alpha(0.6));
            }
            let m = a.stroke("M23 30L37 42L23 54", 6.5).or(&a.stroke("M45 56H64", 6.5));
            a.fill(&m, hex(0xf3f5f8));
        }
        Icon::Calculator => calculator(&mut a, look),
        Icon::Activity => activity(&mut a, look),
        Icon::Paint => paint(&mut a, look),
        Icon::Capture => {
            ground(&mut a, look, 0x8f9bb0, 0x59647a, 0x434a59, 0x22262f);
            let m =
                a.stroke("M24 38V30a6 6 0 0 1 6-6h8 M62 24h8a6 6 0 0 1 6 6v8 M76 62v8a6 6 0 0 1-6 6h-8 M38 76h-8a6 6 0 0 1-6-6v-8", 6.0);
            raised(&mut a, &m, WHITE);
            let lens = a.circle(50.0, 50.0, 13.5);
            raised(&mut a, &lens, WHITE);
            let core = a.circle(50.0, 50.0, 8.0);
            a.fill(&core, if bare { BLACK.alpha(0.55) } else { hex(0x4a566c) });
        }
        Icon::Photos => photos(&mut a, look),
        Icon::Camera => camera(&mut a, look),
        Icon::Clock => clock(&mut a, look),
        Icon::Weather => {
            ground(&mut a, look, 0x2f8df2, 0x7cc8fa, 0x1b4b86, 0x0f2747);
            let sun = a.circle(62.0, 38.0, 17.0);
            a.shadow(&sun, 0.0, 6.0, hex(0xffe27a).alpha(0.55));
            a.fill(&sun, down(21.0, hex(0xffe066), 55.0, hex(0xffb61f)));
            cloud(&mut a, 20.0, 40.0, 1.0);
        }
        Icon::Calendar => calendar(&mut a, look),
        Icon::Qwen => {
            ground(&mut a, look, 0x8f7bff, 0x3b46e0, 0x3a3486, 0x151a4e);
            // A large star and a small one, as if something was about to happen.
            let big = a.path("M45 20c3.400 20.500 13.500 30.600 34 34c-20.500 3.400-30.600 13.500-34 34c-3.400-20.500-13.500-30.600-34-34c20.500-3.400 30.600-13.500 34-34z");
            raised(&mut a, &big, down(20.0, hex(0xffffff), 88.0, hex(0xd9dcff)));
            let small = a.path("M76 11c1.300 7.800 5.200 11.700 13 13c-7.800 1.300-11.700 5.200-13 13c-1.300-7.800-5.200-11.700-13-13c7.800-1.300 11.700-5.200 13-13z");
            raised(&mut a, &small, WHITE);
        }
        Icon::Mail => {
            ground(&mut a, look, 0x56b9fb, 0x1467e8, 0x25568f, 0x122c52);
            let body = a.round(16.0, 28.0, 68.0, 46.0, 8.0);
            raised(&mut a, &body, WHITE);
            let side = a.stroke("M19 71L42 49 M81 71L58 49", 2.2).and(&body);
            a.fill(&side, hex(0x9fc3ee));
            let flap = a.path("M16 34a8 8 0 0 1 4-6h60a8 8 0 0 1 4 6L55 56a8 8 0 0 1-10 0z").and(&body);
            a.shadow(&flap.clone().and(&body), 1.6, 1.8, hex(0x1b4c8f).alpha(0.45));
            a.fill(&flap, down(28.0, hex(0xffffff), 58.0, hex(0xe9f2fd)));
        }
        Icon::Maps => maps(&mut a, look),
        Icon::Store => {
            ground(&mut a, look, 0x4fb3ff, 0x1a62ee, 0x25528f, 0x112a55);
            let handle = a.stroke("M37 42V35a13 13 0 0 1 26 0v7", 5.0);
            raised(&mut a, &handle, WHITE);
            let bag = a.path("M26 38h48a4 4 0 0 1 4 4l3 31a7 7 0 0 1-7 7.500H26a7 7 0 0 1-7-7.500l3-31a4 4 0 0 1 4-4z");
            raised(&mut a, &bag, WHITE);
            let spark = a.path("M50 46c1.500 7.500 4.500 10.500 12 12c-7.500 1.500-10.500 4.500-12 12c-1.500-7.500-4.500-10.500-12-12c7.500-1.500 10.500-4.500 12-12z");
            a.fill(&spark, if bare { BLACK.alpha(0.5).into() } else { down(46.0, hex(0x3b9bff), 70.0, hex(0x1a62ee)) });
        }
        Icon::Music => {
            ground(&mut a, look, 0xff8a5c, 0xe8336d, 0x8f3550, 0x451528);
            let m = a
                .stroke("M40 69V33L70 26V62", 6.0)
                .or(&a.path("M40 30L70 23V35L40 42z"))
                .or(&a.ellipse(33.0, 69.0, 10.0, 8.0))
                .or(&a.ellipse(63.0, 62.0, 10.0, 8.0));
            raised(&mut a, &m, WHITE);
        }
        Icon::Movies => {
            ground(&mut a, look, 0x7d6bf5, 0x3c2fb8, 0x42398c, 0x1c184a);
            let m = a.round(17.0, 27.0, 66.0, 46.0, 9.0);
            raised(&mut a, &m, WHITE);
            let play = a.path("M43 39.500a3 3 0 0 1 4.600-2.500l16 10.500a3 3 0 0 1 0 5l-16 10.500a3 3 0 0 1-4.600-2.500z");
            a.fill(&play, if bare { BLACK.alpha(0.5) } else { hex(0x4a3cc8) });
            for y in [34.0, 44.0, 54.0, 64.0] {
                let hole = a.round(22.0, y - 2.6, 6.0, 5.2, 1.6);
                a.fill(&hole, if bare { BLACK.alpha(0.5) } else { hex(0x6a5ae0) });
            }
        }
        Icon::Voice => {
            ground(&mut a, look, 0xffffff, 0xe6e9ef, 0x2c2e35, 0x131418);
            for (i, h) in [10.0f32, 22.0, 40.0, 58.0, 34.0, 48.0, 26.0, 12.0].into_iter().enumerate() {
                let m = a.round(18.5 + i as f32 * 8.2, 50.0 - h * 0.5, 5.0, h, 2.5);
                a.fill(&m, down(21.0, hex(0xff6a5a), 79.0, hex(0xe0273c)));
            }
        }
        Icon::Stickies => {
            ground(&mut a, look, 0xfff6c9, 0xf3d774, 0x4a4128, 0x262116);
            let back = a.path("M28 22h44a6 6 0 0 1 6 6v44a6 6 0 0 1-6 6H28a6 6 0 0 1-6-6V28a6 6 0 0 1 6-6z");
            raised(&mut a, &back, hex(0xffe26b));
            let front = a.path("M28 22h44a6 6 0 0 1 6 6v32L60 78H28a6 6 0 0 1-6-6V28a6 6 0 0 1 6-6z");
            a.fill(&front, down(22.0, hex(0xffe98a), 78.0, hex(0xffd23f)));
            let fold = a.path("M78 60L60 78V66a6 6 0 0 1 6-6z");
            a.shadow(&fold, 1.0, 2.0, hex(0x8a6400).alpha(0.4));
            a.fill(&fold, Paint::Linear((62.0, 62.0), (72.0, 72.0), vec![(0.0, hex(0xfff1ae)), (1.0, hex(0xf4bd2c))]));
            let lines = a.stroke("M32 38H68 M32 49H68 M32 60H52", 3.2);
            a.fill(&lines, hex(0xa67c12).alpha(0.55));
        }
        Icon::Registry => {
            ground(&mut a, look, 0xf4f7fb, 0xcdd6e3, 0x363c48, 0x191c22);
            for (x, y, t, b) in [
                (22.0, 50.0, 0x58b6f7, 0x2474d8),
                (51.0, 50.0, 0x62d5c0, 0x1f9d8b),
                (22.0, 21.0, 0xffc35a, 0xf08a24),
                (56.0, 15.0, 0xff8b7d, 0xe0473f),
            ] {
                let m = a.round(x, y, 27.0, 27.0, 7.0);
                raised(&mut a, &m, down(y, hex(t), y + 27.0, hex(b)));
                a.inner(&m, 0.0, 1.4, 1.0, WHITE.alpha(0.55));
            }
        }
        Icon::Panel => {
            ground(&mut a, look, 0xdfe5ee, 0xa9b4c6, 0x3c424f, 0x1d2027);
            for (y, x) in [(30.0, 62.0), (50.0, 36.0), (70.0, 54.0)] {
                let bar = a.round(19.0, y - 3.0, 62.0, 6.0, 3.0);
                a.fill(&bar, if bare { WHITE.alpha(0.55) } else { hex(0x6d788c).alpha(0.75) });
                let lit = a.round(19.0, y - 3.0, x - 19.0, 6.0, 3.0);
                a.fill(&lit, hex(0x2f86f6));
                let knob = a.circle(x, y, 8.0);
                raised(&mut a, &knob, WHITE);
            }
        }
        Icon::Characters => {
            ground(&mut a, look, 0xffffff, 0xe3e7ee, 0x30333b, 0x16181c);
            let m = a.stroke("M27 73h13c-9-7-14-15-14-24a24 24 0 0 1 48 0c0 9-5 17-14 24h13", 8.0);
            a.fill(&m, if dark { down(25.0, hex(0xd9c9ff), 77.0, hex(0xa98bff)) } else { down(25.0, hex(0x8b5cf6), 77.0, hex(0x5b2fd0)) });
        }
        Icon::Magnifier => {
            ground(&mut a, look, 0x8fd4ff, 0x3f93e8, 0x2b4f78, 0x14263c);
            let grip = a.stroke("M60 60L77 77", 11.0);
            raised(&mut a, &grip, hex(0x34404f));
            let ring = a.circle(45.0, 45.0, 26.0);
            raised(&mut a, &ring, WHITE);
            let glass = a.circle(45.0, 45.0, 19.5);
            a.fill(&glass, if bare { BLACK.alpha(0.45).into() } else { down(25.0, hex(0xd9f1ff), 65.0, hex(0x86c6f5)) });
            let shine = a.stroke("M33 42a13 13 0 0 1 9-9", 4.0);
            a.fill(&shine, WHITE.alpha(0.9));
        }
        Icon::Keyboard => {
            ground(&mut a, look, 0xb7c0cf, 0x7b879b, 0x434a57, 0x20242b);
            let body = a.round(13.0, 30.0, 74.0, 42.0, 8.0);
            raised(&mut a, &body, hex(0xf7f8fa));
            let ink = if bare { BLACK.alpha(0.5) } else { hex(0x6c7789) };
            for (y, x0, n) in [(37.0, 20.0, 6), (47.5, 20.0, 6)] {
                for i in 0..n {
                    let key = a.round(x0 + i as f32 * 10.3, y, 8.2, 8.0, 2.0);
                    a.fill(&key, ink);
                }
            }
            let space = a.round(31.0, 58.0, 38.0, 7.5, 2.0);
            a.fill(&space, ink);
        }
        Icon::Remote => {
            ground(&mut a, look, 0x6fd0c6, 0x1d8f9e, 0x2b646a, 0x122f34);
            let screen = a.round(16.0, 24.0, 68.0, 43.0, 7.0);
            raised(&mut a, &screen, WHITE);
            let pane = a.round(20.5, 28.5, 59.0, 34.0, 3.5);
            a.fill(&pane, if bare { BLACK.alpha(0.45).into() } else { down(28.0, hex(0x2f6f8f), 63.0, hex(0x123a55)) });
            let arrows = a.stroke("M44 38L35 45.500L44 53 M56 38L65 45.500L56 53", 5.0);
            a.fill(&arrows, WHITE);
            let stand = a.path("M43 67h14l2 9H41z").or(&a.round(33.0, 74.0, 34.0, 5.0, 2.5));
            a.fill(&stand, hex(0xe8eef2));
        }
        Icon::Help => {
            ground(&mut a, look, 0xffb35c, 0xf0702b, 0x85502a, 0x3c2413);
            let m = a.stroke("M36 39a14 14 0 1 1 21 12c-5 3-7 5.500-7 11", 8.0).or(&a.circle(50.0, 76.0, 5.2));
            raised(&mut a, &m, WHITE);
        }
    }
    a.pixels()
}

/// The tile's own colour. Left out when the icon is to be etched into glass.
fn ground(a: &mut Art, look: Look, top: u32, bottom: u32, dark_top: u32, dark_bottom: u32) {
    let (t, b) = match look {
        Look::Light => (top, bottom),
        Look::Dark => (dark_top, dark_bottom),
        Look::Bare => return,
    };
    let all = a.path("M-5-5h110v110h-110z");
    a.fill(&all, down(0.0, hex(t), 100.0, hex(b)));
}

/// A shape standing slightly proud of the tile.
fn raised(a: &mut Art, m: &Mask, p: impl Into<Paint>) {
    a.shadow(m, 2.0, 2.4, BLACK.alpha(0.26));
    a.fill(m, p);
}

fn finder(a: &mut Art, look: Look) {
    ground(a, look, 0x5ecbfb, 0x1670ea, 0x1f5ea6, 0x0e2a55);
    // A folder with a face: cheerful, and clearly where files live.
    let back = a.path("M17 31a7 7 0 0 1 7-7h14a7 7 0 0 1 5 2l5 5h28a7 7 0 0 1 7 7v32a7 7 0 0 1-7 7H24a7 7 0 0 1-7-7z");
    a.shadow(&back, 2.5, 3.0, hex(0x0a3d8c).alpha(0.40));
    a.fill(&back, down(24.0, hex(0xd3ecff), 50.0, hex(0xa9d6fb)));
    let front = a.round(17.0, 38.0, 66.0, 40.0, 8.0);
    a.shadow(&front, -1.0, 2.0, hex(0x0a4a9c).alpha(0.30));
    a.fill(&front, down(38.0, hex(0xffffff), 78.0, hex(0xe4f2ff)));
    let ink = if look == Look::Bare { BLACK.alpha(0.6) } else { hex(0x1560cf) };
    let face = a.stroke("M39 49V56.500 M61 49V56.500 M36 64.500q14 9.500 28 0", 4.6);
    a.fill(&face, ink);
}

fn launchpad(a: &mut Art, look: Look) {
    ground(a, look, 0xf7f8fb, 0xcfd4de, 0x3e424c, 0x1f2127);
    const C: [(u32, u32); 9] = [
        (0xff7a6b, 0xe93d4a),
        (0xffc44d, 0xfb9a1f),
        (0x7fdc76, 0x2fb457),
        (0x5cc3fb, 0x1b82ee),
        (0xb18cf8, 0x7646e3),
        (0xff8fb8, 0xea4788),
        (0x6ee0d2, 0x1fae9f),
        (0x8f9bf7, 0x4a59e0),
        (0xffa26a, 0xf0662f),
    ];
    for (i, (t, b)) in C.into_iter().enumerate() {
        let (x, y) = (15.5 + (i % 3) as f32 * 24.7, 15.5 + (i / 3) as f32 * 24.7);
        let m = a.round(x, y, 19.6, 19.6, 5.8);
        a.shadow(&m, 1.1, 1.2, BLACK.alpha(0.28));
        a.fill(&m, down(y, hex(t), y + 19.6, hex(b)));
        a.inner(&m, 0.0, 1.1, 0.8, WHITE.alpha(0.45));
    }
}

/// A gear with rounded teeth, as path data.
fn gear(cx: f32, cy: f32, teeth: usize, inner: f32, outer: f32) -> String {
    let mut s = String::new();
    let n = teeth * 4;
    for i in 0..n {
        // Each tooth: up the flank, across the top, down the flank, along the valley.
        let (r, skew) = match i % 4 {
            0 => (inner, -0.10),
            1 => (outer, 0.14),
            2 => (outer, -0.14),
            _ => (inner, 0.10),
        };
        let t = (i as f32 + 0.5 + skew * 2.0) / n as f32 * std::f32::consts::TAU;
        s += &format!("{}{:.3} {:.3}", if i == 0 { "M" } else { "L" }, cx + r * t.cos(), cy + r * t.sin());
    }
    s + "z"
}

fn settings(a: &mut Art, look: Look) {
    ground(a, look, 0xe9ecf1, 0xb9c0cc, 0x454953, 0x1f2126);
    let (t, b) = if look == Look::Light { (0x737b89, 0x3b414c) } else { (0xf1f3f7, 0xaab1bd) };
    let body = a.path(&gear(50.0, 50.0, 12, 28.5, 35.5)).or(&a.circle(50.0, 50.0, 29.0));
    let ring = body.without(&a.circle(50.0, 50.0, 21.5));
    raised(a, &ring, down(15.0, hex(t), 85.0, hex(b)));
    // Three spokes to a hub, like a real cog.
    let spokes = a
        .stroke("M50 50V29 M50 50L31.800 60.500 M50 50L68.200 60.500", 5.4)
        .or(&a.circle(50.0, 50.0, 9.5))
        .without(&a.circle(50.0, 50.0, 4.2));
    a.fill(&spokes, down(28.0, hex(t), 70.0, hex(b)));
    a.inner(&ring, 0.0, 1.2, 0.8, WHITE.alpha(0.35));
}

/// A picture, and a glass to look at it with.
fn preview(a: &mut Art, look: Look) {
    ground(a, look, 0xcfe9ff, 0x86c1f2, 0x33507a, 0x1b2a45);
    let bare = look == Look::Bare;
    if !bare {
        let sun = a.circle(27.0, 27.0, 8.5);
        a.shadow(&sun, 0.0, 5.0, hex(0xfff3c4).alpha(0.9));
        a.fill(&sun, hex(0xfff6d6));
        let far = a.path("M-5 76L24 46L41 62L66 38L105 74V105H-5z");
        a.fill(&far, down(38.0, hex(0x7fb4c9), 105.0, hex(0x4f8fa8)));
        let near = a.path("M-5 88C18 70 34 72 52 80S88 90 105 76V105H-5z");
        a.fill(&near, down(70.0, hex(0x7cc46a), 105.0, hex(0x3d8f4b)));
    }
    let handle = a.stroke("M69.500 69.500L87 87", 10.5);
    a.shadow(&handle, 1.6, 2.2, BLACK.alpha(0.34));
    a.fill(
        &handle,
        if bare {
            WHITE.into()
        } else {
            Paint::Linear((74.0, 82.0), (82.0, 74.0), vec![(0.0, hex(0x23262e)), (0.5, hex(0x5b6170)), (1.0, hex(0x2c3039))])
        },
    );
    let glass = a.circle(54.0, 54.0, 22.0);
    a.fill(&glass, WHITE.alpha(0.26));
    let ring = a.circle(54.0, 54.0, 25.0).without(&a.circle(54.0, 54.0, 19.5));
    a.shadow(&ring, 1.4, 2.0, BLACK.alpha(0.30));
    a.fill(&ring, if bare { WHITE.into() } else { down(29.0, hex(0xfdfdfe), 79.0, hex(0xb9c0cc)) });
    let shine = a.stroke("M41.500 50A14 14 0 0 1 51 40.500", 3.2);
    a.fill(&shine, WHITE.alpha(0.85));
}

/// Something to play.
fn player(a: &mut Art, look: Look) {
    ground(a, look, 0xfdfdfe, 0xdfe5ee, 0x343842, 0x17191e);
    let bare = look == Look::Bare;
    let ring = a.circle(50.0, 50.0, 34.0).without(&a.circle(50.0, 50.0, 24.5));
    a.shadow(&ring, 1.4, 2.4, hex(0x0b3f9a).alpha(0.30));
    a.fill(&ring, if bare { WHITE.into() } else { down(16.0, hex(0x4cc2ff), 84.0, hex(0x1560e0)) });
    a.inner(&ring, 0.0, 1.4, 1.2, WHITE.alpha(0.45));
    let play = a.path(
        "M43.500 37.600v24.800a2.600 2.600 0 0 0 4 2.200l19.200-12.400a2.600 2.600 0 0 0 0-4.400L47.500 35.400a2.600 2.600 0 0 0-4 2.200z",
    );
    a.shadow(&play, 1.0, 1.6, hex(0x0b3f9a).alpha(0.30));
    a.fill(&play, if bare { WHITE.into() } else { down(35.0, hex(0x3aaeff), 65.0, hex(0x1a66e6)) });
}

fn notes(a: &mut Art, look: Look) {
    ground(a, look, 0xffffff, 0xf0f1f4, 0x3a3c43, 0x1e1f24);
    let bare = look == Look::Bare;
    if !bare {
        let head = a.path("M-5-5h110v32h-110z");
        a.shadow(&head, 1.0, 1.4, BLACK.alpha(0.22));
        a.fill(&head, down(0.0, hex(0xffdb5c), 27.0, hex(0xf8ac1c)));
    }
    let lines = a.stroke("M17 43H83 M17 58H83 M17 73H52", 3.0);
    a.fill(&lines, if look == Look::Light { hex(0xc5cad3) } else { WHITE.alpha(0.5) });
    // A pencil, lying across the page.
    let tip = a.path("M42.500 86L45.800 74.800L53.700 82.700z");
    let wood = a.path("M45.800 74.800L72.600 48L80.500 55.900L53.700 82.700z");
    let end = a.path("M72.600 48L77 43.600a4 4 0 0 1 5.700 0l2.200 2.200a4 4 0 0 1 0 5.700L80.500 55.900z");
    a.shadow(&tip.clone().or(&wood).or(&end), 2.0, 2.0, BLACK.alpha(0.28));
    a.fill(&wood, Paint::Linear((59.0, 61.0), (67.0, 69.0), vec![(0.0, hex(0xff9a4a)), (0.5, hex(0xf77f26)), (1.0, hex(0xdd6413))]));
    a.fill(&end, hex(0xe8505b));
    a.fill(&tip, hex(0xf6d9b0));
    let lead = a.path("M42.500 86L43.800 81.600L46.900 84.700z");
    a.fill(&lead, hex(0x33363d));
}

fn calculator(a: &mut Art, look: Look) {
    ground(a, look, 0x4a4d56, 0x1d1e23, 0x3b3e46, 0x141518);
    let bare = look == Look::Bare;
    let screen = a.round(16.0, 15.0, 68.0, 19.0, 5.0);
    a.fill(&screen, if bare { WHITE.alpha(0.6).into() } else { down(15.0, hex(0xdfe7e2), 34.0, hex(0xb9c8bf)) });
    a.inner(&screen, 0.0, 1.6, 1.4, BLACK.alpha(0.35));
    let one = a.stroke("M72 20L75.500 19V30", 2.4);
    a.fill(&one, hex(0x2a3330));
    for r in 0..3 {
        for c in 0..4 {
            let (x, y) = (24.0 + c as f32 * 17.35, 47.5 + r as f32 * 16.2);
            let m = a.circle(x, y, 6.6);
            let p = if c == 3 {
                down(y - 7.0, hex(0xffb347), y + 7.0, hex(0xf7861c))
            } else {
                down(y - 7.0, hex(0xa3a8b3), y + 7.0, hex(0x777d8a))
            };
            a.shadow(&m, 1.0, 1.0, BLACK.alpha(0.4));
            a.fill(&m, if bare { WHITE.into() } else { p });
        }
    }
}

fn activity(a: &mut Art, look: Look) {
    ground(a, look, 0x3b3f48, 0x17181c, 0x31343c, 0x111215);
    let bare = look == Look::Bare;
    let screen = a.round(9.0, 9.0, 82.0, 82.0, 16.0);
    if !bare {
        a.fill(&screen, down(9.0, hex(0x10231c), 91.0, hex(0x07110d)));
        let grid = a.stroke("M9 29.500H91 M9 50H91 M9 70.500H91 M29.500 9V91 M50 9V91 M70.500 9V91", 0.9).and(&screen);
        a.fill(&grid, hex(0x3fdc8a).alpha(0.20));
    }
    let pulse = a.stroke("M9 55H27L34 41L44 73L55 24L64 60L69 50H91", 4.4).and(&screen);
    if !bare {
        a.shadow(&pulse, 0.0, 3.2, hex(0x35f08f).alpha(0.75));
    }
    a.fill(&pulse, down(24.0, hex(0x9dffc8), 73.0, hex(0x2fe086)));
}

fn paint(a: &mut Art, look: Look) {
    ground(a, look, 0xfdfdfe, 0xe2e6ed, 0x3a3d45, 0x1b1d21);
    let board =
        a.path("M48 18c20 0 35 12 35 28 0 11-8 17-18 17h-6c-5 0-7 3-5.500 7 2 5-.500 10-7.500 10C29 80 15 67 15 49 15 31 29 18 48 18z");
    raised(a, &board, down(18.0, hex(0xf3d3a2), 80.0, hex(0xd39a58)));
    a.inner(&board, 0.0, 1.6, 1.0, WHITE.alpha(0.5));
    for (x, y, c) in
        [(31.0, 44.0, 0xef4b4b), (39.0, 30.5, 0xffb930), (55.0, 28.5, 0x46c069), (68.0, 39.0, 0x2f8df5), (33.0, 60.5, 0x9157e8)]
    {
        let m = a.circle(x, y, 6.3);
        a.shadow(&m, 0.8, 1.0, BLACK.alpha(0.3));
        a.fill(&m, hex(c));
        a.inner(&m, 0.0, 1.4, 1.2, WHITE.alpha(0.5));
    }
    let stick = a.stroke("M62 73L83 52", 5.0);
    let hair = a.path("M58 72c3-1 7 2 6 6-1 5-7 8-14 6 4-2 3-10 8-12z");
    a.shadow(&stick.clone().or(&hair), 1.8, 1.8, BLACK.alpha(0.28));
    a.fill(&stick, hex(0x3a5a86));
    a.fill(&hair, down(72.0, hex(0xff8a4c), 86.0, hex(0xe0552a)));
}

fn photos(a: &mut Art, look: Look) {
    ground(a, look, 0x4fa8f5, 0xffd9a8, 0x23346b, 0xa8577a);
    let sun = a.circle(68.0, 34.0, 11.5);
    if look != Look::Bare {
        a.shadow(&sun, 0.0, 7.0, hex(0xfff0b0).alpha(0.8));
    }
    a.fill(&sun, hex(0xfff6d2));
    let far = a.path("M-5 72L22 44a5 5 0 0 1 7 0L47 62L60 50a5 5 0 0 1 7 0L105 84V105H-5z");
    a.fill(&far, down(42.0, hex(0x7e9bdc), 90.0, hex(0x5a6fc0)));
    let near = a.path("M-5 88C14 70 30 68 46 76S82 90 105 72V105H-5z");
    a.fill(&near, down(68.0, hex(0x3f9a6c), 100.0, hex(0x1f6a52)));
}

fn camera(a: &mut Art, look: Look) {
    ground(a, look, 0xd9dde4, 0x98a1af, 0x42464f, 0x1c1e22);
    let bare = look == Look::Bare;
    let body = a.round(12.0, 29.0, 76.0, 48.0, 10.0).or(&a.path("M36 30L41 22a4 4 0 0 1 3.500-2h11a4 4 0 0 1 3.500 2L64 30z"));
    raised(a, &body, if bare { WHITE.into() } else { down(20.0, hex(0x565c67), 77.0, hex(0x25282e)) });
    for (r, t, b) in [(18.5, 0xf2f4f7, 0xaab1bc), (15.5, 0x1a1c21, 0x0b0c0e), (11.0, 0x3f5fa8, 0x1a1440)] {
        let m = a.circle(50.0, 53.0, r);
        a.fill(&m, if bare && r < 16.0 { BLACK.alpha(0.4).into() } else { down(53.0 - r, hex(t), 53.0 + r, hex(b)) });
    }
    let shine = a.circle(45.5, 48.5, 3.4);
    a.fill(&shine, WHITE.alpha(0.85));
    let lamp = a.round(70.0, 36.0, 10.0, 5.6, 2.8);
    a.fill(&lamp, hex(0xffd86b));
}

fn clock(a: &mut Art, look: Look) {
    ground(a, look, 0x35373e, 0x101114, 0x2c2e34, 0x0c0d0f);
    let bare = look == Look::Bare;
    let face = a.circle(50.0, 50.0, 38.0);
    a.fill(&face, if bare { WHITE.into() } else { down(12.0, hex(0xffffff), 88.0, hex(0xe7eaef)) });
    for i in 0..12 {
        let t = i as f32 / 12.0 * std::f32::consts::TAU;
        let (s, c) = t.sin_cos();
        let r0 = if i % 3 == 0 { 28.5 } else { 31.0 };
        let m = a.stroke(
            &format!("M{:.2} {:.2}L{:.2} {:.2}", 50.0 + s * r0, 50.0 - c * r0, 50.0 + s * 33.5, 50.0 - c * 33.5),
            if i % 3 == 0 { 3.0 } else { 2.0 },
        );
        a.fill(&m, hex(0x22242a));
    }
    let hands = a.stroke("M50 50L35 36.500", 4.6).or(&a.stroke("M50 50L66 24.500", 3.6));
    a.fill(&hands, hex(0x16171b));
    let sec = a.stroke("M46 42L58.500 74", 1.9);
    a.fill(&sec, hex(0xff8a1f));
    let pin = a.circle(50.0, 50.0, 3.0);
    a.fill(&pin, hex(0xff8a1f));
}

fn cloud(a: &mut Art, x: f32, y: f32, k: f32) {
    let m = a
        .circle(x + 15.0 * k, y + 21.0 * k, 12.5 * k)
        .or(&a.circle(x + 31.0 * k, y + 15.0 * k, 16.0 * k))
        .or(&a.circle(x + 48.0 * k, y + 22.0 * k, 11.5 * k))
        .or(&a.round(x + 3.0 * k, y + 17.0 * k, 56.5 * k, 16.5 * k, 8.2 * k));
    a.shadow(&m, 2.4, 3.0, hex(0x0b3a7a).alpha(0.30));
    a.fill(&m, down(y, WHITE, y + 34.0 * k, hex(0xdcecfb)));
}

fn calendar(a: &mut Art, look: Look) {
    ground(a, look, 0xffffff, 0xeff1f5, 0x35373e, 0x1b1c21);
    if look != Look::Bare {
        let head = a.path("M-5-5h110v33h-110z");
        a.fill(&head, down(0.0, hex(0xff6a5e), 28.0, hex(0xe63a40)));
    }
    let bar = a.round(30.0, 11.5, 40.0, 6.0, 3.0);
    a.fill(&bar, WHITE.alpha(0.95));
    for r in 0..3 {
        for c in 0..5 {
            let (x, y) = (19.0 + c as f32 * 15.5, 43.0 + r as f32 * 17.5);
            let today = (r, c) == (1, 3);
            let m = a.circle(x, y, if today { 7.0 } else { 4.0 });
            let ink = if look == Look::Light { hex(0xb4bac5) } else { WHITE.alpha(0.55) };
            a.fill(&m, if today { hex(0xee4649) } else { ink });
        }
    }
}

fn maps(a: &mut Art, look: Look) {
    if look != Look::Bare {
        ground(a, look, 0xd7ecc2, 0xb6dba0, 0x34503a, 0x1b2d21);
        let water = a.path("M105-5V34C86 40 78 30 62 22S40 6 38-5z");
        a.fill(&water, if look == Look::Dark { hex(0x2b5a86) } else { hex(0x8fd0f7) });
        let park = a.path("M-5 62C14 56 26 66 34 80S40 98 40 105H-5z");
        a.fill(&park, if look == Look::Dark { hex(0x2f6a45) } else { hex(0x8ccf7a) });
    }
    let road = a.stroke("M-4 40C22 44 40 52 58 66S88 88 104 90", 12.0);
    a.fill(&road, WHITE);
    let lane = a.stroke("M-4 40C22 44 40 52 58 66S88 88 104 90", 7.6);
    a.fill(&lane, hex(0xffc94a));
    let side = a.stroke("M22 105C28 84 44 60 74 44L105 32", 7.0);
    a.fill(&side, WHITE);
    let pin = a.path("M50 70C40 56 32 48 32 37a18 18 0 0 1 36 0C68 48 60 56 50 70z");
    a.shadow(&pin, 3.0, 3.0, BLACK.alpha(0.35));
    a.fill(&pin, down(19.0, hex(0xff6f61), 70.0, hex(0xdd2f3d)));
    let eye = a.circle(50.0, 37.0, 7.2);
    a.fill(&eye, WHITE);
}

// ---- The orange ------------------------------------------------------------------------------

/// A whole orange with its leaf, centred on (x, y) with radius `r`.
pub fn fruit(a: &mut Art, x: f32, y: f32, r: f32) {
    let at = |u: f32, v: f32| (x + u * r, y + v * r);
    let body = a.circle(x, y, r);
    a.shadow(&body, r * 0.10, r * 0.10, hex(0x7a3300).alpha(0.30));
    a.fill(
        &body,
        Paint::Radial(
            at(-0.30, -0.34),
            r * 1.42,
            vec![(0.0, hex(0xffc24a)), (0.42, hex(0xff9d1e)), (0.80, hex(0xf57c0a)), (1.0, hex(0xdb5f05))],
        ),
    );
    // Light bouncing back from below, as on any round fruit.
    a.inner(&body, 0.0, -r * 0.10, r * 0.12, hex(0xffb95a).alpha(0.40));
    for (u, v) in [(0.10, 0.28), (0.38, 0.12), (-0.18, 0.55), (0.28, 0.60), (-0.46, 0.20), (0.62, 0.38), (0.02, -0.06), (-0.10, 0.22)] {
        let p = at(u, v);
        let m = a.circle(p.0, p.1, r * 0.042);
        a.fill(&m, hex(0xc95a00).alpha(0.38));
    }
    let g = at(-0.40, -0.44);
    let shine = a.ellipse(g.0, g.1, r * 0.24, r * 0.15);
    a.shadow(&shine, 0.0, r * 0.07, WHITE.alpha(0.75));
    // The little green star where the stalk was.
    let (sx, sy) = at(0.02, -0.80);
    let star = a.ellipse(sx, sy, r * 0.17, r * 0.085);
    a.fill(&star, hex(0x4c7a1e));
    let s = |u: f32, v: f32| format!("{:.3} {:.3}", x + u * r, y + v * r);
    let stalk = a.stroke(&format!("M{}Q{} {}", s(0.02, -0.80), s(0.02, -0.98), s(0.10, -1.10)), r * 0.10);
    a.fill(&stalk, hex(0x6d5220));
    let leaf = a.path(&format!(
        "M{}C{} {} {}C{} {} {}z",
        s(0.05, -0.92),
        s(0.14, -1.42),
        s(0.62, -1.52),
        s(1.00, -1.34),
        s(0.90, -0.96),
        s(0.50, -0.70),
        s(0.05, -0.92)
    ));
    a.shadow(&leaf, r * 0.06, r * 0.07, hex(0x6b2c00).alpha(0.30));
    a.fill(&leaf, Paint::Linear(at(0.35, -1.42), at(0.60, -0.84), vec![(0.0, hex(0x9be04e)), (1.0, hex(0x3d9a2b))]));
    let rib = a.stroke(&format!("M{}Q{} {}", s(0.10, -0.94), s(0.45, -1.16), s(0.86, -1.28)), r * 0.045);
    a.fill(&rib, hex(0x2c7a22).alpha(0.65));
}

/// The orange alone on a transparent square.
pub fn orange(size: u32) -> Pixels {
    let mut a = Art::new(size, 0);
    // Leaf and fruit together fill the square.
    fruit(&mut a, 46.0, 60.5, 38.5);
    a.pixels()
}

// ---- Things that stand free of a tile ---------------------------------------------------------

/// The bin, with `margin` pixels to spare around it.
pub fn bin(size: u32, margin: u32, full: bool) -> Pixels {
    let mut a = Art::new(size, margin);
    let body = a.path("M21 21L27.500 87a8 6 0 0 0 7.500 6h30a8 6 0 0 0 7.500-6L79 21z");
    a.shadow(&body, 2.5, 3.0, BLACK.alpha(0.32));
    let inside = a.ellipse(50.0, 20.5, 29.5, 8.0);
    a.fill(
        &body,
        Paint::Linear(
            (21.0, 50.0),
            (79.0, 50.0),
            vec![
                (0.0, hex(0xaeb6c3).alpha(0.94)),
                (0.18, hex(0xf3f5f9).alpha(0.92)),
                (0.50, hex(0xdde2ea).alpha(0.90)),
                (0.82, hex(0xf0f3f7).alpha(0.92)),
                (1.0, hex(0xa4adbb).alpha(0.94)),
            ],
        ),
    );
    // A woven basket: bands and staves, seen through frosted glass.
    for i in 0..9 {
        let t = (i as f32 + 0.5) / 9.0 * 2.0 - 1.0;
        // Staves crowd together towards the sides, as they would around a cylinder.
        let u = (t * std::f32::consts::FRAC_PI_2).sin();
        let m = a.stroke(&format!("M{:.2} 30L{:.2} 88", 50.0 + u * 27.5, 50.0 + u * 21.5), 1.5).and(&body);
        a.fill(&m, hex(0x7c8698).alpha(0.42));
    }
    for (y, rx) in [(42.0, 26.6), (58.0, 25.0), (74.0, 23.4)] {
        let m = a.stroke(&format!("M{:.2} {y}Q50 {:.2} {:.2} {y}", 50.0 - rx, y + 9.0, 50.0 + rx), 1.4).and(&body);
        a.fill(&m, hex(0x7c8698).alpha(0.40));
    }
    a.fill(&inside, down(12.0, hex(0x5f6878), 29.0, hex(0x99a2b1)));
    let rim = a.ellipse(50.0, 20.5, 31.0, 9.2).without(&a.ellipse(50.0, 20.5, 28.0, 7.0));
    a.fill(&rim, hex(0xe6eaf0));
    if full {
        let lid = a.path("M-5-5h110V20.500H79.500a29.500 8 0 0 1-59 0H-5z");
        a.clip(Some(lid));
        for (d, c) in [
            ("M27 24L31 9L43 5L52 13L48 27z", 0xe9edf3),
            ("M44 26L47 7L60 3L67 12L62 28z", 0xffffff),
            ("M57 26L61 11L70 9L75 20L70 28z", 0xdfe4ec),
            ("M36 28L40 15L50 12L58 20L55 30z", 0xf7f9fb),
        ] {
            let m = a.path(d);
            a.shadow(&m, 0.8, 1.4, BLACK.alpha(0.30));
            a.fill(&m, hex(c));
        }
        let creases = a.stroke("M33 12L40 18L38 25 M52 8L55 17L51 24 M64 13L66 21 M44 17L50 20L49 27", 0.9);
        a.fill(&creases, hex(0x8d97a7).alpha(0.7));
        a.clip(None);
    }
    let front = a.path("M-5 20.500h110V105H-5z");
    a.fill(&rim.and(&front), down(20.0, hex(0xffffff), 30.0, hex(0xc3cad5)));
    a.pixels()
}

/// Press a symbol into a surface, centred on (x, y) and `w` units wide.
fn emboss(a: &mut Art, s: Sym, x: f32, y: f32, w: f32, ink: Color, lip: Color) {
    let (line, fill) = s.paths();
    let m = a.grid(x - w * 0.5, y - w * 0.5, w / 24.0, |a| a.stroke(line, Sym::WIDTH * 1.15).or(&a.path(fill)));
    a.shadow(&m, 0.9, 0.3, lip);
    a.fill(&m, ink);
}

/// A folder, with a symbol on the front for the special ones.
pub fn folder(size: u32, mark: Option<Sym>) -> Pixels {
    let mut a = Art::new(size, 0);
    let back = a.path("M7 24.500a7.500 7.500 0 0 1 7.500-7.500h20.500a8 8 0 0 1 5.700 2.400l4.300 4.400a4 4 0 0 0 2.900 1.200H85.500a7.500 7.500 0 0 1 7.500 7.500V76a7.500 7.500 0 0 1-7.500 7.500h-71A7.500 7.500 0 0 1 7 76z");
    a.shadow(&back, 2.2, 2.4, BLACK.alpha(0.28));
    a.fill(&back, down(17.0, hex(0x4fb0f2), 50.0, hex(0x2c86dc)));
    a.inner(&back, 0.0, 1.0, 0.7, WHITE.alpha(0.40));
    let front = a.round(7.0, 32.5, 86.0, 51.0, 7.5);
    a.shadow(&front, -1.0, 1.4, hex(0x0b4d93).alpha(0.38));
    a.fill(&front, down(32.0, hex(0x93d7fd), 84.0, hex(0x4bacf4)));
    a.inner(&front, 0.0, 1.0, 0.7, WHITE.alpha(0.75));
    a.inner(&front, 0.0, -1.2, 1.2, hex(0x1f77cf).alpha(0.45));
    if let Some(s) = mark {
        emboss(&mut a, s, 50.0, 58.5, 33.0, hex(0x2377c8).alpha(0.80), WHITE.alpha(0.45));
    }
    a.pixels()
}

/// A sheet of paper with a turned-down corner. `badge` is the icon of the app that opens it.
pub fn document(size: u32, badge: Option<&Pixels>) -> Pixels {
    let mut a = Art::new(size, 0);
    let page = a.path("M21 5.500H59.500L82 28V88.500a6 6 0 0 1-6 6H21a6 6 0 0 1-6-6V11.500a6 6 0 0 1 6-6z");
    a.shadow(&page, 1.6, 2.2, BLACK.alpha(0.30));
    a.fill(&page, down(5.0, hex(0xffffff), 95.0, hex(0xeef0f4)));
    a.inner(&page, 0.0, 0.0, 0.5, hex(0x9aa3b2).alpha(0.55));
    let fold = a.path("M59.500 5.500L82 28H65.500a6 6 0 0 1-6-6z");
    a.shadow(&fold, 1.4, 1.8, BLACK.alpha(0.22));
    a.fill(&fold, Paint::Linear((61.0, 27.0), (72.0, 16.0), vec![(0.0, hex(0xffffff)), (1.0, hex(0xd6dbe3))]));
    a.inner(&fold, 0.0, 0.0, 0.4, hex(0x9aa3b2).alpha(0.55));
    match badge {
        Some(b) => a.picture(b, 27.0, 36.0, 43.0),
        None => {
            let m = a.stroke("M27 42H70 M27 53H70 M27 64H70 M27 75H53", 2.6);
            a.fill(&m, hex(0xc3c9d3));
        }
    }
    a.pixels()
}

/// A sheet of paper closed with a zip.
pub fn archive(size: u32) -> Pixels {
    let plain = document(size, None);
    let mut a = Art::new(size, 0);
    a.picture(&plain, 0.0, 0.0, 100.0);
    let blank = a.path("M21 32H76V88H21z");
    a.fill(&blank, down(5.0, hex(0xffffff), 95.0, hex(0xeef0f4)));
    for i in 0..9 {
        let y = 10.0 + i as f32 * 5.4;
        let m = a.round(if i % 2 == 0 { 41.5 } else { 48.5 }, y, 7.0, 3.6, 1.2);
        a.fill(&m, hex(0x8f99a9));
    }
    let pull = a.round(41.0, 60.0, 15.0, 21.0, 4.5);
    a.shadow(&pull, 1.2, 1.4, BLACK.alpha(0.3));
    a.fill(&pull, down(60.0, hex(0xaab3c1), 81.0, hex(0x7d889a)));
    let eye = a.round(45.0, 69.0, 7.0, 8.0, 2.5);
    a.fill(&eye, hex(0xf0f2f6));
    a.pixels()
}

/// A picture with a thin white border, keeping its own shape.
pub fn photo(size: u32, p: &Pixels) -> Pixels {
    let mut a = Art::new(size, 0);
    let k = 86.0 / p.w.max(p.h).max(1) as f32;
    let (w, h) = (p.w as f32 * k, p.h as f32 * k);
    // Set low rather than in the middle, so a row of pictures stands on one line.
    let (x, y) = (50.0 - w * 0.5, (93.0 - h).min(50.0 - h * 0.5 + 12.0).max(4.0));
    let r = 3.0f32.min(w.min(h) * 0.2);
    let frame = a.round(x - 1.8, y - 1.8, w + 3.6, h + 3.6, r + 1.6);
    a.shadow(&frame, 1.4, 1.8, BLACK.alpha(0.34));
    a.fill(&frame, WHITE);
    let hole = a.round(x, y, w, h, r);
    a.clip(Some(hole));
    a.picture(p, x, y, w);
    a.clip(None);
    a.pixels()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Disk {
    Fixed,
    Removable,
    Network,
    Optical,
}

pub fn drive(size: u32, kind: Disk) -> Pixels {
    let mut a = Art::new(size, 0);
    if kind == Disk::Optical {
        let disc = a.circle(50.0, 50.0, 41.0).without(&a.circle(50.0, 50.0, 6.5));
        a.shadow(&disc, 2.0, 2.4, BLACK.alpha(0.30));
        let sweep = vec![(0.0, hex(0xe9edf4)), (0.3, hex(0xbfd9f4)), (0.5, hex(0xf6e9f6)), (0.7, hex(0xcfe9dc)), (1.0, hex(0xd4d9e2))];
        a.fill(&disc, Paint::Linear((18.0, 18.0), (82.0, 82.0), sweep));
        let hub = a.circle(50.0, 50.0, 15.0).without(&a.circle(50.0, 50.0, 6.5));
        a.fill(&hub, WHITE.alpha(0.65));
        return a.pixels();
    }
    let (top, side, lip) = match kind {
        Disk::Removable => ((0xffd27a, 0xf3a53a), (0xe08a22, 0xb96812), 0xfff0cf),
        Disk::Network => ((0x9fd3fb, 0x5ea9ee), (0x3c86d2, 0x2763a6), 0xe2f3ff),
        _ => ((0xf7f9fb, 0xcfd5de), (0xaab2bf, 0x838d9c), 0xffffff),
    };
    // The case seen from a little above: a lid, and a front edge with its light.
    let body =
        a.path("M22.500 20H77.500a7 7 0 0 1 6.700 5L93 56.500V73a7 7 0 0 1-7 7H14a7 7 0 0 1-7-7V56.500L15.800 25a7 7 0 0 1 6.700-5z");
    a.shadow(&body, 2.4, 2.8, BLACK.alpha(0.32));
    a.fill(&body, down(56.0, hex(side.0), 80.0, hex(side.1)));
    let lid = a
        .path("M22.500 20H77.500a7 7 0 0 1 6.700 5L92.300 54a6 6 0 0 1-5.800 7.500H13.500A6 6 0 0 1 7.700 54L15.800 25a7 7 0 0 1 6.700-5z");
    a.fill(&lid, down(20.0, hex(top.0), 61.0, hex(top.1)));
    a.inner(&lid, 0.0, -1.1, 0.7, hex(lip).alpha(0.85));
    a.inner(&lid, 0.0, 0.9, 0.6, WHITE.alpha(0.7));
    match kind {
        Disk::Network => emboss(&mut a, Sym::Globe, 50.0, 40.0, 30.0, WHITE.alpha(0.95), BLACK.alpha(0.18)),
        Disk::Removable => emboss(&mut a, Sym::Bolt, 50.0, 40.0, 26.0, WHITE.alpha(0.92), BLACK.alpha(0.18)),
        _ => {
            let plate = a.round(31.0, 31.0, 38.0, 19.0, 4.0);
            a.fill(&plate, hex(0x98a2b1).alpha(0.22));
        }
    }
    let lamp = a.circle(82.0, 71.0, 2.6);
    a.shadow(&lamp, 0.0, 1.8, hex(0x7dff9c).alpha(0.9));
    a.fill(&lamp, hex(0x4be372));
    a.pixels()
}

/// This computer, as a desktop display.
pub fn computer(size: u32) -> Pixels {
    let mut a = Art::new(size, 0);
    let stand = a.path("M41 68H59L62.500 84H37.500z").or(&a.round(29.0, 82.0, 42.0, 5.5, 2.7));
    a.shadow(&stand, 1.6, 2.0, BLACK.alpha(0.30));
    a.fill(&stand, down(68.0, hex(0xaab2be), 88.0, hex(0xe3e7ed)));
    let case = a.round(6.0, 12.0, 88.0, 58.0, 6.5);
    a.shadow(&case, 2.0, 2.4, BLACK.alpha(0.30));
    a.fill(&case, down(12.0, hex(0xf7f9fb), 70.0, hex(0xc9cfd8)));
    let screen = a.round(9.5, 15.5, 81.0, 48.0, 3.5);
    a.fill(&screen, Paint::Linear((10.0, 16.0), (90.0, 64.0), vec![(0.0, hex(0xffc27a)), (0.45, hex(0xf27a9b)), (1.0, hex(0x5b6ff0))]));
    let bar = a.round(36.0, 56.5, 28.0, 4.6, 2.2);
    a.fill(&bar, WHITE.alpha(0.65));
    a.inner(&screen, 0.0, 0.0, 0.6, BLACK.alpha(0.5));
    a.pixels()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_windows_own_tools_are_redrawn() {
        let get = |k: &str| drawn(k, IconStyle::Tiles);
        assert_eq!(get(r"exe:c:\windows\explorer.exe"), Some(Drawn::App(Icon::Finder)));
        assert_eq!(get(r"exe:c:\windows\system32\notepad.exe"), Some(Drawn::App(Icon::Notes)));
        assert_eq!(get(r"id:{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}\cmd.exe"), Some(Drawn::App(Icon::Terminal)));
        assert_eq!(get("id:microsoft.windowsterminalpreview_8wekyb3d8bbwe!app"), Some(Drawn::App(Icon::Terminal)));
        assert_eq!(
            get("id:windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"),
            Some(Drawn::App(Icon::Settings))
        );
        assert_eq!(get(r"exe:d:\tools\notepad.exe"), None, "somebody else's program of the same name");
        assert_eq!(get(r"exe:c:\program files\google\chrome\application\chrome.exe"), None);
        assert_eq!(get(r"exe:c:\windows\system32\mmc.exe"), None);
        assert_eq!(drawn(r"exe:c:\windows\explorer.exe", IconStyle::Original), None, "original icons were asked for");
        assert!(drawn(TRASH_FULL, IconStyle::Original).is_some());
    }

    #[test]
    fn nicknames() {
        assert_eq!(nickname(r"exe:c:\windows\explorer.exe"), Some("Finder"));
        assert_eq!(nickname(LIBRARY), Some("Launchpad"));
        assert_eq!(nickname(r"exe:c:\windows\system32\notepad.exe"), None, "people look for Notepad by its name");
    }

    #[test]
    fn artwork_fills_its_tile_and_keeps_to_its_size() {
        for i in Icon::ALL {
            for look in [Look::Light, Look::Dark, Look::Bare] {
                let p = app(i, 40, look);
                assert_eq!((p.w, p.h), (40, 40));
                let solid = p.at(20, 1)[3] == 255 && p.at(1, 20)[3] == 255 && p.at(38, 20)[3] == 255;
                assert_eq!(solid, look != Look::Bare, "{i:?} {look:?}");
                assert!(p.has_alpha(), "{i:?} {look:?} is empty");
            }
        }
        for d in [Drawn::App(Icon::Finder), Drawn::Bin { full: true }] {
            assert_eq!(finished(d, 50, IconStyle::Tiles, false).w, tile::canvas_size(50));
        }
    }
}
