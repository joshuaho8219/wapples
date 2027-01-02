//! Qwen: the assistant that runs on this computer.

use super::input::{shortcut, SHORTCUTS};
use super::model::*;
use super::rows::*;
use crate::ai::{engine, store, voice};
use crate::apps;
use crate::logic::parts::{amount, by_id, Part, EARS, ENGINE, MINDS, TONGUES, VOICE, WAKE};
use crate::logic::symbols::Sym;
use crate::settings::Speak;
use crate::ui::form::*;
use crate::ui::kit::Tone;

pub fn qwen(m: &Model) -> Vec<G> {
    let a = &m.cfg.assistant;
    let mind = engine::mind(&a.mind);
    let there = store::has(&ENGINE) && store::has(&mind.part);
    let mut out = vec![hero(
        Sym::Spark,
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
        let mut all: Vec<(String, String)> = vec![(String::new(), "As in Windows".into())];
        if store::has(&VOICE) {
            all.push(("natural".into(), "Natural".into()));
        }
        all.extend(voice::voices().into_iter().map(|(id, name, lang)| (id, format!("{}, {lang}", name.trim_start_matches("Microsoft ")))));
        let cur = all.iter().position(|v| v.0 == a.voice).unwrap_or(0);
        let names = all.iter().map(|v| v.1.clone()).collect();
        let about = match (a.voice == "natural" && cur > 0, store::has(&TONGUES)) {
            (false, _) => "For other languages, it takes a voice that Windows has for them.",
            (_, true) => {
                "English, Spanish, French, Italian, Portuguese, Hindi, Chinese and Japanese. Windows\u{2019} voices speak the others."
            }
            _ => "For now, only English. More languages for it can be downloaded above, under Choose.",
        };
        speak.push(row("Voice", about, popup(names, cur, move |m, n| m.edit(|s| s.assistant.voice = all[n].0.clone()))));
        speak.push(row(
            "Speed",
            "",
            slider((a.pace - 0.6) / 1.2, ("Slow", "Fast"), |m, v| m.edit(|s| s.assistant.pace = ((0.6 + v * 1.2) * 20.0).round() / 20.0)),
        ));
    }
    out.push(group("Spoken answers", speak));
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
