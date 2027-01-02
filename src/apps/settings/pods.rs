//! AirPods: a page for each pair, and everything that can be set on it.

use super::model::*;
use super::rows::{set as ours, *};
use crate::geom::*;
use crate::gfx::*;
use crate::logic::pods::aap::{self, set, yes, Equalizer, Mode};
use crate::logic::pods::helper::{self, Helper, Why};
use crate::logic::pods::pictures::View;
use crate::logic::pods::state::*;
use crate::logic::pods::{can, spelled};
use crate::settings::Airpods;
use crate::sys::pc::sound;
use crate::sys::pods::share;
use crate::sys::power;
use crate::ui::form::*;
use crate::ui::kit::*;
use crate::ui::menu::on_accent;
use crate::ui::pods as look;

const BLUE: u32 = 0x3b82f6;
const GREY: u32 = 0x8a93a3;

impl Model {
    /// The pair that the page is about, or the one to speak of if it does not say.
    pub fn pair(&self) -> Option<&Pair> {
        let all = self.pods.as_ref()?;
        u64::from_str_radix(&self.here.sub, 16).ok().and_then(|a| all.pair(a)).or(all.first())
    }

    fn pair_mut(&mut self) -> Option<&mut Pair> {
        let a = self.pair()?.address;
        self.pods.as_mut()?.pairs.iter_mut().find(|p| p.address == a)
    }

    fn own(&self) -> Own {
        self.pair().map(|p| self.cfg.airpods.of(p.address)).unwrap_or_default()
    }

    /// Change something that is decided here for the pair.
    fn decide(&mut self, f: impl FnOnce(&mut Own)) {
        if let Some(a) = self.pair().map(|p| p.address) {
            self.edit(|s| f(s.airpods.about(a)));
        }
    }

    fn order(&self, o: Order) {
        // Of several from one slider, only the last one counts.
        let name = match o {
            Order::Set(_, set::ADAPT, _) => "adapt",
            Order::Set(_, set::TONES, _) => "tones",
            Order::Equalizer(..) => "equalizer",
            _ => "",
        };
        self.act(name, move || {
            share::ask(&o);
        });
    }

    /// Change something that the pair keeps by itself. It is shown at once, and comes back once they have done it.
    fn tell_pair(&mut self, which: u8, to: [u8; 2]) {
        let Some(p) = self.pair_mut() else { return };
        p.set.insert(which, to);
        let a = p.address;
        self.order(Order::Set(a, which, to));
    }

    fn with_pair(&mut self, f: impl FnOnce(&mut Pair) -> Order) {
        if let Some(o) = self.pair_mut().map(f) {
            self.order(o);
        }
    }
}

/// A switch for something that the pair keeps by itself.
fn flag(p: &Pair, which: u8) -> C {
    toggle(p.on(which) == Some(true), move |m, on| m.tell_pair(which, [yes(on), 0]))
}

/// One of three, of which the first is the usual.
fn three(p: &Pair, which: u8, names: [&str; 3]) -> C {
    let cur = (p.value(which).unwrap_or(0) as usize).min(2);
    popup(names.map(str::to_string).into(), cur, move |m, i| m.tell_pair(which, [i as u8, 0]))
}

/// A switch for something that is decided here.
fn mine(on: bool, get: fn(&mut Own) -> &mut bool) -> C {
    toggle(on, move |m, v| m.decide(|o| *get(o) = v))
}

fn to_page(name: &str, note: &str, sym: Sym, color: u32, page: &'static str) -> R {
    let lead = move |m: &mut Model, _: &mut crate::ctx::Ctx, _| {
        let sub = m.here.sub.clone();
        m.go_sub(page, &sub);
    };
    row(name, "", Ctl::Go(note.into(), Box::new(lead))).mark(Mark::Tile(sym, color))
}

// ---- The page of a pair ------------------------------------------------------------------------------

pub fn find(m: &mut Model) {
    m.find("sound level", || sound::level(false), |m, v| m.f.level = v);
}

