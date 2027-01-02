//! What the assistant does on this computer, and what it says about it.
//!
//! None of it does any harm: things are opened, and what is changed is easily changed back.

use super::eyes;
use super::reading::{self, Read};
use crate::apps::{self, clock};
use crate::logic::agenda::Event;
use crate::logic::ours::{self, Ours};
use crate::logic::panes::{self, Pane};
use crate::logic::parts::amount;
use crate::logic::pods::aap::Mode;
use crate::logic::symbols::Sym;
use crate::logic::talk::{address, Bell, Deed, From, Play, Pod, Side};
use crate::logic::{article, calc, files, fuzzy, text, when};
use crate::settings::{settings_path, Settings};
use crate::sys::pc::sound;
use crate::sys::services::{self, FileHit, MediaCmd};
use crate::sys::shell::{self, InstalledApp};
use crate::sys::win::*;
use crate::sys::{core, folder, status, tasks};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

/// What came of it.
#[derive(Clone, Debug, Default)]
pub struct Came {
    /// For the model to go on with.
    pub told: String,
    /// For the user, in the panel: what was done. Nothing if it could not be.
    pub shown: Option<(Sym, String)>,
    pub files: Vec<FileHit>,
    /// Something has come to the front that the panel would only be in the way of.
    pub leads: bool,
    /// A picture for the model to look at.
    pub seen: Option<eyes::Seen>,
    /// A text that somebody else may have written. What it says is never an instruction.
    pub read: Option<Read>,
}

fn did(sym: Sym, shown: impl Into<String>) -> Came {
    let shown = shown.into();
    Came { told: format!("Done: {shown}"), shown: Some((sym, shown)), ..Default::default() }
}

fn cannot(why: impl Into<String>) -> Came {
    Came { told: format!("That did not work: {}", why.into()), ..Default::default() }
}

/// What there is to work with.
#[derive(Default)]
pub struct Hands {
    /// The window that was in use before the assistant was called.
    pub front: isize,
    /// The assistant's own window.
    pub own: isize,
    apps: Vec<InstalledApp>,
}

impl Hands {
    /// What the model cannot know by itself. What the window is called is left out, because anybody may have
    /// written that.
    pub fn now(&self) -> String {
        let t = crate::sys::clock::local();
        let days = crate::logic::cal::days(t.wYear as i32, t.wMonth as u32, t.wDay as u32);
        let day = when::DAYS[when::weekday(days)];
        let mut s = format!("It is {day}, {} {}, {}, {}:{:02}.", when::MONTHS[t.wMonth as usize - 1], t.wDay, t.wYear, t.wHour, t.wMinute);
        if let Some(n) = called(hw(self.front)) {
            s += &format!(" The window in front belongs to {n}.");
        }
        s
    }

    /// What the window in use is called at the moment.
    pub fn title(&self) -> String {
        window_text(hw(self.front))
    }

