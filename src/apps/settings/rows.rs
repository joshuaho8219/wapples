//! Short ways to write down the rows of a page.

use super::model::*;
use crate::geom::*;
use crate::gfx::*;
use crate::settings::Settings;
use crate::ui::form::*;
use crate::ui::kit::*;

pub type G = Group<Model>;
pub type R = Row<Model>;
pub type C = Ctl<Model>;

pub fn toggle(on: bool, f: impl Fn(&mut Model, bool) + 'static) -> C {
    Ctl::Toggle(on, Box::new(move |m, _, v| f(m, v)))
}

/// Switches one of our own settings.
pub fn set(m: &Model, get: fn(&mut Settings) -> &mut bool) -> C {
    let on = *get(&mut m.cfg.clone());
    toggle(on, move |m, v| m.edit(|s| *get(s) = v))
}

pub fn slider(v: f32, ends: (&'static str, &'static str), f: impl Fn(&mut Model, f32) + 'static) -> C {
    Ctl::Slider { v, ends, steps: 0, act: Box::new(move |m, _, v| f(m, v)) }
}

/// One that stops at each of `n` places, and tells which.
pub fn steps(cur: u32, n: u32, ends: (&'static str, &'static str), f: impl Fn(&mut Model, u32) + 'static) -> C {
    let last = (n - 1) as f32;
    Ctl::Slider { v: cur as f32 / last, ends, steps: n as usize, act: Box::new(move |m, _, v| f(m, (v * last).round() as u32)) }
}

pub fn popup(names: Vec<String>, cur: usize, f: impl Fn(&mut Model, usize) + 'static) -> C {
    Ctl::Popup(names, cur, Box::new(move |m, _, i| f(m, i)))
}

pub fn segment(names: &[&'static str], cur: usize, f: impl Fn(&mut Model, usize) + 'static) -> C {
    Ctl::Segment(names.to_vec(), cur, Box::new(move |m, _, i| f(m, i)))
}

pub fn button(label: &str, f: impl Fn(&mut Model) + 'static) -> C {
    Ctl::Buttons(vec![(label.into(), Tone::Plain, true)], Box::new(move |m, _, _| f(m)))
}

pub fn buttons(labels: &[(&str, Tone)], f: impl Fn(&mut Model, usize) + 'static) -> C {
    Ctl::Buttons(labels.iter().map(|l| (l.0.to_string(), l.1, true)).collect(), Box::new(move |m, _, i| f(m, i)))
}

pub fn info(s: impl Into<String>) -> C {
    Ctl::Info(s.into())
}

pub fn go(note: impl Into<String>, page: &'static str) -> C {
    Ctl::Go(note.into(), Box::new(move |m, _, _| m.go(page)))
}

/// Leads to one of Windows' own pages.
pub fn windows(note: impl Into<String>, link: &'static str) -> C {
    Ctl::Go(note.into(), Box::new(move |m, _, _| m.windows(link)))
}

pub fn own(h: f32, f: impl Fn(&mut Ui, Rect, &mut Model) + 'static) -> C {
    Ctl::Own(h, Box::new(f))
}

/// Shown until something is known.
pub fn waiting() -> Vec<G> {
    note_page("One moment…")
}

pub fn note_page(s: &'static str) -> Vec<G> {
    let draw = move |ui: &mut Ui, r: Rect, _: &mut Model| ui.text(s, r, Style::new(13.0).center().wrapped(), ui.th.dim());
    let mut g = group("", vec![row("", "", own(90.0, draw))]);
    g.bare = true;
    vec![g]
}

/// Times to choose from, in seconds, with the present one among them. 0 is never.
pub fn times(cur: u32, all: &[u32], f: impl Fn(&mut Model, u32) + 'static) -> C {
    let mut v = all.to_vec();
    if !v.contains(&cur) {
        v.push(cur);
    }
    v.sort_by_key(|t| if *t == 0 { u32::MAX } else { *t });
    let at = v.iter().position(|t| *t == cur).unwrap_or(0);
    let names = v.iter().map(|t| length(*t)).collect();
    popup(names, at, move |m, i| f(m, v[i]))
}

pub fn length(secs: u32) -> String {
    let (n, unit) = match secs {
        0 => return "Never".into(),
        s if s < 60 => (s, "second"),
        s if s < 3600 => (s.div_ceil(60), "minute"),
        s if s % 3600 == 0 => (s / 3600, "hour"),
        s => return format!("{} h {} min", s / 3600, s % 3600 / 60),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

/// How full something is, as a bar with a name for each part of it.
pub fn bar(ui: &Ui, r: Rect, parts: &[(f32, Color)]) {
    let th = ui.th;
    ui.c.fill_round(r, 6.0, th.ink.alpha(0.08));
    let mut x = r.x;
    for (i, (share, c)) in parts.iter().enumerate() {
        let w = (r.w * share).max(if *share > 0.0 { 1.5 } else { 0.0 }).min(r.right() - x);
        if w <= 0.0 {
            continue;
        }
        let q = rect(x, r.y, w, r.h);
        if i == 0 {
            // Round where the bar is round, and straight where the next part begins.
            ui.c.fill_round(rect(x, r.y, w.max(12.0), r.h), 6.0, *c);
            if w > 12.0 {
                ui.c.fill(rect(x + w - 6.0, r.y, 6.0, r.h), *c);
            }
        } else {
            ui.c.fill(q, *c);
        }
        ui.c.fill(rect(q.right() - 1.0, r.y, 1.0, r.h), th.card);
        x += w;
    }
}

pub fn size(bytes: u64) -> String {
    crate::logic::text::human_size(bytes)
}
