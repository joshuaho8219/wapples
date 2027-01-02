//! Reads what the user has in front of them: the text of a web page, a document or a message, or what they have
//! selected in it. Windows lets programs do that so that screens can be read aloud.

use crate::logic::article;
use crate::sys::win::*;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Read {
    pub title: String,
    /// The address of a page, where there is one.
    pub address: String,
    pub text: String,
}

/// More than that is not read at once.
const MOST: i32 = 400_000;

/// Windows' own way of asking other programs about what they show.
struct Reader(IUIAutomation);

impl Reader {
    fn new() -> Result<Reader> {
        unsafe {
            let a: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            if let Ok(b) = a.cast::<IUIAutomation2>() {
                // A program that is busy is not waited for very long.
                let _ = (b.SetConnectionTimeout(2000), b.SetTransactionTimeout(4000));
            }
            Ok(Reader(a))
        }
    }

    fn all(&self, from: &IUIAutomationElement, kind: UIA_CONTROLTYPE_ID) -> Result<Vec<IUIAutomationElement>> {
        unsafe {
            let c = self.0.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind.0))?;
            let v = from.FindAll(TreeScope_Subtree, &c)?;
            Ok((0..v.Length()?).filter_map(|i| v.GetElement(i).ok()).collect())
        }
    }

    /// What has the most text among the documents, or else the largest thing to write in.
    fn body(&self, root: &IUIAutomationElement) -> Option<(IUIAutomationElement, String)> {
        let text = |e: &IUIAutomationElement| unsafe {
            let t: IUIAutomationTextPattern = e.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
            Some(t.DocumentRange().ok()?.GetText(MOST).ok()?.to_string())
        };
        let best = |kind| {
            let all = self.all(root, kind).unwrap_or_default();
            all.into_iter().take(24).filter_map(|e| text(&e).map(|t| (e, t))).max_by_key(|e| e.1.len()).filter(|e| !e.1.trim().is_empty())
        };
        best(UIA_DocumentControlTypeId).or_else(|| best(UIA_EditControlTypeId))
    }

    /// Everything that is written anywhere in a window, for programs that have no document as such.
    fn labels(&self, root: &IUIAutomationElement) -> String {
        let names = self.all(root, UIA_TextControlTypeId).unwrap_or_default();
        let t = Instant::now();
        let names = names.iter().take(1500).take_while(|_| t.elapsed() < Duration::from_secs(3));
        names
            .filter_map(|e| unsafe { e.CurrentName() }.ok())
            .map(|n| n.to_string())
            .filter(|n| !n.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// `focused` if the keyboard is in that window.
    fn selected(&self, root: &IUIAutomationElement, focused: bool) -> Option<String> {
        let of = |e: &IUIAutomationElement| unsafe {
            let t: IUIAutomationTextPattern = e.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
            let v = t.GetSelection().ok()?;
            let all = (0..v.Length().ok()?).filter_map(|i| v.GetElement(i).ok()?.GetText(MOST).ok());
            let s = all.map(|s| s.to_string()).collect::<Vec<_>>().join("\n");
            Some(s).filter(|s| !s.trim().is_empty())
        };
        // Mostly it is in what has the keyboard, or in the page around that.
        let here = unsafe { self.0.GetFocusedElement() }.ok().filter(|_| focused).and_then(|e| of(&e));
        let any = |kind| self.all(root, kind).ok()?.iter().take(12).find_map(of);
        here.or_else(|| any(UIA_DocumentControlTypeId)).or_else(|| any(UIA_EditControlTypeId))
    }
}

/// Everything here wants to be asked from a thread like that.
fn ready() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// What one of our own apps has in its window, or what is selected there.
fn ours(h: HWND, selected: bool) -> Option<String> {
    use crate::{apps, finder, sys::core};
    let path = crate::settings::cache_dir().join(format!("told-{}.txt", super::fetch::secret()));
    let to = path.to_string_lossy();
    let asked = match our_app(h) {
        Some(o) => core::ask_app(o.id, apps::TELL, &format!("{}|{}|{to}", selected as u8, id(h)), false),
        None => is_finder(h) && core::ask_finder(finder::TELL, &format!("{}|{to}", id(h)), false),
    };
    let t = Instant::now();
    while asked && t.elapsed() < Duration::from_millis(1500) {
        if let Ok(s) = std::fs::read_to_string(&path) {
            let _ = std::fs::remove_file(&path);
            return Some(s).filter(|s| !s.trim().is_empty());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    None
}

/// The file that a window is about: the only one that is selected in the Finder, or the one that Preview shows.
pub fn about(h: isize) -> Option<String> {
    let w = hw(h);
    if !is_ours(w) {
        return None;
    }
    let t = ours(w, false)?;
    let one = if is_finder(w) { Some(t.as_str()).filter(|t| !t.contains('\n')) } else { t.strip_prefix("file:") };
    one.map(str::to_string).filter(|p| std::path::Path::new(p).is_file())
}

/// How much of a file is read, in bytes, and how many pages of a PDF file.
const LARGE: u64 = 4 << 20;
const PAGES: u32 = 24;

/// The text in a file, if it is of a kind that has any. `tell` hears how far it is, and says whether to go on.
pub fn file(path: &str, tell: &mut dyn FnMut(u32, u32) -> bool) -> Option<Read> {
    ready();
    let inside = |part: &str| -> Option<String> {
        use std::os::windows::process::CommandExt;
        // These are archives, which Windows has had a program for since 2018.
        let tar = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join(r"System32\tar.exe");
        let o = std::process::Command::new(tar).args(["-xOf", path, part]).creation_flags(0x0800_0000).output().ok()?;
        Some(article::markup(&String::from_utf8_lossy(&o.stdout))).filter(|t| !t.is_empty())
    };
    let text = match crate::logic::files::ending(path).as_str() {
        "pdf" => crate::sys::pdf::words(path, PAGES, tell).inspect_err(|e| crate::log!("{path}: {e}")).ok()?,
        "docx" => inside("word/document.xml")?,
        "pptx" => inside("ppt/slides/slide*.xml")?,
        "odt" | "odp" => inside("content.xml")?,
        _ if crate::apps::is_text(path) => {
            if std::fs::metadata(path).ok()?.len() > LARGE {
                return None;
            }
            crate::logic::encoding::decode(&std::fs::read(path).ok()?, |b| String::from_utf8_lossy(b).into_owned()).0
        }
        _ => return None,
    };
    let title = crate::logic::files::file_name(path).to_string();
    (!text.trim().is_empty()).then_some(Read { title, text, ..Default::default() })
}

/// The text of a window. Web pages come without what is around the article.
pub fn window(h: isize) -> Option<Read> {
    ready();
    let w = hw(h);
    let title = window_text(w);
    if is_ours(w) {
        let text = ours(w, false).filter(|t| !is_finder(w) && !t.starts_with("file:"))?;
        return Some(Read { title, text, ..Default::default() });
    }
    let title = if is_browser(w) { article::page_title(&title) } else { title };
    let r = Reader::new().ok()?;
    let t = Instant::now();
    // Browsers only put together what can be read once somebody asks for it, and that takes a moment.
    let (mut found, mut last) = (None, 0);
    while t.elapsed() < Duration::from_millis(4500) {
        if let Some((e, text)) = unsafe { r.0.ElementFromHandle(w) }.ok().and_then(|root| r.body(&root)) {
            let (len, done) = (text.len(), text.len() == last && text.len() > 400);
            found = Some((e, text));
            last = len;
            if done || !is_browser(w) {
                break;
            }
        } else if !is_browser(w) && t.elapsed() > Duration::from_millis(700) {
            break;
        }
        std::thread::sleep(Duration::from_millis(350));
    }
    let (address, text) = match found {
        Some((e, text)) => {
            let at = unsafe { e.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).and_then(|v| v.CurrentValue()) };
            (at.map(|a| a.to_string()).unwrap_or_default(), text)
        }
        None => (String::new(), r.labels(&unsafe { r.0.ElementFromHandle(w) }.ok()?)),
    };
    let address = if address.starts_with("http") || address.starts_with("file:") { address } else { String::new() };
    let text = article::article(&text);
    (!text.trim().is_empty()).then_some(Read { title, address, text })
}

fn is_browser(h: HWND) -> bool {
    let c = class_name(h);
    c.starts_with("Chrome_WidgetWin") || c == "MozillaWindowClass"
}

/// What is selected in a window, if its program says so.
pub fn marked(h: isize) -> Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    ready();
    if our_app(hw(h)).is_some() {
        return ours(hw(h), true);
    }
    let r = Reader::new().ok()?;
    let s = r.selected(&unsafe { r.0.ElementFromHandle(hw(h)) }.ok()?, unsafe { id(GetForegroundWindow()) } == h)?;
    Some(s.replace('\r', "\n").trim().to_string()).filter(|s| !s.is_empty())
}

/// The same, for somebody who has asked for it. Where nobody says what is selected it is copied, and what was on
/// the clipboard is put back afterwards.
pub fn selection(h: isize, owner: isize) -> Option<String> {
    marked(h).or_else(|| copied(h, owner)).map(|s| s.replace('\r', "\n").trim().to_string()).filter(|s| !s.is_empty())
}

/// To a command line, the keys for copying mean that it should stop what it is doing.
fn is_terminal(h: HWND) -> bool {
    let c = class_name(h);
    ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS", "mintty", "PuTTY", "org.wezfurlong.wezterm", "Alacritty", "VirtualConsoleClass"]
        .iter()
        .any(|t| c.starts_with(t))
}

/// Have a program do something with the keyboard, as if the user had pressed the keys, and come back.
pub fn with_front<T>(h: isize, f: impl FnOnce() -> T) -> Option<T> {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let front = || unsafe { id(GetForegroundWindow()) };
    let before = front();
    if before != h {
        activate(hw(h));
        let t = Instant::now();
        while front() != h {
            if t.elapsed() > Duration::from_millis(600) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    Some(f())
}

/// Put a text where the keyboard is in a window, in place of whatever is selected there.
pub fn write(h: isize, owner: isize, text: &str) -> bool {
    use crate::ui::field::{copy, paste};
    ready();
    let before = paste(hw(owner));
    let done = with_front(h, || {
        copy(hw(owner), &text.replace("\r\n", "\n").replace('\n', "\r\n"));
        send_chord(&[VK_CONTROL, VK_V]);
        // Programs fetch it in their own time.
        std::thread::sleep(Duration::from_millis(400));
    });
    if let Some(b) = before {
        copy(hw(owner), &b);
    }
    done.is_some()
}

fn copied(h: isize, owner: isize) -> Option<String> {
    use crate::ui::field::{copy, paste};
    use windows::Win32::System::DataExchange::{CountClipboardFormats, GetClipboardSequenceNumber};
    let before = paste(hw(owner));
    // A picture or files on the clipboard could not be put back, so those are left alone.
    if is_terminal(hw(h)) || before.is_none() && unsafe { CountClipboardFormats() } > 0 {
        return None;
    }
    let got = with_front(h, || {
        let n = unsafe { GetClipboardSequenceNumber() };
        send_chord(&[VK_CONTROL, VK_C]);
        let t = Instant::now();
        while unsafe { GetClipboardSequenceNumber() } == n {
            if t.elapsed() > Duration::from_millis(700) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(60));
        paste(hw(owner))
    })?;
    if let Some(b) = before {
        copy(hw(owner), &b);
    }
    got
}
