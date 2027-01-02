//! Subtitles from the files that lie beside films.

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds.
    pub from: f64,
    pub to: f64,
    pub text: String,
}

/// "01:02:03,500", "02:03.500" and the like.
fn time(s: &str) -> Option<f64> {
    let mut t = 0.0;
    for p in s.trim().split(':') {
        t = t * 60.0 + p.replace(',', ".").parse::<f64>().ok()?;
    }
    Some(t)
}

/// Without marks such as <i> and {\an8}.
fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut inside = None;
    for c in s.chars() {
        match (inside, c) {
            (None, '<') => inside = Some('>'),
            (None, '{') => inside = Some('}'),
            (Some(e), c) if c == e => inside = None,
            (None, c) => out.push(c),
            _ => {}
        }
    }
    out
}

/// Read an SRT or a WebVTT file.
pub fn parse(s: &str) -> Vec<Line> {
    let s = s.replace("\r\n", "\n");
    let mut out = vec![];
    for block in s.split("\n\n") {
        let mut lines = block.lines().skip_while(|l| !l.contains("-->"));
        let Some((a, b)) = lines.next().and_then(|l| l.split_once("-->")) else { continue };
        let Some((from, to)) = time(a).zip(b.split_whitespace().next().and_then(time)) else { continue };
        let text = lines.map(|l| plain(l).trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        if !text.is_empty() && to > from {
            out.push(Line { from, to, text });
        }
    }
    out.sort_by(|a, b| a.from.total_cmp(&b.from));
    out
}

pub fn at(v: &[Line], t: f64) -> Option<&str> {
    v.iter().rev().find(|l| l.from <= t && t < l.to).map(|l| l.text.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_kinds_are_read() {
        let srt =
            "1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>Hello</i>\r\nthere\r\n\r\n2\r\n01:00:00,000 --> 01:00:01,000\r\n{\\an8}Late\r\n";
        let v = parse(srt);
        assert_eq!(v.len(), 2);
        assert_eq!(at(&v, 1.2), Some("Hello\nthere"));
        assert_eq!(at(&v, 2.5), None);
        assert_eq!(at(&v, 3600.5), Some("Late"));
        let vtt = "WEBVTT\n\nintro\n00:03.000 --> 00:04.000 align:start\nHi\n";
        assert_eq!(parse(vtt), [Line { from: 3.0, to: 4.0, text: "Hi".into() }]);
        assert!(parse("nothing of the kind").is_empty());
    }
}
