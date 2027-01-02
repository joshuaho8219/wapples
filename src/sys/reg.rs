//! Registry access, limited to typed reads and per-user writes.

use super::win::{from_wide, wide};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

fn read_any(root: Root, path: &str, name: &str, kinds: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (p, n) = (HSTRING::from(path), HSTRING::from(name));
    let mut size = 0u32;
    unsafe {
        RegGetValueW(root.key(), &p, &n, kinds, None, None, Some(&mut size)).ok().ok()?;
        let mut b = vec![0u8; size as usize + 2];
        size = b.len() as u32;
        RegGetValueW(root.key(), &p, &n, kinds, None, Some(b.as_mut_ptr() as _), Some(&mut size)).ok().ok()?;
        b.truncate(size as usize);
        Some(b)
    }
}

pub fn read_binary(root: Root, path: &str, name: &str) -> Option<Vec<u8>> {
    read_any(root, path, name, RRF_RT_REG_BINARY)
}

pub fn read_qword(root: Root, path: &str, name: &str) -> Option<u64> {
    read_any(root, path, name, RRF_RT_REG_QWORD)?.try_into().ok().map(u64::from_le_bytes)
}

/// A list of strings.
pub fn read_strings(root: Root, path: &str, name: &str) -> Option<Vec<String>> {
    let b = read_any(root, path, name, RRF_RT_REG_MULTI_SZ)?;
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    Some(w.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect())
}

/// One of the user's, with the names of places in it as they stand.
pub fn read_raw_string(path: &str, name: &str) -> Option<String> {
    let b = read_any(Root::User, path, name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND)?;
    Some(from_wide(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
}

fn open(root: Root, path: &str) -> Option<HKEY> {
    let mut k = HKEY::default();
    unsafe { RegOpenKeyExW(root.key(), &HSTRING::from(path), None, KEY_READ, &mut k).ok().ok()? };
    Some(k)
}

pub fn subkeys(root: Root, path: &str) -> Vec<String> {
    let Some(k) = open(root, path) else { return vec![] };
    let mut out = vec![];
    unsafe {
        for i in 0.. {
            let mut b = [0u16; 260];
            let mut n = b.len() as u32;
            if RegEnumKeyExW(k, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&b[..n as usize]));
        }
        let _ = RegCloseKey(k);
    }
    out
}

pub fn value_names(root: Root, path: &str) -> Vec<String> {
    let Some(k) = open(root, path) else { return vec![] };
    let mut out = vec![];
    unsafe {
        for i in 0.. {
            let mut b = vec![0u16; 16384];
            let mut n = b.len() as u32;
            if RegEnumValueW(k, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            out.push(String::from_utf16_lossy(&b[..n as usize]));
        }
        let _ = RegCloseKey(k);
    }
    out
}

fn write_any(path: &str, name: &str, kind: REG_VALUE_TYPE, b: &[u8]) -> bool {
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), kind.0, Some(b.as_ptr() as _), b.len() as u32)
            == ERROR_SUCCESS
    }
}

pub fn write_binary(path: &str, name: &str, b: &[u8]) -> bool {
    write_any(path, name, REG_BINARY, b)
}

/// A string in which the names of places, such as %SystemRoot%, stand for them.
pub fn write_expandable(path: &str, name: &str, v: &str) -> bool {
    let b: Vec<u8> = wide(v).iter().flat_map(|c| c.to_le_bytes()).collect();
    write_any(path, name, REG_EXPAND_SZ, &b)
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
