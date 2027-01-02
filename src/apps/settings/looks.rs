//! Appearance, menu bar, dock, displays, wallpaper, screen saver, lock screen, search and notifications.

use super::model::*;
use super::rows::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::arrange;
use crate::settings::*;
use crate::sys::pc::displays::{Display, Mode, Share};
use crate::sys::pc::*;
use crate::sys::{dialogs, reg, services, status, wall};
use crate::ui::form::*;
use crate::ui::kit::*;
use crate::ui::menu::on_accent;

// ---- Appearance --------------------------------------------------------------------------------

const ACCENTS: [u32; 8] = [0x3b82f6, 0x7c5cf0, 0xd1559b, 0xe5535f, 0xee8a3a, 0xe2b230, 0x35a96b, 0x7b8494];

fn accents(m: &Model) -> R {
    let cur = m.cfg.accent;
    row(
        "",
        "",
        own(50.0, move |ui, r, m| {
            let th = ui.th;
            ui.text("Accent color", rect(r.x + 16.0, r.y, 200.0, r.h), Style::new(13.0).medium(), th.ink);
            for n in 0..=ACCENTS.len() {
                let x = r.right() - 27.0 - (ACCENTS.len() - n) as f32 * 27.0;
                let c = if n == 0 { status::system_accent().unwrap_or(ACCENTS[0]) } else { ACCENTS[n - 1] };
                let on = if n == 0 { cur.is_none() } else { cur == Some(c) };
                let t = ui.touch(nth("accent", n), Rect::from_center(x, r.cy(), 26.0, 26.0), if n == 0 { "As in Windows" } else { "" });
                if on {
                    ui.c.circle(x, r.cy(), 12.5, th.ink.alpha(0.30));
                    ui.c.circle(x, r.cy(), 11.0, th.card);
                }
                ui.c.circle(x, r.cy(), if on { 9.0 } else { 9.5 }, hex(c));
                if n == 0 {
                    // "A" for automatic: follow Windows.
                    ui.text("A", Rect::from_center(x, r.cy(), 20.0, 20.0), Style::new(10.0).semi().center(), on_accent(hex(c)));
                }
                if t.clicked {
                    m.edit(|s| s.accent = (n > 0).then(|| ACCENTS[n - 1]));
                    ui.again();
                }
            }
        }),
    )
}

/// Two small desktops, one by day and one by night.
fn day_and_night(m: &Model) -> R {
    let _ = m;
    row(
        "",
        "",
        own(126.0, move |ui, r, m| {
            let now = status::system_dark();
            ui.text("Windows and apps", rect(r.x + 16.0, r.y + 14.0, 200.0, 20.0), Style::new(13.0).medium(), ui.th.ink);
            for (i, name) in ["Light", "Dark"].into_iter().enumerate() {
                let q = rect(r.right() - 236.0 + i as f32 * 114.0, r.y + 14.0, 106.0, 68.0);
                let t = ui.touch(nth("look", i), rect(q.x, q.y, q.w, 98.0), name);
                let (on, dark) = ((i == 1) == now, i == 1);
                if on {
                    ui.c.fill_round(q.inset(-3.5, -3.5), 13.0, ui.th.accent);
                }
                ui.c.fill_round(q, 10.0, if dark { hex(0x1d2c52) } else { hex(0x9cc9f5) });
                let w = rect(q.x + 22.0, q.y + 15.0, 66.0, 42.0);
                ui.c.fill_round(w, 6.0, if dark { hex(0x2a2c33) } else { Color::WHITE });
                for (k, c) in [0xff5f57u32, 0xfebc2e, 0x28c840].into_iter().enumerate() {
                    ui.c.circle(w.x + 7.0 + k as f32 * 6.5, w.y + 7.0, 2.2, hex(c));
                }
                let line = if dark { Color::WHITE } else { Color::BLACK }.alpha(0.20);
                ui.c.fill_round(rect(w.x + 7.0, w.y + 17.0, 44.0, 3.5), 1.7, line);
                ui.c.fill_round(rect(w.x + 7.0, w.y + 25.0, 30.0, 3.5), 1.7, line);
                ui.c.fill_round(rect(q.x + 30.0, q.bottom() - 8.0, 46.0, 5.0), 2.5, Color::WHITE.alpha(0.5));
                let st = if on { Style::new(12.0).semi().center() } else { Style::new(12.0).center() };
                ui.text(name, rect(q.x, q.bottom() + 7.0, q.w, 18.0), st, ui.th.ink);
                if t.clicked && !on {
                    m.act("", move || status::set_system_dark(dark));
                    m.stale = Some(crate::sys::win::now() + 0.2);
                }
            }
        }),
    )
}

