//! Lists of files: what is known about each, and how they are sorted, picked and laid out.
//! Shared by the Finder window and the desktop.

use crate::geom::{rect, Rect};
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Class {
    Folder,
    /// A folder that is really one file, such as a zip archive.
    Archive,
    Drive,
    /// A program, or a shortcut to one.
    App,
    /// Something with a picture of its own: photographs, videos, PDFs.
    Visual,
    #[default]
    Document,
    Trash,
    Computer,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// As shown, which may leave out the extension.
    pub name: String,
    /// The name the shell finds it by. A path, for anything on a disk.
    pub path: String,
    pub class: Class,
    /// Plain words, such as "Text Document".
    pub kind: String,
    pub size: Option<u64>,
    /// Last change, in seconds since 1970.
    pub changed: Option<i64>,
    pub hidden: bool,
}

impl Entry {
    /// Opens in place rather than in a program.
    pub fn is_place(&self) -> bool {
        matches!(self.class, Class::Folder | Class::Archive | Class::Drive | Class::Computer | Class::Trash)
    }

    pub fn extension(&self) -> String {
        extension(&self.path)
    }
}

/// Somewhere on a disk or a server. The shell's own places, such as "::{645FF040-…}", are not.
pub fn is_path(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() > 1 && b[0].is_ascii_alphabetic() && b[1] == b':' || s.starts_with(r"\\")
}

/// A file's name without its extension, and the extension with its dot.
pub fn split_name(file: &str) -> (&str, &str) {
    match file.rfind('.') {
        Some(i) if i > 0 && i + 1 < file.len() => file.split_at(i),
        _ => (file, ""),
    }
}

/// Lower-case extension with its dot, or nothing.
pub fn extension(path: &str) -> String {
    split_name(path.rsplit(['\\', '/']).next().unwrap_or(path)).1.to_lowercase()
}

/// The same without the dot, such as "jpg".
pub fn ending(path: &str) -> String {
    extension(path).trim_start_matches('.').to_string()
}

pub fn file_name(path: &str) -> &str {
    path.trim_end_matches('\\').rsplit('\\').next().unwrap_or(path)
}

/// The folder something is in, or nothing for a drive or a name that is not a path.
pub fn parent(path: &str) -> Option<&str> {
    let p = path.trim_end_matches('\\');
    let i = p.rfind('\\')?;
    if p.starts_with("::") || p.starts_with("\\\\") && p[2..].matches('\\').count() < 2 {
        return None;
    }
    // Keep the slash of a bare drive: "C:" alone means something else.
    Some(if i == 2 && p.as_bytes().get(1) == Some(&b':') { &p[..3] } else { &p[..i] })
}

/// Compare names the way people read them: "2" before "10", and capitals beside small letters.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let number = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        s.push(c);
                    }
                    s.trim_start_matches('0').to_string()
                };
                let (m, n) = (number(&mut x), number(&mut y));
                let o = m.len().cmp(&n.len()).then_with(|| m.cmp(&n));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(p), Some(q)) => {
                let o = p.to_lowercase().cmp(q.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Name,
    Date,
    Size,
    Kind,
}

/// Folders stay together at the top, as Windows users expect; `down` reverses within each group.
pub fn sort(v: &mut [Entry], by: SortBy, down: bool) {
    v.sort_by(|a, b| {
        let o = match by {
            SortBy::Name => Ordering::Equal,
            // Newest and largest first is the useful way round.
            SortBy::Date => b.changed.cmp(&a.changed),
            SortBy::Size => b.size.cmp(&a.size),
            SortBy::Kind => natural(&a.kind, &b.kind),
        };
        let o = o.then_with(|| natural(&a.name, &b.name));
        let rank = |e: &Entry| !matches!(e.class, Class::Folder | Class::Drive | Class::Computer);
        rank(a).cmp(&rank(b)).then(if down { o.reverse() } else { o })
    });
}

/// Which items are picked, by position, and where the next range would start.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    pub set: BTreeSet<usize>,
    /// The item the keyboard is on.
    pub at: Option<usize>,
    anchor: Option<usize>,
}

impl Picks {
    pub fn clear(&mut self) {
        *self = Picks::default();
    }

