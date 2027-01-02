//! Qwen: the assistant that runs on this computer.

use super::input::{shortcut, SHORTCUTS};
use super::model::*;
use super::rows::*;
use crate::ai::{engine, store, voice};
use crate::apps;
use crate::logic::parts::{amount, by_id, Part, EARS, ENGINE, MINDS, TONGUES, WAKE};
use crate::logic::sounds::{self, From};
use crate::logic::symbols::Sym;
use crate::logic::tongues::{self, by_code, SPOKEN};
use crate::settings::{Assistant, Speak};
use crate::sys::pc::time::language;
use crate::ui::form::*;
use crate::ui::kit::Tone;
use std::cell::RefCell;

thread_local! {
    /// Says a few words, so that one can hear what has been chosen.
    static SAMPLE: RefCell<Option<(Assistant, voice::Voice)>> = const { RefCell::new(None) };
}

/// Let the voice for a language be heard.
fn play(a: &Assistant, core: isize, code: &str) {
    let Some(words) = SPOKEN.iter().find(|l| l.0 == code) else { return };
    // The words could also be from a language next to it, so they are not left to guessing.
    let a = Assistant { follow: false, tongue: code.into(), ..a.clone() };
    SAMPLE.with(|s| {
        let mut s = s.borrow_mut();
        if s.as_ref().is_none_or(|s| s.0 != a) {
            *s = Some((a.clone(), voice::Voice::start(core, &a)));
        }
        if let Some((_, v)) = &*s {
            v.stop();
            v.say(words.2, by_code(code));
        }
    });
}

/// How a voice is kept in the settings, and what it is called.
type Reader = (String, String);

/// The plain one, if it is there.
fn plain() -> Vec<Reader> {
    let both = [(voice::PLAIN, "Plain, female"), (voice::PLAIN_MAN, "Plain, male")];
    if store::has(&TONGUES) {
        both.map(|v| (v.0.to_string(), v.1.to_string())).into()
    } else {
        vec![]
    }
}

/// Who can read a language here. Whoever does so as long as nobody is chosen comes first.
fn readers(code: &str, windows: &(Vec<voice::Theirs>, String)) -> Vec<Reader> {
    let here = sounds::ALL.iter().any(|a| a.0 == code && voice::natural_speaks(a.2));
    let natural = sounds::VOICES.iter().filter(|v| here && v.0 == code);
    let mut all: Vec<Reader> = natural.map(|v| (format!("{}{}", voice::NATURAL, v.1), format!("{}, {}", v.2, v.3))).collect();
    let rank = |v: &voice::Theirs| tongues::rank(by_code(code)?, &v.lang, v.woman, &windows.1);
    let mut theirs: Vec<_> = windows.0.iter().filter_map(|v| Some((rank(v)?, v))).collect();
    theirs.sort_by_key(|v| v.0);
    all.extend(theirs.iter().map(|(_, v)| {
        let name = v.name.trim_start_matches("Microsoft ");
        (v.id.clone(), format!("{name}, {}, Windows", if v.woman { "female" } else { "male" }))
    }));
    all.extend(plain());
    all
}

/// The row to choose who reads a language. Whoever is chosen says something.
fn reader(a: &Assistant, name: &str, about: &str, code: &'static str, sample: &'static str, all: Vec<Reader>) -> R {
    let at = |id: &String| all.iter().position(|v| v.0 == *id);
    let now = a.voices.get(code).and_then(at).or_else(|| at(&a.voice)).unwrap_or(0);
    let names = all.iter().map(|v| v.1.clone()).collect();
    let choose = move |m: &mut Model, n: usize| {
        m.edit(|s| {
            s.assistant.voices.insert(code.into(), all[n].0.clone());
        });
        play(&m.cfg.assistant, m.core, sample);
    };
    row(name, about, popup(names, now, choose))
}

/// Who speaks: one voice for each language, or a single one for everything.
fn speakers(a: &Assistant) -> G {
    let windows = voice::voices();
    let all: Vec<_> = SPOKEN.iter().map(|l| (l, readers(l.0, &windows))).filter(|l| !l.1.is_empty()).collect();
    let at = |code: &str| all.iter().position(|l| l.0 .0 == code);
    let mine = at(&language()).or(at("en")).unwrap_or(0);
    let first = all.get(mine).map_or("en", |l| l.0 .0);
    let mut rows = vec![row(
        "Switch languages automatically",
        "Reads each answer with the voice for its language. Otherwise, a single voice reads everything.",
        toggle(a.follow, move |m, on| {
            m.edit(|s| {
                s.assistant.follow = on;
                if s.assistant.tongue.is_empty() {
                    s.assistant.tongue = first.into();
                }
            })
        }),
    )];
    if a.follow {
        let plain = plain();
        // Those that there is a choice for, with the one of this computer on top.
        let (own, other): (Vec<_>, Vec<_>) = all.into_iter().partition(|l| l.1.len() > plain.len());
        let (top, rest): (Vec<_>, Vec<_>) = own.into_iter().partition(|l| l.0 .0 == first);
        rows.extend(top.into_iter().chain(rest).map(|(l, all)| reader(a, l.1, "", l.0, l.0, all)));
        if !plain.is_empty() {
            let sample = other.iter().find(|l| l.0 .0 == "de").or(other.first()).map_or("en", |l| l.0 .0);
            rows.push(reader(a, "Other languages", "These only have a plain voice, like a robot.", "", sample, plain));
        }
    } else if let Some(i) = at(&a.tongue).or((!all.is_empty()).then_some(mine)) {
        let codes: Vec<_> = all.iter().map(|l| l.0 .0).collect();
        let names = all.iter().map(|l| l.0 .1.to_string()).collect();
        rows.push(row("Language", "", popup(names, i, move |m, n| m.edit(|s| s.assistant.tongue = codes[n].into()))));
        let (l, readers) = all.into_iter().nth(i).expect("it was found there");
        rows.push(reader(a, "Voice", "Reads everything. Words from other languages get its accent.", l.0, l.0, readers));
        rows.push(row("Listen to it", "", buttons(&[("Play Sample", Tone::Plain)], |m, _| play(&m.cfg.assistant, m.core, l.0))));
    }
    let note = match (voice::natural_speaks(From::Engine), store::has(&TONGUES)) {
        (false, _) => "Voices that sound natural, for eight languages, can be downloaded above, under Choose.",
        (_, false) => "Natural voices for seven more languages can be downloaded above, under Choose.",
        _ => "",
    };
    group("Voices", rows).note(note)
}

