//! The Calculator, in place of the one that comes with Windows.

use super::*;
use crate::geom::*;
use crate::gfx::*;
use crate::logic::pocket::{show, Do, Key, Mem, Op, Pocket};
use crate::ui::field::{copy, paste};
use crate::ui::kit::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

pub struct Calculator {
    p: Pocket,
    full: bool,
    /// The second set of functions.
    second: bool,
    past: bool,
    /// The key that was last pressed on the keyboard, to light it up, and when.
    lit: Option<(Key, f64)>,
    resize: bool,
}

const B: f32 = 54.0;
const GAP: f32 = 8.0;
const EDGE: f32 = 16.0;
const TOP: f32 = 156.0;

const COPY: u32 = 1;
const PASTE: u32 = 2;
const BASIC: u32 = 3;
const FULL: u32 = 4;
const PAST: u32 = 5;
const CLEAR_PAST: u32 = 6;
const RAD: u32 = 7;

impl Calculator {
    pub fn new(cx: &Ctx) -> Calculator {
        let p = Pocket::new((cx.now * 1e6) as u64 ^ (std::process::id() as u64) << 20);
        Calculator { p, full: false, second: false, past: false, lit: None, resize: false }
    }

    fn size(&self) -> (f32, f32) {
        let cols = if self.full { 10.0 } else { 4.0 };
        let w = EDGE * 2.0 + cols * B + (cols - 1.0) * GAP + if self.past { 210.0 } else { 0.0 };
        (w, TOP + 5.0 * B + 4.0 * GAP + EDGE)
    }

    fn press(&mut self, k: Key) {
        self.p.press(k);
    }

