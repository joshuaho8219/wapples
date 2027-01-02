//! Reading another program's classic menu bar, so its real menus can appear in ours.
//!
//! Menu handles are shared between processes on a desktop, so items can be listed directly.
//! The program is told a menu is opening first, because most only enable, tick or fill in items
//! at that moment.

use super::win::*;
use crate::ctx::Cmd;
use crate::logic::text::split_menu_label;
use crate::ui::menu::{Item, Kind};
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::PWSTR;

fn hm(m: isize) -> HMENU {
    HMENU(m as *mut _)
}

struct Raw {
    text: String,
    id: u32,
    kind: MENU_ITEM_TYPE,
    state: MENU_ITEM_STATE,
    sub: isize,
}

fn raw(m: HMENU, i: u32) -> Option<Raw> {
    let mut b = [0u16; 256];
    let mut mi = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STRING | MIIM_ID | MIIM_FTYPE | MIIM_STATE | MIIM_SUBMENU,
        dwTypeData: PWSTR(b.as_mut_ptr()),
        cch: b.len() as u32 - 1,
        ..Default::default()
    };
    unsafe { GetMenuItemInfoW(m, i, true, &mut mi).ok()? };
    Some(Raw { text: from_wide(&b), id: mi.wID, kind: mi.fType, state: mi.fState, sub: mi.hSubMenu.0 as isize })
}

/// Titles across the window's menu bar, or empty when it has none worth showing.
pub fn titles(h: isize) -> Vec<(String, u32)> {
    unsafe {
        let m = GetMenu(hw(h));
        if m.is_invalid() {
            return vec![];
        }
        let n = GetMenuItemCount(Some(m)).max(0) as u32;
        let v: Vec<(String, u32)> = (0..n.min(16))
            .filter_map(|i| raw(m, i).map(|r| (r, i)))
            .filter(|(r, _)| r.sub != 0 && r.state.0 & MFS_DISABLED.0 == 0)
            .map(|(r, i)| (split_menu_label(&r.text).0, i))
            .filter(|(t, _)| !t.is_empty())
            .collect();
        // Owner-drawn bars carry no text; a lone title is usually a remnant.
        if v.len() >= 2 {
            v
        } else {
            vec![]
        }
    }
}

pub fn bar(h: isize) -> isize {
    unsafe { GetMenu(hw(h)).0 as isize }
}

pub fn submenu(menu: isize, index: u32) -> isize {
    unsafe { GetSubMenu(hm(menu), index as i32).0 as isize }
}

/// Everything in one submenu, freshly updated by the program that owns it.
pub fn read(hwnd: isize, menu: isize, index: u32) -> Vec<Item> {
    let h = hw(hwnd);
    if menu == bar(hwnd) {
        send_timeout(h, WM_INITMENU, menu as usize, 0, 300);
    }
    let sub = submenu(menu, index);
    if sub == 0 {
        return vec![];
    }
    send_timeout(h, WM_INITMENUPOPUP, sub as usize, index as isize, 500);
    let mut out: Vec<Item> = vec![];
    let n = unsafe { GetMenuItemCount(Some(hm(sub))) }.max(0) as u32;
    for i in 0..n.min(200) {
        let Some(r) = raw(hm(sub), i) else { continue };
        if r.kind.0 & MFT_SEPARATOR.0 != 0 {
            if out.last().is_some_and(|l| !matches!(l.kind, Kind::Separator)) {
                out.push(Item::separator());
            }
            continue;
        }
        let (label, key) = split_menu_label(&r.text);
        if label.is_empty() {
            continue;
        }
        let kind = if r.sub != 0 { Kind::Native { hwnd, menu: sub, index: i } } else { Kind::Act(Box::new(Cmd::NativeMenu(hwnd, r.id))) };
        out.push(Item { label, key, enabled: r.state.0 & MFS_DISABLED.0 == 0, checked: r.state.0 & MFS_CHECKED.0 != 0, kind });
    }
    while out.last().is_some_and(|l| matches!(l.kind, Kind::Separator)) {
        out.pop();
    }
    out
}

/// Run a command from a program's menu.
pub fn choose(hwnd: isize, id: u32) {
    unsafe {
        let _ = PostMessageW(Some(hw(hwnd)), WM_COMMAND, WPARAM(id as usize & 0xffff), LPARAM(0));
    }
}