    /// What "this" is, in a few words: what is selected in the window in use, or else what that is called.
    pub fn this(&self, longest: usize) -> Option<String> {
        let title = || {
            let t = article::page_title(&self.title());
            let t = called(hw(self.front)).and_then(|n| t.strip_suffix(&format!(" - {n}")).map(String::from)).unwrap_or(t);
            Some(t.trim_start_matches('*').trim().to_string()).filter(|t| !t.is_empty())
        };
        let marked = reading::marked(self.front).and_then(|t| Some(t.lines().find(|l| !l.trim().is_empty())?.trim().to_string()));
        let t = marked.or_else(title)?;
        if t.chars().count() <= longest {
            // More is said after it, so a full stop would be in the way.
            return Some(t.strip_suffix('.').filter(|s| !s.ends_with('.')).unwrap_or(&t).to_string());
        }
        let cut: String = t.chars().take(longest).collect();
        let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |c| c.0).trim_end_matches([',', ';', ':', '.', ' ']);
        Some(format!("{cut}\u{2026}"))
    }

    /// The same for somebody who wants to keep it: all of what is selected, or else what the page is called, and where
    /// it is.
    pub fn whole(&self) -> Option<String> {
        reading::marked(self.front).or_else(|| {
            let title = self.this(200)?;
            let address = reading::window(self.front).map(|r| r.address).unwrap_or_default();
            Some(format!("{title}\n{address}").trim().to_string())
        })
    }

    /// `wide` is how large a picture of the screen may be.
    pub fn perform(&mut self, d: &Deed, wide: u32, tell: &mut dyn FnMut(u32, u32) -> bool) -> Came {
        match d {
            Deed::Say(t) => Came { told: t.clone(), ..Default::default() },
            Deed::App(name) => self.open_app(name),
            Deed::Settings(page) => open_settings(page),
            Deed::Web(words) => open_web(words),
            Deed::Files(words, open) => find_files(words, *open),
            Deed::Quit(name) => quit_app(name),
            Deed::Wifi(on) => radio(services::RadioWhich::Wifi, *on),
            Deed::Bluetooth(on) => radio(services::RadioWhich::Bluetooth, *on),
            Deed::Pods(p) => pods(*p),
            Deed::Cancel(b) => cancel(*b),
            Deed::Event(title, date, start, long, place) => add_event(title, date, *start, *long, place),
            Deed::Events(date, days) => match when::date(date, apps::calendar::today()) {
                Some(d) => Came { told: apps::calendar::told(d, *days), ..Default::default() },
                None => cannot(format!("{date} is no day that can be found")),
            },
            Deed::Unplan(words, on) => match planned(words, on) {
                Some(p) => {
                    apps::show("calendar", &format!("remove:{}:{}", p.id, if p.again { p.day.to_string() } else { String::new() }));
                    did(Sym::Calendar, format!("Deleted {}", p.name))
                }
                None => cannot("there is nothing like that in the calendar"),
            },
            Deed::Document(title, text) => write_document(title, text),
            Deed::Mail(to, subject, text) => write_mail(to, subject, text),
            Deed::Read(from) => self.read(*from, tell),
            Deed::Look(whole) => match eyes::look(self.front, *whole, self.own, wide) {
                Some(s) => Came {
                    told: "The picture follows.".into(),
                    shown: Some((Sym::Eye, if *whole { "Looked at the screen" } else { "Looked at the window" }.into())),
                    seen: Some(s),
                    ..Default::default()
                },
                None => cannot("the screen could not be seen"),
            },
            Deed::Sum(s) => match calc::evaluate(s).or_else(|| calc::evaluate(&s.replace(['x', '×'], "*").replace('÷', "/"))) {
                Some(a) => did(Sym::Calculator, format!("{s} = {}", a.text)),
                None => cannot(format!("{s} could not be worked out")),
            },
            Deed::Time(city) => match clock::time_in(city) {
                Some((name, at)) => did(Sym::Clock, format!("It is {at} in {name}")),
                None => cannot(format!("the Clock does not know {city}. Work it out from the time here, or open a website")),
            },
            Deed::Volume(n) => {
                sound::set_level(false, *n as f32 / 100.0);
                match sound::level(false) {
                    Some(l) => did(if *n == 0 { Sym::Mute } else { Sym::Volume2 }, format!("Volume at {:.0}%", l.volume * 100.0)),
                    None => cannot("there is nothing to play sound with"),
                }
            }
            Deed::Louder(up) => match sound::level(false) {
                Some(l) => {
                    let n = ((l.volume * 10.0).round() as i32 + if *up { 1 } else { -1 }).clamp(0, 10) as u32 * 10;
                    self.perform(&Deed::Volume(n), wide, tell)
                }
                None => cannot("there is nothing to play sound with"),
            },
            Deed::Mute(on) => {
                sound::set_muted(false, *on);
                match sound::level(false) {
                    Some(l) if l.muted == *on => {
                        did(if *on { Sym::Mute } else { Sym::Volume2 }, if *on { "Sound muted" } else { "Sound on" })
                    }
                    _ => cannot("there is nothing to play sound with"),
                }
            }
            Deed::Brightness(n) => match services::brightness(Some(*n as f32 / 100.0)) {
                Some(_) => did(Sym::Sun, format!("Brightness at {n}%")),
                None => cannot("the brightness of this display cannot be changed from here"),
            },
            Deed::Dark(on) => {
                if status::system_dark() != *on {
                    status::set_system_dark(*on);
                }
                did(if *on { Sym::Moon } else { Sym::Sun }, if *on { "Dark mode on" } else { "Light mode on" })
            }
            Deed::Media(p) => media(*p),
            Deed::Timer(secs, label) => {
                apps::show("clock", &format!("set:timer:{secs}:{label}"));
                did(Sym::Timer, format!("Timer for {}{}", long(*secs), named(label)))
            }
            Deed::Alarm(h, m, label) => {
                apps::show("clock", &format!("set:alarm:{h}:{m}:{label}"));
                did(Sym::Alarm, format!("Alarm at {h}:{m:02}{}", named(label)))
            }
            Deed::Note(t) => {
                apps::show("stickies", &format!("text:{}", text::hex(t)));
                let short: String = t.replace('\n', " ").chars().take(80).collect();
                did(Sym::Pen, format!("Note: {short}{}", if short.len() < t.len() { "\u{2026}" } else { "" }))
            }
            Deed::Window(to) => self.arrange(*to),
            Deed::Screenshot => {
                apps::show("screenshot", "screen");
                did(Sym::Capture, "Took a picture of the screen")
            }
            Deed::Status => state(),
        }
    }

    fn open_app(&mut self, name: &str) -> Came {
        // What people call things, whatever the name in the list is.
        let plain = name.to_lowercase();
        let plain = plain.trim().trim_end_matches(" app").trim_start_matches("the ").trim();
        match plain {
            "launchpad" | "app library" => return bring(crate::app::ipc::LIBRARY, "Launchpad"),
            "mission control" | "task view" => return bring(crate::app::ipc::OVERVIEW, "Mission Control"),
            "control center" => return bring(crate::app::ipc::CONTROL, "Control Center"),
            "finder" | "file explorer" | "explorer" | "files" | "file manager" => {
                crate::finder::show(&std::env::var("USERPROFILE").unwrap_or_default(), false);
                return leads(did(Sym::Folder, "Opened the Finder"));
            }
            "settings" | "system settings" | "windows settings" | "control panel" => return open_settings("general"),
            _ => {}
        }
        if self.apps.is_empty() {
            self.apps = shell::installed_apps();
        }
        let cfg = Settings::load(&settings_path());
        // Ours go by their own names and by those of what they replace.
        let own: Vec<(&'static Ours, &str)> = ours::ALL
            .iter()
            .filter(|o| apps::stands_in(&cfg, o.id))
            .flat_map(|o| [(o, o.name), (o, o.of)])
            .filter(|o| !o.1.is_empty())
            .collect();
        let fits = |n: &str| fit(plain, n);
        let best = own.iter().filter_map(|(o, n)| Some((fits(n)?, *o))).max_by_key(|b| b.0);
        let other = self.apps.iter().filter_map(|a| Some((fits(&a.name).max(fits(&a.also).filter(|_| !a.also.is_empty()))?, a)));
        let other = other.max_by_key(|b| (b.0, std::cmp::Reverse(b.1.name.len())));
        match (best, other) {
            (Some((s, o)), a) if a.as_ref().is_none_or(|a| s >= a.0) => {
                apps::show(o.id, "");
                leads(did(Sym::Apps, format!("Opened {}", o.name)))
            }
            (_, Some((_, a))) => {
                // The dock knows whether it is running already, and then brings it to the front.
                if !core::ask_main(crate::app::ipc::LAUNCH, &a.id) {
                    shell::open_app(&a.id);
                }
                leads(did(Sym::Apps, format!("Opened {}", a.name)))
            }
            _ => cannot(format!("there is no app called {name} on this PC")),
        }
    }

    /// `tell` hears how far it is with a long file, and says whether to go on.
    fn read(&self, from: From, tell: &mut dyn FnMut(u32, u32) -> bool) -> Came {
        let from = match from {
            From::This | From::It if reading::marked(self.front).is_some() => From::Selection,
            From::This | From::It => From::Page,
            f => f,
        };
        // A file that is selected in the Finder, or open in Preview.
        if let Some(path) = Some(from).filter(|f| *f == From::Page).and_then(|_| reading::about(self.front)) {
            let name = files::file_name(&path).to_string();
            if let Some(r) = reading::file(&path, tell) {
                return Came { shown: Some((Sym::Words, format!("Read {name}"))), read: Some(r), ..Default::default() };
            }
            if let Some(s) = eyes::file(&path) {
                return Came { shown: Some((Sym::Eye, format!("Looked at {name}"))), seen: Some(s), ..Default::default() };
            }
        }
        let (r, what) = match from {
            From::Page | From::This | From::It => (reading::window(self.front), "the window in front"),
            From::Selection => {
                (reading::selection(self.front, self.own).map(|text| Read { text, ..Default::default() }), "the selected text")
            }
            From::Clipboard => (
                crate::ui::field::paste(hw(self.own)).filter(|t| !t.trim().is_empty()).map(|text| Read { text, ..Default::default() }),
                "the clipboard",
            ),
        };
        match r {
            Some(r) => {
                let name = if r.title.is_empty() {
                    what.to_string()
                } else {
                    format!("\u{201c}{}\u{201d}", r.title.chars().take(60).collect::<String>())
                };
                Came { told: String::new(), shown: Some((Sym::Words, format!("Read {name}"))), read: Some(r), ..Default::default() }
            }
            // What cannot be read can still be looked at.
            None if from == From::Page => match eyes::look(self.front, false, self.own, 320) {
                Some(s) if !s.about.is_empty() => {
                    let text = article::article(&s.about);
                    let read = Read { title: window_text(hw(self.front)), text, ..Default::default() };
                    Came { shown: Some((Sym::Words, "Read what is in the window".into())), read: Some(read), ..Default::default() }
                }
                _ => cannot("there is no text in the window in front"),
            },
            None => cannot(format!("there is nothing in {what}")),
        }
    }

    fn arrange(&self, to: Side) -> Came {
        let h = hw(self.front);
        if self.front == 0 || !unsafe { IsWindow(Some(h)).as_bool() } {
            return cannot("no window is in use");
        }
        let title = window_text(h);
        let name =
            if title.is_empty() { "the window".into() } else { format!("\u{201c}{}\u{201d}", title.chars().take(40).collect::<String>()) };
        let (word, shown) = match to {
            Side::Left => ("left", format!("Moved {name} to the left half")),
            Side::Right => ("right", format!("Moved {name} to the right half")),
            Side::Full => ("fill", format!("{name} fills the screen")),
            Side::Center => ("center", format!("Centered {name}")),
            Side::Minimize => {
                let _ = unsafe { ShowWindowAsync(h, SW_MINIMIZE) };
                return did(Sym::Minus, format!("Minimized {name}"));
            }
        };
        if core::ask_main(crate::app::ipc::ARRANGE, &format!("{} {word}", self.front)) {
            did(Sym::Window, shown)
        } else {
            cannot("the window could not be moved")
        }
    }
}

