//! Pages of settings: groups of rows, each with a name, a word of explanation and something to set.
//!
//! A page is a list made afresh from whatever it is about, `M`. Each control comes with what to do when
//! it is used, so that everything about a setting stands in one place.

use crate::ctx::Ctx;
use crate::geom::*;
use crate::gfx::*;
use crate::ui::kit::*;
use crate::ui::menu::on_accent;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

pub type Act<M, T> = Box<dyn Fn(&mut M, &mut Ctx, T)>;

/// A picture at the left end of a row.
pub enum Mark {
    /// A symbol on a small tile of a colour.
    Tile(Sym, u32),
    /// A symbol by itself.
    Plain(Sym),
    Picture(ID2D1Bitmap1),
    /// A dot, such as for whether something is connected.
    Dot(Option<u32>),
}

pub enum Ctl<M> {
    Toggle(bool, Act<M, bool>),
    Slider {
        v: f32,
        ends: (&'static str, &'static str),
        /// Only this many places to stop at.
        steps: usize,
        act: Act<M, f32>,
    },
    Popup(Vec<String>, usize, Act<M, usize>),
    Segment(Vec<&'static str>, usize, Act<M, usize>),
    Buttons(Vec<(String, Tone, bool)>, Act<M, usize>),
    Info(String),
    /// Leads to another page. Says something about it beforehand.
    Go(String, Act<M, ()>),
    /// One of several, with a tick.
    Pick(bool, Act<M, ()>),
    /// A line to write in, and what to do with it once it is done.
    Field(&'static str, Act<M, String>),
    /// Something of its own, this tall.
    Own(f32, Box<dyn Fn(&mut Ui, Rect, &mut M)>),
    Nothing,
}

pub struct Row<M> {
    pub mark: Option<Mark>,
    pub name: String,
    pub note: String,
    pub ctl: Ctl<M>,
    pub able: bool,
}

pub struct Group<M> {
    pub title: String,
    /// Below it, in small.
    pub note: String,
    pub rows: Vec<Row<M>>,
    /// Without the card around it.
    pub bare: bool,
}

pub fn row<M>(name: impl Into<String>, note: impl Into<String>, ctl: Ctl<M>) -> Row<M> {
    Row { mark: None, name: name.into(), note: note.into(), ctl, able: true }
}

impl<M> Row<M> {
    pub fn mark(mut self, m: Mark) -> Self {
        self.mark = Some(m);
        self
    }
    pub fn when(mut self, able: bool) -> Self {
        self.able = able;
        self
    }
}

pub fn group<M>(title: impl Into<String>, rows: Vec<Row<M>>) -> Group<M> {
    Group { title: title.into(), note: String::new(), rows, bare: false }
}

impl<M> Group<M> {
    pub fn note(mut self, s: impl Into<String>) -> Self {
        self.note = s.into();
        self
    }
}

/// What a page opens with: what it is, and what it is for.
pub fn hero<M: 'static>(sym: Sym, color: u32, title: &'static str, text: &'static str) -> Group<M> {
    let draw = move |ui: &mut Ui, r: Rect, _: &mut M| {
        let th = ui.th;
        let b = Rect::from_center(r.cx(), r.y + 42.0, 54.0, 54.0);
        tile(ui, b, sym, color);
        ui.text(title, rect(r.x, r.y + 76.0, r.w, 24.0), Style::new(17.0).semi().center(), th.ink);
        ui.text(text, rect(r.x + 40.0, r.y + 102.0, r.w - 80.0, 34.0), Style::new(12.5).wrapped().center(), th.dim());
    };
    group("", vec![row("", "", Ctl::Own(146.0, Box::new(draw)))])
}

/// A symbol on a small tile.
pub fn tile(ui: &Ui, b: Rect, sym: Sym, color: u32) {
    let c = hex(color);
    let rad = b.w * 0.27;
    ui.c.fill_round(b, rad, c);
    ui.c.fade_down(Rect { h: b.h * 0.5, ..b }.inset(rad * 0.6, 0.0), Color::WHITE.alpha(0.10), Color::WHITE.alpha(0.0));
    ui.c.symbol(sym, b.inset(b.w * 0.18, b.h * 0.18), Color::WHITE);
}

const LABEL: Style = Style::new(13.0).medium();
const NOTE: Style = Style::new(11.5).wrapped();

fn control_width<M>(ui: &Ui, c: &Ctl<M>) -> f32 {
    match c {
        Ctl::Toggle(..) => 42.0,
        Ctl::Slider { .. } => 210.0,
        Ctl::Segment(n, ..) => {
            n.iter().map(|s| ui.width(s, Style::new(12.5).medium())).fold(44.0, f32::max).ceil() * n.len() as f32 + 22.0 * n.len() as f32
        }
        Ctl::Popup(names, cur, _) => {
            (ui.width(names.get(*cur).map_or("", |s| s), Style::new(12.5).medium()) + 44.0).clamp(110.0, 260.0).ceil()
        }
        Ctl::Buttons(v, _) => v.iter().map(|b| ui.button_width(&b.0) + 8.0).sum::<f32>() - 8.0,
        Ctl::Info(s) => ui.width(s, Style::new(13.0).tabular()).min(330.0).ceil() + 2.0,
        Ctl::Go(s, _) => ui.width(s, Style::new(13.0)).min(220.0).ceil() + 18.0,
        Ctl::Pick(..) => 18.0,
        Ctl::Field(..) => 220.0,
        Ctl::Own(..) | Ctl::Nothing => 0.0,
    }
}

/// Draw a page within `view`, and carry out whatever was done to it.
pub fn page<M>(ui: &mut Ui, m: &mut M, view: Rect, roll: Id, groups: Vec<Group<M>>) {
    let th = ui.th;
    let hair = 1.0 / ui.c.scale();
    let off = ui.roll(roll, view);
    let (x, w) = (view.x + 20.0, view.w - 40.0);
    let mut y = view.y + 4.0 - off;
    for (gi, g) in groups.into_iter().enumerate() {
        if g.rows.is_empty() {
            continue;
        }
        if !g.title.is_empty() {
            ui.text(&g.title, rect(x + 12.0, y, w - 24.0, 24.0), Style::new(12.5).semi(), th.ink.alpha(0.78));
            y += 27.0;
        }
        let hs: Vec<f32> = g.rows.iter().map(|r| row_height(ui, r, w)).collect();
        let card = rect(x, y, w, hs.iter().sum());
        if !g.bare && !g.rows.is_empty() {
            ui.c.fill_round(card, 14.0, th.card);
            ui.c.stroke_round(card, 14.0, hair, th.ink.alpha(0.07));
        }
        for (ri, (r, h)) in g.rows.into_iter().zip(hs).enumerate() {
            let q = rect(x, y, w, h);
            if ri > 0 && !g.bare {
                let from = if r.mark.is_some() { 52.0 } else { 16.0 };
                ui.c.fill(rect(x + from, y, w - from - 16.0, 1.0).snap(ui.c.scale()), th.ink.alpha(0.07));
            }
            // Rows far out of sight are only measured.
            if q.bottom() > view.y - 40.0 && q.y < view.bottom() + 40.0 {
                draw_row(ui, m, q, r, nth("row", gi * 1000 + ri), ri == 0);
            }
            y += h;
        }
        if !g.note.is_empty() {
            let h = ui.c.measure(&g.note, NOTE, w - 24.0).1;
            ui.text(&g.note, rect(x + 12.0, y + 7.0, w - 24.0, h), NOTE, th.dim());
            y += h + 9.0;
        }
        y += 20.0;
    }
    ui.end_roll(roll, y + off - view.y + 4.0);
}

fn row_height<M>(ui: &Ui, r: &Row<M>, w: f32) -> f32 {
    match &r.ctl {
        Ctl::Own(h, _) => *h,
        c if !r.note.is_empty() => {
            let lead = if r.mark.is_some() { 52.0 } else { 16.0 };
            let nw = (w - lead - control_width(ui, c) - 30.0).max(60.0);
            (ui.c.measure(&r.note, NOTE, nw).1.max(15.0) + 37.0).max(52.0)
        }
        Ctl::Slider { ends, .. } if !ends.0.is_empty() => 52.0,
        _ => 43.0,
    }
}

fn draw_row<M>(ui: &mut Ui, m: &mut M, r: Rect, row: Row<M>, id: Id, first: bool) {
    let th = ui.th;
    let Row { mark, name, note, ctl, able } = row;
    let ink = if able { th.ink } else { th.ink.alpha(0.38) };
    let right = r.right() - 16.0;
    let cw = control_width(ui, &ctl);
    // The whole of a row that leads somewhere can be clicked.
    let whole = matches!(ctl, Ctl::Go(..) | Ctl::Pick(..)) && able;
    let t = if whole { ui.touch(id, r, &name) } else { Touch::default() };
    if whole && t.hover {
        ui.c.fill_round(r.inset(5.0, if first { 5.0 } else { 3.0 }), 9.0, th.ink.alpha(if t.down { 0.09 } else { 0.05 }));
    }
    let mut x = r.x + 16.0;
    if let Some(k) = mark {
        let b = Rect::from_center(r.x + 29.0, r.cy(), 26.0, 26.0);
        match k {
            Mark::Tile(s, c) => tile(ui, b, s, c),
            Mark::Plain(s) => ui.c.symbol(s, b.inset(3.0, 3.0), th.accent),
            Mark::Picture(p) => ui.c.bitmap_round(&p, b.inset(-2.0, -2.0), 7.0, if able { 1.0 } else { 0.5 }),
            Mark::Dot(c) => ui.c.circle(b.cx(), b.cy(), 4.5, c.map_or(th.ink.alpha(0.22), hex)),
        }
        x = r.x + 52.0;
    }
    if !name.is_empty() {
        let tw = (right - cw - x - 14.0).max(40.0);
        if note.is_empty() {
            ui.text(&name, rect(x, r.y, tw, r.h), LABEL, ink);
        } else {
            ui.text(&name, rect(x, r.y + 8.0, tw, 19.0), LABEL, ink);
            ui.text(&note, rect(x, r.y + 27.0, tw, r.h - 32.0), NOTE, th.dim());
        }
    }
    match ctl {
        Ctl::Toggle(on, act) => {
            let q = rect(right - 42.0, r.cy() - 12.0, 42.0, 24.0);
            if !able {
                ui.c.fill_round(q, 12.0, if on { th.accent.alpha(0.4) } else { th.ink.alpha(0.10) });
                ui.c.fill_round(rect(if on { q.right() - 26.0 } else { q.x + 2.0 }, q.y + 2.0, 24.0, 20.0), 10.0, Color::WHITE.alpha(0.8));
            } else if ui.toggle(id, q, &name, on) {
                act(m, ui.cx, !on);
                ui.again();
            }
        }
        Ctl::Slider { v, ends, steps, act } => {
            let up = if ends.0.is_empty() { 0.0 } else { 6.0 };
            let q = rect(right - 210.0, r.cy() - 12.0 - up, 210.0, 24.0);
            let at = |v: f32| if steps > 1 { (v * (steps - 1) as f32).round() / (steps - 1) as f32 } else { v };
            if steps > 1 && steps < 24 {
                for i in 0..steps {
                    let px = q.x + 10.0 + (q.w - 20.0) * i as f32 / (steps - 1) as f32;
                    ui.c.fill(rect(px - 0.5, q.cy() + 4.0, 1.0, 5.0), th.ink.alpha(0.22));
                }
            }
            if let Some(n) = ui.slider(id, q, &name, v).map(at).filter(|n| *n != at(v)) {
                act(m, ui.cx, n);
                ui.again();
            }
            let st = Style::new(10.0);
            ui.text(ends.0, rect(q.x + 10.0, q.bottom() - 2.0, 100.0, 13.0), st, th.ink.alpha(0.5));
            ui.text(ends.1, rect(q.right() - 110.0, q.bottom() - 2.0, 100.0, 13.0), st.right(), th.ink.alpha(0.5));
        }
        Ctl::Popup(names, cur, act) => {
            let q = rect(right - cw, r.cy() - 13.5, cw, 27.0);
            if let Some(i) = ui.popup(id, q, &name, &names, cur).filter(|i| *i != cur) {
                act(m, ui.cx, i);
                ui.again();
            }
        }
        Ctl::Segment(names, cur, act) => {
            if let Some(i) = ui.segment(id, rect(right - cw, r.cy() - 13.5, cw, 27.0), &names, cur) {
                act(m, ui.cx, i);
                ui.again();
            }
        }
        Ctl::Buttons(v, act) => {
            let mut bx = right - cw;
            for (i, (label, tone, can)) in v.iter().enumerate() {
                let bw = ui.button_width(label);
                if ui.button_as(id ^ ((i as u64 + 1) << 40), rect(bx, r.cy() - 13.5, bw, 27.0), label, *tone, *can && able) {
                    act(m, ui.cx, i);
                    ui.again();
                }
                bx += bw + 8.0;
            }
        }
        Ctl::Info(s) => ui.text(&s, rect(right - cw - 2.0, r.y, cw + 2.0, r.h), Style::new(13.0).right().tabular(), th.dim()),
        Ctl::Go(s, act) => {
            ui.text(&s, rect(right - cw, r.y, cw - 18.0, r.h), Style::new(13.0).right(), th.dim());
            ui.c.symbol_w(Sym::Right, rect(right - 11.0, r.cy() - 6.0, 12.0, 12.0), th.ink.alpha(0.35), 1.5);
            if t.clicked {
                act(m, ui.cx, ());
                ui.again();
            }
        }
        Ctl::Pick(on, act) => {
            if on {
                ui.c.symbol_w(Sym::Check, rect(right - 15.0, r.cy() - 7.5, 15.0, 15.0), th.accent, 1.3);
            }
            if t.clicked && !on {
                act(m, ui.cx, ());
                ui.again();
            }
        }
        Ctl::Field(hint, act) => {
            let e = ui.boxed(id, rect(right - 220.0, r.cy() - 13.5, 220.0, 27.0), &name, hint);
            if e.entered {
                let s = ui.st.text(id).to_string();
                act(m, ui.cx, s);
                ui.again();
            }
        }
        Ctl::Own(_, draw) => draw(ui, r, m),
        Ctl::Nothing => {}
    }
}

/// A word on a small capsule, such as for a state.
pub fn badge(ui: &Ui, right: f32, cy: f32, s: &str, color: Color) -> f32 {
    let st = Style::new(11.0).semi();
    let w = ui.width(s, st) + 14.0;
    ui.c.fill_round(rect(right - w, cy - 9.0, w, 18.0), 9.0, color);
    ui.text(s, rect(right - w, cy - 9.0, w, 18.0), st.center(), on_accent(color));
    w
}