    pub fn only(&mut self, i: usize) {
        *self = Picks { set: [i].into(), at: Some(i), anchor: Some(i) };
    }

    pub fn has(&self, i: usize) -> bool {
        self.set.contains(&i)
    }

    /// Add or remove one, as Ctrl does.
    pub fn toggle(&mut self, i: usize) {
        if !self.set.remove(&i) {
            self.set.insert(i);
        }
        (self.at, self.anchor) = (Some(i), Some(i));
    }

    /// Everything from where the range began, as Shift does.
    pub fn through(&mut self, i: usize) {
        let a = self.anchor.unwrap_or(0);
        self.set = (a.min(i)..=a.max(i)).collect();
        (self.at, self.anchor) = (Some(i), Some(a));
    }

    pub fn all(&mut self, n: usize) {
        self.set = (0..n).collect();
        self.at = self.at.or(n.checked_sub(1));
    }

    /// Keep the same files picked after the list around them has changed.
    pub fn carry(&self, old: &[Entry], new: &[Entry]) -> Picks {
        if *self == Picks::default() {
            return Picks::default();
        }
        // By name, as there may be thousands on both sides.
        let place: HashMap<&str, usize> = new.iter().enumerate().map(|(i, e)| (e.path.as_str(), i)).collect();
        let find = |i: usize| old.get(i).and_then(|e| place.get(e.path.as_str()).copied());
        Picks { set: self.set.iter().filter_map(|i| find(*i)).collect(), at: self.at.and_then(find), anchor: self.anchor.and_then(find) }
    }
}

/// Typing a name picks the first item that starts with it, beginning after `from`.
pub fn type_ahead(v: &[Entry], typed: &str, from: usize) -> Option<usize> {
    let t = typed.to_lowercase();
    (0..v.len()).map(|i| (from + i) % v.len()).find(|i| v[*i].name.to_lowercase().starts_with(&t))
}

/// A grid of equal cells filling a width, left to right and then down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cells {
    pub cols: usize,
    pub w: f32,
    pub h: f32,
    pad: f32,
}

impl Cells {
    pub fn fit(width: f32, w: f32, h: f32, pad: f32) -> Cells {
        let cols = (((width - pad * 2.0) / w).floor() as usize).max(1);
        // Spread what is left over between the columns, so the right edge is not ragged.
        Cells { cols, w: (width - pad * 2.0).max(w) / cols as f32, h, pad }
    }
    pub fn cell(&self, i: usize) -> Rect {
        rect(self.pad + (i % self.cols) as f32 * self.w, self.pad + (i / self.cols) as f32 * self.h, self.w, self.h)
    }
    pub fn height(&self, n: usize) -> f32 {
        self.pad * 2.0 + n.div_ceil(self.cols) as f32 * self.h
    }
    /// Cells a span of heights can touch.
    pub fn within(&self, top: f32, bottom: f32, n: usize) -> std::ops::Range<usize> {
        let a = ((top - self.pad) / self.h).floor().max(0.0) as usize * self.cols;
        let b = (((bottom - self.pad) / self.h).ceil().max(0.0) as usize * self.cols).min(n);
        a.min(b)..b
    }
}

/// Days since 1970 to (year, month, day).
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = ((doy - (153 * mp + 2) / 5 + 1) as u32, if mp < 10 { mp + 3 } else { mp - 9 } as u32);
    (yoe + era * 400 + (m <= 2) as i64, m, d)
}

/// "Today at 9:41 AM", "Yesterday at …", or "Mar 3, 2026 at …". Both times are local seconds since 1970.
pub fn when(t: i64, now: i64) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (day, today, s) = (t.div_euclid(86_400), now.div_euclid(86_400), t.rem_euclid(86_400));
    let (h, m) = (s / 3600, s / 60 % 60);
    let clock = format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" });
    match today - day {
        0 => format!("Today at {clock}"),
        1 => format!("Yesterday at {clock}"),
        _ => {
            let (y, mo, d) = civil(day);
            format!("{} {d}, {y} at {clock}", M[mo as usize - 1])
        }
    }
}

