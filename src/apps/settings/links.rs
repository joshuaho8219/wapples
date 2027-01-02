//! Wi-Fi, Bluetooth, network, battery and sound.

use super::model::*;
use super::rows::*;
use crate::geom::*;
use crate::gfx::*;
use crate::sys::pc::*;
use crate::sys::services::{radios, RadioWhich};
use crate::ui::form::*;
use crate::ui::kit::*;

const BLUE: u32 = 0x3b82f6;
const GREEN: u32 = 0x35b556;

// ---- Wi-Fi -------------------------------------------------------------------------------------

pub fn find_wifi(m: &mut Model) {
    m.find("radios", || radios(None), |m, v| m.f.radios = Some(v));
    m.find(
        "wifi",
        || {
            let first = wifi::look();
            wifi::scan();
            (first, wifi::joined())
        },
        |m, (w, j)| (m.f.wifi, m.f.joined) = (Some(w), j),
    );
}

/// How strong it is, and whether it has a lock on it.
fn strength(ui: &Ui, right: f32, cy: f32, signal: u32, locked: bool) {
    let (on, off) = (ui.th.ink.alpha(0.75), ui.th.ink.alpha(0.20));
    let b = rect(right - 18.0, cy - 9.0, 18.0, 18.0);
    for (i, s) in [Sym::WifiDot, Sym::WifiNear, Sym::WifiMid, Sym::WifiFar].into_iter().enumerate() {
        ui.c.symbol(s, b, if signal >= i as u32 * 25 { on } else { off });
    }
    if locked {
        ui.c.symbol(Sym::Lock, rect(b.x - 21.0, cy - 7.5, 15.0, 15.0), ui.th.ink.alpha(0.6));
    }
}

fn net_row(n: &wifi::Net, i: usize, joining: bool) -> R {
    let n = n.clone();
    row(
        "",
        "",
        own(43.0, move |ui, r, m| {
            let th = ui.th;
            let t = ui.touch(nth("network", i), r, &n.name);
            if t.hover {
                ui.c.fill_round(r.inset(5.0, 4.0), 9.0, th.ink.alpha(if t.down { 0.09 } else { 0.05 }));
            }
            if n.joined {
                ui.c.symbol_w(Sym::Check, rect(r.x + 14.0, r.cy() - 7.0, 14.0, 14.0), th.accent, 1.4);
            }
            ui.text(&n.name, rect(r.x + 36.0, r.y, r.w - 190.0, r.h), Style::new(13.0).medium(), th.ink);
            let state = if joining {
                "Joining…"
            } else if n.joined {
                "Connected"
            } else {
                ""
            };
            ui.text(state, rect(r.right() - 200.0, r.y, 134.0, r.h), Style::new(12.5).right(), th.dim());
            strength(ui, r.right() - 16.0, r.cy(), n.signal, n.kind != wifi::Kind::Open);
            if t.clicked && !joining {
                pick_net(m, &n);
            }
        }),
    )
}

fn pick_net(m: &mut Model, n: &wifi::Net) {
    if n.joined {
        return m.go_sub("link", "Wi-Fi");
    }
    match n.kind {
        _ if n.known => m.join(n.clone(), None),
        wifi::Kind::Open => m.join(n.clone(), None),
        // Names, certificates and the like are best left to the part of Windows that knows them all.
        wifi::Kind::Work => m.windows("ms-settings:network-wifi"),
        wifi::Kind::Password { .. } => {
            m.wanted = Some(n.clone());
            m.ask = Some(Alert {
                about: ASK_PASSWORD,
                title: format!("“{}” asks for a password", n.name),
                text: "Windows keeps it, and joins this network by itself from then on.".into(),
                buttons: vec![("Join".into(), Tone::Main), ("Cancel".into(), Tone::Plain)],
                field: Some((PASSWORD, "Password", true)),
            });
        }
    }
}