pub fn appearance(m: &Model) -> Vec<G> {
    let s = &m.cfg;
    vec![
        group(
            "",
            vec![
                day_and_night(m),
                row(
                    "Dock, menu bar and panels",
                    "",
                    segment(&["Match", "Light", "Dark"], s.appearance as usize, |m, i| {
                        m.edit(|s| s.appearance = [Appearance::Auto, Appearance::Light, Appearance::Dark][i])
                    }),
                ),
                accents(m),
                row(
                    "Typeface",
                    "",
                    segment(&["Inter", "Segoe"], s.font as usize, |m, i| m.edit(|s| s.font = [FontChoice::Inter, FontChoice::System][i])),
                ),
            ],
        ),
        group(
            "Liquid glass",
            vec![
                row(
                    "Clarity",
                    "Applies to every glass surface at once.",
                    slider(s.glass.tint, ("Clear", "Tinted"), |m, v| m.edit(|s| s.glass.tint = v)),
                ),
                row(
                    "Refraction",
                    "How strongly edges bend what is behind them.",
                    slider(s.glass.refraction, ("None", "Strong"), |m, v| m.edit(|s| s.glass.refraction = v)),
                ),
                row(
                    "Live glass",
                    "Shows what is behind it as it is right now: other windows, moving wallpapers and widgets.",
                    toggle(s.glass.live == LiveGlass::Auto, |m, v| {
                        m.edit(|s| s.glass.live = if v { LiveGlass::Auto } else { LiveGlass::Off })
                    }),
                ),
                row("Reduce motion", "Panels appear at once instead of flowing into place.", set(m, |s| &mut s.glass.reduce_motion)),
            ],
        ),
        group("", vec![row("Colors and themes of Windows", "", windows("", "ms-settings:themes"))]),
    ]
}

// ---- Menu bar ----------------------------------------------------------------------------------

pub fn menubar(m: &Model) -> Vec<G> {
    vec![
        group(
            "",
            vec![
                row("Show the menu bar", "", set(m, |s| &mut s.bar.enabled)),
                row("On every display", "", set(m, |s| &mut s.bar.all_monitors)),
                row("Glass background", "Otherwise the bar is clear and shows the wallpaper.", set(m, |s| &mut s.bar.background)),
                row("App menus", "Menus for whichever app you are using.", set(m, |s| &mut s.bar.app_menus)),
                row("Tray icons", "Show notification-area icons in the bar.", set(m, |s| &mut s.bar.tray_icons)),
            ],
        ),
        group(
            "Clock and battery",
            vec![
                row("Date", "", set(m, |s| &mut s.bar.date)),
                row("Seconds", "Redraws the bar once a second.", set(m, |s| &mut s.bar.seconds)),
                row("Battery percentage", "", set(m, |s| &mut s.bar.battery_percent)),
                row("Date, time and time zone", "", go("", "time")),
            ],
        ),
    ]
}

// ---- Desktop and dock --------------------------------------------------------------------------