pub fn pods(m: &Model) -> Vec<G> {
    let Some(p) = m.pair() else { return none(m) };
    let own = m.own();
    let here = p.link == Link::Connected;
    let mut out = vec![head(p)];
    if !p.trouble.is_empty() && !here {
        out.push(group("", vec![row("Could not connect", p.trouble.clone(), Ctl::Nothing).mark(Mark::Plain(Sym::Info))]));
    }
    // ---- How much gets through
    let modes = p.modes(own.allow_off);
    if p.ready() && !modes.is_empty() {
        let mut rows = vec![row("", "", own_modes(modes))];
        if p.mode() == Some(Mode::Adaptive) {
            let v = p.value(set::ADAPT).unwrap_or(50) as f32 / 100.0;
            let slide = slider(v, ("More Sound In", "Less"), |m, v| m.tell_pair(set::ADAPT, [(v * 100.0).round() as u8, 0]));
            rows.push(row("Adaptive Audio", "How much of your surroundings it keeps away.", slide));
        }
        out.push(group("Listening Mode", rows));
    }
    if let Some(l) = m.f.level.as_ref().filter(|_| here && p.output) {
        let slide = slider(if l.muted { 0.0 } else { l.volume }, ("", ""), |m, v| {
            if let Some(l) = &mut m.f.level {
                (l.volume, l.muted) = (v, l.muted && v <= 0.0);
            }
            m.act("volume", move || sound::set_level(false, v));
        });
        out.push(group("", vec![row("Volume", "", slide).mark(Mark::Tile(Sym::Volume2, 0xf0457a))]));
    } else if here && !p.output {
        let a = p.address;
        let take = button("Use Them", move |m| m.order(Order::Connect(a)));
        out.push(group("", vec![row("Sound goes somewhere else", "", take).mark(Mark::Tile(Sym::Volume2, 0xf0457a))]));
    }
    // ---- What it takes
    let pods = m.pods.as_ref().expect("the pair is from there");
    if here && !p.ready() || !pods.helper.installed() || !matches!(pods.helper, Helper::Ready | Helper::Starting) {
        out.push(group("", vec![full_row(p, &pods.helper)]));
    }
    // ---- Everything else
    let c = p.can();
    let mut rows = vec![to_page("Audio & Routing", "", Sym::Volume2, 0xf0457a, "pods-audio")];
    if c & (can::PRESS | can::CROWN) != 0 {
        rows.push(to_page("Controls & Gestures", "", Sym::Press, BLUE, "pods-controls"));
    }
    if c & can::HEARING != 0 {
        rows.push(to_page("Hearing Health", "", Sym::Ear, BLUE, "pods-hearing"));
    }
    if c & can::PRESS != 0 {
        rows.push(to_page("Accessibility", "", Sym::Access, BLUE, "pods-access"));
    }
    if c & can::HEART != 0 {
        let rate = p.heart.filter(|_| own.heart).map_or(String::new(), |h| format!("{h} BPM"));
        rows.push(to_page("Heart Rate", &rate, Sym::Heart, 0xf04438, "pods-heart"));
    }
    rows.push(to_page("Battery", &p.charge(), Sym::Battery, 0x35b556, "pods-battery"));
    rows.push(to_page("Full Control", state_word(&pods.helper), Sym::Key, 0x6a5cf0, "pods-full"));
    rows.push(to_page("About", p.model().name, Sym::Info, GREY, "pods-about"));
    out.push(group("", rows));
    let (a, name) = (p.address, p.name.clone());
    let forget = move |m: &mut Model, i: usize| {
        if i == 0 {
            m.order(if here { Order::Disconnect(a) } else { Order::Connect(a) });
            return;
        }
        let text = "They have to be paired with this PC again before they can be used.";
        m.confirm(ASK_FORGET, format!("Forget “{name}”?"), text, "Forget", move |m| {
            m.act("", move || {
                crate::sys::pods::air::forget(a);
            });
            m.go("bluetooth");
        });
    };
    let link = if here { "Disconnect" } else { "Connect" };
    out.push(group("", vec![row("", "", buttons(&[(link, Tone::Plain), ("Forget This Device…", Tone::Danger)], forget))]));
    out
}

/// Without any pair.
fn none(m: &Model) -> Vec<G> {
    let text = "Hold the button of their case, with its lid open, until the light flashes white. Then connect them here.";
    let mut out = vec![hero(Sym::Pods, GREY, "No AirPods yet", text)];
    if m.cfg.airpods.on {
        out.push(group("", vec![row("Nearby devices", "", go("Bluetooth", "bluetooth")).mark(Mark::Tile(Sym::Bluetooth, BLUE))]));
    } else {
        out.push(group("", vec![row("Look after AirPods", "", ours(m, |s| &mut s.airpods.on))]));
    }
    out
}

