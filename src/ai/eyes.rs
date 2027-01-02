//! Lets the assistant look at the screen when the user asks for that, and only then. The picture goes to the model
//! on this computer, and is forgotten after that.

use crate::geom::IRect;
use crate::gfx::photo;
use crate::logic::article;
use crate::sys::win::*;
use crate::sys::{ocr, shoot};
use windows::Win32::UI::WindowsAndMessaging::*;

/// What was seen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// A JPEG picture, as text.
    pub picture: String,
    /// What is known about it otherwise: which windows there are, and the words on it.
    pub about: String,
}

/// How wide a picture of a file is for the model. More takes it longer, and does not help it much: it is told the
/// words.
const WIDE: u32 = 1120;
/// How much of the words it is told.
const WORDS: usize = 3500;

/// Look at a window, or at the whole display it is on, without the assistant's own.
pub fn look(front: isize, whole: bool, own: isize, wide: u32) -> Option<Seen> {
    let w = hw(front);
    let there = front != 0 && unsafe { IsWindow(Some(w)).as_bool() && !IsIconic(w).as_bool() };
    let all = monitors();
    let m = there.then(|| unsafe {
        use windows::Win32::Graphics::Gdi::*;
        monitor_info(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST))
    });
    let m = m.flatten().or_else(|| all.iter().find(|m| m.primary).cloned())?;
    let r: IRect = if there && !whole { frame_rect(w).intersect(&m.rect) } else { m.rect };
    let take = || shoot::screen(r, false);
    let px = without(hw(own), &[], take).unwrap_or_else(take)?;
    let words = ocr::read(&px).unwrap_or_default();
    let mut words = article::lines(words.iter().map(|w| (w.text.as_str(), w.line)));
    if words.len() > WORDS {
        let end = (0..=WORDS).rev().find(|i| words.is_char_boundary(*i)).unwrap_or(0);
        words.truncate(end);
    }
    let mut about = vec![];
    if there {
        about.push(format!("The window in front is \"{}\".", window_text(w)));
    }
    if whole {
        let others: Vec<String> = shoot::windows()
            .into_iter()
            .filter(|s| s.h != front && s.h != own && !s.title.is_empty() && s.r.intersects(&r))
            .map(|s| s.title)
            .take(6)
            .collect();
        if !others.is_empty() {
            about.push(format!("Behind it: {}.", others.join("; ")));
        }
    }
    if !words.trim().is_empty() {
        about.push(format!("The words in the picture:\n{words}"));
    }
    Some(Seen { picture: encode(&px, wide)?, about: about.join("\n") })
}

/// A picture that the user has given to the assistant.
pub fn file(path: &str) -> Option<Seen> {
    let p = photo::load(std::path::Path::new(path), 1600).ok()?;
    let px = p.frames.into_iter().next()?.0;
    let words = ocr::read(&px).unwrap_or_default();
    let words = article::lines(words.iter().map(|w| (w.text.as_str(), w.line)));
    let words: String = words.chars().take(WORDS).collect();
    let name = crate::logic::files::file_name(path);
    let about = if words.trim().is_empty() {
        format!("The file is called {name}.")
    } else {
        format!("The file is called {name}. The words in it:\n{words}")
    };
    Some(Seen { picture: encode(&px, WIDE)?, about })
}

fn encode(px: &crate::logic::pixels::Pixels, wide: u32) -> Option<String> {
    let small = if px.w > wide { px.resized(wide, (px.h as f32 * wide as f32 / px.w as f32).round().max(1.0) as u32) } else { px.clone() };
    Some(crate::logic::text::base64(&photo::jpeg(&small).ok()?))
}
