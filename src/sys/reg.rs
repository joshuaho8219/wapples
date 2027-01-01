//! Registry access, limited to typed reads and per-user writes.

use super::win::{from_wide, wide};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;

#[derive(Clone, Copy)]
pub enum Root {
    User,
    Machine,
    /// File types and programs: what both of the others say about them, combined.
    Classes,
}

impl Root {
    fn key(self) -> HKEY {
        match self {
            Root::User => HKEY_CURRENT_USER,
            Root::Machine => HKEY_LOCAL_MACHINE,
            Root::Classes => HKEY_CLASSES_ROOT,
        }
    }
}

pub fn exists(root: Root, path: &str) -> bool {
    unsafe {
        let mut k = HKEY::default();
        let r = RegOpenKeyExW(root.key(), &HSTRING::from(path), None, KEY_READ, &mut k);
        let _ = RegCloseKey(k);
        r == ERROR_SUCCESS
    }
}

pub fn read_dword(root: Root, path: &str, name: &str) -> Option<u32> {
    let mut v = 0u32;
    let mut n = 4u32;
    let r = unsafe {
        RegGetValueW(
            root.key(),
            &HSTRING::from(path),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut _ as _),
            Some(&mut n),
        )
    };
    (r == ERROR_SUCCESS).then_some(v)
}

pub fn read_string(root: Root, path: &str, name: &str) -> Option<String> {
    let mut b = vec![0u16; 2048];
    let mut n = (b.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(
            root.key(),
            &HSTRING::from(path),
            &HSTRING::from(name),
            RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
            None,
            Some(b.as_mut_ptr() as _),
            Some(&mut n),
        )
    };
    (r == ERROR_SUCCESS).then(|| from_wide(&b))
}

pub fn write_dword(path: &str, name: &str, v: u32) -> bool {
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), REG_DWORD.0, Some(&v as *const _ as _), 4)
            == ERROR_SUCCESS
    }
}

pub fn write_string(path: &str, name: &str, v: &str) -> bool {
    let w = wide(v);
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(w.as_ptr() as _),
            (w.len() * 2) as u32,
        ) == ERROR_SUCCESS
    }
}

pub fn delete_value(path: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name));
    }
}
