//! Pictures on the clipboard.

use super::win::hw;
use crate::logic::pixels::Pixels;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;

const CF_DIB: u32 = 8;

unsafe fn put(kind: u32, b: &[u8]) -> bool {
    let Ok(h) = GlobalAlloc(GMEM_MOVEABLE, b.len()) else { return false };
    let p = GlobalLock(h);
    if p.is_null() {
        return false;
    }
    std::ptr::copy_nonoverlapping(b.as_ptr(), p as *mut u8, b.len());
    let _ = GlobalUnlock(h);
    SetClipboardData(kind, Some(HANDLE(h.0))).is_ok()
}

/// Copy a picture, for programs that know PNG and for those that only know what Windows always had.
pub fn copy(owner: isize, px: &Pixels) -> bool {
    let png = crate::gfx::photo::png(px).unwrap_or_default();
    let head = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: px.w as i32,
        biHeight: px.h as i32,
        biPlanes: 1,
        biBitCount: 32,
        ..Default::default()
    };
    let mut dib = vec![];
    unsafe {
        dib.extend_from_slice(std::slice::from_raw_parts(&head as *const _ as *const u8, size_of::<BITMAPINFOHEADER>()));
        // From the bottom up.
        for row in px.data.chunks_exact(px.w as usize * 4).rev() {
            dib.extend_from_slice(row);
        }
        for _ in 0..10 {
            if OpenClipboard(Some(hw(owner))).is_ok() {
                let _ = EmptyClipboard();
                let named = png.is_empty() || put(RegisterClipboardFormatW(w!("PNG")), &png);
                let ok = put(CF_DIB, &dib) && named;
                let _ = CloseClipboard();
                return ok;
            }
            // Another program is at it.
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    false
}
