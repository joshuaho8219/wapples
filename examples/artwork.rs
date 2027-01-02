//! Writes the built-in artwork to a folder as raw images, to look at or to make the .ico from:
//! `cargo run --example artwork -- <folder>`. Files are named `<name>-<width>x<height>.bgra`.

use wapples::logic::icons::*;
use wapples::logic::pixels::Pixels;
use wapples::logic::pods;
use wapples::logic::symbols::Sym;
use wapples::logic::tile;
use wapples::settings::IconStyle;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a folder to write to"));
    std::fs::create_dir_all(&dir).unwrap();
    let save = |name: &str, p: &Pixels| std::fs::write(dir.join(format!("{name}-{}x{}.bgra", p.w, p.h)), &p.data).unwrap();
    for n in [16, 20, 24, 32, 40, 48, 64, 128, 256] {
        save("fruit", &orange(n));
        save("icon", &tile::art(&app(Icon::Orange, n, Look::Light), n, IconStyle::Tiles, false));
    }
    for (style, look, dark, tag) in [
        (IconStyle::Tiles, Look::Light, false, "light"),
        (IconStyle::Dark, Look::Dark, true, "dark"),
        (IconStyle::Clear, Look::Bare, true, "clear"),
    ] {
        for i in Icon::ALL {
            for n in [56, 128] {
                save(&format!("{tag}-{i:?}"), &tile::art(&app(i, n, look), n, style, dark));
            }
        }
    }
    for look in [pods::Look::Classic, pods::Look::Short, pods::Look::Pro, pods::Look::Max] {
        for v in pods::pictures::View::ALL {
            save(&format!("pods-{look:?}-{v:?}"), &pods::pictures::draw(look, v, 256));
        }
    }
    for n in [56, 128, 256] {
        save("bin-empty", &bin(n, 0, false));
        save("bin-full", &bin(n, 0, true));
        save("folder", &folder(n, None));
        for m in [Sym::Download, Sym::Picture, Sym::Music, Sym::Film, Sym::File, Sym::Window, Sym::Launch, Sym::Home] {
            save(&format!("folder-{m:?}"), &folder(n, Some(m)));
        }
        save("document", &document(n, None));
        let badge = tile::art(&app(Icon::Notes, n / 2, Look::Light), n / 2, IconStyle::Tiles, false);
        save("document-app", &document(n, Some(&badge)));
        for d in [Disk::Fixed, Disk::Removable, Disk::Network, Disk::Optical] {
            save(&format!("drive-{d:?}"), &drive(n, d));
        }
        save("computer", &computer(n));
        save("archive", &archive(n));
        let mut shot = Pixels::new(160, 100);
        for (i, p) in shot.data.chunks_exact_mut(4).enumerate() {
            p.copy_from_slice(&[200, (i % 160) as u8, (i / 160 * 2) as u8, 255]);
        }
        save("photo", &photo(n, &shot));
    }
}