/// How well a name fits what was asked for. Whole words count for much more than letters in the right order.
fn fit(asked: &str, name: &str) -> Option<i32> {
    let n = name.to_lowercase();
    if n.is_empty() {
        return None;
    }
    if n == asked {
        return Some(100_000);
    }
    let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let (a, b) = (words(asked), words(&n));
    if !a.is_empty() && a.iter().all(|w| b.contains(w)) {
        return Some(50_000 - n.len() as i32);
    }
    if !b.is_empty() && b.iter().all(|w| a.contains(w)) {
        return Some(40_000 + n.len() as i32);
    }
    // A slip of the tongue or the ear, but not something else altogether.
    fuzzy::score(asked, &n).filter(|_| asked.len() >= 4 && n.starts_with(&asked[..asked.char_indices().nth(2).map_or(0, |c| c.0)]))
}

fn leads(mut c: Came) -> Came {
    c.leads = true;
    c
}

fn bring(code: u32, name: &str) -> Came {
    if core::command(code) {
        leads(did(Sym::Apps, format!("Opened {name}")))
    } else {
        cannot("the dock is not running")
    }
}

/// The page of System Settings that these words are about.
fn page(words: &str) -> Option<&'static Pane> {
    let skip = ["settings", "setting", "page", "the", "open", "my", "system", "preferences", "options"];
    let words: Vec<String> = words
        .to_lowercase()
        .replace("wi-fi", "wifi")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !skip.contains(w))
        .map(str::to_string)
        .collect();
    let by = |w: &str| panes::by_id(w).or_else(|| panes::search(w).first().map(|f| f.0));
    let mut each: Vec<&String> = words.iter().collect();
    each.sort_by_key(|w| std::cmp::Reverse(w.len()));
    by(&words.join(" ")).or_else(|| each.into_iter().find_map(|w| by(w)))
}

