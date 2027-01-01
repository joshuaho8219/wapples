//! General and everything below it, users, and privacy.

use super::model::*;
use super::rows::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::ours;
use crate::logic::panes;
use crate::sys::pc::*;
use crate::sys::{autostart, dialogs, shell};
use crate::ui::form::*;
use crate::ui::kit::*;
use std::path::Path;

const GRAY: u32 = 0x8a93a3;
const GREEN: u32 = 0x35b556;
const AMBER: u32 = 0xf0a23a;

// ---- General -----------------------------------------------------------------------------------

pub fn general(_: &Model) -> Vec<G> {
    let to = |id: &'static str| {
        let p = panes::by_id(id).unwrap();
        row(p.name, "", go("", id)).mark(Mark::Tile(p.sym, p.color))
    };
    vec![
        hero(Sym::Gear, GRAY, "General", "How this PC is set up, what is installed on it, and how full it is."),
        group("", vec![to("about"), to("update"), to("storage")]),
        group("", vec![to("login"), to("programs")]),
        group("", vec![to("time"), to("region")]),
        group("", vec![to("wapples"), to("windows")]),
    ]
}

// ---- About -------------------------------------------------------------------------------------

pub fn find_about(m: &mut Model) {
    m.find("about", || (about::about(), disks::disks()), |m, v| (m.f.about, m.f.disks) = (Some(v.0), Some(v.1)));
}

/// A computer, with the wallpaper's colours on it.
fn computer(ui: &Ui, r: Rect, laptop: bool) {
    let (w, h) = if laptop { (118.0, 74.0) } else { (128.0, 78.0) };
    let s = Rect::from_center(r.cx(), r.y + 50.0, w, h);
    ui.c.fill_round(s, 8.0, hex(0x1b1c20));
    let inner = s.inset(4.0, 4.0);
    ui.c.fill_round(inner, 5.0, hex(0x6a5cf0));
    ui.c.fade_down(inner.inset(2.0, 2.0), hex(0x7ec8f7), hex(0xf08fb0));
    let metal = if ui.th.dark { hex(0x8d929c) } else { hex(0xc3c7ce) };
    if laptop {
        ui.c.fill_round(rect(s.cx() - 78.0, s.bottom() + 1.0, 156.0, 7.0), 3.5, metal);
        ui.c.fill_round(rect(s.cx() - 14.0, s.bottom() + 1.0, 28.0, 3.0), 1.5, Color::BLACK.alpha(0.18));
    } else {
        ui.c.fill(rect(s.cx() - 11.0, s.bottom(), 22.0, 13.0), metal.mix(Color::BLACK, 0.12));
        ui.c.fill_round(rect(s.cx() - 26.0, s.bottom() + 12.0, 52.0, 4.5), 2.2, metal);
    }
}

pub fn about(m: &Model) -> Vec<G> {
    let Some(a) = m.f.about.clone() else { return waiting() };
    let picture = {
        let a = a.clone();
        own(154.0, move |ui, r, _| {
            computer(ui, r, a.laptop);
            ui.text(&a.name, rect(r.x, r.y + 108.0, r.w, 24.0), Style::new(17.0).semi().center(), ui.th.ink);
            let model = format!("{} {}", a.maker, a.model);
            ui.text(model.trim(), rect(r.x, r.y + 130.0, r.w, 18.0), Style::new(12.0).center(), ui.th.dim());
        })
    };
    let mut first = group("", vec![row("", "", picture)]);
    first.bare = true;
    let mut rows = vec![
        row("Name", "", Ctl::Go("Rename".into(), Box::new(|m: &mut Model, _: &mut crate::ctx::Ctx, _| m.windows("ms-settings:about")))),
        row(
            "Chip",
            "",
            info(
                [a.chip.clone(), format!("{} threads", a.cores)].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · "),
            ),
        ),
        row("Memory", "", info(size(a.memory))),
    ];
    for g in &a.graphics {
        rows.push(row("Graphics", "", info(g.clone())));
    }
    if let Some(d) = m.f.disks.iter().flatten().find(|d| d.main) {
        rows.push(row("Startup disk", "", go(format!("{}, {} free", d.name, size(d.free)), "storage")));
    }
    vec![
        first,
        group("", rows),
        group(
            "",
            vec![
                row(a.windows.clone(), "", info(a.version.clone())),
                row("Build", "", info(a.build.clone())),
                row("Running for", "", info(crate::logic::text::duration(a.up as u32))),
                row("Product key and activation", "", windows("", "ms-settings:activation")),
            ],
        ),
    ]
}

