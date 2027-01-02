//! Receiving files dragged from Explorer and other programs.

use super::win::*;
use crate::event::{push, Ev};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

#[implement(IDropTarget)]
struct Sink {
    hwnd: isize,
    has_files: std::cell::Cell<bool>,
}

const FORMAT: FORMATETC =
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };

/// "Link" tells the source its files stay where they are. Browsers and archives only offer a copy.
fn effect(offered: DROPEFFECT) -> DROPEFFECT {
    if offered & DROPEFFECT_LINK != DROPEFFECT_NONE {
        DROPEFFECT_LINK
    } else {
        offered & DROPEFFECT_COPY
    }
}

fn local(h: isize, p: &POINTL) -> (i32, i32) {
    let mut q = POINT { x: p.x, y: p.y };
    unsafe {
        let _ = ScreenToClient(hw(h), &mut q);
    }
    (q.x, q.y)
}

/// Paths of the files being dragged, or of the first `most` of them.
pub fn files(d: &IDataObject, most: u32) -> Vec<String> {
    unsafe {
        let Ok(mut st) = d.GetData(&FORMAT) else { return vec![] };
        let h = HDROP(st.u.hGlobal.0);
        let n = DragQueryFileW(h, u32::MAX, None);
        let v = (0..n.min(most))
            .map(|i| {
                let len = DragQueryFileW(h, i, None) as usize;
                let mut b = vec![0u16; len + 1];
                DragQueryFileW(h, i, Some(&mut b));
                from_wide(&b)
            })
            .collect();
        ReleaseStgMedium(&mut st);
        v
    }
}

impl IDropTarget_Impl for Sink_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: *mut DROPEFFECT) -> Result<()> {
        self.has_files.set(d.as_ref().is_some_and(|d| unsafe { d.QueryGetData(&FORMAT) } == S_OK));
        self.DragOver(MODIFIERKEYS_FLAGS(0), pt, fx)
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: *mut DROPEFFECT) -> Result<()> {
        if self.has_files.get() {
            let (x, y) = local(self.hwnd, pt);
            push(self.hwnd, Ev::DragOver(x, y));
        }
        unsafe { *fx = if self.has_files.get() { effect(*fx) } else { DROPEFFECT_NONE } };
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        push(self.hwnd, Ev::DragLeave);
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: *mut DROPEFFECT) -> Result<()> {
        let v = d.as_ref().map(|d| files(d, 512)).unwrap_or_default();
        let (x, y) = local(self.hwnd, pt);
        push(self.hwnd, if v.is_empty() { Ev::DragLeave } else { Ev::Drop(x, y, v) });
        unsafe { *fx = effect(*fx) };
        Ok(())
    }
}

pub fn accept(h: HWND) {
    let t: IDropTarget = Sink { hwnd: id(h), has_files: Default::default() }.into();
    unsafe {
        if let Err(e) = RegisterDragDrop(h, &t) {
            crate::log!("drag and drop unavailable: {e}");
        }
    }
}

pub fn revoke(h: HWND) {
    unsafe {
        let _ = RevokeDragDrop(h);
    }
}