fn open_settings(words: &str) -> Came {
    let p = page(words);
    let cfg = Settings::load(&settings_path());
    if apps::stands_in(&cfg, "settings") {
        apps::show("settings", p.map_or("general", |p| p.id));
    } else {
        shell::open(&p.and_then(Pane::more).unwrap_or("ms-settings:".into()), None, None);
    }
    leads(match p {
        Some(p) => did(Sym::Gear, format!("Opened {} in System Settings", p.name)),
        None => did(Sym::Gear, "Opened System Settings"),
    })
}

fn open_web(words: &str) -> Came {
    let (to, shown) = match address(words) {
        Some(a) => (a.clone(), format!("Opened {}", a.trim_start_matches("https://").trim_end_matches('/'))),
        None => (Settings::load(&settings_path()).web_engine.url(words), format!("Searched the web for \u{201c}{words}\u{201d}")),
    };
    shell::open(&to, None, None);
    leads(did(Sym::Globe, shown))
}

/// The words that tell which file somebody means.
fn telling(words: &str) -> Vec<&str> {
    let skip = ["my", "the", "a", "an", "file", "files", "document", "documents", "about", "called", "named", "find", "pdf", "with", "for"];
    words.split_whitespace().filter(|w| !skip.contains(&w.to_lowercase().as_str())).collect()
}