/// What they look like, how they are connected, and how full they are.
fn head(p: &Pair) -> G {
    let p = p.clone();
    let draw = move |ui: &mut Ui, r: Rect, m: &mut Model| {
        let th = ui.th;
        let size = 132.0;
        let gpu = ui.cx.gpu.clone();
        let dull = if p.link == Link::Connected { 1.0 } else { 0.55 };
        let pic = Rect::from_center(r.cx(), r.y + 82.0, size, size);
        m.pictures.draw(&gpu, &ui.c, p.model().look, View::Pair, pic, dull);
        ui.text(&p.name, rect(r.x, r.y + 152.0, r.w, 24.0), Style::new(18.0).semi().center(), th.ink);
        ui.text(look::link(&p), rect(r.x, r.y + 176.0, r.w, 18.0), Style::new(12.5).center(), th.dim());
        let all = look::batteries(&p);
        if !all.is_empty() {
            let w = 104.0;
            let x = r.cx() - w * all.len() as f32 / 2.0;
            for (i, (name, l)) in all.iter().enumerate() {
                let q = rect(x + i as f32 * w, r.y + 204.0, w, 42.0);
                let words = format!("{}%", l.percent);
                ui.text(
                    if name.is_empty() { "Battery" } else { full_name(name) },
                    rect(q.x, q.y, w, 15.0),
                    Style::new(11.0).center(),
                    th.dim(),
                );
                let tw = ui.width(&words, Style::new(15.0).semi().tabular());
                let left = q.cx() - (tw + 32.0) / 2.0;
                ui.text(&words, rect(left, q.y + 17.0, tw + 4.0, 20.0), Style::new(15.0).semi().tabular(), th.ink);
                look::cell(&ui.c, rect(left + tw + 7.0, q.y + 22.0, 20.0, 10.0), *l, th.ink);
            }
        }
    };
    group("", vec![row("", "", own(258.0, draw))])
}

fn full_name(short: &str) -> &'static str {
    match short {
        "L" => "Left",
        "R" => "Right",
        _ => "Case",
    }
}

/// A button for each listening mode.
fn own_modes(modes: Vec<Mode>) -> C {
    own(112.0, move |ui, r, m| {
        let th = ui.th;
        let cur = m.pair().and_then(Pair::mode);
        let w = ((r.w - 32.0) / modes.len() as f32).min(150.0);
        let x = r.cx() - w * modes.len() as f32 / 2.0;
        for (i, mode) in modes.iter().enumerate() {
            let q = rect(x + i as f32 * w, r.y + 10.0, w, r.h - 16.0);
            let t = ui.touch(nth("listening mode", i), q, mode.name());
            let on = cur == Some(*mode);
            let b = Rect::from_center(q.cx(), q.y + 27.0, 50.0, 50.0);
            let back = if on {
                th.accent
            } else {
                th.ink.alpha(if t.down {
                    0.16
                } else if t.hover {
                    0.12
                } else {
                    0.08
                })
            };
            ui.c.circle(b.cx(), b.cy(), 25.0, back);
            ui.c.symbol(look::sign(*mode), b.inset(11.0, 11.0), if on { on_accent(th.accent) } else { th.ink });
            let st = Style::new(12.0).medium().center();
            ui.text(mode.name(), rect(q.x, q.y + 60.0, q.w, 18.0), st, if on { th.ink } else { th.dim() });
            if t.clicked && !on {
                let to = *mode;
                m.with_pair(|p| {
                    p.set.insert(set::MODE, [to.value(), 0]);
                    Order::Mode(p.address, to)
                });
                ui.again();
            }
        }
    })
}

/// What keeps the rest of a page from being changed, if anything does.
fn blocked(p: &Pair) -> Option<G> {
    if p.ready() {
        return None;
    }
    let text = match (p.link, p.reach) {
        (Link::Connected, Reach::Waiting) => "One moment… They are being asked for their settings.",
        (Link::Connected, _) => "What they keep themselves can only be changed with full control.",
        _ => "Connect them to change what they keep themselves.",
    };
    Some(group("", vec![row("", "", own(40.0, move |ui, r, _| ui.text(text, r.inset(16.0, 0.0), Style::new(12.5).center(), ui.th.dim())))]))
}

fn page(m: &Model, f: impl Fn(&Pair, &Own) -> Vec<G>) -> Vec<G> {
    let Some(p) = m.pair() else { return none(m) };
    let mut out: Vec<G> = blocked(p).into_iter().collect();
    out.extend(f(p, &m.own()));
    out
}

// ---- Audio & Routing ---------------------------------------------------------------------------------