// ---- Software update ---------------------------------------------------------------------------

pub fn find_update(m: &mut Model) {
    if m.f.updates.is_none() {
        m.find("updates", || update::look(false), |m, v| m.f.updates = Some(v));
    }
}

pub fn software(m: &Model) -> Vec<G> {
    let asking = m.finding("updates now");
    let u = m.f.updates.clone().unwrap_or_default();
    let known = m.f.updates.is_some();
    let n = u.waiting.len();
    let look = button(if asking { "Checking…" } else { "Check Now" }, |m| {
        m.find("updates now", || update::look(true), |m, v| m.f.updates = Some(v));
    });
    let (title, sym, color) = match (known, u.restart, n) {
        (false, ..) => ("Looking…".to_string(), Sym::Update, GRAY),
        (_, true, _) => ("Restart to finish updating".into(), Sym::Restart, AMBER),
        (_, _, 0) if !u.known => ("Windows does not say whether there are updates".into(), Sym::Update, GRAY),
        (_, _, 0) => ("Windows is up to date".into(), Sym::Check, GREEN),
        (_, _, 1) => ("1 update is waiting".into(), Sym::Update, 0x3b82f6),
        (_, _, n) => (format!("{n} updates are waiting"), Sym::Update, 0x3b82f6),
    };
    let when = u.looked.as_ref().map_or(String::new(), |d| format!("Last checked: {d}"));
    let mut out = vec![group("", vec![row(title, when, look).mark(Mark::Tile(sym, color))])];
    if n > 0 || u.restart {
        let mut rows: Vec<R> = u.waiting.iter().map(|w| row(w.clone(), "", Ctl::Nothing)).collect();
        rows.push(row("", "", button("Install in Windows Update…", |m| m.windows("ms-settings:windowsupdate-action"))));
        out.push(group("", rows));
    }
    out.push(group(
        "",
        vec![
            row("Pause, active hours and other choices", "", windows("In Windows Settings", "ms-settings:windowsupdate")),
            row("Optional updates and drivers", "", windows("In Windows Settings", "ms-settings:windowsupdate-optionalupdates")),
        ],
    ));
    if !u.past.is_empty() {
        out.push(group(
            "Installed lately",
            u.past.iter().take(12).map(|(name, day)| row(name.clone(), day.clone(), Ctl::Nothing)).collect(),
        ));
    }
    out
}

// ---- Storage -----------------------------------------------------------------------------------

pub fn find_storage(m: &mut Model) {
    m.find("disks", disks::disks, |m, v| m.f.disks = Some(v));
    if !m.f.filled && !m.finding("fill") {
        m.f.fill.clear();
        let (tell, here) = (m.teller(), m.while_here());
        m.find(
            "fill",
            move || {
                disks::fill(|k, n| tell(Box::new(move |m: &mut Model| m.f.fill.push((k, n)))), &here);
                here()
            },
            |m, all| {
                m.f.filled = all;
                // It was left and come back to, all while this was going on.
                if !all && m.here.page == "storage" {
                    m.stale = Some(crate::sys::win::now());
                }
            },
        );
    }
}

