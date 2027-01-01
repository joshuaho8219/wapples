//! What the assistant does on this computer, and what it says about it.
//!
//! None of it does any harm: things are opened, and what is changed is easily changed back.

use crate::apps;
use crate::logic::ours::{self, Ours};
use crate::logic::panes::{self, Pane};
use crate::logic::parts::amount;
use crate::logic::symbols::Sym;
use crate::logic::talk::{address, Deed, Play, Side};
use crate::logic::{fuzzy, text};
use crate::settings::{settings_path, Settings};
use crate::sys::pc::sound;
use crate::sys::services::{self, FileHit, MediaCmd};
use crate::sys::shell::{self, InstalledApp};
use crate::sys::win::*;
use crate::sys::{core, folder, status};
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
    apps: Vec<InstalledApp>,
}

impl Hands {
    pub fn perform(&mut self, d: &Deed) -> Came {
        match d {
            Deed::Say(t) => Came { told: t.clone(), ..Default::default() },
            Deed::App(name) => self.open_app(name),
            Deed::Settings(page) => open_settings(page),
            Deed::Web(words) => open_web(words),
            Deed::Files(words) => find_files(words),
            Deed::Volume(n) => {
                sound::set_level(false, *n as f32 / 100.0);
                match sound::level(false) {
                    Some(l) => did(if *n == 0 { Sym::Mute } else { Sym::Volume2 }, format!("Volume at {:.0}%", l.volume * 100.0)),
                    None => cannot("there is nothing to play sound with"),
                }
            }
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
                did(Sym::Pen, format!("Note: {t}"))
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
        let own: Vec<(&'static Ours, &str)> =
            ours::ALL.iter().filter(|o| apps::stands_in(&cfg, o.id)).flat_map(|o| [(o, o.name), (o, o.of)]).collect();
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

fn find_files(words: &str) -> Came {
    let skip = ["my", "the", "a", "file", "files", "document", "documents", "about", "called", "named", "find"];
    let some: Vec<&str> = words.split_whitespace().filter(|w| !skip.contains(&w.to_lowercase().as_str())).collect();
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
    let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    Came {
        told: format!("Found, and shown to the user in a list: {}", names.join("; ")),
        shown: Some((Sym::Search, format!("Files for \u{201c}{words}\u{201d}"))),
        files,
        leads: false,
    }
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