pub fn desktop(m: &Model) -> Vec<G> {
    let s = &m.cfg;
    let span = |v: f32, lo: f32, hi: f32| clamp01((v - lo) / (hi - lo));
    let mut dock = vec![
        row(
            "Size",
            "",
            slider(span(s.dock.icon_size, 32.0, 84.0), ("Small", "Large"), |m, v| {
                m.edit(|s| s.dock.icon_size = lerp(32.0, 84.0, v).round())
            }),
        ),
        row("Magnify on hover", "", set(m, |s| &mut s.dock.magnify)),
    ];
    if s.dock.magnify {
        dock.push(row(
            "Magnification",
            "",
            slider(span(s.dock.magnification, 1.1, 2.0), ("Less", "More"), |m, v| m.edit(|s| s.dock.magnification = lerp(1.1, 2.0, v))),
        ));
    }
    const STYLES: [IconStyle; 4] = [IconStyle::Tiles, IconStyle::Dark, IconStyle::Clear, IconStyle::Original];
    dock.extend([
        row(
            "Icons",
            "",
            segment(&["Tiles", "Dark", "Clear", "Original"], s.dock.icons as usize, |m, i| m.edit(|s| s.dock.icons = STYLES[i])),
        ),
        row("Show the dock", "", set(m, |s| &mut s.dock.enabled)),
        row("Hide until needed", "Slides away, and returns when you touch the bottom edge.", set(m, |s| &mut s.dock.autohide)),
        row("Window previews on hover", "", set(m, |s| &mut s.dock.previews)),
        row("Click the active app to minimize it", "As the Windows taskbar does.", set(m, |s| &mut s.dock.click_minimizes)),
        row("Show Launchpad", "", set(m, |s| &mut s.dock.show_library)),
        row("Show Trash", "", set(m, |s| &mut s.dock.show_trash)),
    ]);
    let corner = |name: &str, i: usize| {
        let cur = CornerAction::ALL.iter().position(|c| c.0 == s.corners[i]).unwrap_or(0);
        let names = CornerAction::ALL.iter().map(|c| c.1.to_string()).collect();
        row(name, "", popup(names, cur, move |m, v| m.edit(|s| s.corners[i] = CornerAction::ALL[v].0)))
    };
    vec![
        group("Dock", dock),
        group(
            "Windows",
            vec![
                row(
                    "Mac-style window frames",
                    "Round buttons on every window. Rest on the green one to tile.",
                    set(m, |s| &mut s.windows.frames),
                ),
                row(
                    "Windows with tabs or tools at the top",
                    "Their round buttons are on the left too. Without room for them there, such a window gets a bar above it.",
                    popup(vec!["Buttons on the left".into(), "On the right, without a bar".into()], s.windows.right as usize, |m, v| {
                        m.edit(|s| s.windows.right = v == 1)
                    }),
                ),
                row(
                    "Titles",
                    "Where a window has nothing but a title bar. Browsers and others with tabs or tools up there never show one.",
                    set(m, |s| &mut s.windows.titles),
                ),
                row("Snap and virtual desktops", "", windows("", "ms-settings:multitasking")),
            ],
        ),
        group(
            "Desktop",
            vec![
                row("Mac-style icons", "From the top right down, without shortcut arrows.", set(m, |s| &mut s.desktop.icons)),
                row(
                    "Icon size",
                    "",
                    slider(span(s.desktop.size, 40.0, 112.0), ("Small", "Large"), |m, v| {
                        m.edit(|s| s.desktop.size = lerp(40.0, 112.0, v).round())
                    }),
                ),
                row(
                    "Make room for widgets",
                    "Icons move out from under Rainmeter skins and other widgets, and back once those are gone.",
                    set(m, |s| &mut s.desktop.make_room),
                ),
            ],
        ),
        group(
            "Files",
            vec![
                row(
                    "Open folders in Finder",
                    "From the dock, the menu bar, Search and Win+E. File Explorer stays available.",
                    set(m, |s| &mut s.finder),
                ),
                row("Quick Look with Space", "In File Explorer, as in the Finder.", set(m, |s| &mut s.peek)),
            ],
        ),
        group("Hot corners", vec![corner("Top left", 0), corner("Top right", 1), corner("Bottom left", 2), corner("Bottom right", 3)]),
    ]
}

// ---- Displays ----------------------------------------------------------------------------------

pub fn find_displays(m: &mut Model) {
    m.find(
        "displays",
        || (displays::list(), displays::sharing(), services::brightness(None)),
        |m, v| (m.f.displays, m.f.sharing, m.f.brightness) = (Some(v.0), v.1, v.2),
    );
}

