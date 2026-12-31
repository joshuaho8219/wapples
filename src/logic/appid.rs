//! The names Windows files an app's jump list under.

/// Folders written as their known-folder ID in the identity Windows makes up for a program that
/// does not state one, longest path first where one lies inside another.
const FOLDERS: [(&str, &str); 5] = [
    (r"%SystemRoot%\System32", "{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}"),
    (r"%SystemRoot%\SysWOW64", "{D65231B0-B2F1-4857-A4CE-A8E7C6EA7D27}"),
    ("%SystemRoot%", "{F38BF404-1D43-42F2-9305-67DE0B28FC23}"),
    ("%ProgramFiles(x86)%", "{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}"),
    ("%ProgramFiles%", "{6D809377-6AF0-444B-8957-A3773F02200E}"),
];

/// The identity Windows gives a program that does not state its own.
pub fn from_path(exe: &str, env: impl Fn(&str) -> Option<String>) -> String {
    for (dir, id) in FOLDERS {
        let Some((var, tail)) = dir[1..].split_once('%') else { continue };
        let Some(root) = env(var).map(|v| v + tail) else { continue };
        // Compared as bytes, so a path cannot be cut in the middle of a character.
        let (p, r) = (exe.as_bytes(), root.as_bytes());
        if p.len() > r.len() && p[..r.len()].eq_ignore_ascii_case(r) && p[r.len()] == b'\\' {
            return format!("{id}{}", &exe[r.len()..]);
        }
    }
    exe.to_string()
}

/// CRC-64 of the identity in capitals: the file name of its jump list.
pub fn hash(app_id: &str) -> u64 {
    const POLY: u64 = 0x92C6_4265_D321_39A4;
    let mut crc = u64::MAX;
    for b in app_id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        crc ^= b as u64;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ POLY } else { crc >> 1 };
        }
    }
    crc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(v: &str) -> Option<String> {
        Some(
            match v {
                "SystemRoot" => r"C:\Windows",
                "ProgramFiles" => r"C:\Program Files",
                "ProgramFiles(x86)" => r"C:\Program Files (x86)",
                _ => return None,
            }
            .into(),
        )
    }

    /// File names well known from Windows forensics.
    #[test]
    fn hashes_match_published_ones() {
        assert_eq!(hash("Microsoft.Windows.Explorer"), 0xf01b4d95cf55d32a);
        assert_eq!(hash("Chrome"), 0x5d696d521de238c3);
        assert_eq!(hash(&from_path(r"C:\Windows\system32\notepad.exe", env)), 0x9b9cdc69c1c24e2b);
    }

    #[test]
    fn paths_use_folder_ids() {
        assert_eq!(from_path(r"c:\program files (x86)\A\b.exe", env), r"{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\A\b.exe");
        assert_eq!(from_path(r"C:\Program Files\A\b.exe", env), r"{6D809377-6AF0-444B-8957-A3773F02200E}\A\b.exe");
        assert_eq!(from_path(r"C:\Windows\regedit.exe", env), r"{F38BF404-1D43-42F2-9305-67DE0B28FC23}\regedit.exe");
        assert_eq!(from_path(r"D:\Tools\é.exe", env), r"D:\Tools\é.exe");
        assert_eq!(from_path(r"C:\Windowsé\x.exe", env), r"C:\Windowsé\x.exe");
    }
}
