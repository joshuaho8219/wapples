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
    /// The pages of Windows' it stands for. The first one has everything that is not here.
    pub links: &'static [&'static str],
    /// What is on it, and other words for that.
    pub find: &'static [(&'static str, &'static str)],
}

const fn p(id: &'static str, name: &'static str, sym: Sym, color: u32, block: u8) -> Pane {
    Pane { id, name, sym, color, block: Some(block), up: "", links: &[], find: &[] }
}

const fn sub(up: &'static str, id: &'static str, name: &'static str, sym: Sym, color: u32) -> Pane {
    Pane { id, name, sym, color, block: None, up, links: &[], find: &[] }
}

pub static ALL: &[Pane] = &[
    Pane {
        links: &["network-wifi", "network-wifisettings", "availablenetworks", "wifi-provisioning"],
        find: &[("Wi-Fi", "wireless network internet wlan password"), ("Known networks", "forget saved join automatically")],
        ..p("wifi", "Wi-Fi", Sym::Wifi, 0x3b82f6, 0)
    },
    Pane {
        links: &["bluetooth", "connecteddevices", "devices"],
        find: &[("Bluetooth", "headphones earbuds pair wireless devices")],
        ..p("bluetooth", "Bluetooth", Sym::Bluetooth, 0x3b82f6, 0)
    },
    Pane {
        links: &["network", "network-status", "network-ethernet", "network-advancedsettings", "network-dialup"],
        find: &[("Network", "internet ethernet lan ip address dns router"), ("VPN", "private network"), ("Proxy", "server")],
        ..p("network", "Network", Sym::Globe, 0x3b82f6, 0)
    },
    Pane {
        links: &["powersleep", "batterysaver", "batterysaver-settings", "batterysaver-usagedetails"],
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
        links: &[
            "easeofaccess-display",
            "easeofaccess",
            "easeofaccess-visualeffects",
            "easeofaccess-narrator",
            "easeofaccess-magnifier",
            "easeofaccess-highcontrast",
            "easeofaccess-keyboard",
            "easeofaccess-mouse",
            "easeofaccess-audio",
            "easeofaccess-closedcaptioning",
            "easeofaccess-colorfilter",
            "easeofaccess-cursorandpointersize",
            "easeofaccess-mousepointer",
            "easeofaccess-cursor",
            "easeofaccess-speechrecognition",
            "easeofaccess-eyecontrol",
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
        links: &["colors", "personalization", "personalization-colors", "themes", "fonts"],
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
        links: &["taskbar"],
        find: &[("Menu bar", "clock date seconds battery percentage tray icons")],
        ..p("menubar", "Menu Bar", Sym::TopBar, 0x5a6272, 1)
    },
    Pane {
        links: &["multitasking", "personalization-start", "personalization-start-places"],
        find: &[
            ("Dock", "icon size magnify hide taskbar launchpad"),
            ("Window frames", "title bars round buttons traffic lights"),
            ("Desktop icons", "size"),
            ("Hot corners", "overview"),
            ("Finder", "file explorer folders quick look"),
            ("Snap", "multitasking virtual desktops tile"),
        ],
        ..p("desktop", "Desktop & Dock", Sym::DockBar, 0x23252b, 1)
    },
    Pane {
        links: &["display", "display-advanced", "display-advancedgraphics", "screenrotation", "nightlight", "project"],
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
        links: &["search-permissions", "cortana-windowssearch", "search"],
        find: &[("Search", "spotlight find files web engine")],
        ..p("search", "Search", Sym::Search, 0x8a93a3, 1)
    },
    Pane {
        links: &["personalization-background"],
        find: &[("Wallpaper", "background desktop picture")],
        ..p("wallpaper", "Wallpaper", Sym::Picture, 0x35b3c9, 1)
    },
    Pane {
        links: &["notifications", "quiethours", "quietmomentshome"],
        find: &[("Notifications", "alerts banners toast"), ("Do not disturb", "focus quiet hours")],
        ..p("notices", "Notifications", Sym::Bell, 0xf04438, 2)
    },
    Pane {
        links: &["sound", "apps-volume", "sound-devices", "sound-defaultoutputproperties", "sound-defaultinputproperties"],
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
        links: &["lockscreen"],
        find: &[("Lock screen", "picture password"), ("Ask for the password", "require sign in")],
        ..p("lock", "Lock Screen", Sym::Lock, 0x23252b, 3)
    },
    Pane {
        links: &[
            "privacy",
            "windowsdefender",
            "privacy-location",
            "privacy-webcam",
            "privacy-microphone",
            "privacy-contacts",
            "privacy-calendar",
            "privacy-documents",
            "privacy-pictures",
            "privacy-broadfilesystemaccess",
            "privacy-graphicscaptureprogrammatic",
        ],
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
        links: &["otherusers", "yourinfo", "signinoptions", "emailandaccounts"],
        find: &[("Users", "account people"), ("Your account", "picture name profile"), ("Password", "pin fingerprint face hello sign in")],
        ..p("users", "Users", Sym::Users, 0x3b82f6, 3)
    },
    Pane {
        links: &["typing", "keyboard", "devices-typing", "typing-hwkbtextsuggestions"],
        find: &[("Keyboard", "key repeat delay typing caret blink"), ("Shortcuts", "hotkeys keys"), ("Keyboard layouts", "language input")],
        ..p("keyboard", "Keyboard", Sym::Keyboard, 0x8a93a3, 4)
    },
    Pane {
        links: &["mousetouchpad"],
        find: &[("Mouse", "pointer tracking speed double click scroll wheel left handed acceleration")],
        ..p("mouse", "Mouse", Sym::Mouse, 0x8a93a3, 4)
    },
    Pane {
        links: &["devices-touchpad"],
        find: &[("Trackpad", "touchpad gestures tap click natural scrolling")],
        ..p("trackpad", "Trackpad", Sym::Trackpad, 0x8a93a3, 4)
    },
    Pane {
        links: &["printers"],
        find: &[("Printers", "scanner print queue default")],
        ..p("printers", "Printers", Sym::Printer, 0x8a93a3, 4)
    },
    Pane {
        links: &["about", "deviceinformation"],
        find: &[("About this PC", "name model processor memory ram windows version specifications")],
        ..sub("general", "about", "About", Sym::Info, 0x8a93a3)
    },
    Pane {
        links: &["windowsupdate", "windowsupdate-action", "windowsupdate-history", "windowsupdate-options"],
        find: &[("Software update", "windows update upgrade")],
        ..sub("general", "update", "Software Update", Sym::Update, 0x8a93a3)
    },
    Pane {
        links: &["storagesense", "storagepolicies", "storagerecommendations", "disksandvolumes", "savelocations"],
        find: &[("Storage", "disk space full clean up")],
        ..sub("general", "storage", "Storage", Sym::Drive, 0x8a93a3)
    },
    Pane {
        links: &["startupapps"],
        find: &[("Login items", "startup open at login boot launch")],
        ..sub("general", "login", "Login Items", Sym::List, 0x8a93a3)
    },
    Pane {
        links: &["appsfeatures", "appsfeatures-app"],
        find: &[("Installed apps", "uninstall remove programs delete")],
        ..sub("general", "programs", "Applications", Sym::Apps, 0x3b82f6)
    },
    Pane {
        links: &["dateandtime"],
        find: &[("Date and time", "clock"), ("Time zone", "timezone"), ("24-hour time", "clock am pm")],
        ..sub("general", "time", "Date & Time", Sym::Clock, 0x3b82f6)
    },
    Pane {
        links: &["regionlanguage", "regionformatting", "language"],
        find: &[("Language", "locale"), ("Region", "country first day of week metric units")],
        ..sub("general", "region", "Language & Region", Sym::Globe, 0x3b82f6)
    },
    Pane {
        find: &[("Wapples", "quit reset open at login taskbar version"), ("Apps in place of Windows’ own", "textedit notepad replace")],
        ..sub("general", "wapples", "Wapples", Sym::Orange, 0xf08a2e)
    },
    Pane { find: &[("More settings in Windows", "")], ..sub("general", "windows", "Windows Settings", Sym::Window, 0x3b82f6) },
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
    let page = link.strip_prefix("ms-settings:")?.split(['?', '&']).next()?.to_lowercase();
    if page.is_empty() || page == "home" {
        return by_id("general");
    }
    ALL.iter().find(|p| p.links.contains(&page.as_str()))
}

impl Pane {
    /// The page in Windows with everything about it.
    pub fn more(&self) -> Option<String> {
        self.links.first().map(|l| format!("ms-settings:{l}"))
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
        assert_eq!(id("ms-settings:quiethours?x=1"), Some("notices"));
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