/// Try something out. Unless the user says that it can be seen, it is undone again.
fn try_mode(m: &mut Model, d: &Display, to: Mode) {
    let (device, back) = (d.device.clone(), d.mode);
    let then = device.clone();
    m.find(
        "mode",
        move || displays::set_mode(&device, to),
        move |m, r| {
            m.stale = Some(crate::sys::win::now() + 0.3);
            match r {
                Ok(()) => {
                    let undo = Box::new(move || {
                        let _ = displays::set_mode(&then, back);
                    });
                    m.trial = Some(Trial { until: crate::sys::win::now() + 15.0, undo });
                }
                Err(e) => {
                    crate::log!("display: {e}");
                    m.tell("The display cannot do that", "It stays as it was.");
                }
            }
        },
    );
}

/// The displays as they stand beside each other. They can be dragged about.
fn arrangement(v: &[Display]) -> R {
    let all: Vec<Display> = v.to_vec();
    row(
        "",
        "",
        own(190.0, move |ui, r, m| {
            let th = ui.th;
            ui.c.fill_round(r.inset(10.0, 10.0), 10.0, th.ink.alpha(0.045));
            let mut boxes: Vec<arrange::Box4> = all.iter().map(|d| (d.at.0, d.at.1, d.mode.w as i32, d.mode.h as i32)).collect();
            let (l, t) = (boxes.iter().map(|b| b.0).min().unwrap_or(0), boxes.iter().map(|b| b.1).min().unwrap_or(0));
            let (w, h) = (boxes.iter().map(|b| b.0 + b.2).max().unwrap_or(1) - l, boxes.iter().map(|b| b.1 + b.3).max().unwrap_or(1) - t);
            let k = ((r.w - 150.0) / w as f32).min((r.h - 64.0) / h as f32);
            let o = (r.cx() - w as f32 * k * 0.5, r.cy() - h as f32 * k * 0.5 - 2.0);
            for (i, d) in all.iter().enumerate() {
                let b = boxes[i];
                let mut q = rect(o.0 + (b.0 - l) as f32 * k, o.1 + (b.1 - t) as f32 * k, b.2 as f32 * k, b.3 as f32 * k);
                let touch = ui.touch(nth("display", i), q, &d.name);
                let by = (ui.st.pos.0 - ui.st.from.0, ui.st.pos.1 - ui.st.from.1);
                if touch.down && all.len() > 1 {
                    q = q.offset(by.0, by.1);
                }
                ui.c.fill_round(q.inset(1.0, 1.0), 5.0, if d.main { th.accent } else { th.accent.mix(th.card, 0.45) });
                if d.main {
                    ui.c.fill_round(rect(q.x + 1.0, q.y + 1.0, q.w - 2.0, 6.0), 3.0, Color::WHITE.alpha(0.85));
                }
                let st = Style::new(11.5).medium().center();
                ui.text(&d.name, rect(q.x + 4.0, q.cy() - 9.0, q.w - 8.0, 18.0), st, Color::WHITE);
                if touch.clicked && by.0.hypot(by.1) > 6.0 && all.len() > 1 {
                    boxes[i].0 += (by.0 / k) as i32;
                    boxes[i].1 += (by.1 / k) as i32;
                    arrange::settle(&mut boxes, i);
                    arrange::from_main(&mut boxes, all.iter().position(|d| d.main).unwrap_or(0));
                    let to: Vec<_> = all.iter().zip(&boxes).map(|(d, b)| (d.device.clone(), (b.0, b.1))).collect();
                    if let Some(v) = &mut m.f.displays {
                        v.iter_mut().zip(&boxes).for_each(|(d, b)| d.at = (b.0, b.1));
                    }
                    m.act("place", move || {
                        if let Err(e) = displays::place(&to) {
                            crate::log!("displays: {e}");
                        }
                    });
                }
            }
            let hint = if all.len() > 1 { "Drag the displays to where they stand on your desk." } else { "" };
            ui.text(hint, rect(r.x, r.bottom() - 30.0, r.w, 16.0), Style::new(11.0).center(), th.dim());
        }),
    )
}

