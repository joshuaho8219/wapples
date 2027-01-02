//! Windows' own dialogs for choosing files, which know every place there is.

use super::shell::take;
use super::win::*;
use windows::core::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, Default)]
pub struct Ask {
    pub win: isize,
    /// What it is for, to go with the answer.
    pub about: u32,
    pub save: bool,
    pub folder: bool,
    pub title: String,
    /// Suggested name, and folder to begin in.
    pub name: String,
    pub dir: String,
    /// Kinds of files: what they are called, and patterns such as "*.txt;*.md".
    pub kinds: Vec<(String, String)>,
}

/// Returns nothing if the user thinks better of it.
pub fn ask(a: &Ask) -> Option<Vec<String>> {
    unsafe {
        let class = if a.save { &FileSaveDialog } else { &FileOpenDialog };
        let d: IFileDialog = CoCreateInstance(class, None, CLSCTX_INPROC_SERVER).ok()?;
        let wide: Vec<(HSTRING, HSTRING)> = a.kinds.iter().map(|k| (HSTRING::from(&k.0), HSTRING::from(&k.1))).collect();
        let kinds: Vec<COMDLG_FILTERSPEC> =
            wide.iter().map(|k| COMDLG_FILTERSPEC { pszName: PCWSTR(k.0.as_ptr()), pszSpec: PCWSTR(k.1.as_ptr()) }).collect();
        if !kinds.is_empty() {
            let _ = d.SetFileTypes(&kinds);
        }
        let mut o = d.GetOptions().ok()? | FOS_FORCEFILESYSTEM;
        if a.folder {
            o |= FOS_PICKFOLDERS;
        } else if !a.save {
            o |= FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST;
        }
        let _ = d.SetOptions(o);
        if !a.title.is_empty() {
            let _ = d.SetTitle(&HSTRING::from(&a.title));
        }
        if !a.name.is_empty() {
            let _ = d.SetFileName(&HSTRING::from(&a.name));
        }
        if a.save {
            let ext = a.kinds.first().and_then(|k| k.1.split(';').next()).and_then(|p| p.strip_prefix("*.")).unwrap_or("");
            let _ = d.SetDefaultExtension(&HSTRING::from(ext.trim_matches('*')));
        }
        if let Ok(f) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(&a.dir), None) {
            let _ = d.SetFolder(&f);
        }
        d.Show(Some(hw(a.win))).ok()?;
        let path = |i: IShellItem| i.GetDisplayName(SIGDN_FILESYSPATH).ok().map(|p| take(p));
        if let Ok(many) = d.cast::<IFileOpenDialog>().and_then(|d| d.GetResults()) {
            return Some((0..many.GetCount().ok()?).filter_map(|i| path(many.GetItemAt(i).ok()?)).collect());
        }
        Some(vec![path(d.GetResult().ok()?)?])
    }
}
