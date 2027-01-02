//! What is remembered of each pair from one time to the next. The keys to its broadcasts are sealed, so that
//! nobody but this user can read them.

use crate::logic::pods::aap::About;
use crate::logic::pods::beacon::Keys;
use crate::settings::{cache_dir, Airpods};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::*;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Kept {
    /// Sealed, in digits.
    keys: String,
    pub about: About,
    /// Windows does not use them for calls any more, and has to be given that back.
    pub quiet: bool,
}

pub fn folder() -> PathBuf {
    cache_dir().join("pods")
}

fn file(address: u64) -> PathBuf {
    folder().join(format!("{}.json", Airpods::key(address)))
}

/// Seal something for this user, or open it again.
fn sealed(data: &[u8], open: bool) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut to = CRYPT_INTEGER_BLOB::default();
    unsafe {
        if open {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        } else {
            CryptProtectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        }
        let v = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(to.pbData as _)));
        Some(v)
    }
}

impl Kept {
    pub fn load(address: u64) -> Kept {
        std::fs::read(file(address)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, address: u64) {
        let run = || -> std::io::Result<()> {
            std::fs::create_dir_all(folder())?;
            let (to, part) = (file(address), file(address).with_extension("part"));
            std::fs::write(&part, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(part, to)
        };
        if let Err(e) = run() {
            crate::log!("pods: {e}");
        }
    }

    pub fn keys(&self) -> Option<Keys> {
        let digits = |i: usize| self.keys.get(i * 2..i * 2 + 2).and_then(|d| u8::from_str_radix(d, 16).ok());
        let b: Vec<u8> = (0..self.keys.len() / 2).map_while(digits).collect();
        let v = sealed(&b, true).filter(|v| v.len() == 32)?;
        Some(Keys { own: v[..16].try_into().ok()?, levels: v[16..].try_into().ok()? })
    }

    pub fn set_keys(&mut self, k: &Keys) {
        let v = sealed(&[k.own, k.levels].concat(), false).unwrap_or_default();
        self.keys = v.iter().map(|b| format!("{b:02x}")).collect();
    }
}

/// All pairs that something is remembered of.
pub fn all() -> Vec<(u64, Kept)> {
    let Ok(dir) = std::fs::read_dir(folder()) else { return vec![] };
    let one = |e: std::fs::DirEntry| {
        let name = e.file_name().to_string_lossy().into_owned();
        let address = u64::from_str_radix(name.strip_suffix(".json")?, 16).ok()?;
        Some((address, Kept::load(address)))
    };
    dir.flatten().filter_map(one).collect()
}