pub fn displays(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.displays else { return waiting() };
    if v.is_empty() {
        return note_page("Windows says nothing about its displays here. That is so in a remote session.");
    }
    let mut out = vec![group("", vec![arrangement(v)])];
    if let Some(s) = m.f.sharing {
        let cur = [Share::Extend, Share::Mirror, Share::First, Share::Second].iter().position(|x| *x == s).unwrap_or(0);
        out.push(group(
            "",
            vec![row(
                "With more than one display",
                "",
                segment(&["Extend", "Mirror", "First Only", "Second Only"], cur, |m, i| {
                    let to = [Share::Extend, Share::Mirror, Share::First, Share::Second][i];
                    m.f.sharing = Some(to);
                    m.act("share", move || {
                        displays::set_sharing(to);
                    });
                }),
            )],
        ));
    }
    for d in v {
        let mut rows = vec![];
        if d.built_in || v.len() == 1 {
            if let Some(b) = m.f.brightness {
                rows.push(row(
                    "Brightness",
                    "",
                    slider(b, ("", ""), |m, v| {
                        m.f.brightness = Some(v);
                        m.act("brightness", move || {
                            services::brightness(Some(v));
                        });
                    }),
                ));
            }
        }
        if let Some((all, cur, suggested)) = &d.scales {
            let names = all
                .iter()
                .enumerate()
                .map(|(i, s)| if i == *suggested { format!("{s} % (suggested)") } else { format!("{s} %") })
                .collect();
            let e = d.clone();
            rows.push(row(
                "Size of text and apps",
                "",
                popup(names, *cur, move |m, i| {
                    let e = e.clone();
                    m.act("scale", move || {
                        displays::set_scale(&e, i);
                    });
                }),
            ));
        } else {
            rows.push(row("Size of text and apps", "", windows("", "ms-settings:display")));
        }
        let (sizes, now) = (d.sizes.clone(), (d.mode.w, d.mode.h));
        let names =
            sizes.iter().enumerate().map(|(i, s)| format!("{} × {}{}", s.0, s.1, if i == 0 { " (sharpest)" } else { "" })).collect();
        let e = d.clone();
        rows.push(row(
            "Resolution",
            "",
            popup(names, sizes.iter().position(|s| *s == now).unwrap_or(0), move |m, i| {
                let (w, h) = sizes[i];
                let hz = displays::rate_for(&e.device, w, h, e.mode.turn, e.mode.hz);
                try_mode(m, &e, Mode { w, h, hz, turn: e.mode.turn });
            }),
        ));
        if d.rates.len() > 1 {
            let (rates, e) = (d.rates.clone(), d.clone());
            let names = rates.iter().map(|r| format!("{r} Hz")).collect();
            rows.push(row(
                "Refresh rate",
                "",
                popup(names, rates.iter().position(|r| *r == d.mode.hz).unwrap_or(0), move |m, i| {
                    try_mode(m, &e, Mode { hz: rates[i], ..e.mode });
                }),
            ));
        }
        let e = d.clone();
        let turns = ["Standard", "90°", "180°", "270°"].map(str::to_string).to_vec();
        rows.push(row(
            "Rotation",
            "",
            popup(turns, d.mode.turn.min(3) as usize, move |m, i| {
                let (i, o) = (i as u32, e.mode);
                let (w, h) = if (i + o.turn) % 2 == 1 { (o.h, o.w) } else { (o.w, o.h) };
                try_mode(m, &e, Mode { w, h, hz: o.hz, turn: i });
            }),
        ));
        if let Some(on) = d.hdr {
            let e = d.clone();
            rows.push(row(
                "High dynamic range",
                "Brighter lights and more colors, where there are any.",
                toggle(on, move |m, v| {
                    let e = e.clone();
                    m.act("hdr", move || {
                        displays::set_hdr(&e, v);
                    });
                }),
            ));
        }
        if v.len() > 1 && !d.main {
            let (all, device) = (v.clone(), d.device.clone());
            rows.push(row(
                "",
                "",
                button("Make It the Main Display", move |m| {
                    let (all, device) = (all.clone(), device.clone());
                    m.act("main", move || {
                        if let Err(e) = displays::make_main(&all, &device) {
                            crate::log!("displays: {e}");
                        }
                    });
                }),
            ));
        }
        out.push(group(if v.len() > 1 { d.name.as_str() } else { "" }, rows));
    }
    out.push(group(
        "",
        vec![
            row("Night light", "Warmer colors in the evening.", windows("", "ms-settings:nightlight")),
            row("Graphics and color profiles", "", windows("", "ms-settings:display-advanced")),
        ],
    ));
    out
}

// ---- Wallpaper ---------------------------------------------------------------------------------

