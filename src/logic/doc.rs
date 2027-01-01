//! The text of a document, and all that typing does to it.

/// A place in the text: a line, and a byte offset within it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Pos {
    pub line: usize,
    pub at: usize,
}

pub const fn pos(line: usize, at: usize) -> Pos {
    Pos { line, at }
}

#[derive(Clone, Debug)]
struct Edit {
    at: Pos,
    old: String,
    new: String,
    /// Anchor and caret from before.
    was: (Pos, Pos),
    /// Typed one letter after another, and may be joined by the next.
    typing: bool,
    /// Undone together with the one before it.
    joined: bool,
}

/// How lines have changed: from which on, how many there were, and how many there are now.
pub type Touched = (usize, usize, usize);

pub struct Doc {
    lines: Vec<String>,
    pub caret: Pos,
    pub anchor: Pos,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    /// How many edits there were when it was last saved, as long as those are still there.
    saved: Option<usize>,
    touched: Vec<Touched>,
    /// Grows with every change.
    pub stamp: u64,
}

fn split(s: &str) -> Vec<String> {
    let mut v = vec![String::new()];
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' => {
                it.next_if_eq(&'\n');
                v.push(String::new());
            }
            '\n' => v.push(String::new()),
            c => v.last_mut().unwrap().push(c),
        }
    }
    v
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '\''
}