pub fn audio(m: &Model) -> Vec<G> {
    page(m, |p, o| {
        let (c, ready) = (p.can(), p.ready());
        let mut out = vec![];
        if let Some(e) = p.equalizer.filter(|_| c & can::H2 != 0) {
            let change = |f: fn(&mut Equalizer, f32), v: f32| {
                move |m: &mut Model| {
                    m.with_pair(|p| {
                        let mut e = p.equalizer.unwrap_or_default();
                        f(&mut e, v);
                        p.equalizer = Some(e);
                        Order::Equalizer(p.address, e)
                    })
                }
            };
            let kind = segment(&["Recommended", "Custom"], e.on as usize, move |m, i| change(|e, v| e.on = v > 0.5, i as f32)(m));
            let mut rows = vec![row("Equalizer", "", kind).when(ready)];
            if e.on {
                // The middle is hard to hit otherwise.
                fn part(v: f32) -> u8 {
                    if (v - 0.5).abs() < 0.03 {
                        50
                    } else {
                        (v * 100.0).round() as u8
                    }
                }
                let bands: [(&str, fn(&mut Equalizer, f32)); 3] =
                    [("Low", |e, v| e.bands[0] = part(v)), ("Mid", |e, v| e.bands[1] = part(v)), ("High", |e, v| e.bands[2] = part(v))];
                for (i, (name, f)) in bands.into_iter().enumerate() {
                    let slide = slider(e.bands[i] as f32 / 100.0, ("Less", "More"), move |m, v| change(f, v)(m));
                    rows.push(row(name, "", slide).when(ready));
                }
            }
            out.push(group("", rows).note("For music and everything else that plays through them. They keep it on all devices."));
        }
        // ---- While somebody speaks
        let mut rows = vec![];
        if c & can::OWN_VOLUME != 0 {
            let text = "Fits the volume to your surroundings and to what you like over time.";
            rows.push(row("Personalized Volume", text, flag(p, set::OWN_VOLUME)).when(ready));
        }
        if c & can::AWARE != 0 {
            let text = "Lowers what plays and lets voices in when you start speaking.";
            rows.push(row("Conversation Awareness", text, flag(p, set::AWARE)).when(ready));
            if p.on(set::AWARE) == Some(true) {
                let slide = slider(o.hush as f32 / 100.0, ("Quiet", "Loud"), |m, v| m.decide(|o| o.hush = (v * 100.0).round() as u8));
                rows.push(row("Volume while you speak", "", slide));
            }
        }
        out.push(group("", rows));
        // ---- The microphone
        let mut rows = vec![];
        if c & can::BUDS != 0 {
            let names = ["Automatically Switch AirPods", "Always Left AirPod", "Always Right AirPod"];
            // They count the other way around.
            let cur = [0, 2, 1][o.microphone.min(2) as usize];
            let pick = popup(names.map(str::to_string).into(), cur, |m, i| m.decide(|o| o.microphone = [0, 2, 1][i]));
            rows.push(row("Microphone", "", pick));
        }
        if c & can::H2 != 0 && ready {
            let text = "Your voice in full quality, while music keeps playing in stereo. Programs see it as a microphone of its own.";
            rows.push(row("Studio-quality microphone", text, mine(o.studio, |o| &mut o.studio)));
            if o.studio {
                let text = "Leaves out everything but your voice.";
                rows.push(row("Voice Isolation", text, mine(o.isolate, |o| &mut o.isolate)));
            }
        }
        if !(o.studio && p.studio) {
            let text = "Windows lowers the sound of AirPods as soon as a program uses their microphone. With this, it uses another one.";
            rows.push(row("Keep full sound during calls", text, mine(o.full, |o| &mut o.full)));
        }
        out.push(group("Microphone", rows));
        // ---- What happens by itself
        let mut rows = vec![];
        if c & can::WORN != 0 {
            let text = "Pauses what plays when you take one out, and goes on when you put it back.";
            rows.push(row("Automatic Ear Detection", text, mine(o.worn, |o| &mut o.worn)));
        }
        if c & can::SLEEP != 0 {
            rows.push(row("Pause Media When Falling Asleep", "", flag(p, set::SLEEP)).when(ready));
        }
        let names = vec!["Automatically".to_string(), "When Last Connected to This PC".to_string()];
        rows.push(row("Connect to This PC", "", popup(names, !o.join as usize, |m, i| m.decide(|o| o.join = i == 0))));
        let text = "Sounds begin at once after silence, where the start would be cut off otherwise. Takes a little more battery.";
        rows.push(row("Keep the connection awake", text, mine(o.awake, |o| &mut o.awake)));
        if c & can::ALLOW_OFF != 0 {
            let text = "Adds Off to the listening modes.";
            rows.push(row("Off Listening Mode", text, mine(o.allow_off, |o| &mut o.allow_off)));
        }
        out.push(group("", rows));
        out
    })
}

// ---- Controls & Gestures -----------------------------------------------------------------------------