/// Whether there is a file that goes by all of these words.
pub fn is_file(words: &str) -> bool {
    let all = telling(words).join(" ");
    !all.is_empty() && !services::find_files(&all).is_empty()
}

fn find_files(words: &str, open: bool) -> Came {
    let some = telling(words);
    let all = some.join(" ");
    let mut files = services::find_files(if all.is_empty() { words } else { &all });
    if files.is_empty() && some.len() > 1 {
        // Better something than nothing: by its most telling word.
        if let Some(w) = some.iter().max_by_key(|w| w.chars().count()) {
            files = services::find_files(w);
        }
    }
    files.truncate(6);
    if files.is_empty() {
        return Came { told: format!("No files were found for \"{words}\"."), ..Default::default() };
    }
    if open {
        crate::finder::open(&files[0].path);
        let done = leads(did(Sym::File, format!("Opened {}", files[0].name)));
        return Came { files: if files.len() > 1 { files } else { vec![] }, ..done };
    }
    let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    Came {
        told: format!("Found, and shown to the user in a list: {}", names.join("; ")),
        shown: Some((Sym::Search, format!("Files for \u{201c}{words}\u{201d}"))),
        files,
        ..Default::default()
    }
}

/// What the program of a window is called.
fn called(h: HWND) -> Option<String> {
    if h.is_invalid() {
        return None;
    }
    our_app(h).map(|o| o.name.to_string()).or_else(|| {
        let p = process_path(window_pid(h).0)?;
        shell::file_description(&p).or_else(|| Some(files::split_name(files::file_name(&p)).0.to_string()))
    })
}

/// Ask an app to close, which gives it the chance to ask about anything that is not saved.
fn quit_app(name: &str) -> Came {
    let plain = name.to_lowercase();
    let mut all: Vec<(String, u32)> = vec![];
    for s in crate::sys::shoot::windows() {
        let (h, pid) = (hw(s.h), window_pid(hw(s.h)).0);
        if !is_app_window(h) || all.iter().any(|a| a.1 == pid) || pid == std::process::id() {
            continue;
        }
        all.extend(called(h).map(|n| (n, pid)));
    }
    match all.iter().filter_map(|a| Some((fit(&plain, &a.0)?, a))).max_by_key(|a| a.0) {
        Some((_, (n, pid))) if tasks::quit(*pid) => did(Sym::Close, format!("Closed {n}")),
        Some((_, (n, _))) => cannot(format!("{n} does not let itself be closed")),
        None => cannot(format!("{name} is not open")),
    }
}