pub fn wifi(m: &Model) -> Vec<G> {
    let Some(w) = &m.f.wifi else { return waiting() };
    if *w == wifi::Wifi::Missing {
        return vec![hero(Sym::WifiOff, 0x8a93a3, "No Wi-Fi", "This PC has none, or it is switched off by a key or a switch of its own.")];
    }
    let on = *w != wifi::Wifi::Off;
    let mut out =
        vec![group("", vec![row("Wi-Fi", "", toggle(on, |m, v| m.radio(RadioWhich::Wifi, v))).mark(Mark::Tile(Sym::Wifi, BLUE))])];
    match w {
        wifi::Wifi::Hidden => out.push(
            group(
                "",
                vec![row(
                    "Networks nearby are hidden",
                    "Windows shows them to programs only while location services are on.",
                    button("Location…", |m| m.windows("ms-settings:privacy-location")),
                )],
            )
            .note("The list in the menu bar’s Control Center, and the one in Windows, work either way."),
        ),
        wifi::Wifi::On(all) => {
            let joining = |n: &wifi::Net| m.joining.as_ref() == Some(&n.name);
            let of = |known: bool| -> Vec<R> {
                all.iter().enumerate().filter(|n| (n.1.known || n.1.joined) == known).map(|(i, n)| net_row(n, i, joining(n))).collect()
            };
            let (known, other) = (of(true), of(false));
            if !known.is_empty() {
                out.push(group("Known networks", known));
            }
            if !other.is_empty() {
                out.push(group("Other networks", other));
            }
            if all.is_empty() {
                out.extend(note_page("Looking for networks…"));
            }
        }
        _ => {}
    }
    out.push(group(
        "",
        vec![
            row("Known networks", "", go("", "networks")),
            row("Share this PC’s connection", "", windows("Mobile hotspot", "ms-settings:network-mobilehotspot")),
        ],
    ));
    out
}

pub fn find_networks(m: &mut Model) {
    m.find("saved", wifi::saved, |m, v| m.f.saved = Some(v));
}

pub fn networks(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.saved else { return waiting() };
    if v.is_empty() {
        return note_page("This PC has not joined any network yet.");
    }
    let rows = v.iter().enumerate().map(|(i, s)| {
        let s = s.clone();
        row(
            "",
            "",
            own(43.0, move |ui, r, m| {
                let th = ui.th;
                ui.text(&s.name, rect(r.x + 16.0, r.y, r.w - 290.0, r.h), Style::new(13.0).medium(), th.ink);
                let w = ui.button_width("Forget");
                let b = rect(r.right() - 16.0 - w, r.cy() - 13.5, w, 27.0);
                if ui.button_as(nth("forget", i), b, "Forget", Tone::Plain, true) {
                    let name = s.name.clone();
                    let text = "This PC no longer joins it by itself, and asks for the password the next time.";
                    m.confirm(ASK_FORGET, format!("Forget “{name}”?"), text, "Forget", move |m| {
                        m.act("", move || {
                            wifi::forget(&name);
                        });
                    });
                }
                let t = rect(b.x - 54.0, r.cy() - 12.0, 42.0, 24.0);
                ui.text("Join by itself", rect(t.x - 110.0, r.y, 100.0, r.h), Style::new(12.0).right(), th.dim());
                if ui.toggle(nth("auto", i), t, &format!("Join {}", s.name), s.auto) {
                    let (name, on) = (s.name.clone(), !s.auto);
                    if let Some(q) = m.f.saved.as_mut().and_then(|v| v.iter_mut().find(|q| q.name == name)) {
                        q.auto = on;
                    }
                    m.act("", move || {
                        wifi::set_auto(&name, on);
                    });
                    ui.again();
                }
            }),
        )
    });
    vec![group("", rows.collect())]
}

// ---- Bluetooth ---------------------------------------------------------------------------------

pub fn find_bluetooth(m: &mut Model) {
    m.find("radios", || radios(None), |m, v| m.f.radios = Some(v));
    m.find("bluetooth", bluetooth::paired, |m, v| m.f.devices = Some(v));
    // Whatever wants to be paired is looked for as long as somebody is on this page.
    if !m.finding("nearby") {
        let (here, tell) = (m.while_here(), m.teller());
        let look = move || {
            let Some(s) = bluetooth::Search::start(|| {}) else { return };
            let mut last = vec![];
            while here() {
                std::thread::sleep(std::time::Duration::from_millis(400));
                let now = s.found();
                if now != last {
                    last = now.clone();
                    tell(Box::new(move |m: &mut Model| m.f.nearby = now));
                }
            }
        };
        m.find("nearby", look, |m, _| m.f.nearby.clear());
    }
}

