//! Keeps a process going until its work on files is done. The shell copies and moves files on
//! threads of its own, and ending the process would cut them off half way.

use std::cell::RefCell;
use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use windows::core::IUnknown;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Changes of our own that are under way.
static OURS: AtomicI32 = AtomicI32::new(0);
/// How many parts of the shell hold on to this process, and how many did to begin with.
static SHELL: AtomicI32 = AtomicI32::new(0);
static BASE: AtomicI32 = AtomicI32::new(0);

thread_local!(static KEEP: RefCell<Option<IUnknown>> = const { RefCell::new(None) });

/// Give the shell something to hold. Call this once, on the thread that has the windows.
pub fn begin() {
    unsafe {
        let mut r = None;
        if SHCreateThreadRef(SHELL.as_ptr(), &mut r).is_err() {
            return;
        }
        if let Some(u) = &r {
            let _ = SHSetThreadRef(u);
            SHSetInstanceExplorer(u);
        }
        BASE.store(SHELL.load(SeqCst), SeqCst);
        KEEP.with(|k| *k.borrow_mut() = r);
    }
}

/// Files are still being worked on.
pub fn busy() -> bool {
    OURS.load(SeqCst) > 0 || SHELL.load(SeqCst) > BASE.load(SeqCst)
}

/// Exists for as long as one of our own changes takes.
pub struct Work(());

impl Work {
    pub fn start() -> Work {
        OURS.fetch_add(1, SeqCst);
        Work(())
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        OURS.fetch_sub(1, SeqCst);
    }
}

/// Wait for everything to be finished. The shell may need this thread to answer in the meantime.
pub fn finish() {
    while busy() {
        unsafe {
            MsgWaitForMultipleObjectsEx(None, 250, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}
