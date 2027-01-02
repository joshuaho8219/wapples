//! Text to write in: a `Doc` on screen, with a caret, a selection and a scroll bar.

use crate::ctx::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::doc::{pos, Doc, Pos};
use crate::sys::win::*;
use crate::ui::field::{copy, paste};
use crate::ui::kit::*;
use crate::ui::menu::Item;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::IDC_IBEAM;
use windows_numerics::Vector2;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Face {
    #[default]
    Mono,
    Plain,
    Serif,
}

impl Face {
    fn names(self) -> &'static [&'static str] {
        match self {
            Face::Mono => &["Cascadia Mono", "Cascadia Code", "Consolas", "Lucida Console", "Courier New", "Liberation Mono"],
            Face::Plain => &["Segoe UI Variable Text", "Segoe UI", "Arial", "Liberation Sans"],
            Face::Serif => &["Georgia", "Cambria", "Times New Roman", "Liberation Serif"],
        }
    }
}

#[derive(Default)]
struct Row {
    /// Height as laid out, or a guess until then.
    h: f32,
    lay: Option<IDWriteTextLayout>,
}

/// What is picked by dragging: letters, whole words or whole lines.
#[derive(Clone, Copy, PartialEq)]
enum Unit {
    Letter,
    Word,
    Line,
}

pub struct Editor {
    pub doc: Doc,
    pub face: Face,
    pub size: f32,
    pub wrap: bool,
    pub pad: (f32, f32),
    id: Id,
    rows: Vec<Row>,
    /// What the rows were laid out for.
    made: Option<(Face, u32, u32)>,
    format: Option<IDWriteTextFormat>,
    /// Sideways place to return to when moving through shorter lines.
    goal: Option<f32>,
    /// Bring the caret into view.
    follow: bool,
    blink: f64,
    /// Places found by a search, and the one that is being looked at.
    pub marks: Vec<(Pos, Pos)>,
    pub mark: Option<usize>,
    unit: Unit,
    start: (Pos, Pos),
    clicks: (f64, u32),
    /// How far it is scrolled sideways, where lines are not broken.
    aside: f32,
    tall: f32,
}

/// The same place counted in UTF-16, and back.
fn wide(l: &str, at: usize) -> u32 {
    l[..at].encode_utf16().count() as u32
}

fn narrow(l: &str, n: u32) -> usize {
    let mut left = n as usize;
    for (i, c) in l.char_indices() {
        if left == 0 {
            return i;
        }
        left = left.saturating_sub(c.len_utf16());
    }
    l.len()
}

impl Editor {
    pub fn new(name: &str, text: &str) -> Editor {
        Editor {
            doc: Doc::new(text),
            face: Face::Mono,
            size: 14.0,
            wrap: true,
            pad: (22.0, 14.0),
            id: tag(name),
            rows: vec![],
            made: None,
            format: None,
            goal: None,
            follow: false,
            blink: 0.0,
            marks: vec![],
            mark: None,
            unit: Unit::Letter,
            start: Default::default(),
            clicks: (0.0, 0),
            aside: 0.0,
            tall: 0.0,
        }
    }

    pub fn id(&self) -> Id {
        self.id
    }

    /// Show another text altogether.
    pub fn set(&mut self, text: &str) {
        self.doc = Doc::new(text);
        (self.made, self.goal, self.mark) = (None, None, None);
        self.marks.clear();
    }

    fn line_height(&self) -> f32 {
        (self.size * 1.42).round()
    }

    /// Something was done to the text, or to the caret.
    pub fn touched(&mut self) {
        (self.follow, self.goal, self.blink) = (true, None, now());
    }

    // ---- Laying out ----

    fn prepare(&mut self, gpu: &Gpu, width: f32) {
        let want = (self.face, (self.size * 8.0) as u32, width as u32);
        if self.made != Some(want) {
            if self.made.is_none_or(|m| (m.0, m.1) != (want.0, want.1)) || self.format.is_none() {
                self.format = self.typeface(gpu).ok();
            }
            self.made = Some(want);
            self.rows.clear();
        }
        let n = self.doc.lines().len();
        let (h, per) = (self.line_height(), (width / (self.size * 0.56)).max(1.0));
        let guess = |l: &str| Row { h: h * (l.len() as f32 / per).ceil().max(1.0), lay: None };
        let touched = self.doc.take_touched();
        if self.rows.is_empty() {
            self.rows = self.doc.lines().iter().map(|l| guess(l)).collect();
            return;
        }
        for (at, old, new) in touched {
            let fresh = (0..new).map(|_| Row { h, lay: None });
            self.rows.splice(at..(at + old).min(self.rows.len()), fresh);
        }
        // Every change is accounted for, but a line too many would be the end of us.
        self.rows.resize_with(n, Row::default);
    }

