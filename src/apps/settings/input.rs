//! Keyboard, mouse, trackpad, printers and accessibility.

use super::model::*;
use super::rows::*;
use crate::geom::*;
use crate::gfx::*;
use crate::settings::{Hotkey, Settings};
use crate::sys::pc::input::Tap;
use crate::sys::pc::*;
use crate::ui::form::*;
use crate::ui::kit::*;
use crate::ui::menu::on_accent;

// ---- Keyboard ----------------------------------------------------------------------------------

pub fn find_keyboard(m: &mut Model) {
    m.find("keys", input::keys, |m, v| m.f.keys = Some(v));
}

type Short = (&'static str, fn(&mut Settings) -> &mut Hotkey);

pub const SHORTCUTS: [Short; 7] = [
    ("Search", |s| &mut s.shortcuts.search),
    ("Overview", |s| &mut s.shortcuts.overview),
    ("Launchpad", |s| &mut s.shortcuts.library),
    ("Control Center", |s| &mut s.shortcuts.control_center),
    ("Next window of this app", |s| &mut s.shortcuts.next_window),
    ("Ask Qwen", |s| &mut s.shortcuts.assistant),
    ("Dictation", |s| &mut s.shortcuts.dictation),
];

pub fn shortcut(m: &Model, i: usize) -> R {
    let (name, get) = SHORTCUTS[i];
    let (label, wait) = (get(&mut m.cfg.clone()).label(), m.binding == Some(i));
    row(
        "",
        "",
        own(43.0, move |ui, r, m| {
            let th = ui.th;
            ui.text(name, rect(r.x + 16.0, r.y, 260.0, r.h), Style::new(13.0).medium(), th.ink);
            let b = rect(r.right() - 192.0, r.cy() - 13.5, 176.0, 27.0);
            let t = ui.touch(nth("shortcut", i), b, name);
            let bg = if wait { th.accent } else { th.ink.alpha(if t.hover { 0.13 } else { 0.075 }) };
            ui.c.fill_round(b, 13.5, bg);
            let ink = if wait { on_accent(th.accent) } else { th.ink };
            ui.text(if wait { "Press the new keys…" } else { &label }, b, Style::new(12.5).medium().center(), ink);
            if t.clicked {
                m.binding = if wait { None } else { Some(i) };
                ui.again();
            }
        }),
    )
}

pub fn keyboard(m: &Model) -> Vec<G> {
    let Some(k) = &m.f.keys else { return waiting() };
    const BLINKS: [u32; 4] = [0, 900, 530, 250];
    let blink = BLINKS.iter().position(|b| *b == k.blink).unwrap_or(2);
    let set = |m: &mut Model, f: &dyn Fn(&mut input::Keys)| {
        if let Some(k) = &mut m.f.keys {
            f(k);
        }
    };
    let layouts = if k.layouts.is_empty() { "As Windows has it".into() } else { k.layouts.join(", ") };
    vec![
        group(
            "",
            vec![
                row(
                    "Key repeat",
                    "How fast a key repeats while it is held.",
                    steps(k.rate / 2, 16, ("Slow", "Fast"), move |m, v| {
                        let v = (v * 2 + 1).min(31);
                        set(m, &|k| k.rate = v);
                        m.act("rate", move || input::set_rate(v));
                    }),
                ),
                row(
                    "Delay until repeat",
                    "",
                    steps(3 - k.delay, 4, ("Long", "Short"), move |m, v| {
                        set(m, &|k| k.delay = 3 - v);
                        m.act("delay", move || input::set_delay(3 - v));
                    }),
                ),
                row(
                    "Blinking of the text cursor",
                    "",
                    segment(&["Off", "Slow", "Normal", "Fast"], blink, move |m, i| {
                        set(m, &|k| k.blink = BLINKS[i]);
                        m.act("blink", move || input::set_blink(BLINKS[i]));
                    }),
                ),
                row(
                    "Underline access keys",
                    "The letters in menus that work together with Alt.",
                    toggle(k.underline, move |m, v| {
                        set(m, &|k| k.underline = v);
                        m.act("underline", move || input::set_underline(v));
                    }),
                ),
            ],
        ),
        group("Shortcuts", (0..SHORTCUTS.len()).map(|i| shortcut(m, i)).collect())
            .note("Click one, then press the new keys. Backspace turns it off. All of Windows’ own shortcuts keep working."),
        group(
            "Text input",
            vec![
                row("Keyboards", layouts, windows("Add or remove", "ms-settings:regionlanguage")),
                row("Suggestions and corrections", "", windows("", "ms-settings:typing")),
            ],
        ),
    ]
}

// ---- Mouse -------------------------------------------------------------------------------------

pub fn find_mouse(m: &mut Model) {
    m.find("mouse", input::mouse, |m, v| m.f.mouse = Some(v));
}

pub fn mouse(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.mouse else { return waiting() };
    let set = |m: &mut Model, f: &dyn Fn(&mut input::Mouse)| {
        if let Some(v) = &mut m.f.mouse {
            f(v);
        }
    };
    let page = v.lines > 100;
    let mut wheel = vec![];
    if !page {
        wheel.push(row(
            "Scrolling speed",
            "",
            steps(v.lines.clamp(1, 20) - 1, 20, ("Slow", "Fast"), move |m, n| {
                set(m, &|v| v.lines = n + 1);
                m.act("lines", move || input::set_lines(n + 1));
            }),
        ));
    }
    wheel.push(row(
        "Scroll a whole page at a time",
        "",
        toggle(page, move |m, on| {
            let n = if on { u32::MAX } else { 3 };
            set(m, &|v| v.lines = n);
            m.act("lines", move || input::set_lines(n));
        }),
    ));
    wheel.push(row(
        "Scroll what the pointer is over",
        "Even in windows that are not in use.",
        toggle(v.hover, move |m, on| {
            set(m, &|v| v.hover = on);
            m.act("hover", move || input::set_hover(on));
        }),
    ));
    vec![
        group(
            "",
            vec![
                row(
                    "Tracking speed",
                    "",
                    steps(v.speed.clamp(1, 20) - 1, 20, ("Slow", "Fast"), move |m, n| {
                        set(m, &|v| v.speed = n + 1);
                        m.act("speed", move || input::set_speed(n + 1));
                    }),
                ),
                row(
                    "Pointer acceleration",
                    "Quick movements take the pointer further.",
                    toggle(v.precise, move |m, on| {
                        set(m, &|v| v.precise = on);
                        m.act("precise", move || input::set_precise(on));
                    }),
                ),
                row(
                    "Main button",
                    "",
                    segment(&["Left", "Right"], v.swapped as usize, move |m, i| {
                        set(m, &|v| v.swapped = i == 1);
                        m.act("swap", move || input::set_swapped(i == 1));
                    }),
                ),
                row(
                    "Double-click speed",
                    "",
                    steps((900 - v.double_ms.clamp(200, 900)) / 70, 11, ("Slow", "Fast"), move |m, n| {
                        let ms = 900 - n * 70;
                        set(m, &|v| v.double_ms = ms);
                        m.act("double", move || input::set_double(ms));
                    }),
                ),
            ],
        ),
        group("Wheel", wheel),
        group("", vec![row("Pointer size and color", "", windows("", "ms-settings:easeofaccess-mousepointer"))]),
    ]
}

// ---- Trackpad ----------------------------------------------------------------------------------

pub fn find_trackpad(m: &mut Model) {
    m.find("pad", || (input::has_pad(), input::pad()), |m, v| m.f.pad = Some(v));
}

pub fn trackpad(m: &Model) -> Vec<G> {
    let p = match &m.f.pad {
        None => return waiting(),
        Some((false, _)) => return vec![hero(Sym::Trackpad, 0x8a93a3, "No Trackpad", "Connect one, and its settings appear here.")],
        Some((_, None)) => {
            return vec![
                hero(Sym::Trackpad, 0x8a93a3, "Trackpad", "This version of Windows keeps the settings of trackpads to itself."),
                group("", vec![row("Gestures, tapping and scrolling", "", windows("In Windows Settings", "ms-settings:devices-touchpad"))]),
            ]
        }
        Some((_, Some(p))) => *p,
    };
    fn change(m: &mut Model, f: impl FnOnce(&mut input::Pad)) {
        if let Some((_, Some(p))) = &mut m.f.pad {
            f(p);
            let p = *p;
            m.act("pad", move || {
                p.save();
            });
        }
    }
    let flag = |t: Tap| toggle(p.on(t), move |m, v| change(m, |p| p.put(t, v)));
    let mut point = vec![
        row("Tracking speed", "", steps(p.speed.clamp(1, 20) - 1, 20, ("Slow", "Fast"), |m, n| change(m, |p| p.speed = n + 1))),
        row("Tap to click", "With one finger.", flag(Tap::Tap)),
        row("Secondary click", "Click or tap with two fingers.", flag(Tap::TwoFinger)),
        row("Secondary click in the corner", "Press at the bottom right.", flag(Tap::Corner)),
        row("Tap twice and drag", "Selects text and moves things without pressing.", flag(Tap::TapDrag)),
        row("Ignore touches while typing", "", steps(4 - p.dull.min(4), 5, ("More", "Less"), |m, n| change(m, |p| p.dull = 4 - n))),
    ];
    if p.has_feedback() {
        point.push(row("Haptic feedback", "", flag(Tap::Feedback)));
        point.push(row(
            "Strength of it",
            "",
            slider(p.feedback as f32 / 100.0, ("Light", "Firm"), |m, v| change(m, |p| p.feedback = (v * 100.0) as u32)),
        ));
    }
    vec![
        group("Point and click", point),
        group(
            "Scroll and zoom",
            vec![
                row("Scroll with two fingers", "", flag(Tap::Scroll)),
                row(
                    "Natural scrolling",
                    "What you see follows your fingers.",
                    toggle(!p.on(Tap::Reversed), |m, v| change(m, |p| p.put(Tap::Reversed, !v))),
                ),
                row("Zoom with two fingers", "", flag(Tap::Zoom)),
            ],
        ),
        group(
            "",
            vec![
                row("Leave it on while a mouse is connected", "", flag(Tap::WithMouse)),
                row("Gestures with three and four fingers", "", windows("In Windows Settings", "ms-settings:devices-touchpad")),
            ],
        ),
    ]
}

// ---- Printers ----------------------------------------------------------------------------------

pub fn find_printers(m: &mut Model) {
    m.find("printers", printers::list, |m, v| m.f.printers = Some(v));
}

pub fn printers(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.printers else { return waiting() };
    let mut out = vec![];
    if v.is_empty() {
        out.push(hero(Sym::Printer, 0x8a93a3, "No Printers", "Add one that is plugged in, or on the same network."));
    } else {
        let rows = v.iter().map(|p| {
            let name = p.name.clone();
            let note = match (p.main, p.waiting) {
                (true, 0) => format!("{} · Default", p.state),
                (_, 0) => p.state.to_string(),
                (_, 1) => "1 document waiting".into(),
                (_, n) => format!("{n} documents waiting"),
            };
            let labels: &[(&str, Tone)] =
                if p.main { &[("Queue…", Tone::Plain)] } else { &[("Use as Default", Tone::Plain), ("Queue…", Tone::Plain)] };
            let n = labels.len();
            row(
                p.name.clone(),
                note,
                buttons(labels, move |m, i| {
                    let name = name.clone();
                    if i + 1 == n {
                        m.act("", move || printers::queue(&name));
                    } else {
                        m.f.printers.iter_mut().flatten().for_each(|p| p.main = p.name == name);
                        m.act("", move || {
                            printers::set_main(&name);
                        });
                    }
                }),
            )
            .mark(Mark::Tile(Sym::Printer, 0x8a93a3))
        });
        out.push(group("", rows.collect()));
    }
    out.push(group("", vec![row("Add a printer or scanner", "", windows("In Windows Settings", "ms-settings:printers"))]));
    out
}

// ---- Accessibility -----------------------------------------------------------------------------

pub fn find_access(m: &mut Model) {
    m.find("ease", ease::ease, |m, v| m.f.ease = Some(v));
}

pub fn access(m: &Model) -> Vec<G> {
    let Some(e) = &m.f.ease else { return waiting() };
    fn flag(on: bool, get: fn(&mut ease::Ease) -> &mut bool, set: fn(bool)) -> C {
        toggle(on, move |m, v| {
            if let Some(e) = &mut m.f.ease {
                *get(e) = v;
            }
            m.act("", move || set(v));
        })
    }
    // Part of Windows, and best at what they do.
    let tool = |name: &str, note: &str, sym: Sym, exe: &'static str| {
        let open = button("Open", move |m| m.act("", move || crate::sys::shell::open(exe, None, None)));
        row(name, note, open).mark(Mark::Tile(sym, 0x3b82f6))
    };
    let eleven = crate::sys::win::os_build() >= 22000;
    const LINGER: [u32; 6] = [5, 7, 15, 30, 60, 300];
    let mut hearing =
        vec![row("Flash the title bar for alerts", "For when a sound would be missed.", flag(e.flash, |e| &mut e.flash, ease::set_flash))];
    if eleven {
        hearing.insert(0, tool("Live captions", "Writes down what is being said, in any app.", Sym::Words, "LiveCaptions.exe"));
    }
    hearing.push(row("Play both sides in one ear", "", windows("Mono audio", "ms-settings:easeofaccess-audio")));
    vec![
        group(
            "Vision",
            vec![
                tool("Narrator", "Reads aloud what is on the screen. Win + Ctrl + Enter starts and ends it.", Sym::Volume2, "narrator.exe"),
                tool("Magnifier", "Win and + make things larger, Win and Esc end it.", Sym::ZoomIn, "magnify.exe"),
                row("Text size", "", windows(format!("{} %", e.text), "ms-settings:easeofaccess-display")),
                row("Contrast themes", "", windows(if e.contrast { "On" } else { "Off" }, "ms-settings:easeofaccess-highcontrast")),
                row("Color filters", "", windows("", "ms-settings:easeofaccess-colorfilter")),
            ],
        ),
        group(
            "Display",
            vec![
                row(
                    "Reduce motion",
                    "In Windows, and in everything of Wapples’.",
                    toggle(!e.motion, |m, v| {
                        if let Some(e) = &mut m.f.ease {
                            e.motion = !v;
                        }
                        m.act("", move || ease::set_motion(!v));
                    }),
                ),
                row(
                    "Reduce transparency",
                    "In Windows. How clear our glass is can be set under Appearance.",
                    toggle(!e.clear, |m, v| {
                        if let Some(e) = &mut m.f.ease {
                            e.clear = !v;
                        }
                        m.act("", move || ease::set_clear(!v));
                    }),
                ),
                row(
                    "Always show scroll bars",
                    "",
                    toggle(!e.hiding_bars, |m, v| {
                        if let Some(e) = &mut m.f.ease {
                            e.hiding_bars = !v;
                        }
                        m.act("", move || ease::set_hiding_bars(!v));
                    }),
                ),
                row(
                    "Notifications stay for",
                    "",
                    times(e.linger, &LINGER, |m, t| {
                        if let Some(e) = &mut m.f.ease {
                            e.linger = t;
                        }
                        m.act("", move || ease::set_linger(t));
                    }),
                ),
            ],
        ),
        group("Hearing", hearing),
        group(
            "Keyboard and mouse",
            vec![
                tool("On-screen keyboard", "", Sym::Keyboard, "osk.exe"),
                row(
                    "Sticky keys",
                    "Shift, Ctrl and Alt can be pressed one after the other.",
                    flag(e.sticky, |e| &mut e.sticky, ease::set_sticky),
                ),
                row("Slow keys", "A key counts only when it is held for a moment.", flag(e.slow, |e| &mut e.slow, ease::set_slow)),
                row("Beep for Caps Lock", "And for the other keys that lock.", flag(e.beep, |e| &mut e.beep, ease::set_beep)),
                row("Move the pointer with the number keys", "", flag(e.mouse_keys, |e| &mut e.mouse_keys, ease::set_mouse_keys)),
            ],
        ),
    ]
}