pub fn find_wallpaper(m: &mut Model) {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Wallpapers";
    m.f.background = reg::read_dword(reg::Root::User, key, "BackgroundType").unwrap_or(0);
    m.find("fit", wall::fit, |m, v| m.f.fit = v);
}

/// The built-in ones, to choose from.
pub fn walls(m: &Model) -> R {
    let cur = m.cfg.wallpaper.theme.clone();
    row(
        "",
        "",
        own(116.0, move |ui, r, m| {
            let th = ui.th;
            let all = &wallpaper::THEMES;
            if m.thumbs.0 != Some(ui.cx.dark) {
                m.thumbs = (Some(ui.cx.dark), vec![]);
                for t in all {
                    let px = wallpaper::render(&ui.cx.gpu, t, ui.cx.dark, 208, 130).and_then(|x| x.read(&ui.cx.gpu)).ok();
                    let b = px.and_then(|d| image::to_bitmap(&image::Pixels { w: 208, h: 130, data: d }, &ui.cx.gpu).ok());
                    m.thumbs.1.push(b);
                }
            }
            let n = all.len() as f32;
            let w = (r.w - 28.0 - (n - 1.0) * 10.0) / n;
            for (i, t) in all.iter().enumerate() {
                let q = rect(r.x + 14.0 + i as f32 * (w + 10.0), r.y + 14.0, w, w * 0.6);
                let touch = ui.touch(nth("wallpaper", i), q, t.name);
                let on = cur == t.id;
                if on || touch.hover {
                    ui.c.fill_round(q.inset(-3.5, -3.5), 13.5, if on { th.accent } else { th.ink.alpha(0.18) });
                }
                match m.thumbs.1.get(i).and_then(|b| b.as_ref()) {
                    Some(b) => ui.c.bitmap_round(b, q, 10.0, 1.0),
                    None => ui.c.fill_round(q, 10.0, th.fill()),
                }
                ui.text(t.name, rect(q.x, q.bottom() + 6.0, q.w, 18.0), Style::new(11.5).medium().center(), th.ink.alpha(0.75));
                if touch.clicked {
                    m.cfg.wallpaper.theme = t.id.into();
                    set_wallpaper(m, t.id.into());
                    ui.again();
                }
            }
        }),
    )
}

/// A built-in one by its name, a file by "file:" and its path, or what there was before by nothing.
pub fn set_wallpaper(m: &mut Model, what: String) {
    m.act("wallpaper", move || {
        if !crate::sys::core::ask_main(crate::app::ipc::WALLPAPER, &what) {
            if let Some(p) = what.strip_prefix("file:") {
                wall::show_picture(p);
            }
        }
    });
}

pub fn wallpaper(m: &Model) -> Vec<G> {
    let ours = !m.cfg.wallpaper.theme.is_empty();
    let mut mine = vec![row(
        "Your own picture",
        "On every display.",
        button("Choose…", |m| {
            m.choose = Some(dialogs::Ask {
                win: m.hwnd,
                about: CHOOSE_WALLPAPER,
                kinds: vec![("Pictures".into(), "*.jpg;*.jpeg;*.png;*.bmp;*.gif;*.tif;*.tiff;*.webp;*.heic;*.avif".into())],
                ..Default::default()
            });
        }),
    )];
    if ours {
        mine.push(row(
            "What you had before",
            "Comes back by itself when you quit Wapples.",
            button("Put It Back", |m| {
                m.cfg.wallpaper.theme.clear();
                set_wallpaper(m, String::new());
            }),
        ));
    }
    let names = ["Center", "Tile", "Stretch", "Fit", "Fill", "Span"].map(str::to_string).to_vec();
    mine.push(row(
        "How it fits",
        "",
        popup(names, m.f.fit.clamp(0, 5) as usize, |m, i| {
            m.f.fit = i as i32;
            m.act("fit", move || wall::set_fit(i as i32));
        }),
    ));
    vec![
        group("Built in", vec![walls(m)]),
        group("", mine),
        group(
            "",
            vec![row(
                "Slide shows, colors and Windows Spotlight",
                // Everything else is put back; Windows offers no way to switch this one on.
                if m.f.background == 3 { "Spotlight picks yours now. Turn it back on there after trying a built-in one." } else { "" },
                windows("In Windows Settings", "ms-settings:personalization-background"),
            )],
        ),
    ]
}

