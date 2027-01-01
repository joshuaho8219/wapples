//! Pictures of the screen, and of single windows.

use super::win::*;
use crate::geom::*;
use crate::gfx::surface::Dib;
use crate::logic::pixels::Pixels;
use windows::core::BOOL;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

windows::core::link!("user32.dll" "system" fn PrintWindow(h: HWND, to: HDC, flags: u32) -> BOOL);

/// A part of the screen as it is now, perhaps with the pointer on it.
pub fn screen(r: IRect, pointer: bool) -> Option<Pixels> {
    let d = Dib::new(r.w(), r.h()).ok()?;
    d.grab_screen(r).ok()?;
    if pointer {
        unsafe {
            let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
            if GetCursorInfo(&mut c).is_ok() && c.flags == CURSOR_SHOWING {
                let mut i = ICONINFO::default();
                if GetIconInfo(c.hCursor.into(), &mut i).is_ok() {
                    let at = (c.ptScreenPos.x - i.xHotspot as i32 - r.l, c.ptScreenPos.y - i.yHotspot as i32 - r.t);
                    let _ = DrawIconEx(d.dc, at.0, at.1, c.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
                    let _ = DeleteObject(i.hbmMask.into());
                    let _ = DeleteObject(i.hbmColor.into());
                }
            }
        }
    }
    Some(solid(&d))
}

/// The screen has no see-through parts, but the bytes for them can be anything.
fn solid(d: &Dib) -> Pixels {
    let mut data = d.pixels().to_vec();
    data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    Pixels { w: d.w as u32, h: d.h as u32, data }
}

/// All displays together.
pub fn everything() -> IRect {
    let n = |i| unsafe { GetSystemMetrics(i) };
    let (x, y) = (n(SM_XVIRTUALSCREEN), n(SM_YVIRTUALSCREEN));
    irect(x, y, x + n(SM_CXVIRTUALSCREEN), y + n(SM_CYVIRTUALSCREEN))
}

/// A window that can be taken a picture of.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub h: isize,
    pub r: IRect,
    pub title: String,
}

/// Those that can be seen, the foremost first.
pub fn windows() -> Vec<Shown> {
    unsafe extern "system" fn each(h: HWND, to: LPARAM) -> BOOL {
        let seen = IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && !is_cloaked(h);
        let back = matches!(class_name(h).as_str(), "Progman" | "WorkerW" | "WapplesSurface" | "WapplesDesktop" | "Shell_TrayWnd");
        // Things that clicks go through are decoration of something else.
        let real = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & (WS_EX_TRANSPARENT.0 | WS_EX_TOOLWINDOW.0) == 0;
        let r = frame_rect(h);
        if seen && !back && real && r.w() > 30 && r.h() > 30 {
            let mut b = [0u16; 200];
            let n = GetWindowTextW(h, &mut b);
            (*(to.0 as *mut Vec<Shown>)).push(Shown { h: id(h), r, title: String::from_utf16_lossy(&b[..n.max(0) as usize]) });
        }
        true.into()
    }
    let mut v: Vec<Shown> = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// A window by itself, whatever lies over it.
pub fn window(s: &Shown) -> Option<Pixels> {
    unsafe {
        let whole = window_rect(hw(s.h));
        let d = Dib::new(whole.w(), whole.h()).ok()?;
        // With everything that was drawn by the graphics card.
        if !PrintWindow(hw(s.h), d.dc, 2).as_bool() {
            return None;
        }
        let px = solid(&d).crop(s.r.l - whole.l, s.r.t - whole.t, s.r.w() as u32, s.r.h() as u32);
        // Some programs say that they did it and leave it all black.
        px.data.chunks_exact(4).any(|p| p[..3] != [0, 0, 0]).then_some(px)
    }
}