    fn more(&self) -> [[(&'static str, Key); 6]; 5] {
        let p = |a: (&'static str, Key), b: (&'static str, Key)| if self.second { b } else { a };
        [
            [
                ("(", Key::Open),
                (")", Key::Close),
                ("mc", Key::Store(Mem::Clear)),
                ("m+", Key::Store(Mem::Add)),
                ("m−", Key::Store(Mem::Sub)),
                ("mr", Key::Store(Mem::Recall)),
            ],
            [
                ("2nd", Key::Back),
                ("x^2", Key::Do(Do::Square)),
                ("x^3", Key::Do(Do::Cube)),
                ("x^y", Key::Op(Op::Pow)),
                ("e^x", Key::Do(Do::ExpE)),
                ("10^x", Key::Do(Do::Exp10)),
            ],
            [
                ("1/x", Key::Do(Do::Inverse)),
                ("²√x", Key::Do(Do::Sqrt)),
                ("³√x", Key::Do(Do::Cbrt)),
                ("y√x", Key::Op(Op::Root)),
                ("ln", Key::Do(Do::Ln)),
                ("log", Key::Do(Do::Log)),
            ],
            [
                ("x!", Key::Do(Do::Factorial)),
                p(("sin", Key::Do(Do::Sin)), ("sin^−1", Key::Do(Do::Asin))),
                p(("cos", Key::Do(Do::Cos)), ("cos^−1", Key::Do(Do::Acos))),
                p(("tan", Key::Do(Do::Tan)), ("tan^−1", Key::Do(Do::Atan))),
                ("e", Key::E),
                ("EE", Key::Exp),
            ],
            [
                (if self.p.radians { "Deg" } else { "Rad" }, Key::Back),
                ("sinh", Key::Do(Do::Sinh)),
                ("cosh", Key::Do(Do::Cosh)),
                ("tanh", Key::Do(Do::Tanh)),
                ("π", Key::Pi),
                ("Rand", Key::Random),
            ],
        ]
    }
}

const PAD: [[(&str, Key); 4]; 5] = [
    [("AC", Key::Clear), ("±", Key::Sign), ("%", Key::Percent), ("÷", Key::Op(Op::Div))],
    [("7", Key::Digit(7)), ("8", Key::Digit(8)), ("9", Key::Digit(9)), ("×", Key::Op(Op::Mul))],
    [("4", Key::Digit(4)), ("5", Key::Digit(5)), ("6", Key::Digit(6)), ("−", Key::Op(Op::Sub))],
    [("1", Key::Digit(1)), ("2", Key::Digit(2)), ("3", Key::Digit(3)), ("+", Key::Op(Op::Add))],
    [("0", Key::Digit(0)), (".", Key::Dot), ("back", Key::Back), ("=", Key::Equals)],
];

impl App for Calculator {
    fn spec(&self) -> Spec {
        let (w, h) = self.size();
        Spec { bar: TOP, dense: 0.72, ..Spec::glass(w, h).fixed() }
    }

    fn title(&self) -> String {
        "Calculator".into()
    }

    fn view(&mut self, ui: &mut Ui) {
        let th = ui.th;
        let (w, _) = self.size();
        let ink = th.side;
        let side = if self.past { 210.0 } else { 0.0 };
        // What it shows: the sum in small, and the number as large as it fits.
        let room = rect(EDGE + 4.0, 48.0, w - side - EDGE * 2.0 - 8.0, TOP - 62.0);
        let tape = self.p.tape();
        let st = Style::new(15.0).right().tabular();
        let tw = ui.width(&tape, st);
        ui.push_clip(room.inset(-2.0, -4.0));
        ui.text(&tape, rect(room.x - (tw - room.w).max(0.0), room.y, room.w.max(tw), 22.0), st, ink.alpha(0.55));
        ui.pop_clip();
        let shown = self.p.shown();
        let mut size = 54.0;
        while size > 20.0 && ui.width(&shown, Style::new(size).tabular()) > room.w {
            size -= 2.0;
        }
        ui.text(&shown, rect(room.x, room.bottom() - 62.0, room.w, 62.0), Style::new(size).right().tabular(), ink);
        if self.full {
            let note = match (self.p.radians, self.p.remembers()) {
                (r, true) => format!("{}   M", if r { "Rad" } else { "Deg" }),
                (true, _) => "Rad".into(),
                _ => "Deg".into(),
            };
            ui.text(&note, rect(room.x, room.y, 90.0, 22.0), Style::new(12.0).medium(), ink.alpha(0.5));
        }
        // Tools beside the round buttons.
        let t = rect(w - side - EDGE - 62.0, 11.0, 28.0, 28.0);
        if ui.tool(t, Sym::Clock, "History", self.past, true).clicked {
            (self.past, self.resize) = (!self.past, true);
        }
        if ui.tool(t.offset(32.0, 0.0), Sym::Calculator, "Scientific", self.full, true).clicked {
            (self.full, self.resize) = (!self.full, true);
        }

        let glow = |lit: &Option<(Key, f64)>, k: Key, now: f64| lit.is_some_and(|l| l.0 == k && now - l.1 < 0.14);
        let mut go = None;
        let x0 = if self.full { EDGE + 6.0 * (B + GAP) } else { EDGE };
        for (r, row) in PAD.iter().enumerate() {
            for (c, (name, key)) in row.iter().enumerate() {
                let b = rect(x0 + c as f32 * (B + GAP), TOP + r as f32 * (B + GAP), B, B);
                let t = ui.touch(nth("pad", r * 4 + c), b, name);
                let down = t.down && t.hover || glow(&self.lit, *key, ui.cx.now);
                let waits = matches!(key, Key::Op(o) if self.p.waiting() == Some(*o));
                let (bg, fg) = match (r, c) {
                    (_, 3) if waits => (Color::WHITE, hex(0xff9500)),
                    (_, 3) => (hex(0xff9500), Color::WHITE),
                    (0, _) => (ink.alpha(if th.dark { 0.34 } else { 0.24 }), ink),
                    _ => (ink.alpha(if th.dark { 0.17 } else { 0.11 }), ink),
                };
                let bg = if down {
                    bg.mix(if th.dark || c == 3 { Color::WHITE } else { Color::BLACK }, 0.28)
                } else if t.hover {
                    Color { a: (bg.a + 0.05).min(1.0), ..bg }
                } else {
                    bg
                };
                ui.c.circle(b.cx(), b.cy(), B * 0.5, bg);
                match *name {
                    "back" => ui.c.symbol(Sym::Left, Rect::from_center(b.cx(), b.cy(), 20.0, 20.0), fg),
                    "AC" => {
                        let n = if self.p.clears_entry() { "C" } else { "AC" };
                        ui.text(n, b, Style::new(20.0).medium().center(), fg);
                    }
                    n => ui.text(
                        n,
                        b.offset(0.0, if c == 3 { -1.5 } else { 0.0 }),
                        Style::new(if c == 3 { 29.0 } else { 24.0 }).medium().center(),
                        fg,
                    ),
                }
                if t.clicked {
                    go = Some(*key);
                }
            }
        }
        if self.full {
            for (r, row) in self.more().into_iter().enumerate() {
                for (c, (name, key)) in row.into_iter().enumerate() {
                    let b = rect(EDGE + c as f32 * (B + GAP), TOP + r as f32 * (B + GAP), B, B);
                    let t = ui.touch(nth("more", r * 6 + c), b, name);
                    let on = (r, c) == (1, 0) && self.second || matches!(key, Key::Op(o) if self.p.waiting() == Some(o));
                    let a = if on {
                        0.42
                    } else if t.down {
                        0.30
                    } else if t.hover {
                        0.17
                    } else {
                        0.10
                    };
                    ui.c.circle(b.cx(), b.cy(), B * 0.5, ink.alpha(a));
                    formula(ui, name, b, ink);
                    if t.clicked {
                        match (r, c) {
                            (1, 0) => self.second = !self.second,
                            (4, 0) => self.p.radians = !self.p.radians,
                            _ => go = Some(key),
                        }
                    }
                }
            }
        }
        if let Some(k) = go {
            self.press(k);
        }
        if self.past {
            self.draw_past(ui, rect(w - side, 0.0, side, ui.h));
        }
        if self.lit.is_some_and(|l| ui.cx.now - l.1 >= 0.14) {
            self.lit = None;
        }
    }

    fn menus(&self) -> Menus {
        vec![
            ("&File", vec![line("&Close\tCtrl+W", 99)]),
            ("&Edit", vec![line("&Copy\tCtrl+C", COPY), line("&Paste\tCtrl+V", PASTE)]),
            (
                "&View",
                vec![
                    line("&Basic\tCtrl+1", BASIC).ticked(!self.full),
                    line("&Scientific\tCtrl+2", FULL).ticked(self.full),
                    gap(),
                    line("Use &Radians", RAD).ticked(self.p.radians),
                    gap(),
                    line("Show &History\tCtrl+H", PAST).ticked(self.past),
                    line("Clear H&istory", CLEAR_PAST).when(!self.p.past.is_empty()),
                ],
            ),
        ]
    }

    fn command(&mut self, cx: &mut Ctx, st: &mut State, n: u32) {
        match n {
            COPY => copy(hw(st.hwnd), &self.p.shown().replace(',', "").replace('−', "-")),
            PASTE => {
                let text = paste(hw(st.hwnd)).unwrap_or_default();
                let plain: String = text.trim().chars().filter(|c| !matches!(c, ',' | ' ' | '\u{a0}')).collect();
                match plain.replace('−', "-").parse::<f64>() {
                    Ok(v) if v.is_finite() => self.p.set(v),
                    _ => {
                        if let Some(a) = crate::logic::calc::evaluate(&text) {
                            self.p.set(a.value);
                        }
                    }
                }
            }
            BASIC | FULL => (self.full, self.resize) = (n == FULL, true),
            PAST => (self.past, self.resize) = (!self.past, true),
            CLEAR_PAST => self.p.past.clear(),
            RAD => self.p.radians = !self.p.radians,
            99 => cx.cmd(Cmd::Shut),
            _ => {}
        }
    }

    fn key(&mut self, cx: &mut Ctx, _: &mut State, vk: u32) -> bool {
        if key_down(VK_CONTROL) {
            return false;
        }
        let k = match VIRTUAL_KEY(vk as u16) {
            VK_RETURN => Key::Equals,
            VK_ESCAPE | VK_DELETE => Key::Clear,
            VK_BACK => Key::Back,
            VK_F9 => Key::Sign,
            _ => return false,
        };
        self.press(k);
        self.lit = Some((k, cx.now));
        true
    }

    fn typed(&mut self, cx: &mut Ctx, _: &mut State, c: char) -> bool {
        let k = match c {
            '0'..='9' => Key::Digit(c as u8 - b'0'),
            '.' | ',' => Key::Dot,
            '+' => Key::Op(Op::Add),
            '-' | '−' => Key::Op(Op::Sub),
            '*' | '×' | 'x' => Key::Op(Op::Mul),
            '/' | '÷' | ':' => Key::Op(Op::Div),
            '^' => Key::Op(Op::Pow),
            '=' => Key::Equals,
            '%' => Key::Percent,
            '(' => Key::Open,
            ')' => Key::Close,
            '!' => Key::Do(Do::Factorial),
            'c' => Key::Clear,
            _ => return false,
        };
        self.press(k);
        self.lit = Some((k, cx.now));
        true
    }

    fn again(&self) -> Option<f64> {
        self.lit.map(|_| 0.15)
    }

    fn resized(&mut self) -> Option<(f32, f32)> {
        std::mem::take(&mut self.resize).then(|| self.size())
    }
}

impl Calculator {
    fn draw_past(&mut self, ui: &mut Ui, r: Rect) {
        let th = ui.th;
        let ink = th.side;
        ui.c.fill(rect(r.x, 14.0, 1.0, r.h - 28.0), ink.alpha(0.12));
        ui.text("History", rect(r.x + 16.0, 12.0, 100.0, 26.0), Style::new(13.0).semi(), ink);
        let view = rect(r.x + 6.0, 46.0, r.w - 12.0, r.h - 60.0);
        let off = ui.roll(tag("past"), view);
        let mut y = view.y - off;
        let mut use_it = None;
        if self.p.past.is_empty() {
            ui.text("Nothing yet", rect(view.x, view.y + 40.0, view.w, 20.0), Style::new(12.5).center(), ink.alpha(0.4));
        }
        for (i, (sum, v)) in self.p.past.iter().enumerate().rev() {
            let q = rect(view.x, y, view.w, 48.0);
            let t = ui.touch(nth("past", i), q, "");
            if t.hover {
                ui.c.fill_round(q, 10.0, ink.alpha(0.08));
            }
            ui.text(sum, rect(q.x + 10.0, q.y + 5.0, q.w - 22.0, 17.0), Style::new(11.5).right(), ink.alpha(0.55));
            ui.text(&show(*v), rect(q.x + 10.0, q.y + 21.0, q.w - 22.0, 22.0), Style::new(16.0).medium().right().tabular(), ink);
            if t.clicked {
                use_it = Some(*v);
            }
            y += 50.0;
        }
        ui.end_roll(tag("past"), y + off - view.y);
        if let Some(v) = use_it {
            self.p.set(v);
        }
    }
}

/// A label with something raised after ^, or under a root.
fn formula(ui: &Ui, s: &str, r: Rect, ink: Color) {
    let (big, small) = (Style::new(15.5).medium(), Style::new(10.0).medium());
    if let Some((base, up)) = s.split_once('^') {
        let (w, u) = (ui.width(base, big), ui.width(up, small));
        let x = r.cx() - (w + u) * 0.5;
        ui.text(base, rect(x, r.y, w + 2.0, r.h), big, ink);
        ui.text(up, rect(x + w + 0.5, r.y - 6.0, u + 2.0, r.h), small, ink);
    } else if let Some((n, x)) = s.split_once('√') {
        let n = match n {
            "²" => "",
            "³" => "3",
            n => n,
        };
        ui.c.symbol(Sym::Root, Rect::from_center(r.cx() - 5.0, r.cy(), 20.0, 20.0), ink);
        ui.text(n, rect(r.cx() - 18.0, r.cy() - 13.0, 10.0, 12.0), small, ink);
        ui.text(x, rect(r.cx() + 3.0, r.y + 1.0, 14.0, r.h), big, ink);
    } else {
        ui.text(s, r, big.center(), ink);
    }
}