pub fn controls(m: &Model) -> Vec<G> {
    page(m, |p, o| {
        let (c, ready) = (p.can(), p.ready());
        let mut out = vec![];
        if c & can::MODES != 0 && c & can::BUDS != 0 {
            let side = |name: &str, i: usize| {
                let names = vec!["Noise Control".to_string(), "Qwen".to_string()];
                let to = [Hold::Modes, Hold::Qwen];
                let cur = (o.hold[i] == Hold::Qwen) as usize;
                row(name, "", popup(names, cur, move |m, n| m.decide(|o| o.hold[i] = to[n])))
            };
            out.push(group("Press and Hold AirPods", vec![side("Left", 0), side("Right", 1)]));
        }
        if c & can::MODES != 0 && o.hold.contains(&Hold::Modes) {
            let round = o.round_for(c);
            let rows = p.modes(o.allow_off).into_iter().map(|mode| {
                let on = round & mode.bit() != 0;
                // Going around takes at least two.
                let able = !on || round.count_ones() > 2;
                let flip = toggle(on, move |m, v| {
                    m.decide(|o| {
                        o.round = if v { round | mode.bit() } else { round & !mode.bit() };
                    })
                });
                row(mode.name(), "", flip).mark(Mark::Plain(look::sign(mode))).when(able)
            });
            let what = if c & can::CROWN != 0 { "Pressing the noise control button" } else { "Press and hold" };
            out.push(group("Noise Control", rows.collect()).note(format!("{what} goes through these.")));
        }
        if p.value(set::CALLS).is_some() {
            let twice = p.set.get(&set::CALLS).is_some_and(|v| v[1] == 2);
            let pick = move |flip: bool| {
                let names = vec!["Press Once".to_string(), "Press Twice".to_string()];
                popup(names, (twice != flip) as usize, move |m, i| {
                    let mute_twice = (i == 1) != flip;
                    m.tell_pair(set::CALLS, [0, if mute_twice { 2 } else { 3 }]);
                })
            };
            let rows = vec![row("Mute or Unmute", "", pick(false)).when(ready), row("End Call", "", pick(true)).when(ready)];
            out.push(group("Calls", rows));
        }
        if c & can::SWIPE != 0 {
            let text = "Swipe up or down on the stem.";
            out.push(group("", vec![row("Adjust the volume by swiping", text, flag(p, set::SWIPE)).when(ready)]));
        }
        if c & can::CROWN != 0 {
            let names = vec!["Back to Front".to_string(), "Front to Back".to_string()];
            let cur = (p.on(set::CROWN) == Some(true)) as usize;
            let pick = popup(names, cur, |m, i| m.tell_pair(set::CROWN, [yes(i == 1), 0]));
            out.push(group("Digital Crown", vec![row("Turn up the volume by turning", "", pick).when(ready)]));
        }
        if c & can::H2 != 0 && c & can::BUDS != 0 {
            let text = "When Qwen asks you something, nod for yes and shake your head for no.";
            out.push(group("", vec![row("Head Gestures", text, mine(o.nod, |o| &mut o.nod)).when(ready)]));
        }
        let what = if c & can::CROWN != 0 { "Press the Digital Crown" } else { "Press the stem" };
        let all = [("Once", "Play, pause, or answer a call"), ("Twice", "Next title"), ("Three times", "Previous title")];
        out.push(group(what, all.iter().map(|a| row(a.0, "", info(a.1))).collect()));
        out
    })
}

// ---- Hearing Health ----------------------------------------------------------------------------------

pub fn hearing(m: &Model) -> Vec<G> {
    page(m, |p, _| {
        let ready = p.ready();
        let mut out = vec![];
        match p.hearing_aid() {
            Some(on) => {
                let flip = toggle(on, |m, v| {
                    m.with_pair(|p| {
                        p.set.insert(set::HEARING_AID, [1, yes(v)]);
                        p.set.insert(set::HEARING, [yes(v || p.assists().is_some_and(|a| a.0 || a.1)), 0]);
                        Order::HearingAid(p.address, v)
                    })
                });
                let text = "Makes voices and quiet sounds louder, fitted to your hearing test.";
                out.push(group("", vec![row("Hearing Aid", text, flip).when(ready)]));
                if let Some((calls, media)) = p.assists() {
                    let change = |calls: bool, media: bool| {
                        move |m: &mut Model| {
                            m.with_pair(|p| {
                                if p.assist.len() > 5 {
                                    (p.assist[4], p.assist[5]) = (yes(calls), yes(media));
                                }
                                p.set.insert(set::HEARING, [yes(calls || media || p.hearing_aid() == Some(true)), 0]);
                                Order::Assist(p.address, calls, media)
                            })
                        }
                    };
                    let rows = vec![
                        row("For calls", "", toggle(calls, move |m, v| change(v, media)(m))).when(ready),
                        row("For music and videos", "", toggle(media, move |m, v| change(calls, v)(m))).when(ready),
                    ];
                    out.push(group("Media Assist", rows).note("Fits what plays on this PC to your hearing test."));
                }
            }
            None => {
                let text = "Hearing Aid and Media Assist need the result of a hearing test, which only an iPhone or iPad can do. \
                            The AirPods keep it, and both can be switched on here from then on.";
                let draw = move |ui: &mut Ui, r: Rect, _: &mut Model| {
                    ui.text(text, r.inset(18.0, 14.0), Style::new(13.0).wrapped(), ui.th.ink);
                };
                out.push(group("", vec![row("", "", own(82.0, draw))]));
            }
        }
        out
    })
}

// ---- Accessibility -----------------------------------------------------------------------------------

