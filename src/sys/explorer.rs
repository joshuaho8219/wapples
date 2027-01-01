//! Asking File Explorer what is selected.

use super::win::*;
use crate::logic::files::Entry;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn is_explorer(h: HWND) -> bool {
    matches!(class_name(h).as_str(), "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW")
}

/// True while keyboard focus is on a list of files, and not in a rename box, the address bar or
/// the search field, where a space is just a space.
pub fn files_have_focus(top: HWND) -> bool {
    if !is_explorer(top) {
        return false;
    }
    let (_, tid) = window_pid(top);
    let mut g = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    if unsafe { GetGUIThreadInfo(tid, &mut g) }.is_err() || g.hwndFocus.is_invalid() {
        return false;
    }
    if !matches!(class_name(g.hwndFocus).as_str(), "DirectUIHWND" | "SysListView32") {
        return false;
    }
    let mut h = g.hwndFocus;
    for _ in 0..8 {
        match unsafe { GetParent(h) } {
            Ok(p) if !p.is_invalid() => h = p,
            _ => return false,
        }
        if class_name(h) == "SHELLDLL_DefView" {
            return true;
        }
    }
    false
}

/// Path of the selected item in an Explorer window, or on the desktop.
pub fn selected(top: HWND) -> Option<String> {
    unsafe {
        let wins: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        if matches!(class_name(top).as_str(), "Progman" | "WorkerW") {
            return selection_of(&desktop_of(&wins)?);
        }
        // Explorer keeps one shell window per tab; the front tab is the first child of its class.
        let tab = FindWindowExW(Some(top), None, w!("ShellTabWindowClass"), None).ok().filter(|t| !t.is_invalid());
        for i in 0..wins.Count().ok()? {
            let Ok(d) = wins.Item(&VARIANT::from(i)) else { continue };
            let Ok(b) = d.cast::<IWebBrowser2>() else { continue };
            if b.HWND().ok().map(|h| h.0) != Some(id(top)) {
                continue;
            }
            if let (Some(t), Some(sb)) = (tab, browser(&d)) {
                if sb.GetWindow().ok() != Some(t) {
                    continue;
                }
            }
            return selection_of(&d);
        }
        None
    }
}

unsafe fn desktop_of(wins: &IShellWindows) -> Option<IDispatch> {
    let mut h = 0;
    wins.FindWindowSW(&VARIANT::from(CSIDL_DESKTOP as i32), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH).ok()
}

/// Everything on the desktop, exactly as Explorer has it: the user's files, those shared by everyone,
/// and whichever of the shell's own icons are switched on. Nothing if Explorer cannot be asked.
pub fn desktop_items() -> Option<Vec<Entry>> {
    unsafe {
        let wins: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let view: IFolderView2 = browser(&desktop_of(&wins)?)?.QueryActiveShellView().ok()?.cast().ok()?;
        if view.ItemCount(SVGIO_ALLVIEW).ok()? == 0 {
            // Either there really is nothing, or Explorer has only just started and is not done yet.
            return None;
        }
        let all: IShellItemArray = view.Items(SVGIO_ALLVIEW).ok()?;
        Some((0..all.GetCount().ok()?).filter_map(|i| super::folder::entry(&all.GetItemAt(i).ok()?)).collect())
    }
}

unsafe fn browser(d: &IDispatch) -> Option<IShellBrowser> {
    let sp: IServiceProvider = d.cast().ok()?;
    sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser).ok()
}

unsafe fn selection_of(d: &IDispatch) -> Option<String> {
    let view: IFolderView2 = browser(d)?.QueryActiveShellView().ok()?.cast().ok()?;
    let items = view.GetSelection(false).ok()?;
    let it = items.GetItemAt(0).ok()?;
    let p = it.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let s = p.to_string().ok();
    CoTaskMemFree(Some(p.0 as _));
    s.filter(|s| !s.is_empty())
}
