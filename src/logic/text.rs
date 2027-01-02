//! Small text helpers.

pub fn human_size(bytes: u64) -> String {
    const U: [&str; 6] = ["bytes", "KB", "MB", "GB", "TB", "PB"];
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    match i {
        0 if bytes == 1 => "1 byte".into(),
        0 => format!("{bytes} bytes"),
        _ if v < 10.0 => format!("{v:.1} {}", U[i]),
        _ => format!("{v:.0} {}", U[i]),
    }
}

/// Split a Win32 menu label ("&Save\tCtrl+S") into its text and shortcut.
pub fn split_menu_label(s: &str) -> (String, String) {
    let (label, key) = s.split_once('\t').unwrap_or((s, ""));
    let mut out = String::with_capacity(label.len());
    let mut it = label.chars().peekable();
    while let Some(c) = it.next() {
        if c == '&' {
            if it.peek() == Some(&'&') {
                out.push('&');
                it.next();
            }
        } else {
            out.push(c);
        }
    }
    // Localised menus often write the mnemonic as "File(&F)", which leaves a stray "(F)".
    if let Some(i) = label.find("(&") {
        if label[i..].chars().nth(3) == Some(')') {
            let m: String = label[i..].chars().filter(|c| *c != '&').take(3).collect();
            out = out.replacen(&m, "", 1);
        }
    }
    (out.trim().to_string(), key.trim().to_string())
}

/// Turn a time span into "3 h 05 min" / "42 min".
pub fn duration(secs: u32) -> String {
    let m = secs / 60;
    if m >= 60 {
        format!("{} h {:02} min", m / 60, m % 60)
    } else {
        format!("{m} min")
    }
}

/// Percent-encode a search query for use in a URL.
pub fn url_encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

/// A number for a text, which is another one for any other text.
pub fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Bytes as letters, the way mail and web pages carry pictures.
pub fn base64(b: &[u8]) -> String {
    const L: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { L[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}

/// Anything at all, in letters and digits only.
pub fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<String> {
    let b: Option<Vec<u8>> = s.as_bytes().chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok()).collect();
    String::from_utf8(b?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_as_letters() {
        for (b, want) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(b.as_bytes()), want);
        }
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
        assert_eq!(unhex(&hex("Käse & Co.")).as_deref(), Some("Käse & Co."));
        assert_eq!(unhex("zz"), None);
    }

    #[test]
    fn menu_labels() {
        assert_eq!(split_menu_label("&Save\tCtrl+S"), ("Save".into(), "Ctrl+S".into()));
        assert_eq!(split_menu_label("Find && Replace"), ("Find & Replace".into(), "".into()));
        assert_eq!(split_menu_label("ファイル(&F)"), ("ファイル".into(), "".into()));
        assert_eq!(split_menu_label("Zoom (100%)"), ("Zoom (100%)".into(), "".into()));
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(0), "0 bytes");
        assert_eq!(human_size(1), "1 byte");
        assert_eq!(human_size(1536), "1.5 KB");
        assert_eq!(human_size(50 * 1024 * 1024), "50 MB");
    }

    #[test]
    fn urls() {
        assert_eq!(url_encode("a b&c=é"), "a+b%26c%3D%C3%A9");
    }
}