// ---- Screen saver and lock screen --------------------------------------------------------------

pub fn find_saver(m: &mut Model) {
    m.find("saver", || (saver::saver(), saver::password_after()), |m, v| (m.f.saver, m.f.password_after) = (Some(v.0), v.1));
}

pub fn screen_saver(m: &Model) -> Vec<G> {
    let Some(s) = &m.f.saver else { return waiting() };
    let set = |m: &mut Model, f: &dyn Fn(&mut saver::Saver)| {
        if let Some(s) = &mut m.f.saver {
            f(s);
        }
    };
    let all = s.all.clone();
    let names = s.all.iter().map(|a| a.0.clone()).collect();
    let mut rows = vec![row(
        "Screen saver",
        "",
        popup(names, s.cur, move |m, i| {
            set(m, &|s| s.cur = i);
            let path = all[i].1.clone();
            m.act("", move || saver::choose(&path));
        }),
    )];
    if s.cur > 0 {
        rows.push(row(
            "Start after",
            "",
            times(s.after * 60, &[60, 120, 300, 600, 900, 1200, 1800, 3600], move |m, t| {
                set(m, &|s| s.after = t / 60);
                m.act("", move || saver::set_after(t / 60));
            }),
        ));
        rows.push(row(
            "Ask for the password when it ends",
            "",
            toggle(s.locks, move |m, v| {
                set(m, &|s| s.locks = v);
                m.act("", move || saver::set_locks(v));
            }),
        ));
        let path = s.all[s.cur].1.clone();
        rows.push(row(
            "",
            "",
            buttons(&[("Options…", Tone::Plain), ("Preview", Tone::Plain)], move |m, i| {
                saver::run(&path, (i == 0).then_some(m.hwnd));
            }),
        ));
    }
    vec![group("", rows), group("", vec![row("Turn the display off instead", "Saves energy, and the display too.", go("", "energy"))])]
}

pub fn find_lock(m: &mut Model) {
    find_saver(m);
    find_lock_picture(m);
}

fn find_lock_picture(m: &mut Model) {
    m.find(
        "lock picture",
        || saver::lock_picture().and_then(|b| image::load_memory(&b, 420, 262).ok()),
        |m, v| (m.lock_picture, m.lock_bitmap) = (v, None),
    );
}

pub fn lock(m: &Model) -> Vec<G> {
    const AFTER: [(&str, Option<u32>); 6] = [
        ("At once", Some(0)),
        ("After 1 minute", Some(60)),
        ("After 5 minutes", Some(300)),
        ("After 15 minutes", Some(900)),
        ("After 1 hour", Some(3600)),
        ("Never", None),
    ];
    let at = match m.f.password_after {
        None => AFTER.len() - 1,
        Some(s) => AFTER.iter().position(|a| a.1.is_some_and(|t| t >= s)).unwrap_or(AFTER.len() - 2),
    };
    let picture = own(150.0, |ui, r, m| {
        let th = ui.th;
        if let (None, Some(px)) = (&m.lock_bitmap, &m.lock_picture) {
            m.lock_bitmap = image::to_bitmap(px, &ui.cx.gpu).ok();
        }
        let q = rect(r.x + 16.0, r.y + 16.0, 189.0, 118.0);
        match &m.lock_bitmap {
            Some(b) => ui.c.bitmap_round(b, q, 10.0, 1.0),
            None => ui.c.fill_round(q, 10.0, th.fill()),
        }
        let t = crate::sys::clock::local();
        ui.text(&crate::sys::clock::time(&t, false), rect(q.x, q.y + 12.0, q.w, 34.0), Style::new(24.0).semi().center(), Color::WHITE);
        let x = q.right() + 20.0;
        ui.text("Picture", rect(x, r.y + 16.0, 200.0, 22.0), Style::new(13.0).medium(), th.ink);
        ui.text("Seen before you sign in.", rect(x, r.y + 36.0, r.right() - x - 16.0, 18.0), Style::new(11.5), th.dim());
        let w = ui.button_width("Choose…");
        if ui.button(rect(x, r.y + 64.0, w, 27.0), "Choose…", Tone::Plain) {
            m.choose = Some(dialogs::Ask {
                win: m.hwnd,
                about: CHOOSE_LOCK,
                kinds: vec![("Pictures".into(), "*.jpg;*.jpeg;*.png;*.bmp".into())],
                ..Default::default()
            });
        }
        let w = ui.button_width("Use the Wallpaper");
        if ui.button(rect(x, r.y + 98.0, w, 27.0), "Use the Wallpaper", Tone::Plain) {
            set_lock(m, wall::current_wallpaper());
        }
    });
    vec![
        group("", vec![row("", "", picture)]),
        group(
            "",
            vec![
                row(
                    "Ask for the password",
                    "When the PC wakes up, or the display comes back on.",
                    popup(AFTER.iter().map(|a| a.0.to_string()).collect(), at, |m, i| {
                        m.f.password_after = AFTER[i].1;
                        m.act("", move || saver::set_password_after(AFTER[i].1));
                    }),
                ),
                row("Turn the display off, sleep", "", go("", "energy")),
                row("Screen saver", "", go("", "saver")),
                row("Password, PIN, face and fingerprint", "", windows("In Windows Settings", "ms-settings:signinoptions")),
                row("What the lock screen shows", "", windows("In Windows Settings", "ms-settings:lockscreen")),
            ],
        ),
    ]
}