pub fn storage(m: &Model) -> Vec<G> {
    let Some(all) = &m.f.disks else { return waiting() };
    let mut out = vec![];
    for d in all {
        let (d, fill) = (d.clone(), if d.main { m.f.fill.clone() } else { vec![] });
        let used = d.total - d.free.min(d.total);
        let picture = own(if d.main { 112.0 } else { 78.0 }, move |ui, r, _| {
            let th = ui.th;
            ui.text(&d.name, rect(r.x + 16.0, r.y + 10.0, 320.0, 22.0), Style::new(13.0).semi(), th.ink);
            let note = format!("{} of {} used", size(used), size(d.total));
            ui.text(&note, rect(r.x + 200.0, r.y + 10.0, r.w - 216.0, 22.0), Style::new(12.5).right().tabular(), th.dim());
            let share = |n: u64| n as f32 / d.total.max(1) as f32;
            let mut parts: Vec<(f32, Color)> = vec![];
            let mut x = r.x + 16.0;
            let mut rest = used;
            for (k, name, c) in disks::Kind::ALL {
                let n = fill.iter().find(|f| f.0 == k).map_or(0, |f| f.1).min(rest);
                rest -= n;
                parts.push((share(n), hex(c)));
                // The ones that matter get a word below.
                if share(n) > 0.012 && x < r.right() - 190.0 {
                    let w = ui.width(name, Style::new(11.5));
                    ui.c.circle(x + 4.0, r.y + 84.0, 4.0, hex(c));
                    ui.text(name, rect(x + 12.0, r.y + 75.0, w + 2.0, 18.0), Style::new(11.5), th.dim());
                    x += w + 28.0;
                }
            }
            let other = if fill.is_empty() { th.accent } else { th.ink.alpha(0.32) };
            parts.push((share(rest), other));
            if !fill.is_empty() {
                ui.c.circle(x + 4.0, r.y + 84.0, 4.0, th.ink.alpha(0.32));
                ui.text("Windows and other", rect(x + 12.0, r.y + 75.0, 130.0, 18.0), Style::new(11.5), th.dim());
            }
            bar(ui, rect(r.x + 16.0, r.y + 42.0, r.w - 32.0, 20.0), &parts);
        });
        out.push(group("", vec![row("", "", picture)]));
    }
    let mut kinds: Vec<R> = disks::Kind::ALL
        .iter()
        .filter_map(|(k, name, c)| {
            let n = m.f.fill.iter().find(|f| f.0 == *k)?.1;
            let places = k.places();
            let lead: C = match k {
                disks::Kind::Apps => go(size(n), "programs"),
                _ => Ctl::Go(
                    size(n),
                    Box::new(move |_: &mut Model, _: &mut crate::ctx::Ctx, _| {
                        crate::finder::show(places.first().map_or(crate::sys::folder::BIN, |p| p), false);
                    }),
                ),
            };
            (n > 0).then(|| row(*name, "", lead).mark(Mark::Dot(Some(*c))))
        })
        .collect();
    if m.finding("fill") {
        kinds.push(row("Adding up what is on it…", "", Ctl::Nothing));
    }
    out.push(group("On the startup disk", kinds));
    out.push(group(
        "",
        vec![
            row(
                "Empty the Trash",
                "",
                button("Empty…", |m| {
                    m.confirm(ASK_RESET, "Empty the Trash?".into(), "What is in it will be gone for good.", "Empty", |m| {
                        m.act("", shell::empty_trash);
                        m.f.fill.clear();
                    });
                }),
            ),
            row("Temporary files, and cleaning up by itself", "", windows("In Windows Settings", "ms-settings:storagesense")),
            row("Disks and volumes", "", windows("In Windows Settings", "ms-settings:disksandvolumes")),
        ],
    ));
    out
}

// ---- Login items -------------------------------------------------------------------------------

pub fn find_login(m: &mut Model) {
    m.find("login", login::items, |m, v| m.f.login = Some(v));
}

pub fn login_items(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.login else { return waiting() };
    let rows: Vec<R> = v
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let l = l.clone();
            row(
                "",
                "",
                own(48.0, move |ui, r, m| {
                    let th = ui.th;
                    let icon = m.icons.get(ui, &l.path, 28.0);
                    let b = Rect::from_center(r.x + 30.0, r.cy(), 28.0, 28.0);
                    match &icon {
                        Some(p) => ui.c.bitmap(p, b, 1.0),
                        None => ui.c.symbol(Sym::Apps, b.inset(3.0, 3.0), th.faint()),
                    }
                    let right = r.right() - 16.0;
                    let t = rect(right - 42.0, r.cy() - 12.0, 42.0, 24.0);
                    if ui.toggle(nth("login", i), t, &l.name, l.on) {
                        if let Some(q) = m.f.login.as_mut().and_then(|v| v.get_mut(i)) {
                            q.on = !l.on;
                        }
                        let l = l.clone();
                        m.act("", move || {
                            login::set(&l, !l.on);
                        });
                        ui.again();
                    }
                    let mut w = t.x - 12.0;
                    if l.removable() {
                        let x = rect(t.x - 38.0, r.cy() - 12.0, 24.0, 24.0);
                        let k = ui.touch(nth("remove login", i), x, &format!("Remove {}", l.name));
                        if k.hover {
                            ui.c.fill_round(x, 12.0, th.ink.alpha(0.09));
                        }
                        ui.c.symbol(Sym::Minus, x.inset(5.0, 5.0), th.dim());
                        w = x.x - 8.0;
                        if k.clicked {
                            let l = l.clone();
                            m.confirm(
                                ASK_FORGET,
                                format!("Take “{}” off the list?", l.name),
                                "The program itself stays.",
                                "Remove",
                                move |m| {
                                    m.act("", move || {
                                        login::remove(&l);
                                    });
                                },
                            );
                        }
                    }
                    let x = r.x + 54.0;
                    let note = if l.shared { "For everyone. Changing it takes an administrator." } else { "" };
                    let (y, h) = if note.is_empty() { (r.y, r.h) } else { (r.y + 6.0, 19.0) };
                    ui.text(&l.name, rect(x, y, w - x, h), Style::new(13.0).medium(), th.ink);
                    ui.text(note, rect(x, r.y + 25.0, w - x, 16.0), Style::new(11.5), th.dim());
                }),
            )
        })
        .collect();
    vec![
        group(
            "",
            vec![row(
                "Open at login",
                "These start by themselves when you sign in.",
                button("Add…", |m| {
                    m.choose = Some(dialogs::Ask {
                        win: m.hwnd,
                        about: CHOOSE_LOGIN,
                        title: "Open at Login".into(),
                        dir: std::env::var("ProgramFiles").unwrap_or_default(),
                        kinds: vec![("Programs".into(), "*.exe;*.lnk;*.bat;*.cmd".into()), ("All files".into(), "*.*".into())],
                        ..Default::default()
                    });
                }),
            )],
        ),
        group("", rows),
    ]
}