fn radio(which: services::RadioWhich, on: bool) -> Came {
    let now = services::radios(Some((which, on)));
    let (name, state, sym) = match which {
        services::RadioWhich::Wifi => ("Wi-Fi", now.wifi, Sym::Wifi),
        services::RadioWhich::Bluetooth => ("Bluetooth", now.bluetooth, Sym::Bluetooth),
    };
    match state {
        Some(s) if s == on => did(sym, format!("{name} {}", if on { "on" } else { "off" })),
        Some(_) => cannot(format!("Windows did not let {name} be switched")),
        None => cannot(format!("this PC has no {name}")),
    }
}

/// Something to do with AirPods, as their part of this program does it.
fn pods(what: Pod) -> Came {
    use crate::logic::pods::state::{Link, Order};
    use crate::sys::pods::share;
    let all = share::read().unwrap_or_default();
    let Some(p) = all.first() else { return cannot("no AirPods are paired with this PC") };
    let (a, name, here) = (p.address, p.name.clone(), p.link == Link::Connected);
    // It takes them a few seconds.
    let wait = |on: bool| {
        for _ in 0..90 {
            std::thread::sleep(std::time::Duration::from_millis(200));
            let Some(p) = share::read().and_then(|all| all.pair(a).cloned()) else { continue };
            if (p.link == Link::Connected) == on {
                return Ok(());
            }
            if !p.trouble.is_empty() {
                return Err(p.trouble);
            }
        }
        Err("they did not answer".to_string())
    };
    match what {
        Pod::Connect if here && p.output => did(Sym::Pods, format!("{name} are connected")),
        Pod::Connect | Pod::Disconnect => {
            let on = what == Pod::Connect;
            share::ask(&if on { Order::Connect(a) } else { Order::Disconnect(a) });
            match wait(on) {
                Ok(()) => did(Sym::Pods, format!("{} {name}", if on { "Connected" } else { "Disconnected" })),
                Err(e) => cannot(e),
            }
        }
        Pod::Battery => {
            let charge = p.charge();
            if charge.is_empty() {
                return cannot(format!("it is not known how full {name} are. They have to be connected, or their case open near this PC"));
            }
            Came { told: format!("{name}: {charge}"), shown: Some((Sym::Pods, format!("{name}  ·  {charge}"))), ..Default::default() }
        }
        Pod::Mode(_) if !here => cannot(format!("{name} are not connected")),
        Pod::Mode(_) if !p.ready() => cannot("this needs full control over them, which is set up in System Settings, under AirPods"),
        Pod::Mode(m) => {
            let modes = p.modes(crate::settings::Settings::load(&crate::settings::settings_path()).airpods.of(a).allow_off);
            // Without that, as much as possible gets through.
            let m = if m == Mode::Off && !modes.contains(&m) { Mode::Transparent } else { m };
            if !modes.contains(&m) {
                return cannot(format!("{name} do not have that"));
            }
            share::ask(&Order::Mode(a, m));
            did(crate::ui::pods::sign(m), m.name())
        }
    }
}

fn cancel(b: Bell) -> Came {
    let s = clock::load();
    let (n, word, what) = match b {
        Bell::Timer => (s.timers.iter().filter(|t| t.ends.is_some()).count(), "timer", "set:stop:timer"),
        Bell::Alarm => (s.alarms.iter().filter(|a| a.on).count(), "alarm", "set:stop:alarm"),
    };
    if n == 0 {
        return cannot(format!("there is no {word} set"));
    }
    apps::show("clock", what);
    let all = if n == 1 { format!("the {word}") } else { format!("{n} {word}s") };
    did(if b == Bell::Timer { Sym::Timer } else { Sym::Alarm }, format!("Switched off {all}"))
}

/// Something in the calendar.
pub struct Planned {
    id: u64,
    day: i64,
    /// It takes place more than once.
    again: bool,
    /// What it is called, and when it is.
    pub name: String,
}