    fn typeface(&self, gpu: &Gpu) -> Result<IDWriteTextFormat> {
        unsafe {
            let mut all = None;
            gpu.dwrite.GetSystemFontCollection(&mut all, false)?;
            let there = |name: &&&str| {
                let (mut i, mut found) = (0, BOOL(0));
                all.as_ref().is_some_and(|c| c.FindFamilyName(&HSTRING::from(**name), &mut i, &mut found).is_ok()) && found.as_bool()
            };
            let ours = self.face == Face::Plain && gpu.fonts.is_some();
            let name = if ours { "Inter" } else { self.face.names().iter().find(there).copied().unwrap_or("Consolas") };
            let set = gpu.fonts.as_ref().filter(|_| ours);
            let f = gpu.dwrite.CreateTextFormat(
                &HSTRING::from(name),
                set,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                self.size,
                w!(""),
            )?;
            f.SetWordWrapping(if self.wrap { DWRITE_WORD_WRAPPING_EMERGENCY_BREAK } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, self.line_height(), (self.size * 1.10).round())?;
            f.SetIncrementalTabStop(self.size * 0.5495 * 4.0)?;
            Ok(f)
        }
    }

    /// The layout of a line, and how much taller it is than had been thought.
    fn lay(&mut self, gpu: &Gpu, i: usize) -> Option<(IDWriteTextLayout, f32)> {
        if let Some(l) = self.rows.get(i)?.lay.clone() {
            return Some((l, 0.0));
        }
        let u: Vec<u16> = self.doc.line(i).encode_utf16().collect();
        let width = self.made?.2 as f32;
        unsafe {
            let l = gpu.dwrite.CreateTextLayout(&u, self.format.as_ref()?, width, 1e6).ok()?;
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = l.GetMetrics(&mut m);
            let h = self.line_height() * m.lineCount.max(1) as f32;
            let more = h - self.rows[i].h;
            self.rows[i] = Row { h, lay: Some(l.clone()) };
            Some((l, more))
        }
    }

    /// Throw away layouts far from what is on show.
    fn forget(&mut self, from: usize, to: usize) {
        if self.rows.iter().filter(|r| r.lay.is_some()).count() > 600 {
            for (i, r) in self.rows.iter_mut().enumerate() {
                if i + 200 < from || i > to + 200 {
                    r.lay = None;
                }
            }
        }
    }