// ---- Programs ----------------------------------------------------------------------------------

pub const FILTER: Id = tag("find a program");

pub fn find_programs(m: &mut Model) {
    m.find("programs", programs::list, |m, v| m.f.programs = Some(v));
}

pub fn apps(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.programs else { return waiting() };
    let what = m.filter.to_lowercase();
    let count = v.len();
    let find = own(52.0, move |ui, r, m| {
        ui.search(FILTER, rect(r.x + 12.0, r.cy() - 14.0, 240.0, 28.0), "Search");
        m.filter = ui.st.text(FILTER).to_string();
        ui.text(&format!("{count} apps"), rect(r.right() - 160.0, r.y, 144.0, r.h), Style::new(12.5).right(), ui.th.dim());
    });
    let rows: Vec<R> = v
        .iter()
        .enumerate()
        .filter(|p| what.is_empty() || p.1.name.to_lowercase().contains(&what) || p.1.by.to_lowercase().contains(&what))
        .map(|(i, p)| {
            let p = p.clone();
            row(
                "",
                "",
                own(50.0, move |ui, r, m| {
                    let th = ui.th;
                    let icon = m.icons.get(ui, &p.icon, 30.0);
                    let b = Rect::from_center(r.x + 31.0, r.cy(), 30.0, 30.0);
                    match &icon {
                        Some(q) => ui.c.bitmap(q, b, 1.0),
                        None => ui.c.symbol(Sym::Apps, b.inset(4.0, 4.0), th.faint()),
                    }
                    let w = ui.button_width("Uninstall…");
                    let k = rect(r.right() - 16.0 - w, r.cy() - 13.5, w, 27.0);
                    if ui.button_as(nth("uninstall", i), k, "Uninstall…", Tone::Plain, true) {
                        let p = p.clone();
                        let text =
                            if p.is_package() { "It is removed for you, with its settings." } else { "Its own uninstaller opens next." };
                        m.confirm(ASK_UNINSTALL, format!("Uninstall “{}”?", p.name), text, "Uninstall", move |m| {
                            let name = p.name.clone();
                            m.find(
                                "uninstall",
                                move || p.uninstall(),
                                move |m, r| {
                                    if let Err(e) = r {
                                        m.tell(format!("“{name}” could not be uninstalled"), e);
                                    }
                                    m.stale = Some(crate::sys::win::now() + 1.0);
                                },
                            );
                        });
                    }
                    let more = if p.size > 0 { size(p.size) } else { String::new() };
                    ui.text(&more, rect(k.x - 96.0, r.y, 84.0, r.h), Style::new(12.5).right().tabular(), th.dim());
                    let x = r.x + 58.0;
                    ui.text(&p.name, rect(x, r.y + 7.0, k.x - 108.0 - x, 19.0), Style::new(13.0).medium(), th.ink);
                    let note =
                        [p.by.as_str(), p.version.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                    ui.text(&note, rect(x, r.y + 26.0, k.x - 108.0 - x, 16.0), Style::new(11.5), th.dim());
                }),
            )
        })
        .collect();
    let mut first = group("", vec![row("", "", find)]);
    first.bare = true;
    vec![
        first,
        group("", rows),
        group(
            "",
            vec![
                row("Which app opens what", "", windows("Default apps", "ms-settings:defaultapps")),
                row("Optional features of Windows", "", windows("", "ms-settings:optionalfeatures")),
            ],
        ),
    ]
}

// ---- Date and time -----------------------------------------------------------------------------

pub fn find_time(m: &mut Model) {
    m.find("clock", time::clock, |m, v| m.f.clock = Some(v));
}

pub fn date_time(m: &Model) -> Vec<G> {
    let Some(c) = &m.f.clock else { return waiting() };
    let now = own(58.0, |ui, r, _| {
        use crate::sys::clock;
        let t = clock::local();
        ui.text(&clock::long_date(&t), rect(r.x + 16.0, r.y, r.w * 0.6, r.h), Style::new(14.0).medium(), ui.th.ink);
        ui.text(&clock::time(&t, true), rect(r.x, r.y, r.w - 16.0, r.h), Style::new(17.0).semi().right().tabular(), ui.th.ink);
    });
    let zone = c.zones.get(c.zone).map_or(String::new(), |z| z.name.clone());
    vec![
        group("", vec![row("", "", now)]),
        group(
            "",
            vec![
                row(
                    "24-hour time",
                    "In Windows, and in every app that asks Windows.",
                    toggle(c.day, |m, v| {
                        if let Some(c) = &mut m.f.clock {
                            c.day = v;
                        }
                        m.act("", move || time::set_day_clock(v));
                    }),
                ),
                row("Date in the menu bar", "", set(m, |s| &mut s.bar.date)),
                row("Seconds in the menu bar", "", set(m, |s| &mut s.bar.seconds)),
            ],
        ),
        group(
            "",
            vec![
                row("Time zone", zone, go("", "zones")),
                row(
                    "Set the time by itself",
                    if c.synced {
                        format!("Asks {}.", if c.server.is_empty() { "a time server" } else { &c.server })
                    } else {
                        "Off".into()
                    },
                    windows("In Windows Settings", "ms-settings:dateandtime"),
                ),
            ],
        ),
    ]
}

pub const ZONE: Id = tag("find a time zone");

pub fn zones(m: &Model) -> Vec<G> {
    let Some(c) = &m.f.clock else { return waiting() };
    let what = m.filter.to_lowercase();
    let find = own(46.0, |ui, r, m| {
        ui.search(ZONE, rect(r.x + 12.0, r.cy() - 14.0, 300.0, 28.0), "City or region");
        m.filter = ui.st.text(ZONE).to_string();
    });
    let rows = c.zones.iter().enumerate().filter(|z| what.is_empty() || z.1.name.to_lowercase().contains(&what)).map(|(i, z)| {
        let key = z.key.clone();
        row(
            z.name.clone(),
            "",
            Ctl::Pick(
                i == c.zone,
                Box::new(move |m: &mut Model, _: &mut crate::ctx::Ctx, _| {
                    if let Some(c) = &mut m.f.clock {
                        c.zone = i;
                    }
                    let key = key.clone();
                    m.act("zone", move || {
                        time::set_zone(&key);
                    });
                }),
            ),
        )
    });
    let mut first = group("", vec![row("", "", find)]);
    first.bare = true;
    vec![first, group("", rows.collect())]
}

// ---- Language and region -----------------------------------------------------------------------

pub fn find_region(m: &mut Model) {
    m.find("region", time::region, |m, v| m.f.region = Some(v));
}

pub fn language(m: &Model) -> Vec<G> {
    let Some(r) = &m.f.region else { return waiting() };
    let langs = r.languages.iter().enumerate().map(|(i, l)| row(l.clone(), if i == 0 { "First choice" } else { "" }, Ctl::Nothing));
    let mut rows: Vec<R> = langs.collect();
    if rows.is_empty() {
        rows.push(row(r.language.clone(), "", Ctl::Nothing));
    }
    rows.push(row("", "", button("Add or Arrange…", |m| m.windows("ms-settings:regionlanguage"))));
    vec![
        group("Preferred languages", rows),
        group(
            "",
            vec![
                row("Region", "", windows(r.region.clone(), "ms-settings:regionformatting")),
                row(
                    "First day of the week",
                    "",
                    popup(time::days(), time::first_day(), |m, i| m.act("", move || time::set_first_day(i as u32))),
                ),
                row(
                    "Measurement system",
                    "",
                    segment(&["Metric", "US"], !r.metric as usize, |m, i| {
                        if let Some(r) = &mut m.f.region {
                            r.metric = i == 0;
                        }
                        m.act("", move || time::set_metric(i == 0));
                    }),
                ),
            ],
        ),
        group(
            "How things are written here",
            vec![row("Date", "", info(r.date.clone())), row("Time", "", info(r.time.clone())), row("Numbers", "", info(r.number.clone()))],
        ),
    ]
}

// ---- Wapples -----------------------------------------------------------------------------------

pub fn wapples(m: &Model) -> Vec<G> {
    let running = crate::sys::core::running();
    let main = vec![
        row(
            "Open at login",
            "",
            toggle(autostart::enabled(), |m, v| {
                autostart::set(v);
                m.stale = Some(crate::sys::win::now());
            }),
        ),
        row("Hide the Windows taskbar", "It comes back whenever Wapples is not running.", set(m, |s| &mut s.hide_taskbar)),
    ];
    let apps = ours::ALL.iter().map(|o| {
        let on = !m.cfg.originals.iter().any(|q| q == o.id);
        row(
            o.name,
            if o.of.is_empty() { "An assistant that runs on this PC".into() } else { format!("Instead of {}", o.of) },
            toggle(on, move |m, v| {
                m.edit(|s| {
                    s.originals.retain(|q| q != o.id);
                    if !v {
                        s.originals.push(o.id.into());
                    }
                })
            }),
        )
    });
    let mut out = vec![
        group("", main),
        group("In place of Windows’ own apps", apps.collect())
            .note("Windows’ own are still there. Right-click one of these in the dock to open the original."),
        group(
            "",
            vec![
                row(
                    "Windows’ shortcuts lead to them",
                    "Win + I, Ctrl + Shift + Esc, Win + Shift + S, Win + H and the Copilot key.",
                    set(m, |s| &mut s.keys),
                ),
                row(
                    "Colors for Terminal",
                    "From the next time it starts. What you chose there yourself stays.",
                    set(m, |s| &mut s.terminal),
                ),
            ],
        ),
    ];
    if running {
        out.push(group(
            "",
            vec![
                row(
                    "Quit Wapples",
                    "Puts the taskbar, title bars and wallpaper back.",
                    button("Quit", |m| {
                        m.act("", || {
                            crate::sys::core::ask_main(crate::app::ipc::QUIT, "");
                        })
                    }),
                ),
                row(
                    "Reset all settings",
                    "Keeps your dock.",
                    button("Reset…", |m| {
                        m.confirm(
                            ASK_RESET,
                            "Reset all of Wapples’ settings?".into(),
                            "Your dock and your files stay as they are.",
                            "Reset",
                            |m| {
                                m.act("", || {
                                    crate::sys::core::ask_main(crate::app::ipc::RESET, "");
                                })
                            },
                        )
                    }),
                ),
            ],
        ));
    }
    out.push(group(
        "About",
        vec![
            row("Version", "", info(env!("CARGO_PKG_VERSION"))),
            row("Running on", "", info(crate::sys::status::os_name())),
            row("Typeface", "Inter, by The Inter Project Authors, under the SIL Open Font License 1.1.", Ctl::Nothing),
            row("Independent project", "Not made by, or connected with, Apple or Microsoft.", Ctl::Nothing),
        ],
    ));
    out
}

// ---- Everything else ---------------------------------------------------------------------------

pub fn rest(_: &Model) -> Vec<G> {
    let many = |title: &str, v: &[(&str, &'static str)]| group(title, v.iter().map(|(n, l)| row(*n, "", windows("", l))).collect());
    vec![
        hero(Sym::Window, 0x3b82f6, "Windows Settings", "Everything that has no page of its own here. It opens in Windows’ own Settings."),
        group("", vec![row("All settings", "", windows("", "ms-settings:"))]),
        many(
            "System",
            &[
                ("Snap and multitasking", "ms-settings:multitasking"),
                ("Clipboard history", "ms-settings:clipboard"),
                ("Remote Desktop", "ms-settings:remotedesktop"),
                ("Nearby sharing", "ms-settings:crossdevice"),
                ("Projecting to this PC", "ms-settings:project"),
                ("Optional features", "ms-settings:optionalfeatures"),
                ("Troubleshoot", "ms-settings:troubleshoot"),
                ("Reset and recovery", "ms-settings:recovery"),
                ("Activation", "ms-settings:activation"),
                ("For developers", "ms-settings:developers"),
            ],
        ),
        many(
            "Devices and network",
            &[
                ("Pen and Windows Ink", "ms-settings:pen"),
                ("AutoPlay", "ms-settings:autoplay"),
                ("USB", "ms-settings:usb"),
                ("Your phone", "ms-settings:mobile-devices"),
                ("VPN", "ms-settings:network-vpn"),
                ("Proxy", "ms-settings:network-proxy"),
                ("Mobile hotspot", "ms-settings:network-mobilehotspot"),
                ("Data usage", "ms-settings:datausage"),
            ],
        ),
        many(
            "Accounts and apps",
            &[
                ("Sign-in options", "ms-settings:signinoptions"),
                ("Email and accounts", "ms-settings:emailandaccounts"),
                ("Family", "ms-settings:family-group"),
                ("Backup", "ms-settings:backup"),
                ("Work or school", "ms-settings:workplace"),
                ("Default apps", "ms-settings:defaultapps"),
                ("Offline maps", "ms-settings:maps"),
            ],
        ),
        many(
            "Gaming",
            &[
                ("Game Bar", "ms-settings:gaming-gamebar"),
                ("Captures", "ms-settings:gaming-gamedvr"),
                ("Game Mode", "ms-settings:gaming-gamemode"),
            ],
        ),
    ]
}

// ---- Users -------------------------------------------------------------------------------------

pub fn find_users(m: &mut Model) {
    m.find("people", people::everybody, |m, v| m.f.people = Some(v));
}

/// A round picture of somebody, or the first letters of the name.
pub fn face(ui: &Ui, m: &mut Model, p: &people::Person, b: Rect) {
    if p.me {
        if m.face.is_none() {
            let px = p.picture.as_ref().and_then(|f| {
                let n = (96.0 * ui.c.scale()) as u32;
                image::load_exact(&image::wic_factory().ok()?, Path::new(f), n, n).ok()
            });
            m.face = Some(px.and_then(|px| image::to_bitmap(&px, &ui.cx.gpu).ok()));
        }
        if let Some(Some(f)) = &m.face {
            return ui.c.bitmap_round(f, b, b.w * 0.5, 1.0);
        }
    }
    let first: String = p.name.split_whitespace().take(2).filter_map(|w| w.chars().next()).collect::<String>().to_uppercase();
    ui.c.circle(b.cx(), b.cy(), b.w * 0.5, hex(0x9aa3b2));
    ui.text(&first, b, Style::new(b.w * 0.38).semi().center(), Color::WHITE);
}

fn standing(p: &people::Person) -> &'static str {
    if p.admin {
        "Administrator"
    } else {
        "Standard"
    }
}

pub fn users(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.people else { return waiting() };
    let rows = v.iter().enumerate().map(|(i, p)| {
        let p = p.clone();
        row(
            "",
            "",
            own(54.0, move |ui, r, m| {
                let th = ui.th;
                let t = if p.me { ui.touch(nth("person", i), r, &p.name) } else { Touch::default() };
                if t.hover {
                    ui.c.fill_round(r.inset(5.0, 4.0), 9.0, th.ink.alpha(0.05));
                }
                face(ui, m, &p, Rect::from_center(r.x + 33.0, r.cy(), 34.0, 34.0));
                ui.text(&p.name, rect(r.x + 62.0, r.y + 9.0, r.w - 120.0, 19.0), Style::new(13.0).medium(), th.ink);
                ui.text(standing(&p), rect(r.x + 62.0, r.y + 28.0, r.w - 120.0, 16.0), Style::new(11.5), th.dim());
                if p.me {
                    ui.c.symbol_w(Sym::Right, rect(r.right() - 27.0, r.cy() - 6.0, 12.0, 12.0), th.ink.alpha(0.35), 1.5);
                }
                if t.clicked {
                    m.go("account");
                }
            }),
        )
    });
    vec![
        group("", rows.collect()),
        group(
            "",
            vec![
                row("Add, change or remove accounts", "", windows("In Windows Settings", "ms-settings:otherusers")),
                row("Family", "", windows("", "ms-settings:family-group")),
            ],
        ),
    ]
}

pub fn account(m: &Model) -> Vec<G> {
    let Some(p) = m.f.people.iter().flatten().find(|p| p.me).cloned() else { return waiting() };
    let q = p.clone();
    let picture = own(150.0, move |ui, r, m| {
        face(ui, m, &q, Rect::from_center(r.cx(), r.y + 54.0, 88.0, 88.0));
        ui.text(&q.name, rect(r.x, r.y + 106.0, r.w, 24.0), Style::new(17.0).semi().center(), ui.th.ink);
        ui.text(
            q.online.as_deref().unwrap_or("Account on this PC"),
            rect(r.x, r.y + 128.0, r.w, 18.0),
            Style::new(12.0).center(),
            ui.th.dim(),
        );
    });
    let mut first = group("", vec![row("", "", picture)]);
    first.bare = true;
    vec![
        first,
        group(
            "",
            vec![
                row("Account name", "", info(p.login.clone())),
                row("Kind", "", info(standing(&p))),
                row("Picture", "", windows("Change", "ms-settings:yourinfo")),
                row("Password, PIN, face and fingerprint", "", windows("", "ms-settings:signinoptions")),
                row("Email and other accounts", "", windows("", "ms-settings:emailandaccounts")),
            ],
        ),
        group("", vec![row("Users", "Everybody who can sign in on this PC.", go("", "users"))]),
    ]
}

// ---- Privacy and security ----------------------------------------------------------------------

pub fn find_privacy(m: &mut Model) {
    m.find("safety", safety::safety, |m, v| m.f.safety = Some(v));
}

pub fn privacy(m: &Model) -> Vec<G> {
    let Some(s) = &m.f.safety else { return waiting() };
    let sym = |name: &str| match name {
        "Location" => (Sym::Place, 0x3b82f6u32),
        "Camera" => (Sym::Camera, 0x35a96b),
        "Microphone" => (Sym::Mic, 0xee8a3a),
        "Contacts" => (Sym::Users, 0x8a93a3),
        "Calendar" => (Sym::Calendar, 0xe5535f),
        "Pictures" => (Sym::Picture, 0x35b3c9),
        "Screen recording" => (Sym::Capture, 0x7a6ff0),
        "All files" => (Sym::Drive, 0x59626f),
        _ => (Sym::Folder, 0x4f8df5),
    };
    let gates = s.gates.iter().map(|g| {
        let (s, c) = sym(g.name);
        let note = match &g.last {
            Some((who, true)) => format!("In use by {who}"),
            Some((who, false)) => format!("Last used by {who}"),
            None => String::new(),
        };
        let page = format!("ms-settings:{}", g.page);
        let lead = Ctl::Go(
            if g.open { "Allowed" } else { "Off" }.into(),
            Box::new(move |m: &mut Model, _: &mut crate::ctx::Ctx, _| m.windows(&page)),
        );
        row(g.name, note, lead).mark(Mark::Tile(s, c))
    });
    let state = |name: &str, s: safety::State, good: &str, poor: &str| {
        let (word, c) = match s {
            safety::State::Good => (good, Some(GREEN)),
            safety::State::Poor => (poor, Some(0xf04438)),
            safety::State::Unknown => ("Windows does not say", None),
        };
        row(name, "", Ctl::Go(word.into(), Box::new(|m: &mut Model, _: &mut crate::ctx::Ctx, _| m.windows("windowsdefender:"))))
            .mark(Mark::Dot(c))
    };
    vec![
        group("Privacy", gates.collect()).note("Windows itself decides what an app may use, so a click leads to its own page about it."),
        group(
            "Security",
            vec![
                state("Virus protection", s.virus, "On", "Needs attention"),
                state("Firewall", s.firewall, "On", "Off"),
                state("Asking before big changes", s.control, "On", "Off"),
                row("Encryption of the disk", "", windows("", "ms-settings:deviceencryption")).mark(Mark::Dot(None)),
                row("Find my device", "", windows("", "ms-settings:findmydevice")).mark(Mark::Dot(None)),
            ],
        ),
        group("", vec![row("What Microsoft is told", "", windows("In Windows Settings", "ms-settings:privacy-feedback"))]),
    ]
}

// ---- Welcome -----------------------------------------------------------------------------------

pub fn welcome(m: &Model) -> Vec<G> {
    let point = |name: &str, note: &str, s: Sym, c: u32| row(name, note, Ctl::Nothing).mark(Mark::Tile(s, c));
    vec![
        group(
            "",
            vec![
                point("Dock", "Your apps, along the bottom. Right-click any icon for more.", Sym::DockBar, 0x7a6ff0),
                point("Menu bar", "The active app’s menus, your tray icons and the clock.", Sym::TopBar, 0x5a6272),
                point("Search", "Press Alt + Space for apps, files, sums and settings.", Sym::Search, 0xe5618a),
                point("Finder", "For your files. Press Space on one for a quick look.", Sym::Folder, 0x3b82f6),
                point("Everything Windows", "The Windows key, Snap, Task View and notifications work as before.", Sym::Window, 0xf08a4b),
            ],
        ),
        group("Wallpaper", vec![super::looks::walls(m)]),
        group(
            "",
            vec![
                row("Open at login", "", toggle(autostart::enabled(), |_, v| autostart::set(v))),
                row(
                    "To go back",
                    "Choose Quit Wapples from the menu at the top left. Windows returns to exactly how it was.",
                    Ctl::Buttons(
                        vec![("Get Started".into(), Tone::Main, true)],
                        Box::new(|m: &mut Model, _: &mut crate::ctx::Ctx, _| m.close = true),
                    ),
                ),
            ],
        ),
    ]
}