pub fn set_lock(m: &mut Model, path: String) {
    m.find(
        "set lock",
        move || saver::set_lock_picture(&path),
        |m, r| {
            if let Err(e) = r {
                m.tell("The picture could not be used", e);
            }
            find_lock_picture(m);
        },
    );
}

// ---- Search ------------------------------------------------------------------------------------

pub fn search(m: &Model) -> Vec<G> {
    let engines = WebEngine::ALL.iter().map(|e| e.1.to_string()).collect();
    vec![
        group(
            "",
            vec![
                super::input::shortcut(m, 0),
                row("Find files", "Uses the index Windows already keeps. Nothing leaves this PC.", set(m, |s| &mut s.search_files)),
                row(
                    "Web searches go to",
                    "Only when you choose the web result.",
                    popup(engines, m.cfg.web_engine as usize, |m, i| m.edit(|s| s.web_engine = WebEngine::ALL[i].0)),
                ),
            ],
        )
        .note("Search also finds apps, open windows, settings and actions, and works out sums and units."),
        group("", vec![row("What Windows indexes", "", windows("In Windows Settings", "ms-settings:cortana-windowssearch"))]),
    ]
}

// ---- Notifications -----------------------------------------------------------------------------

pub fn find_notices(m: &mut Model) {
    m.find("notices", notices::notices, |m, v| m.f.notices = Some(v));
}

pub fn notifications(m: &Model) -> Vec<G> {
    let Some(n) = &m.f.notices else { return waiting() };
    fn flag(on: bool, get: fn(&mut notices::Notices) -> &mut bool, set: fn(bool)) -> C {
        toggle(on, move |m, v| {
            if let Some(n) = &mut m.f.notices {
                *get(n) = v;
            }
            m.act("", move || set(v));
        })
    }
    let mut rows = vec![row("Allow notifications", "", flag(n.on, |n| &mut n.on, notices::set_all))];
    if n.on {
        rows.push(row("Play a sound", "", flag(n.sound, |n| &mut n.sound, notices::set_sound)));
        rows.push(row("Show them on the lock screen", "", flag(n.locked, |n| &mut n.locked, notices::set_locked)));
    }
    rows.push(row("Do not disturb", "", windows("In Windows Settings", "ms-settings:notifications")));
    let mut out = vec![group("", rows)];
    if n.on && !n.senders.is_empty() {
        let rows = n.senders.iter().map(|s| {
            let id = s.id.clone();
            row(
                s.name.clone(),
                "",
                toggle(s.on, move |m, v| {
                    if let Some(q) = m.f.notices.as_mut().and_then(|n| n.senders.iter_mut().find(|q| q.id == id)) {
                        q.on = v;
                    }
                    let id = id.clone();
                    m.act("", move || notices::set_sender(&id, v));
                }),
            )
        });
        out.push(group("Apps", rows.collect()));
    }
    out
}
