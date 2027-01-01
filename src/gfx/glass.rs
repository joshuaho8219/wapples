//! The glass material: a blur pyramid over a slice of backdrop (`Plate`) and a pass that draws
//! refracting shapes from it.

use super::*;
use crate::geom::{irect, lerp, smoothstep, Color, IRect, Rect};
use std::cell::{Cell, RefCell};

pub const MAX_SHAPES: usize = 16;
const SRC: &str = include_str!("glass.hlsl");

#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct GlassCb {
    uv_map: [f32; 4],
    tint: [f32; 4],
    lens: [f32; 4],
    light: [f32; 4],
    tone: [f32; 4],
    shade: [f32; 4],
    misc: [f32; 4],
    rects: [[f32; 4]; MAX_SHAPES],
    props: [[f32; 4]; MAX_SHAPES],
}

pub struct Pipeline {
    pub vs: ID3D11VertexShader,
    down: ID3D11PixelShader,
    up: ID3D11PixelShader,
    glass: ID3D11PixelShader,
    blur_cb: ID3D11Buffer,
    glass_cb: ID3D11Buffer,
    pub sampler: ID3D11SamplerState,
}

pub fn constant_buffer(d3d: &ID3D11Device, bytes: usize) -> Result<ID3D11Buffer> {
    let desc = D3D11_BUFFER_DESC {
        ByteWidth: bytes.next_multiple_of(16) as u32,
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
        ..Default::default()
    };
    let mut b = None;
    unsafe { d3d.CreateBuffer(&desc, None, Some(&mut b))? };
    Ok(b.unwrap())
}

pub fn pixel_shader(d3d: &ID3D11Device, src: &str, entry: &str) -> Result<ID3D11PixelShader> {
    let code = shader::compile(src, entry, "ps_4_0")?;
    let mut p = None;
    unsafe { d3d.CreatePixelShader(&code, None, Some(&mut p))? };
    Ok(p.unwrap())
}