/// Split a name over two lines, the way a Mac labels icons: whole words on the first line where
/// they fit, and the end of the name always in sight. `fits` says whether a piece fits one line.
pub fn two_lines(name: &str, fits: impl Fn(&str) -> bool) -> (String, String) {
    if fits(name) {
        return (name.to_string(), String::new());
    }
    let idx: Vec<usize> = name.char_indices().map(|c| c.0).chain([name.len()]).collect();
    let longest = idx.partition_point(|&i| fits(&name[..i])).max(2) - 1;
    // Break after a space or hyphen if there is one in the second half of the line.
    let cut =
        (longest / 2 + 1..=longest).rev().find(|&i| matches!(name[..idx[i]].chars().next_back(), Some(' ' | '-' | '_'))).unwrap_or(longest);
    let (first, rest) = (name[..idx[cut]].trim_end().to_string(), name[idx[cut]..].trim_start());
    if fits(rest) {
        return (first, rest.to_string());
    }
    let chars: Vec<char> = rest.chars().collect();
    for keep in (2..chars.len()).rev() {
        let (a, b) = (keep.div_ceil(2), keep / 2);
        let s: String = chars[..a].iter().chain(&['…']).chain(&chars[chars.len() - b..]).collect();
        if fits(&s) {
            return (first, s);
        }
    }
    (first, "…".into())
}

/// A name for a copy or a new item that nothing else here has.
pub fn free_name(wanted: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(wanted) {
        return wanted.to_string();
    }
    let (stem, ext) = split_name(wanted);
    (2..).map(|n| format!("{stem} {n}{ext}")).find(|s| !taken(s)).unwrap()
}

