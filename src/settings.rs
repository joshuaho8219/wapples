//! User settings, stored as readable JSON in `%APPDATA%\Wapples\settings.json`.
//! Unknown or missing fields fall back to defaults, so old and hand-edited files keep working.

use crate::logic::pods::state::Own;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum LiveGlass {
    /// Show what is behind the glass as it is at every moment, for as long as anything there can move.
    #[default]
    Auto,
    /// Never capture the screen; the glass always shows the wallpaper.
    Off,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum IconStyle {
    /// Every icon sits on a matching rounded tile.
    #[default]
    Tiles,
    /// Tiles with dark backgrounds.
    Dark,
    /// Single-tone icons on clear glass.
    Clear,
    /// The app's own icon, untouched.
    Original,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FontChoice {
    #[default]
    Inter,
    System,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum CornerAction {
    #[default]
    None,
    Overview,
    Library,
    Search,
    ControlCenter,
    ShowDesktop,
    Lock,
    DisplaySleep,
}

impl CornerAction {
    pub const ALL: [(CornerAction, &'static str); 8] = [
        (CornerAction::None, "Off"),
        (CornerAction::Overview, "Overview"),
        (CornerAction::Library, "Launchpad"),
        (CornerAction::Search, "Search"),
        (CornerAction::ControlCenter, "Control Center"),
        (CornerAction::ShowDesktop, "Show Desktop"),
        (CornerAction::Lock, "Lock Screen"),
        (CornerAction::DisplaySleep, "Turn Off Display"),
    ];
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum WebEngine {
    #[default]
    Bing,
    Google,
    DuckDuckGo,
}

impl WebEngine {
    pub const ALL: [(WebEngine, &'static str); 3] =
        [(WebEngine::Bing, "Bing"), (WebEngine::Google, "Google"), (WebEngine::DuckDuckGo, "DuckDuckGo")];

    pub fn url(self, q: &str) -> String {
        let q = crate::logic::text::url_encode(q);
        match self {
            WebEngine::Bing => format!("https://www.bing.com/search?q={q}"),
            WebEngine::Google => format!("https://www.google.com/search?q={q}"),
            WebEngine::DuckDuckGo => format!("https://duckduckgo.com/?q={q}"),
        }
    }
}

/// A global shortcut. `mods` uses the `RegisterHotKey` bits: Alt 1, Ctrl 2, Shift 4, Win 8.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub mods: u32,
    pub key: u32,
}

impl Hotkey {
    pub const OFF: Hotkey = Hotkey { mods: 0, key: 0 };
    pub fn is_off(&self) -> bool {
        self.key == 0
    }
    pub fn label(&self) -> String {
        if self.is_off() {
            return "Off".into();
        }
        let mut s = String::new();
        for (bit, n) in [(2, "Ctrl"), (1, "Alt"), (4, "Shift"), (8, "Win")] {
            if self.mods & bit != 0 {
                s.push_str(n);
                s.push_str(" + ");
            }
        }
        s.push_str(&match self.key {
            0x20 => "Space".to_string(),
            0x25 => "Left".into(),
            0x26 => "Up".into(),
            0x27 => "Right".into(),
            0x28 => "Down".into(),
            0xC0 => "`".into(),
            0x70..=0x87 => format!("F{}", self.key - 0x6F),
            k @ (0x30..=0x39 | 0x41..=0x5A) => (k as u8 as char).to_string(),
            k => format!("Key {k}"),
        });
        s
    }
}

/// Something kept in the dock.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Pin {
    pub name: String,
    /// Executable, shortcut or folder to open.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    /// Command line from the shortcut, for apps that start through a launcher.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub args: String,
    /// Application user model ID; the only identity packaged (Store) apps have.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub aumid: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Glass {
    /// 0 = ultra clear, 1 = fully tinted. Drives every glass surface at once.
    pub tint: f32,
    /// Edge refraction strength, 0..1.
    pub refraction: f32,
    pub live: LiveGlass,
    pub reduce_motion: bool,
}

impl Default for Glass {
    fn default() -> Self {
        Glass { tint: 0.42, refraction: 0.6, live: LiveGlass::Auto, reduce_motion: false }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Dock {
    pub enabled: bool,
    pub icon_size: f32,
    pub magnify: bool,
    pub magnification: f32,
    pub autohide: bool,
    pub icons: IconStyle,
    pub previews: bool,
    /// Clicking the icon of the active app minimises it, as the Windows taskbar does.
    pub click_minimizes: bool,
    pub show_library: bool,
    pub show_trash: bool,
    /// `None` until the first run has imported the user's taskbar pins.
    pub pins: Option<Vec<Pin>>,
}

impl Default for Dock {
    fn default() -> Self {
        Dock {
            enabled: true,
            icon_size: 50.0,
            magnify: true,
            magnification: 1.45,
            autohide: false,
            icons: IconStyle::Tiles,
            previews: true,
            click_minimizes: true,
            show_library: true,
            show_trash: true,
            pins: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Bar {
    pub enabled: bool,
    /// Draw a glass strip behind the bar instead of leaving it clear.
    pub background: bool,
    pub app_menus: bool,
    pub tray_icons: bool,
    pub battery_percent: bool,
    pub seconds: bool,
    pub date: bool,
    pub all_monitors: bool,
}

impl Default for Bar {
    fn default() -> Self {
        Bar {
            enabled: true,
            background: false,
            app_menus: true,
            tray_icons: true,
            battery_percent: false,
            seconds: false,
            date: true,
            all_monitors: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Windows {
    /// Mac-style title bars: round buttons, a centred title, and rounder corners.
    #[serde(alias = "beads")]
    pub frames: bool,
    /// Show the title where there is nothing but a title bar. Programs that keep tabs or tools up there
    /// never get one.
    pub titles: bool,
    /// Where there is no room for the round buttons at the left end of that row, they go to the right end, rather than on a
    /// bar on top of the window.
    pub right: bool,
}

impl Default for Windows {
    fn default() -> Self {
        Windows { frames: true, titles: true, right: false }
    }
}

impl Windows {
    /// Room to keep free above windows that fill the screen, for bars on top of them. In DIPs.
    pub fn headroom(&self) -> f32 {
        if self.frames && !self.right {
            crate::logic::framing::STRIP
        } else {
            0.0
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Desktop {
    /// Show what is on the desktop the way a Mac does, in place of Explorer's own icons.
    pub icons: bool,
    /// Size of a picture, in DIPs.
    pub size: f32,
    /// Icons move out from under the widgets of other programs, such as Rainmeter's skins.
    pub make_room: bool,
}

impl Default for Desktop {
    fn default() -> Self {
        Desktop { icons: true, size: 64.0, make_room: true }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Shortcuts {
    pub search: Hotkey,
    pub overview: Hotkey,
    pub library: Hotkey,
    pub control_center: Hotkey,
    pub next_window: Hotkey,
    pub assistant: Hotkey,
    pub dictation: Hotkey,
}

impl Default for Shortcuts {
    fn default() -> Self {
        Shortcuts {
            search: Hotkey { mods: 1, key: 0x20 },
            overview: Hotkey { mods: 3, key: 0x26 },
            library: Hotkey { mods: 3, key: 0x41 },
            control_center: Hotkey { mods: 3, key: 0x43 },
            next_window: Hotkey { mods: 1, key: 0xC0 },
            // With Ctrl, these would be letters on some keyboards.
            assistant: Hotkey { mods: 5, key: 0x20 },
            dictation: Hotkey { mods: 5, key: 0x44 },
        }
    }
}

/// When the assistant speaks its answers.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Speak {
    Never,
    /// Whoever asks by voice is answered by voice.
    #[default]
    Asked,
    Always,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Assistant {
    /// Which model to use, or nothing for the one that suits the computer.
    pub mind: String,
    /// Listen for "Hey Qwen".
    pub wake: bool,
    pub speak: Speak,
    /// What was chosen before there was a voice for each language: one of Windows', by what Windows calls it.
    pub voice: String,
    /// Read each answer with the voice for the language that it is in. Otherwise, a single voice reads everything.
    pub follow: bool,
    /// The language that this one is for, such as "es".
    pub tongue: String,
    /// The voice for each language, where one was chosen: "natural:" and one of those that run here, "plain" or "plain man"
    /// for that of espeak-ng, or what Windows calls one of its own. "" stands for languages that only have the plain one.
    pub voices: BTreeMap<String, String>,
    /// How fast it speaks.
    pub pace: f32,
    /// Show it in the menu bar.
    pub icon: bool,
}

impl Assistant {
    /// The language of the voice that reads everything, if it is not to change with what there is to read.
    pub fn only(&self) -> Option<&str> {
        (!self.follow).then_some(if self.tongue.is_empty() { "en" } else { &self.tongue })
    }
}

impl Default for Assistant {
    fn default() -> Self {
        Assistant {
            mind: String::new(),
            wake: false,
            speak: Speak::default(),
            voice: String::new(),
            follow: true,
            tongue: String::new(),
            voices: BTreeMap::new(),
            pace: 1.0,
            icon: true,
        }
    }
}

/// AirPods.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Airpods {
    /// Look after them at all.
    pub on: bool,
    /// An icon in the menu bar while a pair is connected.
    pub icon: bool,
    /// A card when a pair connects, when its case is opened near by, and when it runs low.
    pub card: bool,
    /// What the user has decided about each pair, by its address in digits.
    pub own: BTreeMap<String, Own>,
}

impl Default for Airpods {
    fn default() -> Self {
        Airpods { on: true, icon: true, card: true, own: BTreeMap::new() }
    }
}

impl Airpods {
    pub fn key(address: u64) -> String {
        format!("{address:012X}")
    }

    pub fn of(&self, address: u64) -> Own {
        self.own.get(&Self::key(address)).cloned().unwrap_or_default()
    }

    /// To change what has been decided about a pair.
    pub fn about(&mut self, address: u64) -> &mut Own {
        self.own.entry(Self::key(address)).or_default()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Wallpaper {
    /// Name of the built-in wallpaper in use, or empty when the user's own is showing.
    pub theme: String,
    /// The user's desktop from before Wapples changed it, restored on quit.
    pub own: Option<OwnWallpaper>,
    /// The same, as the first release stored it: only a path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<String>,
}

/// A desktop background in enough detail to put it back.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct OwnWallpaper {
    /// Device path of each display and the picture on it; no picture means a plain colour.
    pub displays: Vec<(String, String)>,
    /// Fill, fit, stretch and so on, as a `DESKTOP_WALLPAPER_POSITION`.
    pub fit: i32,
    /// Folder or pictures of a slide show, when one was running.
    pub slides: Vec<String>,
    pub slide_options: i32,
    pub slide_ms: u32,
}

/// Windows state that must be put back on exit. Persisted so a crash cannot lose it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Restore {
    /// `ABM_GETSTATE` value from before the taskbar was hidden.
    pub taskbar_state: Option<u32>,
    /// Process that hid it. A guardian only cleans up after the instance it was watching.
    pub owner: u32,
}

impl Restore {
    /// Take the saved state if it is there to be restored by `whose` guardian (or by anyone).
    pub fn claim(&mut self, whose: Option<u32>) -> Option<u32> {
        if whose.is_some_and(|p| p != self.owner) {
            return None;
        }
        self.taskbar_state.take()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub welcomed: bool,
    pub appearance: Appearance,
    pub font: FontChoice,
    /// `None` follows the Windows accent colour.
    pub accent: Option<u32>,
    pub hide_taskbar: bool,
    pub glass: Glass,
    pub dock: Dock,
    pub bar: Bar,
    pub windows: Windows,
    pub desktop: Desktop,
    /// Apps of Windows' own that stay in use, by the names of ours that would replace them.
    pub originals: Vec<String>,
    /// Win+I, Ctrl+Shift+Esc and Win+Shift+S lead to ours too.
    pub keys: bool,
    /// Offer Windows Terminal colors to match.
    pub terminal: bool,
    /// Open folders in the Finder rather than in File Explorer.
    pub finder: bool,
    pub search_files: bool,
    pub web_engine: WebEngine,
    /// Press Space in File Explorer to preview the selected file.
    pub peek: bool,
    /// Top-left, top-right, bottom-left, bottom-right.
    pub corners: [CornerAction; 4],
    pub shortcuts: Shortcuts,
    pub assistant: Assistant,
    pub airpods: Airpods,
    pub wallpaper: Wallpaper,
    pub restore: Restore,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            welcomed: false,
            appearance: Appearance::Auto,
            font: FontChoice::Inter,
            accent: None,
            hide_taskbar: true,
            glass: Glass::default(),
            dock: Dock::default(),
            bar: Bar::default(),
            windows: Windows::default(),
            desktop: Desktop::default(),
            originals: vec![],
            keys: true,
            terminal: true,
            finder: true,
            search_files: true,
            web_engine: WebEngine::default(),
            peek: true,
            corners: [CornerAction::None; 4],
            shortcuts: Shortcuts::default(),
            assistant: Assistant::default(),
            airpods: Airpods::default(),
            wallpaper: Wallpaper::default(),
            restore: Restore::default(),
        }
    }
}

impl Settings {
    /// Pull out-of-range values from hand-edited files back to something drawable.
    pub fn sanitize(&mut self) {
        let fix = |v: &mut f32, lo: f32, hi: f32, def: f32| {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { def };
        };
        fix(&mut self.glass.tint, 0.0, 1.0, 0.42);
        fix(&mut self.glass.refraction, 0.0, 1.0, 0.6);
        fix(&mut self.dock.icon_size, 28.0, 96.0, 50.0);
        fix(&mut self.desktop.size, 40.0, 112.0, 64.0);
        fix(&mut self.dock.magnification, 1.0, 2.2, 1.45);
        self.airpods.own.values_mut().for_each(Own::sanitize);
    }

    pub fn parse(json: &str) -> Result<Settings, String> {
        let mut s: Settings = serde_json::from_str(json).map_err(|e| e.to_string())?;
        s.sanitize();
        Ok(s)
    }

    pub fn load(path: &Path) -> Settings {
        match std::fs::read_to_string(path) {
            Ok(t) => Settings::parse(&t).unwrap_or_else(|_| {
                // Keep the unreadable file so nothing the user wrote is lost.
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                Settings::default()
            }),
            Err(_) => Settings::default(),
        }
    }

    /// What to change in `self` to get `to`, and nothing else, so that two processes can both change
    /// settings without undoing what the other did.
    pub fn patch(&self, to: &Settings) -> Option<String> {
        let v = |s: &Settings| serde_json::to_value(s).unwrap_or_default();
        difference(&v(self), &v(to)).map(|d| d.to_string())
    }

    /// Follow such a change.
    pub fn follow(&mut self, patch: &str) -> bool {
        let (Ok(mut v), Ok(p)) = (serde_json::to_value(&*self), serde_json::from_str(patch)) else { return false };
        merge(&mut v, p);
        match serde_json::from_value::<Settings>(v) {
            Ok(mut s) => {
                s.sanitize();
                *self = s;
                true
            }
            Err(_) => false,
        }
    }

    /// Write to a temporary file and swap it in, so a power cut never leaves half a file.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, path)
    }
}

/// The fields that differ, where nothing at all stands for one that is to go.
fn difference(a: &Value, b: &Value) -> Option<Value> {
    match (a, b) {
        _ if a == b => None,
        (Value::Object(x), Value::Object(y)) => {
            let mut out = serde_json::Map::new();
            for (k, v) in y {
                if let Some(d) = x.get(k).map_or(Some(v.clone()), |old| difference(old, v)) {
                    out.insert(k.clone(), d);
                }
            }
            for k in x.keys().filter(|k| !y.contains_key(*k)) {
                out.insert(k.clone(), Value::Null);
            }
            Some(Value::Object(out))
        }
        _ => Some(b.clone()),
    }
}

fn merge(to: &mut Value, patch: Value) {
    let Value::Object(p) = patch else {
        *to = patch;
        return;
    };
    if !to.is_object() {
        *to = Value::Object(Default::default());
    }
    if let Value::Object(t) = to {
        for (k, v) in p {
            if v.is_null() {
                t.remove(&k);
            } else {
                merge(t.entry(k).or_insert(Value::Null), v);
            }
        }
    }
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Wapples")
}

/// Regenerable files: compiled shaders, rendered wallpapers, the log.
pub fn cache_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Wapples")
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let mut s = Settings { welcomed: true, accent: Some(0x3478f6), ..Default::default() };
        s.dock.pins = Some(vec![Pin { name: "Terminal".into(), aumid: "X!App".into(), ..Default::default() }]);
        s.corners[1] = CornerAction::ShowDesktop;
        assert_eq!(Settings::parse(&serde_json::to_string(&s).unwrap()).unwrap(), s);
    }

    #[test]
    fn partial_files_fill_in_defaults() {
        let s = Settings::parse(r#"{"glass":{"tint":0.9},"unknown_future_key":1}"#).unwrap();
        assert_eq!(s.glass.tint, 0.9);
        assert_eq!(s.dock, Dock::default());
    }

    #[test]
    fn out_of_range_values_are_pulled_back() {
        let s = Settings::parse(r#"{"dock":{"icon_size":9000,"magnification":-4},"glass":{"tint":7}}"#).unwrap();
        assert_eq!((s.dock.icon_size, s.dock.magnification, s.glass.tint), (96.0, 1.0, 1.0));
    }

    #[test]
    fn a_broken_file_is_kept_aside() {
        let d = std::env::temp_dir().join(format!("wapples-test-{}", std::process::id()));
        let p = d.join("settings.json");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(Settings::load(&p), Settings::default());
        assert!(d.join("settings.json.bad").exists());
        Settings::default().save(&p).unwrap();
        assert_eq!(Settings::load(&p), Settings::default());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_guardian_only_restores_for_its_own_instance() {
        let saved = Restore { taskbar_state: Some(2), owner: 500 };
        assert_eq!(saved.clone().claim(Some(499)), None, "an older guardian must leave a newer instance alone");
        let mut s = saved.clone();
        assert_eq!(s.claim(Some(500)), Some(2));
        assert_eq!(s.claim(Some(500)), None, "restoring twice does nothing");
        assert_eq!(saved.clone().claim(None), Some(2), "start-up and --restore clean up after anyone");
    }

    #[test]
    fn two_processes_change_different_things() {
        let base = Settings { accent: Some(7), ..Default::default() };
        let mut a = base.clone();
        a.dock.autohide = true;
        a.accent = None;
        let mut b = base.clone();
        b.dock.icon_size = 60.0;
        b.dock.pins = Some(vec![Pin { name: "X".into(), ..Default::default() }]);
        let p = base.patch(&a).unwrap();
        assert!(!p.contains("icon_size"), "{p}");
        assert!(b.follow(&p));
        assert_eq!((b.dock.autohide, b.accent, b.dock.icon_size), (true, None, 60.0));
        assert!(b.dock.pins.is_some());
        assert_eq!(base.patch(&base), None);
        assert!(!b.follow("nonsense"));
    }

    #[test]
    fn hotkey_labels() {
        assert_eq!(Hotkey { mods: 1, key: 0x20 }.label(), "Alt + Space");
        assert_eq!(Hotkey { mods: 3, key: 0x41 }.label(), "Ctrl + Alt + A");
        assert_eq!(Hotkey::OFF.label(), "Off");
    }
}