pub fn access(m: &Model) -> Vec<G> {
    page(m, |p, _| {
        let (c, ready) = (p.can(), p.ready());
        let mut rows = vec![];
        let what = if c & can::CROWN != 0 { "the Digital Crown" } else { "the stem" };
        let text = format!("How quickly presses of {what} have to follow each other.");
        rows.push(row("Press Speed", text, three(p, set::SPEED, ["Default", "Slower", "Slowest"])).when(ready));
        let text = format!("How long {what} has to be held.");
        rows.push(row("Press and Hold Duration", text, three(p, set::HOLD, ["Default", "Shorter", "Shortest"])).when(ready));
        if c & can::SWIPE != 0 {
            let text = "Prevents changing the volume by accident.";
            rows.push(row("Volume Swipe", text, three(p, set::SWIPE_WAIT, ["Default", "Longer", "Longest"])).when(ready));
        }
        let mut out = vec![group("", rows)];
        let mut rows = vec![];
        if c & can::ONE != 0 {
            let text = "Keeps noise away from one ear while only one is worn.";
            rows.push(row("Noise Cancellation with One AirPod", text, flag(p, set::ONE)).when(ready));
        }
        if p.value(set::TONES).is_some() {
            let v = p.value(set::TONES).unwrap_or(70) as f32 / 100.0;
            // Lower than this, they cannot be heard at all.
            let slide = slider((v - 0.15) / 0.85, ("Quiet", "Loud"), |m, v| {
                m.tell_pair(set::TONES, [(15.0 + v * 85.0).round() as u8, 0x50]);
            });
            rows.push(row("Tone Volume", "How loud their own sounds are.", slide).when(ready));
        }
        out.push(group("", rows));
        let mono = windows("Mono audio", "ms-settings:easeofaccess-audio");
        out.push(group(
            "In Windows",
            vec![row("Play both sides in one ear", "", mono), row("Everything else", "", go("Accessibility", "access"))],
        ));
        out
    })
}

// ---- Battery, heart rate, about ----------------------------------------------------------------------

pub fn battery(m: &Model) -> Vec<G> {
    let (icon, card) = (ours(m, |s| &mut s.airpods.icon), ours(m, |s| &mut s.airpods.card));
    let mut out = page(m, |p, _| {
        let ready = p.ready();
        let levels: Vec<R> = look::batteries(p)
            .into_iter()
            .map(|(n, l)| {
                let name = if n.is_empty() { "Battery" } else { full_name(n) };
                let draw = move |ui: &mut Ui, r: Rect, _: &mut Model| {
                    let th = ui.th;
                    ui.text(name, rect(r.x + 16.0, r.y, 90.0, r.h), Style::new(13.0).medium(), th.ink);
                    let b = rect(r.x + 110.0, r.cy() - 5.0, r.w - 240.0, 10.0);
                    let c = if l.charging {
                        hex(0x34c77b)
                    } else if l.percent <= 20 {
                        hex(0xf2545b)
                    } else {
                        th.accent
                    };
                    bar(ui, b, &[(l.percent as f32 / 100.0, c)]);
                    let words = format!("{}%{}", l.percent, if l.charging { ", charging" } else { "" });
                    ui.text(&words, rect(r.right() - 130.0, r.y, 114.0, r.h), Style::new(13.0).right().tabular(), th.dim());
                };
                row("", "", self::own(43.0, draw))
            })
            .collect();
        let mut out = vec![];
        if levels.is_empty() {
            let text = "Open their case near this PC, or connect them.";
            out.push(group("", vec![row("Not known at the moment", text, Ctl::Nothing)]));
        } else {
            out.push(group("", levels));
        }
        let mut rows = vec![];
        if p.value(set::CHARGE).is_some() {
            let text = "Waits with the last fifth until you usually need them, which keeps the battery healthy for longer.";
            rows.push(row("Optimized Battery Charging", text, flag(p, set::CHARGE)).when(ready));
        }
        if p.able(can::CASE_SOUNDS) {
            rows.push(row("Charging Case Sounds", "", flag(p, set::CASE_SOUNDS)).when(ready));
        }
        out.push(group("", rows));
        out
    });
    let text = "When they connect, when their case is opened near this PC, and when a battery runs low.";
    out.push(group("On this PC", vec![row("Show in the menu bar while connected", "", icon), row("Show a card", text, card)]));
    out
}

