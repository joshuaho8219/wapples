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

/// Where something let go at a point would end up.
pub enum Onto {
    /// In this folder, or with this program.
    Into(String),
    /// Where it is already; only its place in the window changes.
    Stay,
}

/// Says so for a point on screen in a given window.
type Resolver = fn(isize, i32, i32) -> Option<Onto>;

/// Moves or copies files to a folder in the window's own way. True as the last argument means copy.
type Taker = fn(&[String], &str, bool);

thread_local! {
    static RESOLVE: Cell<Option<Resolver>> = const { Cell::new(None) };
    static TAKE: Cell<Option<Taker>> = const { Cell::new(None) };
}

/// Leave plain moves and copies to this. Without it, they are done by the shell in this process.
pub fn set_taker(f: Taker) {
    TAKE.set(Some(f));
}

pub fn set_resolver(f: Resolver) {
    RESOLVE.set(Some(f));
}

/// What is under the pointer: its path, and the shell's own target for it unless nothing is to move.
struct Over {
    path: String,
    stay: bool,
    target: Option<IDropTarget>,
}

#[implement(IDropTarget)]
struct Target {
    hwnd: isize,
    data: RefCell<Option<IDataObject>>,
    /// The folder that what is being dragged comes from.
    from: RefCell<String>,
    /// Dragged with the right button, which means asking what to do.
    right: Cell<bool>,
    over: RefCell<Option<Over>>,
    image: Option<IDropTargetHelper>,
}

/// The folder the first of the dragged files is in.
unsafe fn origin(d: &IDataObject) -> Option<String> {
    let a: IShellItemArray = SHCreateShellItemArrayFromDataObject(d).ok()?;
    let p = super::shell::take(a.GetItemAt(0).ok()?.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING).ok()?);
    crate::logic::files::parent(&p).map(str::to_string)
}

impl Target {
    /// Change over to whatever is under the pointer now.
    fn aim(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: &mut DROPEFFECT) {
        const COPY_OR_LINK: u32 = 0x8 | 0x20;
        let here = keys.0 & COPY_OR_LINK == 0;
        let to = match RESOLVE.get().and_then(|f| f(self.hwnd, pt.x, pt.y)) {
            // Moving something to the folder it is in already comes to nothing.
            Some(Onto::Into(p)) => Some((here && p.eq_ignore_ascii_case(&self.from.borrow()), p)),
            Some(Onto::Stay) => Some((true, String::new())),
            None => None,
        };
        if self.over.borrow().as_ref().map(|o| (o.stay, o.path.clone())) == to {
            return;
        }
        unsafe {
            if let Some(t) = self.over.borrow_mut().take().and_then(|o| o.target) {
                let _ = t.DragLeave();
            }
            let Some((stay, path)) = to else { return };
            let target = if stay { None } else { self.target_for(&path) };
            if let (Some(t), Some(d)) = (&target, self.data.borrow().as_ref()) {
                let mut e = *fx;
                let _ = t.DragEnter(d, keys, *pt, &mut e);
            }
            *self.over.borrow_mut() = Some(Over { path, stay, target });
        }
    }

    /// Whether this is a plain move or copy of files into a folder, which the window sees to itself.
    unsafe fn taken(&self, over: &Over, d: &IDataObject, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, offered: DROPEFFECT) -> bool {
        let (Some(take), Some(t)) = (TAKE.get(), &over.target) else { return false };
        // Some programs make the files just for this, and delete them as soon as the drop is over. Those
        // that say there is no hurry do not.
        let patient = d.cast::<IDataObjectAsyncCapability>().and_then(|a| a.GetAsyncMode()).is_ok_and(|b| b.as_bool());
        if self.right.get() || !patient || !folder::is_path(&over.path) || !std::path::Path::new(&over.path).is_dir() {
            return false;
        }
        let mut fx = offered;
        let copy = match t.DragOver(keys, *pt, &mut fx).map(|_| fx) {
            Ok(DROPEFFECT_COPY) => true,
            Ok(DROPEFFECT_MOVE) => false,
            _ => return false,
        };
        let v = super::drop::files(d, u32::MAX);
        if v.is_empty() {
            return false;
        }
        let _ = t.DragLeave();
        take(&v, &over.path, copy);
        true
    }

    unsafe fn target_for(&self, path: &str) -> Option<IDropTarget> {
        let item = folder::item(path).ok()?;
        // A folder has one as a place to drop into; a program or an archive, as a thing to drop on.
        item.BindToHandler(None, &BHID_SFViewObject).or_else(|_| item.BindToHandler(None, &BHID_SFUIObject)).ok()
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: *mut DROPEFFECT) -> Result<()> {
        *self.data.borrow_mut() = d.cloned();
        *self.from.borrow_mut() = d.as_ref().and_then(|d| unsafe { origin(d) }).unwrap_or_default();
        unsafe {
            if let (Some(h), Some(d)) = (&self.image, d.as_ref()) {
                let _ = h.DragEnter(hw(self.hwnd), d, &POINT { x: pt.x, y: pt.y }, *fx);
            }
        }
        self.DragOver(keys, pt, fx)
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, fx: *mut DROPEFFECT) -> Result<()> {
        const RIGHT: u32 = 0x2;
        self.right.set(keys.0 & RIGHT != 0);
        unsafe {
            self.aim(keys, pt, &mut *fx);
            push(self.hwnd, Ev::DragOver(pt.x, pt.y));
            match self.over.borrow().as_ref() {
                Some(Over { target: Some(t), .. }) => t.DragOver(keys, *pt, fx)?,
                // Only for show: nothing is moved in the end.
                Some(Over { stay: true, .. }) => *fx = DROPEFFECT((*fx).0 & DROPEFFECT_MOVE.0),
                _ => *fx = DROPEFFECT_NONE,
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
            if let Some(t) = self.over.borrow_mut().take().and_then(|o| o.target) {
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
            if over.is_some() {
                push(self.hwnd, Ev::Landed(pt.x, pt.y));
            }
            if let (Some(o), Some(d)) = (&over, d.as_ref()) {
                if self.taken(o, d, keys, pt, *fx) {
                    *fx = DROPEFFECT_NONE;
                    return Ok(());
                }
            }
            match (over.and_then(|o| o.target), d.as_ref()) {
                (Some(t), Some(d)) => t.Drop(d, keys, *pt, fx)?,
                // Whoever it came from must not think that it has been moved, and delete it.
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
        let t: IDropTarget = Target {
            hwnd: id(h),
            data: RefCell::new(None),
            from: RefCell::default(),
            right: Cell::new(false),
            over: RefCell::new(None),
            image,
        }
        .into();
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
