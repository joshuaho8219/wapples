//! Keeps a process going until its work on files is done. The shell copies and moves files on
//! threads of its own, and ending the process would cut them off half way.

use std::sync::atomic::{AtomicI32, Ordering::SeqCst};
use std::sync::OnceLock;
use windows::core::IUnknown;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Changes of our own that are under way.
static OURS: AtomicI32 = AtomicI32::new(0);
/// How many parts of the shell hold on to this process, and how many did to begin with.
static SHELL: AtomicI32 = AtomicI32::new(0);
static BASE: AtomicI32 = AtomicI32::new(0);

/// What the shell is given to hold. Counting references is all it does, which is safe from any thread.
struct Handle(IUnknown);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
static HANDLE: OnceLock<Option<Handle>> = OnceLock::new();

/// Give the shell something to hold. Call this on each thread that has windows files can be dropped on.
pub fn begin() {
    let make = || unsafe {
        let mut r = None;
        SHCreateThreadRef(SHELL.as_ptr(), &mut r).ok()?;
        let r = r?;
        SHSetInstanceExplorer(&r);
        BASE.store(SHELL.load(SeqCst), SeqCst);
        Some(Handle(r))
    };
    if let Some(h) = HANDLE.get_or_init(make) {
        let was = SHELL.load(SeqCst);
        unsafe {
            let _ = SHSetThreadRef(&h.0);
        }
        // Whether the thread's own hold counts as one is up to Windows.
        BASE.fetch_add(SHELL.load(SeqCst) - was, SeqCst);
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
        unsafe { MsgWaitForMultipleObjectsEx(None, 250, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        attend();
    }
}

/// Deal with whatever messages have come in for this thread.
pub fn attend() {
    unsafe {
        let mut m = MSG::default();
        while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}