pub fn heart(m: &Model) -> Vec<G> {
    page(m, |p, o| {
        let (rate, on) = (p.heart, o.heart && p.ready());
        let draw = move |ui: &mut Ui, r: Rect, _: &mut Model| {
            let th = ui.th;
            let b = Rect::from_center(r.cx(), r.y + 44.0, 46.0, 46.0);
            ui.c.symbol(Sym::Heart, b, if on { hex(0xf04438) } else { th.ink.alpha(0.3) });
            let words = rate.filter(|_| on).map_or("– –".to_string(), |h| h.to_string());
            ui.text(&words, rect(r.x, r.y + 72.0, r.w, 40.0), Style::new(30.0).semi().center().tabular(), th.ink);
            let text = match (on, rate) {
                (false, _) => "Off",
                (_, None) => "Keep them in your ears. The first reading takes a moment.",
                _ => "beats per minute",
            };
            ui.text(text, rect(r.x, r.y + 112.0, r.w, 18.0), Style::new(12.0).center(), th.dim());
        };
        let flip = row("Measure while they are worn", "Shown here, and kept nowhere.", mine(o.heart, |o| &mut o.heart)).when(p.ready());
        vec![group("", vec![row("", "", self::own(142.0, draw))]), group("", vec![flip])]
    })
}

pub fn about(m: &Model) -> Vec<G> {
    page(m, |p, _| {
        let a = &p.about;
        let name = if p.ready() {
            let field = Ctl::Field(
                "Name",
                Box::new(|m: &mut Model, _, s: String| {
                    if aap::rename(&s).is_some() {
                        m.with_pair(|p| {
                            p.name = s.trim().into();
                            Order::Rename(p.address, s)
                        });
                    }
                }),
            );
            row("New name", "They take it with them to other devices.", field)
        } else {
            row("Name", "", info(p.name.clone()))
        };
        let mut rows = vec![row("Model", "", info(p.model().name))];
        let all = [
            ("Model number", a.number.clone()),
            ("Firmware", a.firmware.clone()),
            (if p.able(can::BUDS) { "Serial number of the case" } else { "Serial number" }, a.serials[0].clone()),
            ("Serial number, left", a.serials[1].clone()),
            ("Serial number, right", a.serials[2].clone()),
            ("Bluetooth address", spelled(p.address)),
        ];
        rows.extend(all.into_iter().filter(|a| !a.1.is_empty()).map(|(n, v)| row(n, "", info(v))));
        vec![
            group("", vec![name]),
            group("", rows).note("AirPods keep their firmware up to date by themselves, near an iPhone, iPad or Mac."),
        ]
    })
}

// ---- Full control ------------------------------------------------------------------------------------

fn state_word(h: &Helper) -> &'static str {
    match h {
        Helper::Ready | Helper::Starting => "On",
        Helper::Coming(_) | Helper::Installing | Helper::Leaving | Helper::Updating => "One moment…",
        Helper::Restart => "Restart Needed",
        Helper::Missing => "Not Set Up",
        _ => "Off",
    }
}

/// On the page of a pair: what it takes to change more.
fn full_row(p: &Pair, h: &Helper) -> R {
    let (name, text, button): (&str, &str, &str) = match (p.reach, h) {
        (Reach::Taken, _) => ("Another program controls them", "The app that came with the add-on does, or another one.", "Take Over"),
        (_, Helper::Ready | Helper::Starting) => ("One moment…", "They are being asked for their settings.", ""),
        (_, Helper::Coming(_) | Helper::Installing) => ("Setting up full control…", "", "Show"),
        (_, Helper::Restart) => ("Full control waits for a restart", "Windows has to restart once.", "Show"),
        (_, Helper::Missing | Helper::Failed(_)) => (
            "Listening modes, gestures and all other settings",
            "Windows does not let programs reach these by itself. A free add-on does.",
            "Set Up…",
        ),
        _ => ("Full control is off at the moment", "", "Show"),
    };
    let taken = p.reach == Reach::Taken;
    let lead = move |m: &mut Model| {
        if taken {
            m.order(Order::TakeOver);
        } else {
            let sub = m.here.sub.clone();
            m.go_sub("pods-full", &sub);
        }
    };
    let ctl = if button.is_empty() { Ctl::Nothing } else { self::button(button, lead) };
    row(name, text, ctl).mark(Mark::Tile(Sym::Key, 0x6a5cf0))
}

