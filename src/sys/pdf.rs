//! Pages of PDF files, drawn by Windows.

use super::core;
use crate::gfx::image;
use crate::logic::pixels::Pixels;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Receiver, Sender};
use windows::core::*;
use windows::Data::Pdf::*;
use windows::Storage::StorageFile;
use windows::Storage::Streams::*;
use windows_core::Interface;

pub enum Told {
    /// It is open, and these are the sizes of its pages.
    Pages(Vec<(f32, f32)>),
    /// It asks for a password. True if one was given and is not the right one.
    Locked(bool),
    Failed(String),
    Page(u32, Pixels),
}

/// Pages this wide are for the sidebar.
pub const SMALL: u32 = 200;

enum Ask {
    Password(String),
    Page(u32, u32),
}

/// A file that is open on a thread of its own.
pub struct Pdf {
    ask: Sender<Ask>,
    pub rx: Receiver<Told>,
}

impl Pdf {
    pub fn open(path: &str, window: isize) -> Pdf {
        let (ask, todo) = channel();
        let (tx, rx) = channel();
        let path = path.to_string();
        std::thread::spawn(move || {
            unsafe {
                use windows::Win32::System::Com::*;
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let tell = |t: Told| {
                let ok = tx.send(t).is_ok();
                core::wake(window);
                ok
            };
            let mut password: Option<String> = None;
            let doc = loop {
                match load(&path, password.as_deref()) {
                    Ok(d) => break d,
                    // What Windows says for a wrong password, and for none.
                    Err(e) if e.code() == windows::Win32::Foundation::ERROR_WRONG_PASSWORD.to_hresult() => {
                        tell(Told::Locked(password.is_some()));
                        match todo.recv() {
                            Ok(Ask::Password(p)) => password = Some(p),
                            Ok(_) => {}
                            Err(_) => return,
                        }
                    }
                    Err(e) => {
                        tell(Told::Failed(e.message()));
                        return;
                    }
                }
            };
            let sizes = (0..doc.PageCount().unwrap_or(0))
                .map(|i| doc.GetPage(i).and_then(|p| p.Size()).map_or((612.0, 792.0), |s| (s.Width, s.Height)))
                .collect();
            if !tell(Told::Pages(sizes)) {
                return;
            }
            let mut queue: VecDeque<(u32, u32)> = VecDeque::new();
            loop {
                let next = if queue.is_empty() { todo.recv().ok().into_iter().collect() } else { vec![] };
                if queue.is_empty() && next.is_empty() {
                    return;
                }
                for a in next.into_iter().chain(todo.try_iter()) {
                    if let Ask::Page(p, w) = a {
                        // Only the latest size that a page was asked for in matters, and the latest page most.
                        // Its picture in the sidebar is another matter.
                        queue.retain(|q| q.0 != p || (q.1 <= SMALL) != (w <= SMALL));
                        queue.push_front((p, w));
                    }
                }
                queue.truncate(24);
                if let Some((p, w)) = queue.pop_front() {
                    match draw(&doc, p, w) {
                        Ok(px) => {
                            if !tell(Told::Page(p, px)) {
                                return;
                            }
                        }
                        Err(e) => crate::log!("page {p}: {e}"),
                    }
                }
            }
        });
        Pdf { ask, rx }
    }

    pub fn password(&self, p: &str) {
        let _ = self.ask.send(Ask::Password(p.into()));
    }

    /// Have a page drawn, this many pixels wide.
    pub fn page(&self, n: u32, width: u32) {
        let _ = self.ask.send(Ask::Page(n, width));
    }
}

fn load(path: &str, password: Option<&str>) -> Result<PdfDocument> {
    let f = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    match password {
        Some(p) => PdfDocument::LoadFromFileWithPasswordAsync(&f, &HSTRING::from(p))?.join(),
        None => PdfDocument::LoadFromFileAsync(&f)?.join(),
    }
}

/// The words on the pages of a file, which Windows recognises in pictures of them. `tell` hears how far it is,
/// and says whether to go on.
pub fn words(path: &str, most: u32, tell: &mut dyn FnMut(u32, u32) -> bool) -> Result<String> {
    let doc = load(path, None)?;
    let (all, mut out) = (doc.PageCount()?, String::new());
    for n in 0..all.min(most) {
        if !tell(n + 1, all.min(most)) {
            break;
        }
        // As wide as a page that is easy to read.
        let Ok(w) = draw(&doc, n, 1500).and_then(|px| super::ocr::read(&px)) else { continue };
        out.push_str(&crate::logic::article::lines(w.iter().map(|w| (w.text.as_str(), w.line))));
        out.push('\n');
    }
    Ok(out)
}

fn draw(doc: &PdfDocument, n: u32, width: u32) -> Result<Pixels> {
    // Written down and read again at once, so there is no point in making it small.
    draw_as(doc, n, width, true).or_else(|e| {
        crate::log!("page {n}: {e}");
        draw_as(doc, n, width, false)
    })
}

fn draw_as(doc: &PdfDocument, n: u32, width: u32, plain: bool) -> Result<Pixels> {
    let page = doc.GetPage(n)?;
    let st = InMemoryRandomAccessStream::new()?;
    let o = PdfPageRenderOptions::new()?;
    o.SetDestinationWidth(width)?;
    if plain {
        o.SetBitmapEncoderId(windows::Graphics::Imaging::BitmapEncoder::BmpEncoderId()?)?;
    }
    page.RenderWithOptionsToStreamAsync(&st.cast::<IRandomAccessStream>()?, &o)?.join()?;
    let n = st.Size()? as u32;
    let r = DataReader::CreateDataReader(&st.GetInputStreamAt(0)?)?;
    r.LoadAsync(n)?.join()?;
    let mut b = vec![0u8; n as usize];
    r.ReadBytes(&mut b)?;
    image::load_memory(&b, 16384, 16384)
}
