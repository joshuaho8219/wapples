//! What an app offers when its taskbar button is right-clicked: tasks and lists of its own, and
//! the files it opened recently.

use super::shell::{prop_string, take};
use super::win::*;
use super::work::Reply;
use crate::logic::appid;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use windows::core::*;
use windows::Win32::Storage::EnhancedStorage::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub target: String,
    pub args: String,
    pub dir: String,
    /// A document to open with the app, rather than a program to run.
    pub file: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub entries: Vec<Entry>,
}

const MOST: usize = 8;

/// Look the app up in the background, under each of the identities it may be known by. Disks and
/// network drives can be slow, so nothing waits for the answer.
pub fn request(key: String, ids: Vec<String>, tx: Sender<Reply>, core: isize) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let sections = ids.iter().map(|id| load(id)).find(|v| !v.is_empty()).unwrap_or_default();
        CoUninitialize();
        if tx.send(Reply::JumpList { key, sections }).is_ok() {
            super::core::wake(core);
        }
    });
}

unsafe fn load(id: &str) -> Vec<Section> {
    // An app that makes its own list decides everything in it. The rest get their recent files,
    // or for File Explorer, frequent folders.
    let mut v = custom(id).unwrap_or_else(|| {
        let explorer = id.eq_ignore_ascii_case(super::shell::EXPLORER_ID);
        known(id, if explorer { ADLT_FREQUENT } else { ADLT_RECENT }).into_iter().collect()
    });
    v.retain(|s| !s.entries.is_empty());
    v
}

/// Reads the file an app's own list is kept in: shell links one after another, with small headers.
struct Reader(IStream);

impl Reader {
    unsafe fn bytes<const N: usize>(&self) -> Option<[u8; N]> {
        let mut b = [0u8; N];
        let mut got = 0;
        self.0.Read(b.as_mut_ptr() as _, N as u32, Some(&mut got)).ok().ok()?;
        (got as usize == N).then_some(b)
    }
    unsafe fn u32(&self) -> Option<u32> {
        self.bytes().map(u32::from_le_bytes)
    }
    unsafe fn text(&self) -> Option<String> {
        let n = self.bytes().map(u16::from_le_bytes)?;
        let mut v = Vec::with_capacity(n as usize);
        for _ in 0..n {
            v.push(u16::from_le_bytes(self.bytes()?));
        }
        Some(String::from_utf16_lossy(&v))
    }
}

unsafe fn custom(id: &str) -> Option<Vec<Section>> {
    const FOOTER: u32 = 0xBABF_FBAB;
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Recent\CustomDestinations");
    let n = appid::hash(id);
    let file = [format!("{n:x}"), format!("{n:016x}")].map(|f| dir.join(f + ".customDestinations-ms"));
    let data = file.iter().find_map(|f| std::fs::read(f).ok())?;
    let r = Reader(SHCreateMemStream(Some(&data))?);
    let mut out = vec![];
    let mut tasks = vec![];
    let mut read = || -> Option<()> {
        let (_version, categories, _) = (r.u32()?, r.u32()?, r.u32()?);
        for _ in 0..categories.min(16) {
            let kind = r.u32()?;
            let title = match kind {
                0 => r.text()?,
                1 => {
                    out.extend(known(id, if r.u32()? == 1 { ADLT_FREQUENT } else { ADLT_RECENT }));
                    if r.u32()? != FOOTER {
                        return None;
                    }
                    continue;
                }
                2 => "Tasks".into(),
                _ => return None,
            };
            let mut entries = vec![];
            for _ in 0..r.u32()?.min(200) {
                // Anything but a shell link has a length only its own code knows.
                if GUID::from_u128(u128::from_le_bytes(swap(r.bytes()?))) != ShellLink {
                    return None;
                }
                let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
                l.cast::<IPersistStream>().ok()?.Load(&r.0).ok()?;
                entries.extend(link(&l, false));
            }
            entries.truncate(MOST);
            if kind == 2 { &mut tasks } else { &mut out }.push(Section { title, entries });
            if r.u32()? != FOOTER {
                return None;
            }
        }
        Some(())
    };
    if read().is_none() {
        crate::log!("jump list {n:x} is not laid out as expected; using what could be read");
    }
    out.append(&mut tasks);
    Some(out)
}

/// The bytes of a GUID in memory, as the number `GUID::from_u128` takes.
fn swap(b: [u8; 16]) -> [u8; 16] {
    let mut v = [b[3], b[2], b[1], b[0], b[5], b[4], b[7], b[6], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]];
    v.reverse();
    v
}

/// A list Windows keeps for the app: recent or frequent files.
unsafe fn known(id: &str, kind: APPDOCLISTTYPE) -> Option<Section> {
    let d: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER).ok()?;
    d.SetAppID(&HSTRING::from(id)).ok()?;
    let v: IObjectArray = d.GetList(kind, MOST as u32).ok()?;
    let mut entries = vec![];
    for i in 0..v.GetCount().ok()? {
        if let Ok(it) = v.GetAt::<IShellItem>(i) {
            let name = |k: SIGDN| it.GetDisplayName(k).map(|p| take(p)).unwrap_or_default();
            let (title, target) = (name(SIGDN_NORMALDISPLAY), name(SIGDN_DESKTOPABSOLUTEPARSING));
            if !title.is_empty() && !target.is_empty() {
                entries.push(Entry { title, target, args: String::new(), dir: String::new(), file: true });
            }
        } else if let Ok(l) = v.GetAt::<IShellLinkW>(i) {
            entries.extend(link(&l, true));
        }
    }
    Some(Section { title: if kind == ADLT_FREQUENT { "Frequent" } else { "Recent" }.into(), entries })
}

unsafe fn link(l: &IShellLinkW, file: bool) -> Option<Entry> {
    // Arguments can be as long as a command line.
    let mut b = vec![0u16; 32768];
    let mut read = |f: &dyn Fn(&mut [u16]) -> Result<()>| {
        b[0] = 0;
        f(&mut b).map(|_| from_wide(&b)).unwrap_or_default()
    };
    let target = read(&|b| l.GetPath(b, std::ptr::null_mut(), 0));
    if target.is_empty() {
        return None;
    }
    let (args, dir, about) = (read(&|b| l.GetArguments(b)), read(&|b| l.GetWorkingDirectory(b)), read(&|b| l.GetDescription(b)));
    let stated = l.cast::<IPropertyStore>().ok().and_then(|s| prop_string(&s, &PKEY_Title)).map(|t| match t.starts_with('@') {
        // A reference to a string inside some program.
        true => read(&|b| SHLoadIndirectString(&HSTRING::from(&t), b, None)),
        false => t,
    });
    let stem = || Path::new(&target).file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let title = stated.filter(|t| !t.is_empty()).or(Some(about).filter(|t| !t.is_empty())).unwrap_or_else(stem);
    Some(Entry { title, target, args, dir, file })
}
