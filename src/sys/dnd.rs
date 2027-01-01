//! Dragging files out of our windows and dropping them in, all of it decided by the shell: whether
//! to move or copy, what a program does with a file dropped on it, and the questions to ask first.

use super::folder;
use super::win::*;
use crate::event::{push, Ev};
use std::cell::{Cell, RefCell};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

/// Says where something dropped at a point on screen, in a given window, should go.
type Resolver = fn(isize, i32, i32) -> Option<String>;

thread_local! {
    static RESOLVE: Cell<Option<Resolver>> = const { Cell::new(None) };
}

pub fn set_resolver(f: Resolver) {
    RESOLVE.set(Some(f));
}

#[implement(IDropTarget)]
struct Target {
    hwnd: isize,
    data: RefCell<Option<IDataObject>>,
    /// The shell's own target for the folder or program under the pointer, and its path.
    over: RefCell<Option<(String, IDropTarget)>>,
    image: Option<IDropTargetHelper>,
}

impl Target {
    /// Change over to whatever is under the pointer now.
    fn aim(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: &mut DROPEFFECT) {
        let to = RESOLVE.get().and_then(|f| f(self.hwnd, pt.x, pt.y));
        let was = self.over.borrow().as_ref().map(|o| o.0.clone());
        if to == was {
            return;
        }
        unsafe {
            if let Some((_, t)) = self.over.borrow_mut().take() {
                let _ = t.DragLeave();
            }
            let Some(p) = to else { return };
            let Ok(item) = folder::item(&p) else { return };
            // A folder has one as a place to drop into; a program or an archive, as a thing to drop on.
            let t: Result<IDropTarget> =
                item.BindToHandler(None, &BHID_SFViewObject).or_else(|_| item.BindToHandler(None, &BHID_SFUIObject));
            if let (Ok(t), Some(d)) = (t, self.data.borrow().as_ref()) {
                let mut e = *fx;
                let _ = t.DragEnter(d, keys, *pt, &mut e);
                *self.over.borrow_mut() = Some((p, t));
            }
        }
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: *mut DROPEFFECT) -> Result<()> {
        *self.data.borrow_mut() = d.cloned();
        unsafe {
            if let (Some(h), Some(d)) = (&self.image, d.as_ref()) {
                let _ = h.DragEnter(hw(self.hwnd), d, &POINT { x: pt.x, y: pt.y }, *fx);
            }
        }
        self.DragOver(keys, pt, fx)
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            self.aim(keys, pt, &mut *fx);
            push(self.hwnd, Ev::DragOver(pt.x, pt.y));
            match self.over.borrow().as_ref() {
                Some((_, t)) => t.DragOver(keys, *pt, fx)?,
                None => *fx = DROPEFFECT_NONE,
            }
            if let Some(h) = &self.image {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, *fx);
            }
        }
        crate::ui::window::pump();
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        unsafe {
            if let Some((_, t)) = self.over.borrow_mut().take() {
                let _ = t.DragLeave();
            }
            if let Some(h) = &self.image {
                let _ = h.DragLeave();
            }
        }
        *self.data.borrow_mut() = None;
        push(self.hwnd, Ev::DragLeave);
        crate::ui::window::pump();
        Ok(())
    }

    fn Drop(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            if let (Some(h), Some(d)) = (&self.image, d.as_ref()) {
                let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, *fx);
            }
            let over = self.over.borrow_mut().take();
            *self.data.borrow_mut() = None;
            push(self.hwnd, Ev::DragLeave);
            match (over, d.as_ref()) {
                (Some((_, t)), Some(d)) => t.Drop(d, keys, *pt, fx)?,
                _ => *fx = DROPEFFECT_NONE,
            }
        }
        push(self.hwnd, Ev::Changed);
        Ok(())
    }
}

/// Let files be dropped on a window.
pub fn accept(h: HWND) {
    unsafe {
        let image = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { hwnd: id(h), data: RefCell::new(None), over: RefCell::new(None), image }.into();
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

/// Carry files away from a window. Returns when they have been dropped, or not.
pub fn drag(h: HWND, paths: &[String]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    unsafe {
        let data: IDataObject = folder::items(paths)?.BindToHandler(None, &BHID_DataObject)?;
        SHDoDragDrop(Some(h), &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK)?;
    }
    Ok(())
}