    /// Where a place is within its line.
    fn spot(&mut self, gpu: &Gpu, p: Pos) -> (f32, f32) {
        let n = wide(self.doc.line(p.line), p.at);
        let Some((l, _)) = self.lay(gpu, p.line) else { return (0.0, 0.0) };
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = l.HitTestTextPosition(n, false, &mut x, &mut y, &mut m);
        }
        (x, m.top)
    }

    fn place_at(&mut self, gpu: &Gpu, line: usize, x: f32, y: f32) -> Pos {
        let Some((l, _)) = self.lay(gpu, line) else { return pos(line, 0) };
        let (mut after, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = l.HitTestPoint(x, y, &mut after, &mut inside, &mut m);
        }
        let n = m.textPosition + if after.as_bool() { m.length } else { 0 };
        pos(line, narrow(self.doc.line(line), n))
    }

    fn top_of(&self, line: usize) -> f32 {
        self.rows[..line.min(self.rows.len())].iter().map(|r| r.h).sum()
    }

    // ---- Drawing ----

    pub fn view(&mut self, ui: &mut Ui, r: Rect) {
        let th = ui.th;
        let gpu = ui.cx.gpu.clone();
        let width = if self.wrap { (r.w - self.pad.0 * 2.0).max(40.0) } else { 100_000.0 };
        self.tall = r.h;
        self.prepare(&gpu, width);
        let t = ui.touch(self.id, r, "Text");
        ui.shape(IDC_IBEAM);
        let focused = ui.st.focus == self.id && ui.st.active;
        if self.follow {
            let (x, y) = self.spot(&gpu, self.doc.caret);
            let y = self.top_of(self.doc.caret.line) + y + self.pad.1;
            ui.st.show_now(self.id, y - 8.0, y + self.line_height() + 10.0);
            if self.wrap {
                self.aside = 0.0;
            } else {
                let room = r.w - self.pad.0 * 2.0;
                self.aside = self.aside.clamp((x - room + 20.0).max(0.0), x.max(0.0));
            }
            self.follow = false;
        }
        let off = ui.roll(self.id, r);
        let left = r.x + self.pad.0 - self.aside;
        let (mut i, mut y) = (0, self.pad.1);
        while i + 1 < self.rows.len() && y + self.rows[i].h <= off {
            y += self.rows[i].h;
            i += 1;
        }
        let first = i;
        let (a, b) = self.doc.range();
        let pick = th.accent.alpha(if focused { 0.30 } else { 0.16 });
        let mut shown: Vec<(usize, f32, f32)> = vec![];
        let ink = unsafe {
            gpu.brush.SetColor(&D2D1_COLOR_F_of(th.ink));
            gpu.brush.clone()
        };
        while i < self.rows.len() && y - off < r.h {
            let Some((l, _)) = self.lay(&gpu, i) else { break };
            let (h, top) = (self.rows[i].h, r.y + y - off);
            let text = self.doc.line(i);
            for (n, m) in self.marks.iter().enumerate().filter(|m| m.1 .0.line == i) {
                let on = self.mark == Some(n);
                let c = if on { hex(0xffd60a).alpha(0.95) } else { hex(0xffd60a).alpha(if th.dark { 0.30 } else { 0.42 }) };
                stretch(&l, wide(text, m.0.at), wide(text, m.1.at), |q| ui.c.fill_round(q.offset(left, top).inset(-1.0, 0.0), 4.0, c));
            }
            if a != b && a.line <= i && i <= b.line {
                let (from, to) = (if a.line == i { a.at } else { 0 }, if b.line == i { b.at } else { text.len() });
                let mut end = (0.0, 0.0);
                stretch(&l, wide(text, from), wide(text, to), |q| {
                    end = (q.right(), q.y);
                    ui.c.fill(q.offset(left, top), pick);
                });
                if b.line > i {
                    if from == to {
                        end = self.spot(&gpu, pos(i, to));
                    }
                    ui.c.fill(rect(left + end.0, top + end.1, self.size * 0.4, self.line_height()), pick);
                }
            }
            unsafe {
                gpu.brush.SetColor(&D2D1_COLOR_F_of(th.ink));
                gpu.dc.DrawTextLayout(Vector2 { X: left, Y: top }, &l, &ink, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            }
            shown.push((i, top, h));
            y += h;
            i += 1;
        }
        self.forget(first, i);
        let total: f32 = self.rows.iter().map(|r| r.h).sum::<f32>() + self.pad.1 * 2.0;
        if focused {
            if let Some((_, top, _)) = shown.iter().find(|s| s.0 == self.doc.caret.line).copied() {
                let (x, y) = self.spot(&gpu, self.doc.caret);
                if a == b && ((ui.cx.now - self.blink) * 1.9) as i64 % 2 == 0 {
                    ui.c.fill_round(rect(left + x - 1.0, top + y + 1.0, 2.0, self.line_height() - 2.0), 1.0, th.accent);
                }
                ui.caret(left + x, top + y, self.line_height());
            }
        }
        ui.end_roll(self.id, total);
        self.point(ui, &gpu, t, r, left, &shown);
        self.context(ui, t);
    }

    /// Pick with the pointer.
    fn point(&mut self, ui: &mut Ui, gpu: &Gpu, t: Touch, r: Rect, left: f32, shown: &[(usize, f32, f32)]) {
        if !(t.pressed || t.down || t.right) || shown.is_empty() {
            return;
        }
        let (x, y) = ui.st.pos;
        let row = shown.iter().find(|s| y < s.1 + s.2).or(shown.last()).copied().unwrap();
        let p = self.place_at(gpu, row.0, x - left, (y - row.1).clamp(1.0, row.2 - 1.0));
        if t.right {
            let (a, b) = self.doc.range();
            if !(a <= p && p <= b && a != b) {
                self.doc.go(p, false);
            }
            ui.st.focus = self.id;
            return;
        }
        if t.pressed {
            ui.st.focus = self.id;
            let again = ui.cx.now - self.clicks.0 < 0.45 && (ui.st.from.0 - x).abs() < 4.0;
            self.clicks = (ui.cx.now, if again { self.clicks.1 % 3 + 1 } else { 1 });
            if key_down(VK_SHIFT) {
                self.unit = Unit::Letter;
                self.start = (self.doc.anchor, self.doc.anchor);
            } else {
                self.unit = [Unit::Letter, Unit::Word, Unit::Line][self.clicks.1 as usize - 1];
                self.start = self.around(p);
            }
        }
        let (a, b) = self.around(p);
        let (from, to) = if a < self.start.0 { (self.start.1, a) } else { (self.start.0, b.max(self.start.1)) };
        if (self.doc.anchor, self.doc.caret) != (from, to) {
            self.doc.select(from, to);
            (self.goal, self.blink) = (None, ui.cx.now);
            ui.again();
        }
        // Held beyond the edge, it goes on that way.
        let past = if y < r.y { y - r.y } else { (y - r.bottom()).max(0.0) };
        if past != 0.0 && t.down {
            let to = ui.st.rolled(self.id) + past.clamp(-60.0, 60.0) * 0.25;
            ui.st.roll_to(self.id, to.max(0.0));
            ui.animate();
        }
    }

    fn around(&self, p: Pos) -> (Pos, Pos) {
        match self.unit {
            Unit::Letter => (p, p),
            Unit::Word => self.doc.word_at(p),
            Unit::Line => (pos(p.line, 0), self.doc.clamp(pos(p.line + 1, 0))),
        }
    }

    fn context(&mut self, ui: &mut Ui, t: Touch) {
        const MENU: Id = 0x6d65_6e75_0001;
        let id = self.id ^ MENU;
        if t.right {
            let some = self.doc.picked();
            let line = |n: &str, i: usize, on: bool| Item::new(n, Cmd::Pick(id, i)).enabled(on);
            let (x, y) = ui.st.pos;
            ui.menu(
                rect(x, y, 1.0, 1.0),
                false,
                vec![
                    line("Cut", 0, some).key("Ctrl+X"),
                    line("Copy", 1, some).key("Ctrl+C"),
                    line("Paste", 2, true).key("Ctrl+V"),
                    Item::separator(),
                    line("Select All", 3, true).key("Ctrl+A"),
                ],
            );
        }
        if let Some(i) = ui.picked(id) {
            self.run([Act::Cut, Act::Copy, Act::Paste, Act::All][i.min(3)], ui.st.hwnd);
            ui.again();
        }
    }

    // ---- Keys and commands ----

    pub fn run(&mut self, e: Act, hwnd: isize) {
        match e {
            Act::Undo => drop(self.doc.undo()),
            Act::Redo => drop(self.doc.redo()),
            Act::Copy | Act::Cut => {
                if self.doc.picked() {
                    copy(hw(hwnd), &self.doc.selection().replace('\n', "\r\n"));
                    if e == Act::Cut {
                        self.doc.insert("");
                    }
                }
                if e == Act::Copy {
                    return;
                }
            }
            Act::Paste => {
                if let Some(s) = paste(hw(hwnd)) {
                    self.doc.insert(&s);
                }
            }
            Act::Delete => self.doc.delete(false, false),
            Act::All => {
                self.doc.select_all();
                self.blink = now();
                return;
            }
        }
        self.touched();
    }

    pub fn typed(&mut self, c: char) {
        let mut b = [0; 4];
        self.doc.insert(c.encode_utf8(&mut b));
        self.touched();
    }

    /// Returns whether the key was one for writing or moving about.
    pub fn key(&mut self, gpu: &Gpu, vk: u32) -> bool {
        let (ctrl, shift, alt) = (key_down(VK_CONTROL), key_down(VK_SHIFT), key_down(VK_MENU));
        if alt {
            return false;
        }
        let d = &mut self.doc;
        match VIRTUAL_KEY(vk as u16) {
            VK_BACK => d.delete(true, ctrl),
            VK_DELETE => d.delete(false, ctrl),
            VK_RETURN => d.newline(),
            VK_TAB if ctrl => return false,
            VK_TAB if shift || d.range().0.line != d.range().1.line => d.indent(shift),
            VK_TAB => d.insert("\t"),
            VK_LEFT => d.walk(true, ctrl, shift),
            VK_RIGHT => d.walk(false, ctrl, shift),
            VK_HOME if ctrl => d.go(pos(0, 0), shift),
            VK_END if ctrl => d.go(d.end(), shift),
            k @ (VK_HOME | VK_END) => self.edge(gpu, k == VK_END, shift),
            k @ (VK_UP | VK_DOWN) if !ctrl => return self.climb(gpu, k == VK_UP, 1.0, shift),
            k @ (VK_PRIOR | VK_NEXT) => {
                let rows = (self.tall / self.line_height() - 1.0).max(1.0);
                return self.climb(gpu, k == VK_PRIOR, rows, shift);
            }
            _ => return false,
        }
        self.touched();
        true
    }

    /// To the beginning or end of the line as it is broken on screen.
    fn edge(&mut self, gpu: &Gpu, end: bool, extend: bool) {
        let p = self.doc.caret;
        let n = wide(self.doc.line(p.line), p.at);
        let Some((l, _)) = self.lay(gpu, p.line) else { return };
        let mut m = vec![DWRITE_LINE_METRICS::default(); 4096];
        let mut count = 0;
        unsafe {
            let _ = l.GetLineMetrics(Some(&mut m), &mut count);
        }
        let mut from = 0;
        for (i, q) in m.iter().take(count as usize).enumerate() {
            let last = i + 1 == count as usize;
            if n < from + q.length || last {
                let text = self.doc.line(p.line);
                let to = if last { from + q.length } else { from + q.length - q.trailingWhitespaceLength.min(1) };
                let at = if end {
                    narrow(text, to)
                } else {
                    // First to where the words begin, then to the edge.
                    let start = narrow(text, from);
                    let words = start + text[start..].len() - text[start..].trim_start().len();
                    if i == 0 && p.at != words {
                        words
                    } else {
                        start
                    }
                };
                return self.doc.go(pos(p.line, at), extend);
            }
            from += q.length;
        }
    }

    /// Up or down by rows on screen.
    fn climb(&mut self, gpu: &Gpu, up: bool, rows: f32, extend: bool) -> bool {
        let (a, b) = self.doc.range();
        if !extend && a != b {
            self.doc.go(if up { a } else { b }, false);
        }
        let p = self.doc.caret;
        let (x, y) = self.spot(gpu, p);
        let x = self.goal.unwrap_or(x);
        let h = self.line_height();
        let mut line = p.line;
        let mut y = y + h * 0.5 + if up { -rows * h } else { rows * h };
        loop {
            if y < 0.0 {
                if line == 0 {
                    self.doc.go(pos(0, 0), extend);
                    break;
                }
                line -= 1;
                self.lay(gpu, line);
                y += self.rows[line].h;
            } else if y > self.rows[line].h {
                if line + 1 == self.rows.len() {
                    self.doc.go(self.doc.end(), extend);
                    break;
                }
                y -= self.rows[line].h;
                line += 1;
                self.lay(gpu, line);
            } else {
                let to = self.place_at(gpu, line, x, y);
                self.doc.go(to, extend);
                break;
            }
        }
        self.touched();
        self.goal = Some(x);
        true
    }

    /// Look at the next place found, or the one before.
    pub fn next_mark(&mut self, back: bool) {
        if self.marks.is_empty() {
            self.mark = None;
            return;
        }
        let (a, b) = self.doc.range();
        let n = self.marks.len();
        let i = if back {
            self.marks.iter().rposition(|m| m.0 < a).unwrap_or(n - 1)
        } else {
            self.marks.iter().position(|m| m.0 >= b && (m.0, m.1) != (a, b)).unwrap_or(0)
        };
        self.mark = Some(i);
        let m = self.marks[i];
        self.doc.select(m.0, m.1);
        self.touched();
    }
}

/// What can be done from a menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    All,
}

#[allow(non_snake_case)]
fn D2D1_COLOR_F_of(c: Color) -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
    windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}

/// The boxes that a stretch of text takes up.
fn stretch(l: &IDWriteTextLayout, from: u32, to: u32, mut f: impl FnMut(Rect)) {
    if to <= from {
        return;
    }
    let mut m = vec![DWRITE_HIT_TEST_METRICS::default(); 64];
    let mut n = 0;
    unsafe {
        if l.HitTestTextRange(from, to - from, 0.0, 0.0, Some(&mut m), &mut n).is_err() && n as usize > m.len() {
            m.resize(n as usize, Default::default());
            let _ = l.HitTestTextRange(from, to - from, 0.0, 0.0, Some(&mut m), &mut n);
        }
    }
    for q in m.iter().take(n as usize) {
        f(rect(q.left, q.top, q.width, q.height));
    }
}