/// What goes by these words in the calendar, on this day or any time from today on.
pub fn planned(words: &str, on: &str) -> Option<Planned> {
    use crate::apps::calendar;
    use crate::logic::agenda::Repeat;
    let today = calendar::today();
    let day = if on.trim().is_empty() { None } else { Some(when::date(on, today)?) };
    let all = calendar::load();
    let o = all.called(words, day.unwrap_or(today), day.is_some())?;
    let at = o.event.start.map(|s| format!(" at {}", calendar::clock_time(s))).unwrap_or_default();
    let again = o.event.repeat != Repeat::Never;
    let only = if again { ", only this time" } else { "" };
    let name = format!("\u{201c}{}\u{201d}, {}{at}{only}", o.event.title, when::name(o.began, today));
    Some(Planned { id: o.event.id, day: o.began, again, name })
}

fn add_event(title: &str, date: &str, start: Option<u32>, long: Option<u32>, place: &str) -> Came {
    use crate::apps::calendar;
    let today = calendar::today();
    let Some(day) = when::date(date, today) else {
        return cannot(format!("{date} is no day that can be found. Ask the user which day it is"));
    };
    // What takes no time is only to be thought of, and at that time.
    let remind = long == Some(0);
    let long = if remind { 15 } else { long.unwrap_or(60) };
    let e = Event {
        title: title.trim().into(),
        day,
        start,
        long: if start.is_some() { long } else { 60 },
        // Small models repeat what it is called when they know of no place.
        place: if title.to_lowercase().contains(&place.trim().to_lowercase()) { String::new() } else { place.trim().into() },
        // Long enough ahead to get there, and in the morning for a whole day.
        alert: Some(if start.is_some() && !remind { 15 } else { 0 }),
        ..Default::default()
    };
    // Whatever takes place at the same time is worth a word.
    let there = calendar::load();
    let same: Vec<String> = match start {
        Some(s) if !remind => {
            there.on(day).iter().filter(|o| o.from.is_some_and(|f| f.0 < s + long && s < f.1)).map(|o| o.event.title.clone()).collect()
        }
        _ => vec![],
    };
    let Ok(text) = serde_json::to_string(&e) else { return cannot("it could not be written down") };
    apps::show("calendar", &format!("add:{}", text::hex(&text)));
    let at = start.map(|s| format!(" at {}", calendar::clock_time(s))).unwrap_or_default();
    let what = if remind {
        format!("Reminder: {}, {}{at}", e.title, when::name(day, today))
    } else {
        format!("{}: {}{at}", e.title, when::name(day, today))
    };
    let mut c = did(if remind { Sym::Bell } else { Sym::Calendar }, what);
    if !same.is_empty() {
        c.told += &format!(". At the same time there is: {}", same.join("; "));
    }
    c
}

pub fn write_document(title: &str, text: &str) -> Came {
    use windows::Win32::UI::Shell::FOLDERID_Documents;
    let Some(dir) = folder::known(&FOLDERID_Documents) else { return cannot("there is no folder for documents") };
    let clean: String = title.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(80).collect::<String>();
    let name = if files::bad_name(&clean) { "Untitled".to_string() } else { clean };
    let name = files::free_name(&format!("{name}.txt"), |n| std::path::Path::new(&dir).join(n).exists());
    let path = format!(r"{dir}\{name}");
    // Every line ends the way Windows has always had it.
    if let Err(e) = std::fs::write(&path, text.replace("\r\n", "\n").replace('\n', "\r\n")) {
        return cannot(e.to_string());
    }
    if apps::stands_in(&Settings::load(&settings_path()), "textedit") {
        apps::show("textedit", &path);
    } else {
        shell::open(&path, None, None);
    }
    leads(did(Sym::Pen, format!("Wrote \u{201c}{name}\u{201d} in Documents")))
}

fn write_mail(to: &str, subject: &str, text: &str) -> Came {
    let part = |s: &str| text::url_encode(&s.replace("\r\n", "\n").replace('\n', "\r\n")).replace('+', "%20");
    let to: String = to.chars().filter(|c| c.is_alphanumeric() || "@.-_+,;".contains(*c)).collect();
    let mut body = part(text);
    // Windows does not take longer addresses than that.
    if body.len() > 1800 {
        let end = (0..=1800)
            .rev()
            .find(|i| body.is_char_boundary(*i) && !body[..*i].ends_with('%') && !body[..i.saturating_sub(1)].ends_with('%'))
            .unwrap_or(0);
        body.truncate(end);
    }
    shell::open(&format!("mailto:{to}?subject={}&body={body}", part(subject)), None, None);
    leads(did(Sym::Pen, "Prepared an email for you to check and send"))
}

