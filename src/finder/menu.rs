//! The Finder's menus, as an ordinary Windows menu. The window never shows it: the menu bar at the
//! top of the screen does, the way it does for any other program.

use super::views::View;
use super::window::FileWindow;
use super::*;
use crate::logic::files::SortBy;
use crate::sys::folder;
use windows::core::HSTRING;
use windows::Win32::UI::WindowsAndMessaging::*;

const LINE: &str = "-";

/// Title, and its items: text with any shortcut after a tab, and what it does.
fn menus() -> Vec<(&'static str, Vec<(&'static str, FileCmd)>)> {
    let none = FileCmd::Nothing;
    vec![
        (
            "&File",
            vec![
                ("New Finder &Window\tCtrl+N", FileCmd::NewWindow),
                ("New &Folder\tCtrl+Shift+N", FileCmd::NewFolder),
                (LINE, none.clone()),
                ("&Open\tEnter", FileCmd::Open),
                ("Open in New Window", FileCmd::OpenNew),
                ("Open in File &Explorer", FileCmd::Explorer),
                ("Open in &Terminal", FileCmd::Terminal),
                (LINE, none.clone()),
                ("Get &Info\tAlt+Enter", FileCmd::Info),
                ("&Rename\tF2", FileCmd::Rename),
                ("&Compress", FileCmd::Compress),
                ("&Duplicate\tCtrl+D", FileCmd::Duplicate),
                ("Make &Shortcut", FileCmd::Shortcut),
                ("&Quick Look\tSpace", FileCmd::Look),
                (LINE, none.clone()),
                ("&Move to Trash\tDel", FileCmd::Trash),
                (LINE, none.clone()),
                ("F&ind\tCtrl+F", FileCmd::Find),
                ("&Close Window\tCtrl+W", FileCmd::Close),
            ],
        ),
        (
            "&Edit",
            vec![
                ("&Undo\tCtrl+Z", FileCmd::Undo),
                (LINE, none.clone()),
                ("Cu&t\tCtrl+X", FileCmd::Cut),
                ("&Copy\tCtrl+C", FileCmd::Copy),
                ("&Paste\tCtrl+V", FileCmd::Paste),
                ("Copy as Pat&h\tCtrl+Shift+C", FileCmd::CopyPath),
                ("Select &All\tCtrl+A", FileCmd::SelectAll),
            ],
        ),
        (
            "&View",
            vec![
                ("as &Icons\tCtrl+1", FileCmd::View(View::Icons)),
                ("as &List\tCtrl+2", FileCmd::View(View::List)),
                ("as &Columns\tCtrl+3", FileCmd::View(View::Columns)),
                ("as &Gallery\tCtrl+4", FileCmd::View(View::Gallery)),
                (LINE, none.clone()),
                ("Sort by &Name", FileCmd::Sort(SortBy::Name)),
                ("Sort by &Date", FileCmd::Sort(SortBy::Date)),
                ("Sort by Si&ze", FileCmd::Sort(SortBy::Size)),
                ("Sort by &Kind", FileCmd::Sort(SortBy::Kind)),
                ("&Reverse Order", FileCmd::Reverse),
                (LINE, none.clone()),
                ("Show &Hidden Files\tCtrl+H", FileCmd::Hidden),
                ("R&efresh\tF5", FileCmd::Refresh),
            ],
        ),
        (
            "&Go",
            vec![
                ("&Back\tAlt+Left", FileCmd::Back),
                ("&Forward\tAlt+Right", FileCmd::Ahead),
                ("&Enclosing Folder\tAlt+Up", FileCmd::Up),
                (LINE, none.clone()),
                ("&Recents", FileCmd::Go(folder::RECENTS.into())),
                ("&Applications", FileCmd::Go(folder::APPS.into())),
                ("&Home", FileCmd::GoKnown(0)),
                ("&Desktop", FileCmd::GoKnown(1)),
                ("D&ocuments", FileCmd::GoKnown(2)),
                ("Down&loads", FileCmd::GoKnown(3)),
                (LINE, none.clone()),
                ("This &PC", FileCmd::Go(folder::COMPUTER.into())),
                ("&Network", FileCmd::Go(folder::NETWORK.into())),
                ("&Trash", FileCmd::Go(folder::BIN.into())),
            ],
        ),
    ]
}

/// Items are numbered from here, in order.
const FIRST: u32 = 100;

pub fn build() -> HMENU {
    unsafe {
        let bar = CreateMenu().unwrap_or_default();
        let mut id = FIRST;
        for (title, items) in menus() {
            let m = CreatePopupMenu().unwrap_or_default();
            for (text, _) in items {
                let _ = if text == LINE {
                    AppendMenuW(m, MF_SEPARATOR, 0, None)
                } else {
                    AppendMenuW(m, MF_STRING, id as usize, &HSTRING::from(text))
                };
                id += 1;
            }
            let _ = AppendMenuW(bar, MF_POPUP, m.0 as usize, &HSTRING::from(title));
        }
        bar
    }
}

pub fn command(id: u32) -> Option<FileCmd> {
    menus().into_iter().flat_map(|m| m.1).nth(id.checked_sub(FIRST)? as usize).map(|i| i.1)
}

/// Bring ticks and greyed items up to date.
pub fn refresh(m: HMENU, w: &FileWindow, sh: &Shared) {
    let some = !w.col().picks.set.is_empty();
    let on_disk = folder::is_path(w.place());
    let (back, ahead) = w.can();
    for (i, (_, c)) in menus().into_iter().flat_map(|m| m.1).enumerate() {
        let can = match &c {
            FileCmd::NewFolder | FileCmd::Paste | FileCmd::Undo => on_disk,
            FileCmd::Terminal => on_disk,
            FileCmd::Compress | FileCmd::Duplicate => some && on_disk,
            FileCmd::Open | FileCmd::Shortcut | FileCmd::Trash | FileCmd::Cut | FileCmd::Copy | FileCmd::Look => some,
            FileCmd::OpenNew => w.single().is_some_and(|e| e.is_place()),
            FileCmd::Rename => w.single().is_some(),
            FileCmd::Back => back,
            FileCmd::Ahead => ahead,
            _ => true,
        };
        let on = match &c {
            FileCmd::View(v) => *v == w.view,
            FileCmd::Sort(s) => *s == sh.prefs.sort,
            FileCmd::Reverse => sh.prefs.down,
            FileCmd::Hidden => sh.prefs.hidden,
            _ => false,
        };
        let id = FIRST + i as u32;
        unsafe {
            let _ = EnableMenuItem(m, id, MF_BYCOMMAND | if can { MF_ENABLED } else { MF_GRAYED });
            CheckMenuItem(m, id, (MF_BYCOMMAND | if on { MF_CHECKED } else { MF_UNCHECKED }).0);
        }
    }
}