impl Pipeline {
    pub fn new(d3d: &ID3D11Device) -> Result<Pipeline> {
        let code = shader::compile(SRC, "vs_full", "vs_4_0")?;
        let mut vs = None;
        let mut sampler = None;
        unsafe {
            d3d.CreateVertexShader(&code, None, Some(&mut vs))?;
            let sd = D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxLOD: f32::MAX,
                ..Default::default()
            };
            d3d.CreateSamplerState(&sd, Some(&mut sampler))?;
        }
        Ok(Pipeline {
            vs: vs.unwrap(),
            down: pixel_shader(d3d, SRC, "ps_down")?,
            up: pixel_shader(d3d, SRC, "ps_up")?,
            glass: pixel_shader(d3d, SRC, "ps_glass")?,
            blur_cb: constant_buffer(d3d, 16)?,
            glass_cb: constant_buffer(d3d, std::mem::size_of::<GlassCb>())?,
            sampler: sampler.unwrap(),
        })
    }

    /// Run a full-surface pixel shader pass.
    pub fn pass(
        &self,
        ctx: &ID3D11DeviceContext,
        ps: &ID3D11PixelShader,
        target: &ID3D11RenderTargetView,
        w: u32,
        h: u32,
        cb: &ID3D11Buffer,
        srvs: &[Option<ID3D11ShaderResourceView>],
    ) {
        unsafe {
            // Unbind inputs first: a texture may be the target of this pass and the source of the last one.
            ctx.PSSetShaderResources(0, Some(&[None, None]));
            ctx.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
            ctx.OMSetBlendState(None, None, u32::MAX);
            ctx.OMSetDepthStencilState(None, 0);
            ctx.RSSetState(None);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]));
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vs, None);
            ctx.GSSetShader(None, None);
            ctx.PSSetShader(ps, None);
            ctx.PSSetConstantBuffers(0, Some(&[Some(cb.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            ctx.PSSetShaderResources(0, Some(srvs));
            ctx.Draw(3, 0);
            ctx.PSSetShaderResources(0, Some(&[None, None]));
            ctx.OMSetRenderTargets(None, None);
        }
    }

    fn blur(&self, ctx: &ID3D11DeviceContext, plate: &Plate) {
        let run = |ps: &ID3D11PixelShader, src: &Tex, dst: &Tex| {
            let cb = [0.5 / src.w as f32, 0.5 / src.h as f32, 1.0f32, 0.0];
            unsafe { ctx.UpdateSubresource(&self.blur_cb, 0, None, cb.as_ptr() as _, 0, 0) };
            self.pass(ctx, ps, &dst.rtv, dst.w, dst.h, &self.blur_cb, &[Some(src.srv.clone()), None]);
        };
        let mut src = &plate.sharp;
        for d in &plate.down {
            run(&self.down, src, d);
            src = d;
        }
        for u in &plate.up {
            run(&self.up, src, u);
            src = u;
        }
    }

    /// Clear `target` and draw `shapes` as one body of glass. `origin` is the surface's top-left in screen pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        gpu: &Gpu,
        target: &ID3D11RenderTargetView,
        w: u32,
        h: u32,
        origin: (i32, i32),
        plate: Option<&Plate>,
        shapes: &[Shape],
        look: &GlassLook,
    ) {
        let shapes = &shapes[..shapes.len().min(MAX_SHAPES)];
        if shapes.is_empty() || look.opacity <= 0.0 {
            unsafe { gpu.ctx.ClearRenderTargetView(target, &[0.0; 4]) };
            return;
        }
        let mut cb = GlassCb {
            uv_map: [0.0, 0.0, 1.0, 1.0],
            tint: [look.tint.r, look.tint.g, look.tint.b, look.amount],
            lens: [look.bezel, look.thickness, look.dispersion, look.frost],
            light: [-0.52, -0.854, look.specular, look.rim],
            tone: [look.saturation, look.brightness, if look.through { 2.0 } else { plate.is_some() as u32 as f32 }, look.glow],
            shade: [look.shadow_sigma.max(0.5), look.shadow, look.shadow_sigma * 0.42, look.opacity],
            misc: [look.merge, shapes.len() as f32, look.outline, 0.0],
            rects: [[0.0; 4]; MAX_SHAPES],
            props: [[0.0; 4]; MAX_SHAPES],
        };
        if let Some(p) = plate {
            cb.uv_map =
                [(origin.0 - p.region.l) as f32, (origin.1 - p.region.t) as f32, 1.0 / p.region.w() as f32, 1.0 / p.region.h() as f32];
        }
        for (i, s) in shapes.iter().enumerate() {
            let r = s.rect;
            let rad = s.radius.min(r.w * 0.5).min(r.h * 0.5).max(0.5);
            // A capsule wants true semicircular ends; everything else gets continuous corners.
            let pill = rad >= r.w.min(r.h) * 0.5 - 0.75;
            cb.rects[i] = [r.cx(), r.cy(), r.w * 0.5, r.h * 0.5];
            cb.props[i] = [rad, if pill { 2.0 } else { 2.55 }, s.presence, 0.0];
        }
        let srvs = [plate.map(|p| p.sharp.srv.clone()), plate.map(|p| p.soft().srv.clone())];
        unsafe { gpu.ctx.UpdateSubresource(&self.glass_cb, 0, None, &cb as *const _ as _, 0, 0) };
        self.pass(&gpu.ctx, &self.glass, target, w, h, &self.glass_cb, &srvs);
    }
}

/// One rounded piece of glass, in surface pixels.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
    pub presence: f32,
}

impl Shape {
    pub fn new(rect: Rect, radius: f32) -> Shape {
        Shape { rect, radius, presence: 1.0 }
    }
}

/// Material parameters in pixels, derived from the user's clarity setting, theme and display scale.
#[derive(Clone, Copy, Debug)]
pub struct GlassLook {
    pub tint: Color,
    pub amount: f32,
    pub frost: f32,
    pub bezel: f32,
    pub thickness: f32,
    pub dispersion: f32,
    pub specular: f32,
    pub rim: f32,
    pub saturation: f32,
    pub brightness: f32,
    pub glow: f32,
    pub shadow_sigma: f32,
    pub shadow: f32,
    pub outline: f32,
    pub merge: f32,
    pub opacity: f32,
    /// What is behind shows by itself, drawn by the compositor, so the glass only adds its colour and light.
    pub through: bool,
}

