//! Loading file contents for Peek.

use super::shell;
use super::work::PreviewContent;
use crate::gfx::image;
use crate::logic::text::human_size;
use std::io::Read;
use std::path::Path;

const IMAGES: &[&str] =
    &["png", "jpg", "jpeg", "jpe", "jfif", "gif", "bmp", "dib", "tif", "tiff", "webp", "heic", "heif", "avif", "ico", "jxr", "wdp", "dng"];
const TEXTS: &[&str] = &[
    "txt",
    "md",
    "markdown",
    "log",
    "csv",
    "tsv",
    "json",
    "jsonc",
    "xml",
    "yaml",
    "yml",
    "toml",
    "ini",
    "cfg",
    "conf",
    "env",
    "gitignore",
    "editorconfig",
    "html",
    "htm",
    "css",
    "scss",
    "js",
    "mjs",
    "ts",
    "tsx",
    "jsx",
    "vue",
    "svelte",
    "rs",
    "c",
    "h",
    "cpp",
    "hpp",
    "cc",
    "cs",
    "java",
    "kt",
    "go",
    "py",
    "rb",
    "php",
    "pl",
    "lua",
    "r",
    "swift",
    "m",
    "sh",
    "bash",
    "zsh",
    "ps1",
    "psm1",
    "bat",
    "cmd",
    "reg",
    "sql",
    "tex",
    "srt",
    "vtt",
    "diff",
    "patch",
    "svg",
    "gradle",
    "properties",
    "cmake",
    "dockerfile",
    "makefile",
];

pub fn load(path: &str, w: u32, h: u32) -> PreviewContent {
    let p = Path::new(path);
    let ext = p.extension().or(p.file_name()).unwrap_or_default().to_string_lossy().to_lowercase();
    let meta = std::fs::metadata(p).ok();
    let size = meta.as_ref().filter(|m| m.is_file()).map(|m| human_size(m.len()));
    if IMAGES.contains(&ext.as_str()) {
        if let Ok(wic) = image::wic_factory() {
            if let (Ok(full), Ok(px)) = (image::image_size(&wic, p), image::load_fit(&wic, p, w, h)) {
                let info = format!("{} × {}  ·  {}", full.0, full.1, size.unwrap_or_default());
                return PreviewContent::Image { px, full, info };
            }
        }
    }
    if TEXTS.contains(&ext.as_str()) || meta.as_ref().is_some_and(|m| m.is_file() && m.len() < 64 * 1024 && ext.is_empty()) {
        if let Some(text) = read_text(p) {
            return PreviewContent::Text { text, info: size.unwrap_or_default() };
        }
    }
    if meta.as_ref().is_some_and(|m| m.is_dir()) {
        let n = std::fs::read_dir(p).map(|d| d.take(10_000).count()).unwrap_or(0);
        let info = if n == 1 { "1 item".into() } else { format!("{n} items") };
        return PreviewContent::Icon { px: shell::thumbnail(path, 256), info };
    }
    // PDFs, videos and Office files show whatever preview their own app provides to Explorer.
    match shell::thumbnail(path, w.min(h).min(1600) as i32) {
        Some(px) if px.w.max(px.h) > 256 => PreviewContent::Image { full: (px.w, px.h), px, info: size.unwrap_or_default() },
        px => PreviewContent::Icon { px, info: size.unwrap_or_default() },
    }
}

fn read_text(p: &Path) -> Option<String> {
    let mut b = vec![];
    std::fs::File::open(p).ok()?.take(96 * 1024).read_to_end(&mut b).ok()?;
    let t = match b.as_slice() {
        [0xFF, 0xFE, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xFE, 0xFF, r @ ..] => String::from_utf16_lossy(&r.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        [0xEF, 0xBB, 0xBF, r @ ..] => String::from_utf8_lossy(r).into_owned(),
        // Embedded zeros mean this is not text, whatever its extension says.
        r if r.contains(&0) => return None,
        r => String::from_utf8_lossy(r).into_owned(),
    };
    Some(t.replace("\r\n", "\n").replace('\t', "    ").lines().take(1200).collect::<Vec<_>>().join("\n"))
}