/// Pair with a device that was found near by.
fn pair(m: &mut Model, d: &bluetooth::Device) {
    let (id, name) = (d.id.clone(), d.name.clone());
    m.pairing = Some(id.clone());
    let (tx, rx) = std::sync::mpsc::channel::<Option<String>>();
    let (rx, tell, title) = (std::sync::Mutex::new(rx), m.teller(), name.clone());
    // Most have no question. For the others, somebody has to answer here.
    let ask = move |q: bluetooth::Question| {
        let (tx, title) = (tx.clone(), title.clone());
        tell(Box::new(move |m: &mut Model| m.ask_pairing(&title, q, tx)));
        rx.lock().ok()?.recv_timeout(std::time::Duration::from_secs(40)).ok().flatten()
    };
    m.find(
        "pair",
        move || bluetooth::pair(&id, ask),
        move |m, r| {
            (m.pairing, m.answer, m.stale) = (None, None, Some(crate::sys::win::now()));
            if let Err(e) = r {
                if !e.is_empty() {
                    m.tell(format!("“{name}” could not be connected"), e);
                }
            }
        },
    );
}

fn symbol(k: bluetooth::Kind) -> Sym {
    match k {
        bluetooth::Kind::Audio => Sym::Headphones,
        bluetooth::Kind::Keys => Sym::Keyboard,
        bluetooth::Kind::Mouse => Sym::Mouse,
        bluetooth::Kind::Phone => Sym::Phone,
        bluetooth::Kind::Computer => Sym::Laptop,
        bluetooth::Kind::Game => Sym::Game,
        bluetooth::Kind::Other => Sym::Bluetooth,
    }
}

pub fn bluetooth(m: &Model) -> Vec<G> {
    let Some(r) = m.f.radios else { return waiting() };
    let Some(on) = r.bluetooth else {
        return vec![hero(
            Sym::Bluetooth,
            0x8a93a3,
            "No Bluetooth",
            "This PC has none, or it is switched off by a key or a switch of its own.",
        )];
    };
    let mut out = vec![group(
        "",
        vec![row("Bluetooth", "Headphones, keyboards, mice, phones and more.", toggle(on, |m, v| m.radio(RadioWhich::Bluetooth, v)))
            .mark(Mark::Tile(Sym::Bluetooth, BLUE))],
    )];
    if !on {
        return out;
    }
    let rows: Vec<R> =
        m.f.devices
            .iter()
            .flatten()
            .map(|d| {
                // AirPods have a page of their own, and can be connected from here.
                if let Some((words, label, order, key)) = super::pods::in_list(m, &d.name) {
                    let act = move |m: &mut Model, i: usize| match i {
                        0 => m.act("", {
                            let o = order.clone();
                            move || {
                                crate::sys::pods::share::ask(&o);
                            }
                        }),
                        _ => m.go_sub("pods", &key),
                    };
                    let both = buttons(&[(label, Tone::Plain), ("Settings…", Tone::Plain)], act);
                    return row(d.name.clone(), words, both).mark(Mark::Plain(Sym::Pods));
                }
                let (id, name) = (d.id.clone(), d.name.clone());
                let forget = button("Forget…", move |m| {
                    let id = id.clone();
                    m.confirm(
                        ASK_FORGET,
                        format!("Forget “{name}”?"),
                        "It has to be paired with this PC again before it can be used.",
                        "Forget",
                        move |m| {
                            m.act("", move || {
                                bluetooth::remove(&id);
                            });
                        },
                    );
                });
                row(d.name.clone(), if d.connected { "Connected" } else { "Not connected" }, forget).mark(Mark::Plain(symbol(d.kind)))
            })
            .collect();
    if !rows.is_empty() {
        out.push(group("My devices", rows));
    }
    let wizard = row(
        "Something is missing",
        "Windows’ own window finds devices of every kind.",
        // It has been the same one since Windows 7.
        button("Add…", |m| m.act("", || crate::sys::shell::open("DevicePairingWizard.exe", None, None))),
    );
    let mut near: Vec<R> =
        m.f.nearby
            .iter()
            .map(|d| {
                let pods = d.name.to_lowercase().contains("airpods");
                let sym = if pods { Sym::Pods } else { symbol(d.kind) };
                let ctl = if m.pairing.as_ref() == Some(&d.id) {
                    info("Connecting…")
                } else {
                    let d = d.clone();
                    button("Connect", move |m| pair(m, &d))
                };
                row(d.name.clone(), "", ctl).mark(Mark::Plain(sym)).when(m.pairing.is_none())
            })
            .collect();
    if near.is_empty() {
        near.push(row("Looking for devices…", "Put them in pairing mode. For AirPods, open their case and hold its button.", Ctl::Nothing));
    }
    near.push(wizard);
    out.push(group("Nearby devices", near));
    out
}