/// What Windows will not accept in a file name.
pub fn bad_name(s: &str) -> bool {
    s.trim().is_empty() || s.chars().any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c)) || s.ends_with(['.', ' '])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(name: &str, class: Class, size: u64, changed: i64) -> Entry {
        Entry { name: name.into(), path: format!(r"C:\x\{name}"), class, size: Some(size), changed: Some(changed), ..Default::default() }
    }
    fn names(v: &[Entry]) -> Vec<&str> {
        v.iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn names_sort_as_people_read_them() {
        let mut v = ["b10", "b9", "A2", "a1", "b09x", "B9"].map(|n| e(n, Class::Document, 0, 0));
        sort(&mut v, SortBy::Name, false);
        assert_eq!(names(&v), ["a1", "A2", "B9", "b9", "b09x", "b10"]);
    }

    #[test]
    fn folders_lead_whatever_the_order() {
        let mut v = [
            e("z", Class::Folder, 0, 1),
            e("a.txt", Class::Document, 9, 5),
            e("b.txt", Class::Document, 20, 7),
            e("c", Class::Folder, 0, 9),
        ];
        sort(&mut v, SortBy::Size, false);
        assert_eq!(names(&v), ["c", "z", "b.txt", "a.txt"]);
        sort(&mut v, SortBy::Name, true);
        assert_eq!(names(&v), ["z", "c", "b.txt", "a.txt"]);
        sort(&mut v, SortBy::Date, false);
        assert_eq!(names(&v), ["c", "z", "b.txt", "a.txt"]);
    }

    #[test]
    fn carrying_over_many_picks_is_quick() {
        let old: Vec<Entry> = (0..20_000).map(|i| e(&format!("file {i}"), Class::Document, 0, 0)).collect();
        let new: Vec<Entry> = old.iter().rev().skip(1).cloned().collect();
        let mut p = Picks::default();
        p.all(old.len());
        let t = std::time::Instant::now();
        let q = p.carry(&old, &new);
        assert_eq!((q.set.len(), q.at), (19_999, None));
        assert!(t.elapsed().as_millis() < 500, "{:?}", t.elapsed());
    }

    #[test]
    fn paths() {
        // Lower-casing the first of these makes it longer.
        assert_eq!((split_name("a.İNI"), extension("a.İNI").len()), (("a", ".İNI"), ".i̇ni".len()));
        assert_eq!((split_name(".gitignore"), split_name("dots..")), ((".gitignore", ""), ("dots..", "")));
        assert_eq!(parent(r"C:\Users\me"), Some(r"C:\Users"));
        assert_eq!(parent(r"C:\Users"), Some(r"C:\"));
        assert_eq!(parent(r"C:\"), None);
        assert_eq!(parent(r"\\server\share\docs"), Some(r"\\server\share"));
        assert_eq!(parent(r"\\server\share"), None);
        assert_eq!(parent("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"), None);
        assert!(is_path(r"C:\Users") && is_path(r"\\server\share") && is_path("d:"));
        for s in ["::{645FF040-5081-101B-9F08-00AA002F954E}", "shell:AppsFolder", "wapples:recents", "", "C", ":"] {
            assert!(!is_path(s), "{s}");
        }
        assert_eq!(
            (extension(r"C:\a.b\Photo.JPG").as_str(), extension(r"C:\a.b\README").as_str(), extension(".gitignore").as_str()),
            (".jpg", "", "")
        );
        assert_eq!(file_name(r"C:\Users\me\"), "me");
    }

    #[test]
    fn picking() {
        let mut p = Picks::default();
        p.only(3);
        p.through(6);
        assert_eq!(p.set, (3..=6).collect());
        p.through(1);
        assert_eq!(p.set, (1..=3).collect(), "a range turns around the item it began at");
        p.toggle(2);
        assert_eq!(p.set, [1, 3].into());
        let (old, new) = (
            [e("a", Class::Document, 0, 0), e("b", Class::Document, 0, 0)],
            [e("new", Class::Document, 0, 0), e("b", Class::Document, 0, 0)],
        );
        let mut q = Picks::default();
        q.all(2);
        assert_eq!(q.carry(&old, &new).set, [1].into());
    }

    #[test]
    fn typing_finds_the_next_match() {
        let v = ["Apple", "apricot", "Banana"].map(|n| e(n, Class::Document, 0, 0));
        assert_eq!((type_ahead(&v, "a", 1), type_ahead(&v, "AP", 2), type_ahead(&v, "x", 0)), (Some(1), Some(0), None));
        assert_eq!(type_ahead(&[], "a", 0), None);
    }

    #[test]
    fn cells_cover_what_is_in_view() {
        let c = Cells::fit(700.0, 110.0, 120.0, 10.0);
        assert_eq!(c.cols, 6);
        assert!((c.cell(5).right() - 690.0).abs() < 0.01);
        for (top, bottom) in [(0.0, 300.0), (130.0, 250.0), (500.0, 900.0), (1e4, 2e4)] {
            let r = c.within(top, bottom, 40);
            for i in 0..40 {
                let q = c.cell(i);
                if q.bottom() > top && q.y < bottom {
                    assert!(r.contains(&i), "{i} missing from {r:?}");
                }
            }
        }
    }

    #[test]
    fn dates() {
        assert_eq!((civil(0), civil(19_723), civil(20_818)), ((1970, 1, 1), (2024, 1, 1), (2026, 12, 31)));
        let noon = 20_818 * 86_400 + 12 * 3600 + 5 * 60;
        assert_eq!(when(noon, noon + 60), "Today at 12:05 PM");
        assert_eq!(when(noon - 43_200, noon + 86_400), "Yesterday at 12:05 AM");
        assert_eq!(when(noon, noon + 9 * 86_400), "Dec 31, 2026 at 12:05 PM");
    }

    #[test]
    fn labels_keep_the_end_of_a_long_name() {
        let fits = |s: &str| s.chars().count() <= 12;
        assert_eq!(two_lines("Short", fits), ("Short".into(), "".into()));
        assert_eq!(two_lines("Annual report 2026", fits), ("Annual".into(), "report 2026".into()));
        let (a, b) = two_lines("Screenshot from a very long meeting.png", fits);
        assert!(fits(&a) && fits(&b) && b.contains('…') && b.ends_with("g.png"), "{a} / {b}");
        assert_eq!(two_lines("abcdefghijklmnopqrst", fits), ("abcdefghijkl".into(), "mnopqrst".into()));
        assert_eq!(two_lines("日本語", |s| s.chars().count() <= 2), ("日本".into(), "語".into()));
    }

    #[test]
    fn new_names() {
        let have = ["New Folder", "New Folder 2", "a.txt"];
        let taken = |s: &str| have.contains(&s);
        assert_eq!(free_name("New Folder", taken), "New Folder 3");
        assert_eq!(free_name("a.txt", taken), "a 2.txt");
        assert!(bad_name("a/b") && bad_name(" ") && bad_name("x.") && !bad_name("two words.txt"));
    }
}