pub fn qwen(m: &Model) -> Vec<G> {
    let a = &m.cfg.assistant;
    let mind = engine::mind(&a.mind);
    let there = store::has(&ENGINE) && store::has(&mind.part);
    let mut out = vec![hero(
        Sym::Qwen,
        0x6a5cf0,
        "Qwen",
        "Ask about your screen, a page or a file, or have things done. It runs on this PC, and nothing leaves it.",
    )];
    if !there {
        out.push(group(
            "",
            vec![row("It has to be downloaded first", "", buttons(&[("Set Up\u{2026}", Tone::Main)], |_, _| apps::show("qwen", "choose")))],
        ));
    } else {
        let all: Vec<&'static crate::logic::parts::Mind> = MINDS.iter().filter(|m| store::has(&m.part)).collect();
        let names = all.iter().map(|m| m.part.name.to_string()).collect();
        let cur = all.iter().position(|q| q.part.id == mind.part.id).unwrap_or(0);
        out.push(group(
            "",
            vec![
                row(
                    "Model",
                    format!("{}.", mind.about),
                    popup(names, cur, move |m, n| m.edit(|s| s.assistant.mind = all[n].part.id.into())),
                ),
                row(
                    "More models, seeing, and speech",
                    "",
                    buttons(&[("Choose\u{2026}", Tone::Plain)], |_, _| apps::show("qwen", "choose")),
                ),
            ],
        ));
    }
    if there && engine::has_graphics() {
        let about = if engine::failed_graphics() {
            "Qwen has just failed on it. It tries again tomorrow, or when this is switched on."
        } else {
            "Usually much faster than the processor."
        };
        let switch = toggle(engine::good_graphics(), |m, on| {
            crate::sys::core::end_app("qwen");
            engine::use_graphics(on, false);
            m.stale = Some(crate::sys::win::now());
        });
        out.push(group("", vec![row("Use the graphics card", about, switch)]));
    }
    let keys = ["Ask Qwen", "Dictation"].iter().filter_map(|n| SHORTCUTS.iter().position(|s| s.0 == *n));
    let mut open: Vec<R> = vec![row("Show in the menu bar", "", set(m, |s| &mut s.assistant.icon))];
    open.extend(keys.map(|i| shortcut(m, i)));
    out.push(group("Calling it", open));
    // ---- By voice
    let (ears, wake) = (store::has(&EARS), store::has(&WAKE) && store::has(&EARS));
    let hey = row(
        "Listen for \u{201c}Hey Qwen\u{201d}",
        if wake {
            "A small process listens to the microphone all the time, and understands only these words."
        } else {
            "Needs speech recognition, which can be downloaded above."
        },
        set(m, |s| &mut s.assistant.wake),
    )
    .when(wake);
    out.push(group("By voice", vec![hey]).note(if ears { "What you say is turned into text on this PC, and not kept." } else { "" }));
    // ---- What it says
    let (always, asked) = (a.speak == Speak::Always, a.speak != Speak::Never);
    let mut speak = vec![
        row(
            "Always speak answers",
            "Also what you ask by typing, and what the writing tools make of a text. Escape stops it.",
            toggle(always, |m, on| m.edit(|s| s.assistant.speak = if on { Speak::Always } else { Speak::Asked })),
        ),
        row(
            "Speak when asked by voice",
            "",
            toggle(asked, |m, on| m.edit(|s| s.assistant.speak = if on { Speak::Asked } else { Speak::Never })),
        )
        .when(!always),
    ];
    if a.speak != Speak::Never {
        speak.push(row(
            "Speed",
            "",
            slider((a.pace - 0.6) / 1.2, ("Slow", "Fast"), |m, v| m.edit(|s| s.assistant.pace = ((0.6 + v * 1.2) * 20.0).round() / 20.0)),
        ));
    }
    out.push(group("Spoken answers", speak));
    if a.speak != Speak::Never {
        out.push(speakers(a));
    }
    // ---- What it takes up
    let parts: Vec<&'static Part> = std::fs::read_dir(store::folder())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| by_id(&f.file_name().to_string_lossy()))
        .filter(|p| store::has(p))
        .collect();
    if !parts.is_empty() {
        let rows = parts.into_iter().map(|p| {
            let name = if p.name == "Seeing" {
                let of = MINDS.iter().find(|m| m.eyes.id == p.id).map_or("", |m| m.part.name);
                format!("Seeing, for {of}")
            } else {
                p.name.to_string()
            };
            row(
                name,
                amount(p.size()),
                buttons(&[("Remove", Tone::Danger)], move |m, _| {
                    // It cannot go while it is in use.
                    crate::sys::core::end_app("qwen");
                    if let Err(e) = store::remove(p) {
                        crate::log!("could not remove {}: {e}", p.name);
                    }
                    m.stale = Some(crate::sys::win::now());
                }),
            )
        });
        out.push(group("On the disk", rows.collect()).note("These can be downloaded again at any time."));
    }
    out
}