// ---- Network -----------------------------------------------------------------------------------

pub fn find_network(m: &mut Model) {
    m.find("links", net::links, |m, v| m.f.links = Some(v));
}

fn kind_name(k: net::Kind) -> (&'static str, Sym) {
    match k {
        net::Kind::Wifi => ("Wi-Fi", Sym::Wifi),
        net::Kind::Ethernet => ("Ethernet", Sym::Ethernet),
        net::Kind::Bluetooth => ("Bluetooth", Sym::Bluetooth),
        net::Kind::Vpn => ("VPN", Sym::Shield),
    }
}

pub fn network(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.links else { return waiting() };
    let rows: Vec<R> = v
        .iter()
        .map(|l| {
            let (kind, sym) = kind_name(l.kind);
            let state = match (l.up, l.kind) {
                (true, _) if l.router.is_empty() && l.kind != net::Kind::Vpn => "No internet",
                (true, _) => "Connected",
                (_, net::Kind::Ethernet) => "Not plugged in",
                _ => "Not connected",
            };
            let name = l.name.clone();
            let lead = Ctl::Go(state.into(), Box::new(move |m: &mut Model, _: &mut crate::ctx::Ctx, _| m.go_sub("link", &name)));
            row(if l.name.is_empty() { kind.to_string() } else { l.name.clone() }, l.device.clone(), lead)
                .mark(Mark::Tile(sym, if l.up { BLUE } else { 0x9aa1ad }))
        })
        .collect();
    let mut out = vec![];
    if rows.is_empty() {
        out.extend(note_page("This PC has nothing to connect with."));
    } else {
        out.push(group("", rows));
    }
    out.push(group(
        "",
        vec![
            row("VPN", "", windows("", "ms-settings:network-vpn")).mark(Mark::Tile(Sym::Shield, 0x59626f)),
            row("Proxy", "", windows("", "ms-settings:network-proxy")).mark(Mark::Tile(Sym::Globe, 0x59626f)),
            row("Airplane mode", "", windows("", "ms-settings:network-airplanemode")).mark(Mark::Tile(Sym::Airplane, 0xf08a4b)),
            row("Firewall", "", go("", "privacy")).mark(Mark::Tile(Sym::Lock, 0x59626f)),
        ],
    ));
    out
}

