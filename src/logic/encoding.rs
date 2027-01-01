//! Text files in whatever form they come.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Encoding {
    Utf8,
    /// With a mark at the beginning that says so.
    Utf8Mark,
    Utf16Le,
    Utf16Be,
    /// The old one of the system's own language.
    Ansi,
}

impl Encoding {
    pub const ALL: [(Encoding, &'static str); 5] = [
        (Encoding::Utf8, "UTF-8"),
        (Encoding::Utf8Mark, "UTF-8 with BOM"),
        (Encoding::Utf16Le, "UTF-16 LE"),
        (Encoding::Utf16Be, "UTF-16 BE"),
        (Encoding::Ansi, "ANSI"),
    ];
    pub fn name(self) -> &'static str {
        Encoding::ALL.iter().find(|e| e.0 == self).unwrap().1
    }
}

/// How lines end, going by the first one that does.
pub fn line_end(s: &str) -> &'static str {
    match s.find(['\r', '\n']) {
        Some(i) if s[i..].starts_with("\r\n") => "\r\n",
        Some(i) if s[i..].starts_with('\r') => "\r",
        Some(_) => "\n",
        None => "\r\n",
    }
}

/// Work out the text in a file. `ansi` reads the system's old encoding.
pub fn decode(b: &[u8], ansi: impl FnOnce(&[u8]) -> String) -> (String, Encoding) {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| {
        let u: Vec<u16> = b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect();
        String::from_utf16_lossy(&u)
    };
    match b {
        [0xEF, 0xBB, 0xBF, rest @ ..] => return (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8Mark),
        [0xFF, 0xFE, rest @ ..] => return (wide(rest, u16::from_le_bytes), Encoding::Utf16Le),
        [0xFE, 0xFF, rest @ ..] => return (wide(rest, u16::from_be_bytes), Encoding::Utf16Be),
        _ => {}
    }
    // Without a mark, every other byte of most text in wide letters is nothing.
    let head = &b[..b.len().min(4096) & !1];
    let none = |odd: usize| head.iter().skip(odd).step_by(2).filter(|c| **c == 0).count() * 2;
    if b.len() % 2 == 0 && head.len() >= 4 {
        if none(1) > head.len() * 7 / 10 && none(0) < head.len() / 10 {
            return (wide(b, u16::from_le_bytes), Encoding::Utf16Le);
        }
        if none(0) > head.len() * 7 / 10 && none(1) < head.len() / 10 {
            return (wide(b, u16::from_be_bytes), Encoding::Utf16Be);
        }
    }
    match std::str::from_utf8(b) {
        Ok(s) => (s.to_string(), Encoding::Utf8),
        Err(_) => (ansi(b), Encoding::Ansi),
    }
}

/// The file for some text. `ansi` writes the system's old encoding, or says that it cannot.
pub fn encode(s: &str, e: Encoding, ansi: impl FnOnce(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    Some(match e {
        Encoding::Utf8 => s.as_bytes().to_vec(),
        Encoding::Utf8Mark => [&[0xEF, 0xBB, 0xBF], s.as_bytes()].concat(),
        Encoding::Utf16Le => [0xFF, 0xFE].into_iter().chain(s.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
        Encoding::Utf16Be => [0xFE, 0xFF].into_iter().chain(s.encode_utf16().flat_map(u16::to_be_bytes)).collect(),
        Encoding::Ansi => ansi(s)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_encoding_comes_back_as_it_went() {
        let s = "Grüße, 世界 😀\r\nsecond";
        for (e, _) in Encoding::ALL.iter().filter(|e| e.0 != Encoding::Ansi) {
            let b = encode(s, *e, |_| None).unwrap();
            assert_eq!(decode(&b, |_| panic!()), (s.to_string(), *e), "{e:?}");
        }
    }

    #[test]
    fn guesses_without_a_mark() {
        let wide: Vec<u8> = "plain text".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(decode(&wide, |_| panic!()).1, Encoding::Utf16Le);
        assert_eq!(decode(b"caf\xe9", |_| "café".into()), ("café".into(), Encoding::Ansi));
        assert_eq!(decode(b"", |_| panic!()), (String::new(), Encoding::Utf8));
        assert_eq!(decode("naïve".as_bytes(), |_| panic!()).1, Encoding::Utf8);
    }

    #[test]
    fn line_ends() {
        assert_eq!(line_end("a\r\nb\n"), "\r\n");
        assert_eq!(line_end("a\nb\r\n"), "\n");
        assert_eq!(line_end("a\rb"), "\r");
        assert_eq!(line_end("none"), "\r\n");
    }

    #[test]
    fn nothing_is_lost_without_saying_so() {
        assert_eq!(encode("世", Encoding::Ansi, |_| None), None);
    }
}
