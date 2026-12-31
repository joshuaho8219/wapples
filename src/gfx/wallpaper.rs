//! Built-in wallpapers. They are computed on the GPU at the display's exact size, so the program
//! carries no image files.

use super::*;
use crate::geom::hex;

pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    seed: f32,
    light: [u32; 6],
    dark: [u32; 6],
}

pub const THEMES: [Theme; 5] = [
    Theme {
        id: "orchard",
        name: "Orchard",
        seed: 0.7,
        light: [0xffd9b8, 0xffb39a, 0xf58fa6, 0xc79be8, 0xd9708f, 0xfff1dc],
        dark: [0x3a1c4a, 0x7a2c52, 0xb24a4e, 0x2a2560, 0x120c24, 0xffa877],
    },
    Theme {
        id: "lagoon",
        name: "Lagoon",
        seed: 3.4,
        light: [0xc9f2ea, 0x8fdbe4, 0x6db8ee, 0x9fb0f4, 0x3f93b5, 0xf4fffb],
        dark: [0x0c3f55, 0x0f6a7a, 0x1c4d97, 0x1a2560, 0x050f1c, 0x5fe6d6],
    },
    Theme {
        id: "meadow",
        name: "Meadow",
        seed: 5.1,
        light: [0xe9f3b4, 0xb5e29a, 0x86cfae, 0x8fc4e0, 0x4f9d7c, 0xfffde4],
        dark: [0x1d4a2e, 0x2f7a4a, 0x14605f, 0x173a55, 0x07140f, 0xd2ee7a],
    },
    Theme {
        id: "ember",
        name: "Ember",
        seed: 1.9,
        light: [0xffe0a3, 0xffbb7a, 0xff9270, 0xf08fa8, 0xd8644f, 0xfff6da],
        dark: [0x7a2a1a, 0xb8472a, 0x8a2347, 0x3c1a46, 0x180a0c, 0xffb45a],
    },
    Theme {
        id: "slate",
        name: "Slate",
        seed: 4.2,
        light: [0xe6eaf0, 0xc6cfdb, 0xaebccd, 0xd3d3e2, 0x8493a7, 0xffffff],
        dark: [0x262d38, 0x3a4657, 0x2b3550, 0x1c212b, 0x0a0c10, 0x9db6d6],
    },
];

pub fn theme(id: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|t| t.id == id)
}

pub fn render(gpu: &Gpu, t: &Theme, dark: bool, w: u32, h: u32) -> Result<Tex> {
    let ps = glass::pixel_shader(&gpu.d3d, include_str!("wall.hlsl"), "ps_wall")?;
    let cb = glass::constant_buffer(&gpu.d3d, 7 * 16)?;
    let mut d = [0f32; 28];
    for (i, c) in (if dark { t.dark } else { t.light }).iter().enumerate() {
        let c = hex(*c);
        d[i * 4..i * 4 + 4].copy_from_slice(&[c.r, c.g, c.b, 1.0]);
    }
    d[24..28].copy_from_slice(&[w as f32 / h.max(1) as f32, t.seed, if dark { 0.75 } else { 1.0 }, 1.5 / 255.0]);
    let tex = Tex::new(&gpu.d3d, w, h)?;
    unsafe { gpu.ctx.UpdateSubresource(&cb, 0, None, d.as_ptr() as _, 0, 0) };
    gpu.glass.pass(&gpu.ctx, &ps, &tex.rtv, w, h, &cb, &[None, None]);
    Ok(tex)
}
