//! The pages of System Settings: what they are called, what can be found on them, and which of
//! Windows' own pages they stand for.

use super::symbols::Sym;

pub struct Pane {
    pub id: &'static str,
    pub name: &'static str,
    pub sym: Sym,
    pub color: u32,
    /// Which block of the sidebar it is in. Pages of none are reached from another.
    pub block: Option<u8>,
    pub up: &'static str,
    /// The page in Windows with everything about it.
    pub more: &'static str,
    /// The pages of Windows' it can stand for, because what they are for can be done on it. Any others
    /// would only be one step further away.
    pub links: &'static [&'static str],
    /// What is on it, and other words for that.
    pub find: &'static [(&'static str, &'static str)],
}

const fn p(id: &'static str, name: &'static str, sym: Sym, color: u32, block: u8) -> Pane {
    Pane { id, name, sym, color, block: Some(block), up: "", more: "", links: &[], find: &[] }
}

const fn sub(up: &'static str, id: &'static str, name: &'static str, sym: Sym, color: u32) -> Pane {
    Pane { id, name, sym, color, block: None, up, more: "", links: &[], find: &[] }
}

pub static ALL: &[Pane] = &[
    Pane {
        more: "network-wifi",
        links: &["network-wifi", "network-wifisettings"],
        find: &[("Wi-Fi", "wireless network internet wlan password"), ("Known networks", "forget saved join automatically")],
        ..p("wifi", "Wi-Fi", Sym::Wifi, 0x3b82f6, 0)
    },
    Pane {
        more: "bluetooth",
        links: &["bluetooth", "connecteddevices", "devices"],
        find: &[("Bluetooth", "headphones earbuds pair wireless devices")],
        ..p("bluetooth", "Bluetooth", Sym::Bluetooth, 0x3b82f6, 0)
    },
    Pane {
        more: "network",
        links: &["network", "network-status", "network-ethernet"],
        find: &[("Network", "internet ethernet lan ip address dns router"), ("VPN", "private network"), ("Proxy", "server")],
        ..p("network", "Network", Sym::Globe, 0x3b82f6, 0)
    },
    Pane {
        more: "powersleep",
        links: &["powersleep", "batterysaver", "batterysaver-settings"],
        find: &[
            ("Battery", "power charge health energy saver percent"),
            ("Energy mode", "performance efficiency power plan"),
            ("Turn display off", "screen timeout idle"),
            ("Sleep", "standby hibernate lid power button"),
        ],
        ..p("energy", "Battery", Sym::Battery, 0x35b556, 0)
    },
    Pane { find: &[("General", "")], ..p("general", "General", Sym::Gear, 0x8a93a3, 1) },
    Pane {
        more: "easeofaccess",
        links: &[
            "easeofaccess",
            "easeofaccess-visualeffects",
            "easeofaccess-narrator",
            "easeofaccess-magnifier",
            "easeofaccess-keyboard",
            "easeofaccess-mouse",
        ],
        find: &[
            ("Accessibility", "ease of access"),
            ("Narrator", "screen reader voiceover speak"),
            ("Magnifier", "zoom"),
            ("Text size", "bigger larger font"),
            ("Animations", "reduce motion"),
            ("Transparency", "reduce"),
            ("Sticky keys", "slow keys toggle keys mouse keys"),
            ("On-screen keyboard", ""),
            ("Live captions", "subtitles hearing"),
            ("Color filters", "color blind contrast"),
        ],
        ..p("access", "Accessibility", Sym::Access, 0x3b82f6, 1)
    },
    Pane {
        more: "personalization",
        links: &["colors", "personalization-colors", "personalization"],
        find: &[
            ("Appearance", "theme look"),
            ("Dark mode", "light night theme"),
            ("Accent color", "highlight"),
            ("Liquid glass", "clear tinted transparency clarity refraction"),
            ("Typeface", "font inter segoe"),
        ],
        ..p("appearance", "Appearance", Sym::Contrast, 0x23252b, 1)
    },
    Pane {
        more: "taskbar",
        find: &[("Menu bar", "clock date seconds battery percentage tray icons")],
        ..p("menubar", "Menu Bar", Sym::TopBar, 0x5a6272, 1)
    },
    Pane {
        find: &[
            ("Qwen", "assistant ai siri copilot model chat ask"),
            ("Hey Qwen", "listen microphone voice wake word call by name"),
            ("Spoken answers", "voice speak read aloud speed always language accent male female sample automatic switch"),
            ("Dictation", "speech to text typing"),
        ],
        ..p("qwen", "Qwen", Sym::Qwen, 0x6a5cf0, 1)
    },
    Pane {
        more: "multitasking",
        find: &[
            ("Dock", "icon size magnify hide taskbar launchpad"),
            ("Window frames", "title bars round buttons traffic lights names titles position tabs browser bar on top"),
            ("Desktop icons", "size"),
            ("Make room for widgets", "rainmeter skins gadgets move icons aside"),
            ("Hot corners", "overview"),
            ("Finder", "file explorer folders quick look"),
            ("Snap", "multitasking virtual desktops tile"),
        ],
        ..p("desktop", "Desktop & Dock", Sym::DockBar, 0x23252b, 1)
    },
    Pane {
        more: "display",
        links: &["display", "screenrotation"],
        find: &[
            ("Displays", "monitor screen resolution"),
            ("Resolution", "sharp pixels"),
            ("Size of everything", "scale dpi zoom larger text"),
            ("Refresh rate", "hertz hz"),
            ("Brightness", "dim"),
            ("HDR", "high dynamic range"),
            ("Mirror or extend", "second screen projector arrangement"),
            ("Night light", "blue warm"),
        ],
        ..p("displays", "Displays", Sym::Display, 0x3b82f6, 1)
    },
    Pane { find: &[("Screen saver", "idle")], ..p("saver", "Screen Saver", Sym::Saver, 0x35b3c9, 1) },
    Pane {
        more: "search-permissions",
        links: &["search"],
        find: &[("Search", "spotlight find files web engine")],
        ..p("search", "Search", Sym::Search, 0x8a93a3, 1)
    },
    Pane {
        more: "personalization-background",
        links: &["personalization-background"],
        find: &[("Wallpaper", "background desktop picture")],
        ..p("wallpaper", "Wallpaper", Sym::Picture, 0x35b3c9, 1)
    },
    Pane {
        more: "notifications",
        links: &["notifications"],
        find: &[("Notifications", "alerts banners toast"), ("Do not disturb", "focus quiet hours")],
        ..p("notices", "Notifications", Sym::Bell, 0xf04438, 2)
    },
    Pane {
        more: "sound",
        links: &["sound", "apps-volume", "sound-devices"],
        find: &[
            ("Sound", "audio volume"),
            ("Output", "speakers headphones balance"),
            ("Input", "microphone"),
            ("Volume of each app", "mixer"),
            ("Sound effects", "alerts beep"),
        ],
        ..p("sound", "Sound", Sym::Volume2, 0xf0457a, 2)
    },
    Pane {
        more: "lockscreen",
        links: &["lockscreen"],
        find: &[("Lock screen", "picture password"), ("Ask for the password", "require sign in")],
        ..p("lock", "Lock Screen", Sym::Lock, 0x23252b, 3)
    },
    Pane {
        more: "privacy",
        links: &["privacy", "windowsdefender"],
        find: &[
            ("Privacy", "permissions"),
            ("Location", "gps"),
            ("Camera", "webcam"),
            ("Microphone", ""),
            ("Virus protection", "defender antivirus security malware"),
            ("Firewall", ""),
        ],
        ..p("privacy", "Privacy & Security", Sym::Hand, 0x3b82f6, 3)
    },
    Pane {
        more: "otherusers",
        find: &[("Users", "account people"), ("Your account", "picture name profile"), ("Password", "pin fingerprint face hello sign in")],
        ..p("users", "Users", Sym::Users, 0x3b82f6, 3)
    },
    Pane {
        more: "typing",
        links: &["typing", "keyboard"],
        find: &[("Keyboard", "key repeat delay typing caret blink"), ("Shortcuts", "hotkeys keys"), ("Keyboard layouts", "language input")],
        ..p("keyboard", "Keyboard", Sym::Keyboard, 0x8a93a3, 4)
    },
    Pane {
        more: "mousetouchpad",
        links: &["mousetouchpad"],
        find: &[("Mouse", "pointer tracking speed double click scroll wheel left handed acceleration")],
        ..p("mouse", "Mouse", Sym::Mouse, 0x8a93a3, 4)
    },
    Pane {
        more: "devices-touchpad",
        links: &["devices-touchpad"],
        find: &[("Trackpad", "touchpad gestures tap click natural scrolling")],
        ..p("trackpad", "Trackpad", Sym::Trackpad, 0x8a93a3, 4)
    },
    Pane {
        more: "printers",
        links: &["printers"],
        find: &[("Printers", "scanner print queue default")],
        ..p("printers", "Printers", Sym::Printer, 0x8a93a3, 4)
    },
    Pane {
        more: "about",
        links: &["about", "deviceinformation"],
        find: &[("About this PC", "name model processor memory ram windows version specifications")],
        ..sub("general", "about", "About", Sym::Info, 0x8a93a3)
    },
    Pane {
        more: "windowsupdate",
        links: &["windowsupdate", "windowsupdate-history"],
        find: &[("Software update", "windows update upgrade")],
        ..sub("general", "update", "Software Update", Sym::Update, 0x8a93a3)
    },
    Pane {
        more: "storagesense",
        links: &["storagesense", "storagerecommendations"],
        find: &[("Storage", "disk space full clean up")],
        ..sub("general", "storage", "Storage", Sym::Drive, 0x8a93a3)
    },
    Pane {
        more: "startupapps",
        links: &["startupapps"],
        find: &[("Login items", "startup open at login boot launch")],
        ..sub("general", "login", "Login Items", Sym::List, 0x8a93a3)
    },
    Pane {
        more: "appsfeatures",
        links: &["appsfeatures"],
        find: &[("Installed apps", "uninstall remove programs delete")],
        ..sub("general", "programs", "Applications", Sym::Apps, 0x3b82f6)
    },
    Pane {
        more: "dateandtime",
        links: &["dateandtime"],
        find: &[("Date and time", "clock"), ("Time zone", "timezone"), ("24-hour time", "clock am pm")],
        ..sub("general", "time", "Date & Time", Sym::Clock, 0x3b82f6)
    },
    Pane {
        more: "regionlanguage",
        links: &["regionlanguage", "regionformatting", "language"],
        find: &[("Language", "locale"), ("Region", "country first day of week metric units")],
        ..sub("general", "region", "Language & Region", Sym::Globe, 0x3b82f6)
    },
    Pane {
        find: &[("Wapples", "quit reset open at login taskbar version"), ("Apps in place of Windows’ own", "textedit notepad replace")],
        ..sub("general", "wapples", "Wapples", Sym::Orange, 0xf08a2e)
    },
    Pane { find: &[("More settings in Windows", "")], ..sub("general", "windows", "Windows Settings", Sym::Window, 0x3b82f6) },
    Pane {
        find: &[
            ("AirPods", "headphones earbuds connect listening mode noise cancellation transparency adaptive"),
            ("Equalizer", "airpods bass treble low mid high"),
            ("Conversation Awareness", "airpods personalized volume"),
            ("Ear detection", "airpods pause automatic"),
            ("Microphone of AirPods", "voice isolation studio quality"),
        ],
        ..sub("", "pods", "AirPods", Sym::Pods, 0x8a93a3)
    },
    sub("pods", "pods-audio", "Audio & Routing", Sym::Volume2, 0xf0457a),
    Pane {
        find: &[("Press and hold AirPods", "stem head gestures nod swipe volume crown mute end call qwen")],
        ..sub("pods", "pods-controls", "Controls & Gestures", Sym::Press, 0x3b82f6)
    },
    Pane {
        find: &[("Hearing Aid", "airpods media assist hearing health")],
        ..sub("pods", "pods-hearing", "Hearing Health", Sym::Ear, 0x3b82f6)
    },
    Pane {
        find: &[("AirPods accessibility", "press speed hold duration one airpod tone volume")],
        ..sub("pods", "pods-access", "Accessibility", Sym::Access, 0x3b82f6)
    },
    Pane {
        find: &[("Battery of AirPods", "case charging optimized sounds")],
        ..sub("pods", "pods-battery", "Battery", Sym::Battery, 0x35b556)
    },
    Pane { find: &[("Heart rate", "airpods pulse bpm")], ..sub("pods", "pods-heart", "Heart Rate", Sym::Heart, 0xf04438) },
    sub("pods", "pods-about", "About", Sym::Info, 0x8a93a3),
    Pane { find: &[("Full control of AirPods", "super-airpods add-on")], ..sub("pods", "pods-full", "Full Control", Sym::Key, 0x6a5cf0) },
    sub("", "welcome", "Welcome to Wapples", Sym::Orange, 0xf08a2e),
    sub("", "account", "Your Account", Sym::User, 0x8a93a3),
    sub("wifi", "networks", "Known Networks", Sym::Wifi, 0x3b82f6),
    sub("network", "link", "Connection", Sym::Ethernet, 0x3b82f6),
    sub("time", "zones", "Time Zone", Sym::Globe, 0x3b82f6),
];

