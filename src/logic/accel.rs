//! Keyboard shortcuts, written the way menus show them: "&Save\tCtrl+S".

pub const CTRL: u32 = 2;
pub const ALT: u32 = 1;
pub const SHIFT: u32 = 4;

/// What a menu item says, without the mark for its underlined letter, and its shortcut if it has one.
pub fn split(text: &str) -> (String, Option<&str>) {
    let (name, key) = text.split_once('\t').map_or((text, None), |(a, b)| (a, Some(b)));
    (name.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&"), key)
}

/// A shortcut as (modifiers, virtual key).
pub fn parse(s: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut rest = s.trim();
    loop {
        let (m, n) = match () {
            _ if rest.starts_with("Ctrl+") => (CTRL, 5),
            _ if rest.starts_with("Alt+") => (ALT, 4),
            _ if rest.starts_with("Shift+") => (SHIFT, 6),
            _ => break,
        };
        (mods, rest) = (mods | m, &rest[n..]);
    }
    let vk = match rest {
        "Enter" => 0x0D,
        "Esc" => 0x1B,
        "Space" => 0x20,
        "Tab" => 0x09,
        "Backspace" => 0x08,
        "Del" => 0x2E,
        "Ins" => 0x2D,
        "Home" => 0x24,
        "End" => 0x23,
        "PgUp" => 0x21,
        "PgDn" => 0x22,
        "Left" => 0x25,
        "Up" => 0x26,
        "Right" => 0x27,
        "Down" => 0x28,
        "+" => 0xBB,
        "-" => 0xBD,
        "," => 0xBC,
        "." => 0xBE,
        "[" => 0xDB,
        "]" => 0xDD,
        f if f.len() > 1 && f.starts_with('F') => 0x6F + f[1..].parse::<u32>().ok().filter(|n| (1..=24).contains(n))?,
        c if c.len() == 1 && c.as_bytes()[0].is_ascii_alphanumeric() => c.as_bytes()[0].to_ascii_uppercase() as u32,
        _ => return None,
    };
    Some((mods, vk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts() {
        assert_eq!(parse("Ctrl+S"), Some((CTRL, 0x53)));
        assert_eq!(parse("Ctrl+Shift+N"), Some((CTRL | SHIFT, 0x4E)));
        assert_eq!(parse("Alt+Enter"), Some((ALT, 0x0D)));
        assert_eq!(parse("Ctrl++"), Some((CTRL, 0xBB)));
        assert_eq!(parse("Ctrl+-"), Some((CTRL, 0xBD)));
        assert_eq!(parse("F5"), Some((0, 0x74)));
        assert_eq!(parse("Ctrl+0"), Some((CTRL, 0x30)));
        assert_eq!(parse("Nonsense"), None);
        assert_eq!(parse("F99"), None);
    }

    #[test]
    fn items() {
        assert_eq!(split("&Save\tCtrl+S"), ("Save".into(), Some("Ctrl+S")));
        assert_eq!(split("Fonts && &Colors"), ("Fonts & Colors".into(), None));
    }
}