pub fn link(m: &Model) -> Vec<G> {
    let Some(v) = &m.f.links else { return waiting() };
    let named = |l: &&net::Link| l.name == m.here.sub || kind_name(l.kind).0 == m.here.sub;
    let Some(l) = v.iter().find(named) else { return note_page("This connection is gone.") };
    let list = |v: &[String]| if v.is_empty() { "None".to_string() } else { v.join("\n") };
    let many = |name: &str, v: &[String]| {
        // One below the other, since each can be long.
        let (name, s, n) = (name.to_string(), list(v), v.len().max(1) as f32);
        row(
            "",
            "",
            own(25.0 + 18.0 * n, move |ui, r, _| {
                ui.text(&name, rect(r.x + 16.0, r.y + 10.0, 160.0, 24.0), Style::new(13.0).medium(), ui.th.ink);
                for (i, line) in s.lines().enumerate() {
                    let q = rect(r.x + 180.0, r.y + 10.0 + i as f32 * 18.0, r.w - 196.0, 24.0);
                    ui.text(line, q, Style::new(13.0).right().tabular(), ui.th.dim());
                }
            }),
        )
    };
    let mut out = vec![];
    if let Some(j) = m.f.joined.as_ref().filter(|_| l.kind == net::Kind::Wifi && l.up) {
        out.push(group(
            "",
            vec![
                row("Network", "", info(j.name.clone())),
                row("Signal", "", info(format!("{} %", j.signal))),
                row("Security", "", info(j.security.clone())),
                row("Kind", "", info(j.kind.clone())),
                row("Speed", "Down and up.", info(format!("{} / {} Mbps", j.down, j.up))),
                row(
                    "",
                    "",
                    button("Disconnect", |m| {
                        m.act("", wifi::leave);
                        m.go("wifi");
                    }),
                ),
            ],
        ));
    }
    let mut rows = vec![row("State", "", info(if l.up { "Connected" } else { "Not connected" }))];
    if l.up {
        if l.kind != net::Kind::Wifi && l.speed > 0 {
            rows.push(row("Speed", "", info(net::speed(l.speed))));
        }
        rows.push(row("Configured", "", info(if l.dhcp { "By the router (DHCP)" } else { "By hand" })));
        rows.push(many("IP address", &l.v4));
        rows.push(many("Router", &l.router));
        rows.push(many("DNS servers", &l.dns));
        if !l.v6.is_empty() {
            rows.push(many("IPv6 addresses", &l.v6));
        }
    }
    if !l.mac.is_empty() {
        rows.push(row("Hardware address", "", info(l.mac.clone())));
    }
    rows.push(row("Adapter", "", info(l.device.clone())));
    out.push(group("", rows));
    out
}

// ---- Battery -----------------------------------------------------------------------------------

pub fn find_energy(m: &mut Model) {
    m.find("energy", energy::energy, |m, v| m.f.energy = Some(v));
}

const TIMES: [u32; 15] = [60, 120, 180, 300, 600, 900, 1200, 1500, 1800, 2700, 3600, 7200, 10800, 18000, 0];