impl Doc {
    pub fn new(text: &str) -> Doc {
        Doc {
            lines: split(text),
            caret: Pos::default(),
            anchor: Pos::default(),
            undo: vec![],
            redo: vec![],
            saved: Some(0),
            touched: vec![],
            stamp: 0,
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    pub fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", |s| s)
    }

    /// All of it, with `eol` between lines.
    pub fn text(&self, eol: &str) -> String {
        self.lines.join(eol)
    }

    pub fn is_empty(&self) -> bool {
        self.lines.len() == 1 && self.lines[0].is_empty()
    }

    pub fn end(&self) -> Pos {
        pos(self.lines.len() - 1, self.lines.last().unwrap().len())
    }

    /// The nearest place there is.
    pub fn clamp(&self, p: Pos) -> Pos {
        let line = p.line.min(self.lines.len() - 1);
        let s = &self.lines[line];
        let mut at = if p.line > line { s.len() } else { p.at.min(s.len()) };
        while !s.is_char_boundary(at) {
            at -= 1;
        }
        pos(line, at)
    }

    /// What is picked, from its beginning to its end.
    pub fn range(&self) -> (Pos, Pos) {
        (self.anchor.min(self.caret), self.anchor.max(self.caret))
    }

    pub fn picked(&self) -> bool {
        self.anchor != self.caret
    }

    pub fn slice(&self, a: Pos, b: Pos) -> String {
        if a.line == b.line {
            return self.lines[a.line][a.at..b.at].to_string();
        }
        let mut s = self.lines[a.line][a.at..].to_string();
        for l in &self.lines[a.line + 1..b.line] {
            s.push('\n');
            s += l;
        }
        s.push('\n');
        s + &self.lines[b.line][..b.at]
    }

    pub fn selection(&self) -> String {
        let (a, b) = self.range();
        self.slice(a, b)
    }

    pub fn select(&mut self, a: Pos, b: Pos) {
        (self.anchor, self.caret) = (self.clamp(a), self.clamp(b));
        self.seal();
    }

    pub fn select_all(&mut self) {
        self.select(Pos::default(), self.end());
    }

    /// What comes next is a step of its own.
    fn seal(&mut self) {
        if let Some(e) = self.undo.last_mut() {
            e.typing = false;
        }
    }

    // ---- Changing it ----

    /// Put `new` in place of what is between two places. Returns where it ends.
    fn swap(&mut self, a: Pos, b: Pos, new: &str) -> Pos {
        let tail = self.lines[b.line][b.at..].to_string();
        let mut fresh = split(new);
        fresh[0].insert_str(0, &self.lines[a.line][..a.at]);
        let n = fresh.len();
        let end = pos(a.line + n - 1, fresh[n - 1].len());
        fresh[n - 1] += &tail;
        self.touched.push((a.line, b.line - a.line + 1, n));
        self.lines.splice(a.line..=b.line, fresh);
        self.stamp += 1;
        end
    }

    fn apply(&mut self, a: Pos, b: Pos, new: &str, typing: bool, joined: bool) {
        let old = self.slice(a, b);
        if old.is_empty() && new.is_empty() {
            return;
        }
        let was = (self.anchor, self.caret);
        let end = self.swap(a, b, new);
        (self.anchor, self.caret) = (end, end);
        if self.saved.is_some_and(|n| n > self.undo.len()) {
            // What was saved can no longer be got back to.
            self.saved = None;
        }
        self.redo.clear();
        let kept = self.saved == Some(self.undo.len());
        let follows = |e: &Edit| e.typing && typing && old.is_empty() && !kept && after(e.at, &e.new) == a;
        match self.undo.last_mut() {
            Some(e) if follows(e) => e.new += new,
            _ => self.undo.push(Edit { at: a, old, new: new.to_string(), was, typing, joined }),
        }
    }

    /// Put text in place of whatever is picked.
    pub fn insert(&mut self, s: &str) {
        let (a, b) = self.range();
        // Words are undone one at a time.
        let typing = s.chars().count() == 1 && !s.starts_with('\n');
        if s.starts_with(char::is_whitespace) {
            self.seal();
        }
        self.apply(a, b, s, typing, false);
    }

    /// A new line, as far in as the one it follows.
    pub fn newline(&mut self) {
        let (a, _) = self.range();
        let l = &self.lines[a.line];
        let lead: String = l[..a.at].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        self.insert(&format!("\n{lead}"));
    }

    /// Move the picked lines in by a tab, or out again.
    pub fn indent(&mut self, out: bool) {
        let (a, b) = self.range();
        let last = if b.at == 0 && b.line > a.line { b.line - 1 } else { b.line };
        let (anchor, caret) = (self.anchor, self.caret);
        let mut by = vec![0i32; last + 1];
        let mut first = true;
        for i in a.line..=last {
            let l = &self.lines[i];
            let n = if l.starts_with('\t') { 1 } else { l.bytes().take(4).take_while(|c| *c == b' ').count() };
            if out && n > 0 {
                self.apply(pos(i, 0), pos(i, n), "", false, !first);
                by[i] = -(n as i32);
            } else if !out && !(l.is_empty() && last > a.line) {
                self.apply(pos(i, 0), pos(i, 0), "\t", false, !first);
                by[i] = 1;
            } else {
                continue;
            }
            first = false;
        }
        let moved = |p: Pos| pos(p.line, (p.at as i32 + by.get(p.line).copied().unwrap_or(0)).max(0) as usize);
        (self.anchor, self.caret) = (self.clamp(moved(anchor)), self.clamp(moved(caret)));
    }

    pub fn delete(&mut self, back: bool, word: bool) {
        if !self.picked() {
            self.caret = self.step(self.caret, back, word);
        }
        let (a, b) = self.range();
        self.seal();
        // What was picked before the key went down is picked again by undoing it.
        self.apply(a, b, "", false, false);
    }

    pub fn undo(&mut self) -> bool {
        let mut any = false;
        while let Some(e) = self.undo.pop() {
            let end = after(e.at, &e.new);
            self.swap(e.at, end, &e.old);
            (self.anchor, self.caret) = (self.clamp(e.was.0), self.clamp(e.was.1));
            let more = e.joined;
            self.redo.push(e);
            any = true;
            if !more {
                break;
            }
        }
        any
    }

    pub fn redo(&mut self) -> bool {
        let mut any = false;
        while let Some(mut e) = self.redo.pop() {
            let end = self.swap(e.at, after(e.at, &e.old), &e.new);
            (self.anchor, self.caret) = (end, end);
            e.typing = false;
            self.undo.push(e);
            any = true;
            if !self.redo.last().is_some_and(|e| e.joined) {
                break;
            }
        }
        any
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn changed(&self) -> bool {
        self.saved != Some(self.undo.len())
    }

    pub fn mark_saved(&mut self) {
        self.seal();
        self.saved = Some(self.undo.len());
    }

    /// It differs from what is on disk, whatever is undone.
    pub fn mark_changed(&mut self) {
        self.saved = None;
    }

    /// What has happened to the lines since this was last asked.
    pub fn take_touched(&mut self) -> Vec<Touched> {
        std::mem::take(&mut self.touched)
    }

    // ---- Moving about ----

    /// One letter or word on from a place.
    pub fn step(&self, p: Pos, back: bool, word: bool) -> Pos {
        let l = &self.lines[p.line];
        if back && p.at == 0 {
            return if p.line == 0 { p } else { pos(p.line - 1, self.lines[p.line - 1].len()) };
        }
        if !back && p.at == l.len() {
            return if p.line + 1 == self.lines.len() { p } else { pos(p.line + 1, 0) };
        }
        let at = match (back, word) {
            (true, false) => l[..p.at].char_indices().next_back().map_or(0, |c| c.0),
            (false, false) => l[p.at..].chars().next().map_or(l.len(), |c| p.at + c.len_utf8()),
            (true, true) => {
                let s = l[..p.at].trim_end_matches(|c: char| !is_word(c));
                // Signs that stand alone are words of their own.
                let s = if s.is_empty() && !l[..p.at].trim().is_empty() { l[..p.at].trim_end() } else { s };
                let t = s.trim_end_matches(is_word);
                if t.len() == s.len() {
                    s.char_indices().next_back().map_or(0, |c| c.0)
                } else {
                    t.len()
                }
            }
            (false, true) => {
                let s = &l[p.at..];
                let skip = s.trim_start_matches(|c: char| !is_word(c));
                let skip = skip.trim_start_matches(is_word);
                l.len() - skip.len()
            }
        };
        pos(p.line, at)
    }

    pub fn go(&mut self, to: Pos, extend: bool) {
        self.caret = self.clamp(to);
        if !extend {
            self.anchor = self.caret;
        }
        self.seal();
    }

    /// Left or right, by letters or words.
    pub fn walk(&mut self, back: bool, word: bool, extend: bool) {
        let (a, b) = self.range();
        if self.picked() && !extend && !word {
            return self.go(if back { a } else { b }, false);
        }
        self.go(self.step(self.caret, back, word), extend);
    }

    /// The word around a place, or the run of spaces or signs there.
    pub fn word_at(&self, p: Pos) -> (Pos, Pos) {
        let l = &self.lines[p.line];
        let here = l[p.at..].chars().next().or(l[..p.at].chars().next_back());
        let Some(c) = here else { return (p, p) };
        let kind = |c: char| {
            if is_word(c) {
                0
            } else if c.is_whitespace() {
                1
            } else {
                2
            }
        };
        let k = kind(c);
        let a = l[..p.at].trim_end_matches(|c| kind(c) == k).len();
        let b = l.len() - l[p.at..].trim_start_matches(|c| kind(c) == k).len();
        (pos(p.line, a), pos(p.line, b))
    }

    // ---- Searching ----

    /// Every place some words are found. Letters match whatever their case, unless told otherwise.
    pub fn find_all(&self, what: &str, exact: bool) -> Vec<(Pos, Pos)> {
        if what.is_empty() {
            return vec![];
        }
        let mut v = vec![];
        for (i, l) in self.lines.iter().enumerate() {
            let mut from = 0;
            while let Some((a, b)) = find_in(&l[from..], what, exact) {
                v.push((pos(i, from + a), pos(i, from + b)));
                from += b.max(1);
                if v.len() >= 100_000 {
                    return v;
                }
            }
        }
        v
    }

    /// Put something else in all those places, as a single step.
    pub fn replace_all(&mut self, what: &str, exact: bool, with: &str) -> usize {
        let all = self.find_all(what, exact);
        self.seal();
        // From the end, so that the places further up stay where they are.
        for (n, (a, b)) in all.iter().rev().enumerate() {
            self.apply(*a, *b, with, false, n > 0);
        }
        all.len()
    }

    /// Words, and characters without line ends.
    pub fn count(&self) -> (usize, usize) {
        let words = self.lines.iter().map(|l| l.split_whitespace().count()).sum();
        (words, self.lines.iter().map(|l| l.chars().count()).sum())
    }
}

/// Where a place is once `s` has been put in front of it.
fn after(a: Pos, s: &str) -> Pos {
    match s.rfind('\n') {
        Some(i) => pos(a.line + s.matches('\n').count(), s.len() - i - 1),
        None => pos(a.line, a.at + s.len()),
    }
}

/// Byte range of the first match in a line.
fn find_in(l: &str, what: &str, exact: bool) -> Option<(usize, usize)> {
    if exact {
        return l.find(what).map(|i| (i, i + what.len()));
    }
    // Small letters may take up a different number of bytes, so compare from each letter on.
    let want: Vec<char> = what.chars().flat_map(char::to_lowercase).collect();
    l.char_indices().find_map(|(i, _)| {
        let mut w = want.iter();
        let mut next = w.next();
        for (j, c) in l[i..].char_indices() {
            for q in c.to_lowercase() {
                if next != Some(&q) {
                    return None;
                }
                next = w.next();
            }
            if next.is_none() {
                return Some((i, i + j + c.len_utf8()));
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> Doc {
        let mut d = Doc::new("");
        s.chars().for_each(|c| if c == '\n' { d.newline() } else { d.insert(&c.to_string()) });
        d
    }

    #[test]
    fn any_line_end_will_do() {
        let d = Doc::new("a\r\nb\rc\nd");
        assert_eq!(d.lines().len(), 4);
        assert_eq!(d.text("\r\n"), "a\r\nb\r\nc\r\nd");
        assert!(!d.changed());
    }

    #[test]
    fn typing_and_taking_back() {
        let mut d = typed("one two");
        assert!(d.changed());
        assert!(d.undo());
        assert_eq!(d.text("\n"), "one");
        assert!(d.undo());
        assert!(d.is_empty() && !d.changed() && !d.undo());
        assert!(d.redo() && d.redo() && !d.redo());
        assert_eq!(d.text("\n"), "one two");
        assert_eq!(d.caret, pos(0, 7));
    }

    #[test]
    fn across_lines() {
        let mut d = Doc::new("first\nsecond\nthird");
        d.select(pos(0, 2), pos(2, 1));
        assert_eq!(d.selection(), "rst\nsecond\nt");
        d.insert("-\n-");
        assert_eq!(d.text("\n"), "fi-\n-hird");
        assert_eq!(d.caret, pos(1, 1));
        assert_eq!(d.take_touched(), vec![(0, 3, 2)]);
        d.undo();
        assert_eq!(d.text("\n"), "first\nsecond\nthird");
        assert_eq!(d.selection(), "rst\nsecond\nt", "and it is picked again");
    }

    #[test]
    fn deleting() {
        let mut d = Doc::new("ab\ncd");
        d.go(pos(1, 0), false);
        d.delete(true, false);
        assert_eq!(d.text("\n"), "abcd");
        d.delete(false, false);
        assert_eq!(d.text("\n"), "abd");
        d.go(pos(0, 0), false);
        d.delete(true, false);
        assert_eq!(d.text("\n"), "abd", "nothing before the beginning");
        let mut d = Doc::new("one two three");
        d.go(d.end(), false);
        d.delete(true, true);
        assert_eq!(d.text("\n"), "one two ");
    }

    #[test]
    fn letters_of_any_size() {
        let mut d = Doc::new("aé😀b");
        d.go(pos(0, 0), false);
        for want in [1, 3, 7, 8] {
            d.walk(false, false, false);
            assert_eq!(d.caret.at, want);
        }
        for want in [7, 3, 1, 0] {
            d.walk(true, false, false);
            assert_eq!(d.caret.at, want);
        }
        assert_eq!(d.clamp(pos(0, 5)), pos(0, 3));
    }

    #[test]
    fn words() {
        let d = Doc::new("let it's = foo_bar(1);");
        let mut p = pos(0, 0);
        let mut stops = vec![];
        for _ in 0..4 {
            p = d.step(p, false, true);
            stops.push(p.at);
        }
        assert_eq!(stops, [3, 8, 18, 20]);
        assert_eq!(d.word_at(pos(0, 13)), (pos(0, 11), pos(0, 18)));
        assert_eq!(d.word_at(pos(0, 9)), (pos(0, 9), pos(0, 10)));
    }

    #[test]
    fn a_new_line_keeps_its_indent() {
        let mut d = Doc::new("    if x {");
        d.go(d.end(), false);
        d.newline();
        assert_eq!(d.line(1), "    ");
    }

    #[test]
    fn whole_lines_move_in_and_out() {
        let mut d = Doc::new("a\n\n  b\nc");
        d.select(pos(0, 0), pos(3, 0));
        d.indent(false);
        assert_eq!(d.text("\n"), "\ta\n\n\t  b\nc");
        d.indent(true);
        d.indent(true);
        assert_eq!(d.text("\n"), "a\n\nb\nc");
        d.undo();
        assert_eq!(d.text("\n"), "a\n\n  b\nc", "in one go");
    }

    #[test]
    fn finding_and_replacing() {
        let mut d = Doc::new("Cat cat\nconcatenate\nÄpfel äpfel");
        assert_eq!(d.find_all("cat", false).len(), 3);
        assert_eq!(d.find_all("cat", true).len(), 2);
        assert_eq!(d.find_all("äpfel", false).len(), 2);
        assert_eq!(d.find_all("", false).len(), 0);
        assert_eq!(d.replace_all("cat", false, "dog"), 3);
        assert_eq!(d.text("\n"), "dog dog\ncondogenate\nÄpfel äpfel");
        d.undo();
        assert_eq!(d.text("\n"), "Cat cat\nconcatenate\nÄpfel äpfel", "in one go");
        d.redo();
        assert_eq!(d.text("\n"), "dog dog\ncondogenate\nÄpfel äpfel");
    }

    #[test]
    fn knows_when_it_is_saved() {
        let mut d = typed("abc");
        d.mark_saved();
        assert!(!d.changed());
        d.insert("d");
        assert!(d.changed());
        d.undo();
        assert!(!d.changed(), "back to what is on disk");
        d.undo();
        assert!(d.changed());
        d.insert("x");
        assert!(d.changed());
        d.undo();
        assert!(d.changed(), "what was saved is gone for good");
    }
}