impl GlassLook {
    /// `tint` 0 is ultra clear, 1 is fully tinted.
    pub fn new(tint: f32, refraction: f32, dark: bool, scale: f32) -> GlassLook {
        let t = tint.clamp(0.0, 1.0);
        let amount = if dark { 0.10 + 0.80 * t.powf(1.05) } else { 0.05 + 0.85 * t.powf(1.1) };
        GlassLook {
            tint: if dark { crate::geom::hex(0x17181d) } else { crate::geom::hex(0xf7f8fb) },
            amount,
            frost: lerp(0.18, 1.0, smoothstep(0.0, 0.55, t)),
            bezel: 17.0 * scale,
            thickness: lerp(2.0, 34.0, refraction) * scale,
            dispersion: 0.16 * refraction,
            specular: if dark { 0.62 } else { 0.80 } * lerp(1.0, 0.72, t),
            rim: 1.35 * scale,
            saturation: lerp(1.30, 1.55, t),
            brightness: if dark { 0.96 } else { 1.03 },
            glow: 0.17,
            shadow_sigma: 13.0 * scale,
            shadow: if dark { 0.38 } else { 0.24 },
            outline: if dark { 0.42 } else { 0.10 },
            merge: 0.0,
            opacity: 1.0,
            through: false,
        }
    }
}

/// A slice of whatever lies behind a glass surface, with a blurred copy.
pub struct Plate {
    /// Screen pixels this plate covers.
    pub region: IRect,
    pub sharp: Tex,
    down: Vec<Tex>,
    up: Vec<Tex>,
    /// Mean luminance, 0..1, for choosing legible text colours.
    pub luma: Cell<f32>,
    last: RefCell<Vec<u8>>,
}

impl Plate {
    /// `blur` is the approximate blur radius in pixels.
    pub fn new(gpu: &Gpu, region: IRect, blur: f32) -> Result<Plate> {
        Plate::scaled(gpu, region, region.w().max(1) as u32, region.h().max(1) as u32, blur)
    }

    /// A plate holding a `w` x `h` image stretched over `region`. `blur` is in image pixels.
    pub fn scaled(gpu: &Gpu, region: IRect, w: u32, h: u32, blur: f32) -> Result<Plate> {
        let levels = ((blur / 3.0).max(2.0).log2().round() as u32).clamp(1, 5);
        let sharp = Tex::new(&gpu.d3d, w, h)?;
        let at = |l: u32| Tex::new(&gpu.d3d, (w >> l).max(2), (h >> l).max(2));
        let down = (1..=levels).map(at).collect::<Result<Vec<_>>>()?;
        let up = (1..levels).rev().map(at).collect::<Result<Vec<_>>>()?;
        Ok(Plate { region, sharp, down, up, luma: Cell::new(0.5), last: RefCell::default() })
    }

    pub fn soft(&self) -> &Tex {
        self.up.last().or(self.down.last()).unwrap_or(&self.sharp)
    }

    /// Replace the contents with tightly packed BGRA pixels covering exactly `region`.
    pub fn upload(&self, gpu: &Gpu, bgra: &[u8]) {
        assert_eq!(bgra.len(), self.sharp.w as usize * self.sharp.h as usize * 4);
        unsafe { gpu.ctx.UpdateSubresource(&self.sharp.tex, 0, None, bgra.as_ptr() as _, self.sharp.w * 4, 0) };
        self.luma.set(mean_luma(bgra));
        self.refresh(gpu);
    }

    /// Whether the contents differ from the last time this was asked, judged on a quarter-size copy.
    /// Redrawing the glass is itself a change to the screen, so without this check a live backdrop
    /// could keep itself awake for ever.
    pub fn changed(&self, gpu: &Gpu) -> bool {
        let Some(px) = self.down.get(1).or(self.down.last()).and_then(|t| t.read(gpu).ok()) else { return true };
        let mut last = self.last.borrow_mut();
        if *last == px {
            return false;
        }
        self.luma.set(mean_luma(&px));
        *last = px;
        true
    }

    /// Rebuild the blurred copy after `sharp` changed.
    pub fn refresh(&self, gpu: &Gpu) {
        gpu.glass.blur(&gpu.ctx, self);
    }
}

pub fn mean_luma(bgra: &[u8]) -> f32 {
    let step = (bgra.len() / 4 / 4096).max(1) * 4;
    let (mut s, mut n) = (0u64, 0u64);
    let mut i = 0;
    while i + 2 < bgra.len() {
        s += bgra[i] as u64 * 18 + bgra[i + 1] as u64 * 183 + bgra[i + 2] as u64 * 55;
        n += 256;
        i += step;
    }
    if n == 0 {
        0.5
    } else {
        s as f32 / n as f32 / 255.0
    }
}

/// Grow a surface rect by the blur margin, but keep it on `screen` so the edges sample real pixels.
pub fn plate_region(surface: IRect, margin: i32, screen: IRect) -> IRect {
    let r = surface.inflate(margin).intersect(&screen);
    if r.is_empty() {
        irect(surface.l, surface.t, surface.l + 1, surface.t + 1)
    } else {
        r
    }
}