pub fn by_id(id: &str) -> Option<&'static Pane> {
    ALL.iter().find(|p| p.id == id)
}

/// The page for one of Windows' own, such as "ms-settings:display".
pub fn by_link(link: &str) -> Option<&'static Pane> {
    if link == "ms-availablenetworks:" {
        return by_id("wifi");
    }
    let page = link.strip_prefix("ms-settings:")?.split(['?', '&']).next()?.to_lowercase();
    if page.is_empty() || page == "home" {
        return by_id("general");
    }
    ALL.iter().find(|p| p.links.contains(&page.as_str()))
}

impl Pane {
    pub fn more(&self) -> Option<String> {
        (!self.more.is_empty()).then(|| format!("ms-settings:{}", self.more))
    }
}

/// What a search finds: the page, and what on it matched. The best come first.
pub fn search(what: &str) -> Vec<(&'static Pane, &'static str)> {
    let words: Vec<String> = what.to_lowercase().split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return vec![];
    }
    let mut out: Vec<(u32, &Pane, &str)> = vec![];
    for p in ALL {
        for (name, more) in p.find {
            let all = format!("{} {} {}", name, more, p.name).to_lowercase();
            // Words are found by how they begin.
            let begins =
                |t: &str, w: &str| t.split(|c: char| !c.is_alphanumeric()).any(|q| q.starts_with(w)) || t.contains(w) && w.len() > 3;
            if !words.iter().all(|w| begins(&all, w)) {
                continue;
            }
            let n = name.to_lowercase();
            let score = words.iter().filter(|w| begins(&n, w)).count() as u32 * 2 + n.starts_with(&words[0]) as u32;
            out.push((score, p, name));
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.0));
    out.into_iter().map(|o| (o.1, o.2)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_lead_to_one_page_each() {
        let id = |l: &str| by_link(l).map(|p| p.id);
        assert_eq!(id("ms-settings:display"), Some("displays"));
        assert_eq!(id("ms-settings:"), Some("general"));
        assert_eq!(id("ms-settings:Network-WiFi"), Some("wifi"));
        assert_eq!(id("ms-settings:notifications?x=1"), Some("notices"));
        assert_eq!(id("ms-availablenetworks:"), Some("wifi"));
        assert_eq!(id("ms-settings:nightlight"), None, "only Windows can change that");
        assert_eq!(id("ms-settings:gaming-gamebar"), None, "stays with Windows");
        assert_eq!(id("https://example.com"), None);
        let mut all: Vec<&str> = ALL.iter().flat_map(|p| p.links.iter().copied()).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), n, "no link stands for two pages");
    }

    #[test]
    fn every_page_can_be_reached() {
        for p in ALL {
            assert!(std::ptr::eq(by_id(p.id).unwrap(), p), "{} is there twice", p.id);
            assert!(p.up.is_empty() || by_id(p.up).is_some(), "{}", p.id);
        }
    }

    #[test]
    fn searching() {
        let first = |s: &str| search(s).first().map(|p| (p.0.id, p.1));
        assert_eq!(first("dark"), Some(("appearance", "Dark mode")));
        assert_eq!(first("hz"), Some(("displays", "Refresh rate")));
        assert_eq!(first("uninst"), Some(("programs", "Installed apps")));
        assert_eq!(first("time zone"), Some(("time", "Time zone")));
        assert_eq!(first("mouse").map(|f| f.0), Some("mouse"));
        assert_eq!(first("xyzzy"), None);
        assert!(search("  ").is_empty());
    }
}
