//! Mac-style colors for Windows Terminal, by the way it has for other programs to offer some: a file
//! in a folder made for that. Whatever the user has chosen in Terminal itself comes first, and without
//! the file everything is as it was.

use std::path::PathBuf;

/// PowerShell, the command prompt and the newer PowerShell, by the names that Terminal gives them
/// everywhere. Any that is not there is passed over.
const PROFILES: [&str; 3] =
    ["{61c54bbd-c2c6-5271-96e7-009a87ff44bf}", "{0caa0dad-35be-5f56-a8ff-afceeeaa6101}", "{574e775e-4f2a-5b96-ac1e-a2962a402336}"];

const LIGHT: [&str; 20] = [
    "#FFFFFF", "#1D1D1F", "#3B82F6", "#CFE3FF", "#1D1D1F", "#C4352B", "#2E8B3D", "#9A6B00", "#2563EB", "#9B3FB5", "#0E7C86", "#8E8E93",
    "#5C5C61", "#E5483D", "#3BA84C", "#B88300", "#4F8DF5", "#B65BD0", "#1B98A4", "#1D1D1F",
];
const DARK: [&str; 20] = [
    "#1C1D21", "#E8E8EA", "#F2F2F4", "#3E5C8A", "#3A3B40", "#FF6B60", "#5FD36F", "#F2C14E", "#6BA6FF", "#D08BEA", "#5CCFD9", "#D5D5D8",
    "#6E6F76", "#FF8A80", "#86E394", "#F8D477", "#93BEFF", "#E0AEF3", "#8AE2EA", "#FFFFFF",
];
const NAMES: [&str; 20] = [
    "background",
    "foreground",
    "cursorColor",
    "selectionBackground",
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "purple",
    "cyan",
    "white",
    "brightBlack",
    "brightRed",
    "brightGreen",
    "brightYellow",
    "brightBlue",
    "brightPurple",
    "brightCyan",
    "brightWhite",
];

fn dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows Terminal\Fragments\Wapples"))
}

fn scheme(name: &str, colors: &[&str; 20]) -> serde_json::Value {
    let mut m = serde_json::Map::from_iter(NAMES.iter().zip(colors).map(|(n, c)| (n.to_string(), (*c).into())));
    m.insert("name".into(), name.into());
    m.into()
}

fn fragment() -> String {
    let look = |id: &str| {
        serde_json::json!({
            "updates": id,
            "colorScheme": { "light": "Wapples Light", "dark": "Wapples Dark" },
            "opacity": 92,
            "useAcrylic": true,
            "padding": "12, 8, 12, 8",
            "cursorShape": "filledBox",
        })
    };
    let v = serde_json::json!({
        "profiles": PROFILES.map(look),
        "schemes": [scheme("Wapples Light", &LIGHT), scheme("Wapples Dark", &DARK)],
    });
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// Offer them, or take the offer back.
pub fn set(on: bool) {
    let Some(d) = dir() else { return };
    if !on {
        let _ = std::fs::remove_dir_all(d);
        return;
    }
    // Nothing is left lying about where there is no Terminal.
    if !crate::sys::reg::exists(crate::sys::reg::Root::User, r"Software\Microsoft\Windows\CurrentVersion\App Paths\wt.exe") {
        return;
    }
    let f = d.join("wapples.json");
    let text = fragment();
    if std::fs::read_to_string(&f).is_ok_and(|t| t == text) {
        return;
    }
    if let Err(e) = std::fs::create_dir_all(&d).and_then(|_| std::fs::write(&f, text)) {
        crate::log!("terminal colors: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_offered_is_complete() {
        let v: serde_json::Value = serde_json::from_str(&fragment()).unwrap();
        assert_eq!(v["profiles"].as_array().unwrap().len(), 3);
        for s in v["schemes"].as_array().unwrap() {
            assert!(NAMES.iter().all(|n| s[n].as_str().is_some_and(|c| c.len() == 7 && c.starts_with('#'))));
        }
    }
}