pub fn energy(m: &Model) -> Vec<G> {
    let Some(e) = m.f.energy.clone() else { return waiting() };
    let b = e.battery;
    let mut out = vec![];
    if b.present {
        let note = match (b.plugged, b.charging, b.seconds_left) {
            (true, true, _) => "Charging".to_string(),
            (true, ..) => "Plugged in, not charging".into(),
            (_, _, Some(s)) => format!("About {} left", crate::logic::text::duration(s)),
            _ => "On battery".into(),
        };
        let level = own(66.0, move |ui, r, _| {
            let th = ui.th;
            let c = if b.percent <= 20 && !b.plugged { hex(0xf04438) } else { hex(GREEN) };
            ui.text(&format!("{} %", b.percent), rect(r.x + 16.0, r.y + 9.0, 100.0, 24.0), Style::new(17.0).semi().tabular(), th.ink);
            ui.text(&note, rect(r.x + 120.0, r.y + 9.0, r.w - 136.0, 24.0), Style::new(12.5).right(), th.dim());
            bar(ui, rect(r.x + 16.0, r.y + 42.0, r.w - 32.0, 11.0), &[(b.percent as f32 / 100.0, c)]);
        });
        let mut rows = vec![row("", "", level)];
        if let Some((full, new)) = e.health {
            let n = (full as f32 / new as f32 * 100.0).round().min(100.0);
            let note = if n >= 80.0 { "Holds about what it should." } else { "Holds clearly less than when it was new." };
            rows.push(row("Battery health", note, info(format!("{n} % of its first capacity"))));
        }
        if let Some(at) = e.saver_at {
            let v = [0u32, 10, 20, 30, 40, 50, 100];
            let names = v.iter().map(|p| match p {
                0 => "Never".into(),
                100 => "Always".into(),
                p => format!("At {p} %"),
            });
            let cur = v.iter().position(|p| *p >= at).unwrap_or(0);
            rows.push(row(
                "Save energy",
                "Less goes on in the background, and the screen is dimmer.",
                popup(names.collect(), cur, move |m, i| {
                    if let Some(e) = &mut m.f.energy {
                        e.saver_at = Some(v[i]);
                    }
                    m.act("saver", move || {
                        energy::set_saver_at(v[i]);
                    });
                }),
            ));
        }
        out.push(group("", rows));
    }
    if let Some(n) = e.effort {
        let c = segment(&["Save Energy", "Automatic", "High Power"], n, |m, i| {
            if let Some(e) = &mut m.f.energy {
                e.effort = Some(i);
            }
            m.act("effort", move || {
                energy::set_effort(i);
            });
        });
        out.push(group("", vec![row("Energy mode", "", c)]));
    }
    // One column of choices for when it is plugged in, and one for when it is not.
    type Pick = fn(&mut energy::Energy) -> &mut Option<energy::Both>;
    let both = |title: &str, get: Pick, set: fn(bool, u32) -> bool| -> Vec<R> {
        let mut e = e.clone();
        let Some((ac, dc)) = *get(&mut e) else { return vec![] };
        let one = |plugged: bool, cur: u32| {
            times(cur, &TIMES, move |m, t| {
                if let Some(v) = m.f.energy.as_mut().and_then(|e| get(e).as_mut()) {
                    *(if plugged { &mut v.0 } else { &mut v.1 }) = t;
                }
                m.act(if plugged { "ac" } else { "dc" }, move || {
                    set(plugged, t);
                });
            })
        };
        if b.present {
            vec![row(format!("{title} on battery"), "", one(false, dc)), row(format!("{title} when plugged in"), "", one(true, ac))]
        } else {
            vec![row(title, "", one(true, ac))]
        }
    };
    let screen = both("Turn display off", |e| &mut e.screen, energy::set_screen);
    let sleep = both("Put the PC to sleep", |e| &mut e.sleep, energy::set_sleep);
    out.push(group("When nobody is there", screen.into_iter().chain(sleep).collect()));
    const ACTIONS: [&str; 4] = ["Do Nothing", "Sleep", "Hibernate", "Shut Down"];
    let does = |title: &str, get: Pick, set: fn(bool, u32) -> bool| -> Vec<R> {
        let mut e = e.clone();
        let Some((ac, dc)) = *get(&mut e) else { return vec![] };
        let one = move |plugged: bool, cur: u32| {
            popup(ACTIONS.iter().map(|s| s.to_string()).collect(), cur.min(3) as usize, move |m, i| {
                if let Some(v) = m.f.energy.as_mut().and_then(|e| get(e).as_mut()) {
                    *(if plugged { &mut v.0 } else { &mut v.1 }) = i as u32;
                }
                m.act(if plugged { "does ac" } else { "does dc" }, move || {
                    set(plugged, i as u32);
                });
            })
        };
        if b.present {
            vec![row(format!("{title} on battery"), "", one(false, dc)), row(format!("{title} when plugged in"), "", one(true, ac))]
        } else {
            vec![row(title, "", one(true, ac))]
        }
    };
    let mut buttons = does("Closing the lid", |e| &mut e.lid, energy::set_lid);
    buttons.extend(does("Pressing the power button", |e| &mut e.button, energy::set_button));
    if !buttons.is_empty() {
        out.push(group("Lid and power button", buttons));
    }
    if b.present {
        out.push(group("", vec![row("What uses the battery", "", windows("", "ms-settings:batterysaver-usagedetails"))]));
    }
    out
}

// ---- Sound -------------------------------------------------------------------------------------

pub fn find_sound(m: &mut Model) {
    m.find(
        "sound",
        || (sound::ports(false), sound::ports(true), sound::level(false), sound::level(true), sound::voices(), sound::alerts()),
        |m, v| {
            let f = &mut m.f;
            (f.outputs, f.inputs, f.level, f.input, f.voices, f.alerts) = (Some(v.0), Some(v.1), v.2, v.3, v.4, v.5);
        },
    );
}

