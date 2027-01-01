//! Our own versions of the apps that come with Windows: what they are called, and what they replace.

use super::icons::Icon;

#[derive(Debug, PartialEq)]
pub struct Ours {
    /// What it is called inside the program, and on the command line.
    pub id: &'static str,
    pub name: &'static str,
    pub icon: Icon,
    /// What it replaces, in words.
    pub of: &'static str,
    /// Programs in the Windows folder that it replaces, and the packages.
    exes: &'static [&'static str],
    packages: &'static [&'static str],
    /// Opens each file in a window of its own.
    pub many: bool,
}

pub const ALL: [Ours; 13] = [
    Ours {
        id: "settings",
        name: "System Settings",
        icon: Icon::Settings,
        of: "Settings",
        exes: &["systemsettings.exe"],
        packages: &["windows.immersivecontrolpanel_"],
        many: false,
    },
    Ours {
        id: "textedit",
        name: "TextEdit",
        icon: Icon::Notes,
        of: "Notepad",
        exes: &["notepad.exe"],
        packages: &["microsoft.windowsnotepad_"],
        many: true,
    },
    Ours {
        id: "preview",
        name: "Preview",
        icon: Icon::Preview,
        of: "Photos",
        exes: &[],
        packages: &["microsoft.windows.photos_"],
        many: true,
    },
    Ours {
        id: "player",
        name: "QuickTime Player",
        icon: Icon::Player,
        of: "Media Player",
        exes: &["wmplayer.exe"],
        packages: &["microsoft.zunemusic_", "microsoft.zunevideo_"],
        many: true,
    },
    Ours {
        id: "calculator",
        name: "Calculator",
        icon: Icon::Calculator,
        of: "Calculator",
        exes: &["calc.exe", "win32calc.exe"],
        packages: &["microsoft.windowscalculator_"],
        many: false,
    },
    Ours {
        id: "activity",
        name: "Activity Monitor",
        icon: Icon::Activity,
        of: "Task Manager",
        exes: &["taskmgr.exe"],
        packages: &[],
        many: false,
    },
    Ours { id: "clock", name: "Clock", icon: Icon::Clock, of: "Clock", exes: &[], packages: &["microsoft.windowsalarms_"], many: false },
    Ours {
        id: "calendar",
        name: "Calendar",
        icon: Icon::Calendar,
        of: "Calendar",
        exes: &[],
        // Mail is in the same package.
        packages: &["microsoft.windowscommunicationsapps_8wekyb3d8bbwe!microsoft.windowslive.calendar"],
        many: false,
    },
    Ours { id: "qwen", name: "Qwen", icon: Icon::Qwen, of: "", exes: &[], packages: &[], many: false },
    Ours {
        id: "screenshot",
        name: "Screenshot",
        icon: Icon::Capture,
        of: "Snipping Tool",
        exes: &["snippingtool.exe"],
        packages: &["microsoft.screensketch_"],
        many: false,
    },
    Ours {
        id: "camera",
        name: "Photo Booth",
        icon: Icon::Camera,
        of: "Camera",
        exes: &[],
        packages: &["microsoft.windowscamera_"],
        many: false,
    },
    Ours {
        id: "recorder",
        name: "Voice Memos",
        icon: Icon::Voice,
        of: "Sound Recorder",
        exes: &["soundrecorder.exe"],
        packages: &["microsoft.windowssoundrecorder_"],
        many: false,
    },
    Ours {
        id: "stickies",
        name: "Stickies",
        icon: Icon::Stickies,
        of: "Sticky Notes",
        exes: &["stikynot.exe"],
        packages: &["microsoft.microsoftstickynotes_"],
        many: true,
    },
];

/// The start of the key by which the dock knows each of them.
const KEY: &str = "wapples:app:";

impl Ours {
    pub fn key(&self) -> String {
        format!("{KEY}{}", self.id)
    }

    /// Whether a key of the dock's stands for the app of Windows' that this one replaces.
    fn replaces(&self, key: &str) -> bool {
        if let Some(id) = key.strip_prefix("id:") {
            if self.packages.iter().any(|p| id.starts_with(p)) {
                return true;
            }
        }
        // Somebody else's program may have the same name.
        let windows = key.contains(r"\windows\") || key.contains(r"\windows media player\") || key.starts_with("id:{");
        windows && self.exes.contains(&key.rsplit('\\').next().unwrap_or(key))
    }
}

pub fn by_id(id: &str) -> Option<&'static Ours> {
    ALL.iter().find(|o| o.id == id)
}

pub fn by_key(key: &str) -> Option<&'static Ours> {
    by_id(key.strip_prefix(KEY)?)
}

/// Ours, for the key of one of Windows' own apps.
pub fn instead_of(key: &str) -> Option<&'static Ours> {
    ALL.iter().find(|o| o.replaces(key))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_what_comes_with_windows_and_nothing_else() {
        let id = |k: &str| instead_of(k).map(|o| o.id);
        assert_eq!(id(r"exe:c:\windows\system32\notepad.exe"), Some("textedit"));
        assert_eq!(id(r"exe:c:\windows\notepad.exe"), Some("textedit"));
        assert_eq!(id("id:microsoft.windowsnotepad_8wekyb3d8bbwe!app"), Some("textedit"));
        assert_eq!(id(r"exe:c:\program files\notepad++\notepad++.exe"), None);
        assert_eq!(id(r"exe:d:\tools\notepad.exe"), None);
        assert_eq!(id("id:windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"), Some("settings"));
        assert_eq!(id(r"id:{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}\snippingtool.exe"), Some("screenshot"));
        assert_eq!(id(r"exe:c:\windows\system32\taskmgr.exe"), Some("activity"));
        assert_eq!(id(r"exe:c:\program files\google\chrome\application\chrome.exe"), None);
    }

    #[test]
    fn every_one_is_found_by_its_own_key() {
        for o in &ALL {
            assert_eq!(by_key(&o.key()), Some(o));
            assert_eq!(instead_of(&o.key()), None);
        }
    }
}
