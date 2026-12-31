//! Developer tool: render scenes off-screen to PNG so the look can be reviewed without a desktop.

use crate::geom::*;
use crate::gfx::*;
use std::path::Path;
use windows::core::Result;

pub fn run(scene: &str, out: &str) -> Result<()> {
    let gpu = Gpu::new(crate::settings::FontChoice::Inter)?;
    let (w, h) = if scene.starts_with("wallpaper") { (1920u32, 1080u32) } else { (1280u32, 800u32) };
    let dark = scene.contains("dark");
    let theme = wallpaper::THEMES.iter().find(|t| scene.contains(t.id)).unwrap_or(&wallpaper::THEMES[0]);
    let wall = wallpaper::render(&gpu, theme, dark, w, h)?;
    let wall_px = wall.read(&gpu)?;
    let mut frame = image::Pixels { w, h, data: wall_px };
    if scene == "walls" {
        let (tw, th) = (w / 4, h / 3);
        frame = image::Pixels::new(w, h);
        for (i, t) in wallpaper::THEMES.iter().enumerate() {
            for (k, d) in [false, true].into_iter().enumerate() {
                let n = i * 2 + k;
                let px = wallpaper::render(&gpu, t, d, tw, th)?.read(&gpu)?;
                over(&mut frame, &px, tw, th, ((n % 4) as u32 * tw) as i32, ((n / 4) as u32 * th) as i32);
            }
        }
    }
    if scene.starts_with("glass") {
        glass_sheet(&gpu, &mut frame, dark)?;
    }
    image::save_png(&gpu.wic, Path::new(out), w, h, &frame.data)
}

/// Composite premultiplied `src` over `dst` at (x, y).
pub fn over(dst: &mut image::Pixels, src: &[u8], w: u32, h: u32, x: i32, y: i32) {
    for sy in 0..h as i32 {
        let dy = y + sy;
        if dy < 0 || dy >= dst.h as i32 {
            continue;
        }
        for sx in 0..w as i32 {
            let dx = x + sx;
            if dx < 0 || dx >= dst.w as i32 {
                continue;
            }
            let s = &src[((sy * w as i32 + sx) * 4) as usize..][..4];
            let d = &mut dst.data[((dy * dst.w as i32 + dx) * 4) as usize..][..4];
            let ia = 255 - s[3] as u32;
            for c in 0..4 {
                d[c] = (s[c] as u32 + (d[c] as u32 * ia + 127) / 255).min(255) as u8;
            }
        }
    }
}

fn glass_sheet(gpu: &Gpu, frame: &mut image::Pixels, dark: bool) -> Result<()> {
    // Hard-edged content behind the glass makes refraction easy to judge.
    for i in 0..9 {
        let x0 = 40 + i * 140;
        for y in 0..frame.h {
            for x in x0..(x0 + 10).min(frame.w) {
                let k = ((y * frame.w + x) * 4) as usize;
                let c = if (y / 24) % 2 == 0 { [40, 40, 40, 255] } else { [250, 250, 250, 255] };
                frame.data[k..k + 4].copy_from_slice(&c);
            }
        }
    }
    let ink = if dark { Color::WHITE } else { hex(0x15161a) };
    let mut put = |r: IRect, tint: f32, shapes: &[Shape], merge: f32, label: &str| -> Result<()> {
        let screen = irect(0, 0, frame.w as i32, frame.h as i32);
        let region = glass::plate_region(r, 24, screen);
        let plate = Plate::new(gpu, region, 22.0)?;
        plate.upload(gpu, &frame.crop(region.l, region.t, region.w() as u32, region.h() as u32).data);
        let s = Surface::offscreen(gpu, r.w() as u32, r.h() as u32, 1.0)?;
        let mut look = GlassLook::new(tint, 0.6, dark, 1.0);
        look.merge = merge;
        gpu.glass.draw(gpu, &s.rtv, s.w, s.h, (r.l, r.t), Some(&plate), shapes, &look);
        let c = s.canvas(gpu);
        c.text(label, rect(0.0, 0.0, r.w() as f32, r.h() as f32), Style::new(15.0).medium().center(), ink);
        c.end()?;
        over(frame, &s.read(gpu)?, s.w, s.h, r.l, r.t);
        Ok(())
    };
    for (i, t) in [0.0, 0.25, 0.42, 0.7, 1.0].iter().enumerate() {
        let y = 20 + i as i32 * 112;
        put(irect(20, y, 620, y + 112), *t, &[Shape::new(rect(30.0, 22.0, 540.0, 68.0), 24.0)], 0.0, &format!("Clarity {t}"))?;
    }
    put(
        irect(640, 20, 1260, 250),
        0.42,
        &[
            Shape::new(rect(30.0, 30.0, 400.0, 56.0), 28.0),
            Shape::new(rect(436.0, 30.0, 56.0, 56.0), 28.0),
            Shape::new(rect(520.0, 30.0, 56.0, 56.0), 28.0),
            Shape::new(rect(30.0, 120.0, 250.0, 80.0), 24.0),
            Shape::new(rect(296.0, 120.0, 80.0, 80.0), 24.0),
        ],
        26.0,
        "",
    )?;
    put(irect(640, 250, 1260, 560), 0.42, &[Shape::new(rect(30.0, 30.0, 560.0, 250.0), 30.0)], 0.0, "The quick brown fox")?;

    // Every symbol, on glass.
    let r = irect(20, 590, 1260, 780);
    let region = glass::plate_region(r, 24, irect(0, 0, frame.w as i32, frame.h as i32));
    let plate = Plate::new(gpu, region, 22.0)?;
    plate.upload(gpu, &frame.crop(region.l, region.t, region.w() as u32, region.h() as u32).data);
    let s = Surface::offscreen(gpu, r.w() as u32, r.h() as u32, 1.0)?;
    gpu.glass.draw(
        gpu,
        &s.rtv,
        s.w,
        s.h,
        (r.l, r.t),
        Some(&plate),
        &[Shape::new(rect(16.0, 10.0, 1208.0, 164.0), 26.0)],
        &GlassLook::new(0.6, 0.6, dark, 1.0),
    );
    let c = s.canvas(gpu);
    for (i, sym) in Sym::ALL.iter().enumerate() {
        let (cx, cy) = (46.0 + (i % 24) as f32 * 50.0, 44.0 + (i / 24) as f32 * 48.0);
        c.symbol(*sym, Rect::from_center(cx, cy, 28.0, 28.0), ink);
    }
    c.end()?;
    over(frame, &s.read(gpu)?, s.w, s.h, r.l, r.t);
    Ok(())
}