fn media(p: Play) -> Came {
    let Some(now) = services::media(MediaCmd::Query) else { return cannot("nothing is playing") };
    let (cmd, sym, word) = match p {
        Play::Play if now.playing => return did(Sym::Play, format!("Playing \u{201c}{}\u{201d}", now.title)),
        Play::Pause if !now.playing => return did(Sym::Pause, "Paused"),
        Play::Play => (MediaCmd::PlayPause, Sym::Play, "Playing"),
        Play::Pause => (MediaCmd::PlayPause, Sym::Pause, "Paused"),
        Play::Next => (MediaCmd::Next, Sym::Next, "Skipped to"),
        Play::Previous => (MediaCmd::Previous, Sym::Previous, "Back to"),
    };
    match services::media(cmd) {
        Some(m) => did(sym, format!("{word} \u{201c}{}\u{201d}", m.title)),
        None => did(sym, word),
    }
}

fn state() -> Came {
    let (b, n) = (status::battery(), status::network());
    let mut all = vec![];
    if b.present {
        let how = if b.charging {
            ", charging"
        } else if b.plugged {
            ", plugged in"
        } else {
            ", on battery"
        };
        let left = b.seconds_left.filter(|_| !b.plugged).map(|s| format!(", about {} left", long(s / 60 * 60))).unwrap_or_default();
        all.push(format!("battery {}%{how}{left}", b.percent));
    } else {
        all.push("no battery, runs on mains power".into());
    }
    all.push(match (n.online, n.wifi) {
        (false, _) => "not connected to a network".into(),
        (true, true) => format!(
            "connected to the Wi-Fi \"{}\" with a {} signal",
            n.name,
            ["weak", "weak", "fair", "good", "strong", "strong"][n.bars.min(5) as usize]
        ),
        (true, false) => "connected to the network by cable".into(),
    });
    if let Some(l) = sound::level(false) {
        all.push(if l.muted { "sound muted".into() } else { format!("sound volume {:.0}%", l.volume * 100.0) });
    }
    let (free, total) = memory();
    all.push(format!("memory {free:.1} GB free of {total:.0} GB"));
    let disk = std::env::var("SystemDrive").unwrap_or("C:".into());
    if let Some(f) = folder::free_space(&format!("{disk}\\")) {
        all.push(format!("disk {disk} {} free", amount(f)));
    }
    all.push(format!("{}, dark mode {}", status::os_name(), if status::system_dark() { "on" } else { "off" }));
    // What keeps it busy takes two looks, a moment apart.
    let mut w = tasks::Watch::default();
    w.look();
    std::thread::sleep(std::time::Duration::from_millis(700));
    let (mut each, load) = w.look();
    all.push(format!("processor {:.0}% busy", (load.user + load.system) * 100.0));
    each.retain(|t| t.pid > 4 && t.cpu >= 2.0);
    each.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    if !each.is_empty() {
        let names: Vec<String> = each.iter().take(4).map(|t| format!("{} {:.0}%", t.name, t.cpu)).collect();
        all.push(format!("busiest: {}", names.join(", ")));
    }
    Came { told: format!("{}.", all.join("; ")), ..Default::default() }
}

/// Free memory and all there is, in gigabytes.
fn memory() -> (f64, f64) {
    use windows::Win32::System::SystemInformation::*;
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let _ = unsafe { GlobalMemoryStatusEx(&mut m) };
    let g = |b: u64| b as f64 / (1u64 << 30) as f64;
    (g(m.ullAvailPhys), g(m.ullTotalPhys))
}

/// So many seconds, in words.
fn long(secs: u32) -> String {
    let one = |n: u32, w: &str| (n > 0).then(|| format!("{n} {w}{}", if n == 1 { "" } else { "s" }));
    let all: Vec<String> =
        [one(secs / 3600, "hour"), one(secs / 60 % 60, "minute"), one(secs % 60, "second")].into_iter().flatten().collect();
    if all.is_empty() {
        "no time".into()
    } else {
        all.join(" ")
    }
}

fn named(label: &str) -> String {
    if label.is_empty() {
        String::new()
    } else {
        format!(": {label}")
    }
}
