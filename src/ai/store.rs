//! Where the parts of the assistant are kept, and which of them are there.

use super::fetch::{self, Why};
use crate::logic::parts::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

pub fn folder() -> PathBuf {
    crate::settings::cache_dir().join("ai")
}

pub fn place(p: &Part) -> PathBuf {
    folder().join(p.id)
}

/// Written once a part is complete, with the sums of all that belongs to it.
fn seal(p: &Part) -> String {
    p.pieces.iter().map(|q| format!("{}\n", q.sum)).collect()
}

const SEAL: &str = "complete.txt";

pub fn has(p: &Part) -> bool {
    // Something may have been added since it was fetched. Whoever needed that has found out, and broken the seal.
    std::fs::read_to_string(place(p).join(SEAL)).is_ok_and(|s| !s.is_empty() && seal(p).starts_with(&s))
}

/// There is something missing after all, so that it has to be fetched again.
pub fn lacks(p: &Part) {
    let _ = std::fs::remove_file(place(p).join(SEAL));
}

/// What is there of a part that is not complete yet.
pub fn begun(p: &Part) -> u64 {
    let size = |f: PathBuf| f.metadata().map_or(0, |m| m.len());
    p.pieces.iter().enumerate().map(|(i, q)| size(place(p).join(kept(i, q))).max(size(place(p).join(partial(i)))).min(q.size)).sum()
}

/// The name of a piece that has arrived, which is an archive if it has to be unpacked.
fn kept(i: usize, q: &Piece) -> String {
    match q.keep {
        Keep::File(n) => n.to_string(),
        _ => format!("{i}.archive"),
    }
}

fn partial(i: usize) -> String {
    format!("{i}.part")
}

/// Fetch whatever is missing of a part. `tell` hears how many bytes of it are there.
pub fn get(p: &Part, stop: &AtomicBool, tell: &mut dyn FnMut(u64)) -> Result<(), Why> {
    if has(p) {
        return Ok(());
    }
    let dir = place(p);
    std::fs::create_dir_all(&dir).map_err(|e| Why::Disk(e.to_string()))?;
    // Archives need room twice, for what is in them too.
    let need: u64 = p.pieces.iter().map(|q| if matches!(q.keep, Keep::File(_)) { q.size } else { q.size * 5 }).sum();
    let (missing, room) =
        (need.saturating_sub(begun(p)) + SPARE, crate::sys::folder::free_space(&dir.to_string_lossy()).unwrap_or(u64::MAX));
    if room < missing {
        return Err(Why::Full(missing - room));
    }
    let mut before = 0;
    for (i, q) in p.pieces.iter().enumerate() {
        let to = dir.join(kept(i, q));
        // One that is there has been checked when it arrived.
        if to.metadata().map_or(0, |m| m.len()) != q.size {
            fetch::piece(q, &dir.join(partial(i)), stop, &mut |n| tell(before + n))?;
            std::fs::rename(dir.join(partial(i)), &to).map_err(|e| Why::Disk(e.to_string()))?;
        }
        before += q.size;
        tell(before);
    }
    for (i, q) in p.pieces.iter().enumerate().filter(|q| !matches!(q.1.keep, Keep::File(_))) {
        let from = dir.join(kept(i, q));
        fetch::unpack(q, &from, &dir)?;
        let _ = std::fs::remove_file(from);
    }
    std::fs::write(dir.join(SEAL), seal(p)).map_err(|e| Why::Disk(e.to_string()))
}

/// What has to stay free on the disk.
const SPARE: u64 = 500_000_000;

/// Take a part away again.
pub fn remove(p: &Part) -> std::io::Result<()> {
    let dir = place(p);
    // First of all it is not complete any more, whatever happens then.
    lacks(p);
    if dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Take away engines that earlier versions of Wapples used.
pub fn tidy() {
    for f in std::fs::read_dir(folder()).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.starts_with("engine-") && name != ENGINE.id {
            let _ = std::fs::remove_dir_all(f.path());
        }
    }
}

/// How much room all of it takes.
pub fn size() -> u64 {
    fn all(d: &Path) -> u64 {
        std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| match f.file_type() {
                Ok(t) if t.is_dir() => all(&f.path()),
                _ => f.metadata().map_or(0, |m| m.len()),
            })
            .sum()
    }
    all(&folder())
}