fn ports(v: &[sound::Port], input: bool) -> Vec<R> {
    v.iter()
        .map(|p| {
            let id = p.id.clone();
            let pick = Ctl::Pick(
                p.main,
                Box::new(move |m: &mut Model, _: &mut crate::ctx::Ctx, _| {
                    let list = if input { &mut m.f.inputs } else { &mut m.f.outputs };
                    list.iter_mut().flatten().for_each(|q| q.main = q.id == id);
                    let id = id.clone();
                    m.act("port", move || {
                        sound::choose(&id);
                    });
                }),
            );
            let low = format!("{} {}", p.name, p.of).to_lowercase();
            let sym = match input {
                true => Sym::Mic,
                _ if ["head", "ear", "buds", "pods"].iter().any(|w| low.contains(w)) => Sym::Headphones,
                _ => Sym::Speaker,
            };
            row(p.name.clone(), p.of.clone(), pick).mark(Mark::Plain(sym))
        })
        .collect()
}

pub fn sound(m: &Model) -> Vec<G> {
    let (Some(o), Some(i)) = (&m.f.outputs, &m.f.inputs) else { return waiting() };
    let mut out = vec![];
    let mut rows = ports(o, false);
    if rows.is_empty() {
        rows.push(row("Nothing to play sound with", "Plug in speakers or headphones.", Ctl::Nothing));
    }
    if let Some(l) = &m.f.level {
        rows.push(row(
            "Volume",
            "",
            slider(l.volume, ("", ""), |m, v| {
                if let Some(l) = &mut m.f.level {
                    (l.volume, l.muted) = (v, l.muted && v <= 0.0);
                }
                m.act("volume", move || sound::set_level(false, v));
            }),
        ));
        if let Some(b) = l.balance {
            rows.push(row(
                "Balance",
                "",
                slider((b + 1.0) * 0.5, ("Left", "Right"), |m, v| {
                    // The middle is hard to hit otherwise.
                    let b = if (v - 0.5).abs() < 0.04 { 0.0 } else { v * 2.0 - 1.0 };
                    if let Some(l) = &mut m.f.level {
                        l.balance = Some(b);
                    }
                    m.act("balance", move || sound::set_balance(b));
                }),
            ));
        }
        rows.push(row(
            "Mute",
            "",
            toggle(l.muted, |m, v| {
                if let Some(l) = &mut m.f.level {
                    l.muted = v;
                }
                m.act("mute", move || sound::set_muted(false, v));
            }),
        ));
    }
    out.push(group("Output", rows));
    if !i.is_empty() {
        let mut rows = ports(i, true);
        if let Some(l) = &m.f.input {
            rows.push(row(
                "Level",
                "",
                slider(l.volume, ("", ""), |m, v| {
                    if let Some(l) = &mut m.f.input {
                        l.volume = v;
                    }
                    m.act("input", move || sound::set_level(true, v));
                }),
            ));
        }
        out.push(group("Input", rows));
    }
    if !m.f.voices.is_empty() {
        let rows = m.f.voices.iter().map(|v| {
            let path = v.path.clone();
            row(
                v.name.clone(),
                "",
                slider(if v.muted { 0.0 } else { v.volume }, ("", ""), move |m, to| {
                    if let Some(q) = m.f.voices.iter_mut().find(|q| q.path == path) {
                        (q.volume, q.muted) = (to, to <= 0.0);
                    }
                    let path = path.clone();
                    m.act("voice", move || sound::set_voice(&path, to));
                }),
            )
        });
        out.push(group("Apps", rows.collect()));
    }
    out.push(group(
        "Sound effects",
        vec![row(
            "Windows’ own sounds",
            "For errors, devices and notifications.",
            toggle(m.f.alerts, |m, v| {
                m.f.alerts = v;
                m.act("alerts", move || sound::set_alerts(v));
            }),
        )],
    ));
    out
}
