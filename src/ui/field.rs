//! A single-line text field: caret, selection, clipboard and word movement.

use crate::geom::*;
use crate::gfx::*;
use crate::sys::win::key_down;
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Default, Clone)]
pub struct Field {
    pub text: String,
    /// Caret and selection anchor, as byte offsets on character boundaries.
    caret: usize,
    anchor: usize,
    pub blink_from: f64,
    /// Show dots instead, as for a password.
    pub secret: bool,
}

impl Field {
    pub fn new(now: f64) -> Field {
        Field { blink_from: now, ..Default::default() }
    }

    pub fn set(&mut self, s: &str) {
        self.text = s.to_string();
        self.caret = s.len();
        self.anchor = self.caret;
    }

    /// Select part of the text, given as byte offsets.
    pub fn select(&mut self, from: usize, to: usize) {
        if self.text.is_char_boundary(from) && self.text.is_char_boundary(to) {
            (self.anchor, self.caret) = (from, to);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// The first `n` bytes of the text, the way they are shown.
    fn seen(&self, n: usize) -> std::borrow::Cow<'_, str> {
        if self.secret {
            "•".repeat(self.text[..n].chars().count()).into()
        } else {
            self.text[..n].into()
        }
    }

    /// Where the caret is, from the left end of a field `w` wide.
    pub fn caret_x(&self, c: &Canvas, w: f32, st: Style) -> f32 {
        c.measure(&self.seen(self.caret), st, 20000.0).0.min((w - 4.0).max(0.0))
    }

    /// Put the caret at `x` from the left end of a field `w` wide, or pick up to there.
    pub fn point(&mut self, c: &Canvas, w: f32, st: Style, x: f32, extend: bool) {
        let at = |i: usize| c.measure(&self.seen(i), st, 20000.0).0;
        let shift = (at(self.caret) - w + 4.0).max(0.0);
        let ends = self.text.char_indices().map(|q| q.0).chain([self.text.len()]);
        let best = ends.map(|i| ((at(i) - shift - x).abs(), i)).min_by(|a, b| a.0.total_cmp(&b.0));
        self.caret = best.map_or(0, |b| b.1);
        if !extend {
            self.anchor = self.caret;
        }
    }

    /// Pick the word the caret is in.
    pub fn word(&mut self) {
        let part = |c: char| c.is_alphanumeric() || c == '_';
        let before = self.text[..self.caret].char_indices().rev().take_while(|q| part(q.1)).last().map_or(self.caret, |q| q.0);
        let after = self.text[self.caret..].char_indices().find(|q| !part(q.1)).map_or(self.text.len(), |q| self.caret + q.0);
        (self.anchor, self.caret) = (before, after);
    }

    fn sel(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    fn replace(&mut self, s: &str) {
        let (a, b) = self.sel();
        self.text.replace_range(a..b, s);
        self.caret = a + s.len();
        self.anchor = self.caret;
    }

    pub fn insert(&mut self, c: char) {
        if self.text.len() < 400 {
            let mut b = [0; 4];
            self.replace(c.encode_utf8(&mut b));
        }
    }

    fn step(&self, i: usize, back: bool, word: bool) -> usize {
        let one = |i: usize| -> usize {
            if back {
                self.text[..i].char_indices().next_back().map_or(0, |c| c.0)
            } else {
                self.text[i..].chars().next().map_or(i, |c| i + c.len_utf8())
            }
        };
        let mut j = one(i);
        if word {
            let blank = |k: usize| self.text[k..].chars().next().is_none_or(char::is_whitespace);
            while j > 0 && j < self.text.len() && (blank(if back { one(j) } else { j }) == back || (back && blank(j))) {
                let n = one(j);
                if n == j {
                    break;
                }
                j = n;
            }
        }
        j
    }

    /// Handle an editing key. Returns true if the text changed, `None` if the key is not ours.
    pub fn key(&mut self, vk: u32, core: HWND) -> Option<bool> {
        let (ctrl, shift) = (key_down(VK_CONTROL), key_down(VK_SHIFT));
        let before = self.text.clone();
        match VIRTUAL_KEY(vk as u16) {
            VK_BACK => {
                if self.caret == self.anchor {
                    self.anchor = self.step(self.caret, true, ctrl);
                }
                self.replace("");
            }
            VK_DELETE => {
                if self.caret == self.anchor {
                    self.anchor = self.step(self.caret, false, ctrl);
                }
                self.replace("");
            }
            k @ (VK_LEFT | VK_RIGHT) => {
                let back = k == VK_LEFT;
                let (a, b) = self.sel();
                self.caret = if a != b && !shift {
                    if back {
                        a
                    } else {
                        b
                    }
                } else {
                    self.step(self.caret, back, ctrl)
                };
                if !shift {
                    self.anchor = self.caret;
                }
            }
            k @ (VK_HOME | VK_END) => {
                self.caret = if k == VK_HOME { 0 } else { self.text.len() };
                if !shift {
                    self.anchor = self.caret;
                }
            }
            VK_A if ctrl => {
                self.anchor = 0;
                self.caret = self.text.len();
            }
            k @ (VK_C | VK_X) if ctrl => {
                let (a, b) = self.sel();
                if a != b {
                    copy(core, &self.text[a..b]);
                    if k == VK_X {
                        self.replace("");
                    }
                }
            }
            VK_V if ctrl => {
                if let Some(s) = paste(core) {
                    let line: String = s.lines().next().unwrap_or("").chars().filter(|c| !c.is_control()).take(400).collect();
                    self.replace(&line);
                }
            }
            _ => return None,
        }
        Some(self.text != before)
    }

    pub fn draw(&self, cx: &crate::ctx::Ctx, c: &mut Canvas, r: Rect, st: Style, ink: Color, hint: &str) {
        c.push_clip(r.inset(-2.0, 0.0));
        if self.text.is_empty() {
            c.text(hint, r, st, ink.alpha(0.42));
        }
        let at = |i: usize| c.measure(&self.seen(i), st, 20000.0).0;
        let caret_x = at(self.caret);
        let shift = (caret_x - r.w + 4.0).max(0.0);
        let (a, b) = self.sel();
        if a != b {
            let (xa, xb) = (at(a), at(b));
            c.fill_round(rect(r.x + xa - shift, r.cy() - st.size * 0.72, xb - xa, st.size * 1.44), 4.0, cx.accent.alpha(0.35));
        }
        c.text(&self.seen(self.text.len()), rect(r.x - shift, r.y, 20000.0, r.h), st, ink);
        if ((cx.now - self.blink_from) * 1.9) as i64 % 2 == 0 {
            c.fill_round(rect(r.x + caret_x - shift, r.cy() - st.size * 0.62, 2.0, st.size * 1.24), 1.0, cx.accent);
        }
        c.pop_clip();
    }
}

const CF_UNICODETEXT: u32 = 13;

pub fn copy(owner: HWND, s: &str) {
    unsafe {
        if OpenClipboard(Some(owner)).is_err() {
            return;
        }
        let w = crate::sys::win::wide(s);
        let _ = EmptyClipboard();
        if let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(h) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(h);
                // Ownership passes to the clipboard on success.
                if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(h.0))).is_err() {
                    let _ = GlobalFree(Some(h));
                }
            }
        }
        let _ = CloseClipboard();
    }
}

pub fn paste(owner: HWND) -> Option<String> {
    unsafe {
        OpenClipboard(Some(owner)).ok()?;
        let r = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            // Bounded by the block's real size, in case the terminator is missing.
            let s = crate::sys::win::from_wide(std::slice::from_raw_parts(p, GlobalSize(g) / 2));
            let _ = GlobalUnlock(g);
            Some(s)
        })();
        let _ = CloseClipboard();
        r
    }
}