pub fn full(m: &Model) -> Vec<G> {
    let h = m.pods.as_ref().map(|p| p.helper.clone()).unwrap_or_default();
    let text = "Windows keeps programs away from the controls of AirPods. A free add-on, super-airpods, opens them to Wapples.";
    let mut out = vec![hero(Sym::Key, 0x6a5cf0, "Full Control", text)];
    fn order(o: Order) -> impl Fn(&mut Model) {
        move |m| m.order(o.clone())
    }
    let install = |m: &mut Model| {
        let text = format!(
            "This downloads {} from GitHub and installs it. Windows asks for your permission.\n\n\
             Its service takes over the Bluetooth adapter and hands it on to Windows, so Bluetooth devices are gone for a moment. \
             It only works with adapters on USB, as most are, also inside laptops. Windows may have to restart once. \
             Everything can be undone here.",
            crate::logic::parts::amount(helper::SIZE)
        );
        m.about = Some(Box::new(|m| m.order(Order::Install)));
        m.ask = Some(Alert {
            about: ASK_RESET,
            title: "Set up full control?".into(),
            text,
            buttons: vec![("Install".into(), Tone::Main), ("Cancel".into(), Tone::Plain)],
            ..Default::default()
        });
    };
    let failed;
    let (name, note, ctl): (&str, &str, C) = match &h {
        Helper::Missing => ("Not set up", "", self::buttons(&[("Set Up…", Tone::Main)], move |m, _| install(m))),
        Helper::Coming(p) => ("Downloading…", "", info(format!("{p} %"))),
        Helper::Installing => ("Installing…", "Windows asks for your permission.", Ctl::Nothing),
        Helper::Restart => {
            let restart = buttons(&[("Restart Now…", Tone::Main)], |m, _| {
                let text = "Programs are asked to close first, so that nothing is lost.";
                m.confirm(ASK_RESET, "Restart this PC?".into(), text, "Restart", |_| power::exit_windows(power::Exit::Restart));
            });
            ("Windows has to restart once", "Everything works as before until then.", restart)
        }
        Helper::Stopped => ("It is there, but does not run", "", button("Start", order(Order::Again))),
        Helper::Starting => ("Starting…", "", Ctl::Nothing),
        Helper::Ready => ("On", "", Ctl::Nothing),
        Helper::GaveUp => (
            "It did not get on with the Bluetooth adapter",
            "It has given it back to Windows, and everything works as without it.",
            button("Try Again", order(Order::Again)),
        ),
        Helper::Unable(Why::NotUsb) => (
            "It cannot use the adapter of this PC",
            "It needs one on USB. A small USB adapter for Bluetooth would do.",
            button("Try Again", order(Order::Again)),
        ),
        Helper::Unable(Why::NoAdapter) => ("No Bluetooth adapter was found", "", button("Try Again", order(Order::Again))),
        Helper::Unable(Why::Broken) => ("A part of it is missing", "Remove it, and set it up again.", Ctl::Nothing),
        Helper::Updating => ("It updates itself…", "", Ctl::Nothing),
        Helper::Leaving => ("Removing it…", "Windows asks for your permission.", Ctl::Nothing),
        Helper::Failed(why) => {
            failed = why.clone();
            ("It did not work", &failed, self::buttons(&[("Try Again…", Tone::Main)], move |m, _| install(m)))
        }
    };
    let good = matches!(h, Helper::Ready);
    let dot = Mark::Dot(if good { Some(0x34c77b) } else { None });
    out.push(group("", vec![row(name, note, ctl).mark(dot)]));
    let gives = [
        (Sym::ModeCancel, "Listening modes", "Noise Cancellation, Transparency, Adaptive, and Conversation Awareness"),
        (Sym::Mic, "Studio-quality microphone", "Without the sound getting worse, on AirPods 4, AirPods Pro 2 and later"),
        (Sym::Press, "Every setting", "Gestures, equalizer, hearing, accessibility and the name"),
        (Sym::Battery, "Exact levels", "To the percent, and without a delay"),
    ];
    out.push(group("What it adds", gives.iter().map(|g| row(g.1, g.2, Ctl::Nothing).mark(Mark::Tile(g.0, 0x6a5cf0))).collect()));
    let without = "Connecting, batteries, ear detection, full sound during calls and the card work without it.";
    let version = m.pods.as_ref().map(|p| p.version.clone()).filter(|v| good && !v.is_empty()).unwrap_or(helper::VERSION.into());
    let mut rows = vec![row(
        "super-airpods",
        format!("Version {version}, by Liu223344, under the GPL"),
        button("Website", |m| m.windows(helper::HOME)),
    )];
    if h.installed() && !h.busy() {
        let remove = |m: &mut Model, _: usize| {
            let text = "The Bluetooth adapter goes back to Windows, and your AirPods stay paired.";
            m.confirm(ASK_UNINSTALL, "Remove full control?".into(), text, "Remove", |m| m.order(Order::Remove));
        };
        rows.push(row("Take it away again", "", buttons(&[("Remove…", Tone::Danger)], remove)));
    }
    out.push(group("", rows).note(without));
    out
}

// ---- In other places ---------------------------------------------------------------------------------

/// How a pair is doing, for the page with all Bluetooth devices.
pub fn in_list(m: &Model, name: &str) -> Option<(String, &'static str, Order, String)> {
    let p = m.pods.as_ref()?.pairs.iter().find(|p| p.name == name || p.model().name == name)?;
    let words = [Some(look::link(p).to_string()), Some(p.charge()).filter(|c| !c.is_empty())];
    let (label, order) =
        if p.link == Link::Connected { ("Disconnect", Order::Disconnect(p.address)) } else { ("Connect", Order::Connect(p.address)) };
    Some((words.into_iter().flatten().collect::<Vec<_>>().join("  ·  "), label, order, Airpods::key(p.address)))
}
