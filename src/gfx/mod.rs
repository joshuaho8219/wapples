//! GPU device, text, and shared drawing resources.

pub mod canvas;
pub mod frost;
pub mod glass;
pub mod image;
pub mod live;
pub mod photo;
pub mod shader;
pub mod surface;
pub mod symbols;
pub mod wallpaper;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;

pub use canvas::{Align, Canvas, Style, Weight};
pub use glass::{GlassLook, Plate, Shape};
pub use surface::Surface;
pub use symbols::Sym;

use crate::settings::FontChoice;
use crate::sys::caption::Caption;

pub struct Gpu {
    pub d3d: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
    pub factory: IDXGIFactory2,
    pub d2d: ID2D1Factory1,
    pub dc: ID2D1DeviceContext,
    pub brush: ID2D1SolidColorBrush,
    pub dwrite: IDWriteFactory,
    pub wic: IWICImagingFactory,
    /// Missing only where DirectComposition is not implemented; surfaces then use layered windows.
    pub dcomp: Option<IDCompositionDevice>,
    pub software: bool,
    pub adapter: String,
    pub round: ID2D1StrokeStyle,
    pub glass: glass::Pipeline,
    pub(crate) fonts: Option<IDWriteFontCollection>,
    font: RefCell<FontChoice>,
    system_family: HSTRING,
    formats: RefCell<HashMap<canvas::FormatKey, IDWriteTextFormat>>,
    symbols: RefCell<HashMap<Sym, symbols::Geometry>>,
}

impl Gpu {
    pub fn new(font: FontChoice) -> Result<Rc<Gpu>> {
        unsafe {
            let (d3d, ctx, software) = create_device()?;
            let dxgi: IDXGIDevice1 = d3d.cast()?;
            let _ = dxgi.SetMaximumFrameLatency(1);
            let adapter = dxgi.GetAdapter()?;
            let desc = adapter.GetDesc()?;
            // "Microsoft Basic Render Driver" is offered as hardware, but it runs on the processor too.
            let software = software || (desc.VendorId, desc.DeviceId) == (0x1414, 0x8c);
            let name_len = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
            let factory: IDXGIFactory2 = adapter.GetParent()?;

            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_dev = d2d.CreateDevice(&dxgi)?;
            let dc = d2d_dev.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            dc.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            dc.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            // Glass is translucent, so sub-pixel text would fringe.
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = dc.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?;
            let round = d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                    transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
                },
                None,
            )?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let dcomp: Option<IDCompositionDevice> = DCompositionCreateDevice(&dxgi).ok();
            let glass = glass::Pipeline::new(&d3d)?;
            let fonts = canvas::load_bundled_fonts(&dwrite).ok();
            let system_family = canvas::system_family(&dwrite);
            Ok(Rc::new(Gpu {
                d3d,
                ctx,
                factory,
                d2d,
                dc,
                brush: brush.cast()?,
                dwrite,
                wic,
                dcomp,
                software,
                adapter: String::from_utf16_lossy(&desc.Description[..name_len]),
                round: round.cast()?,
                glass,
                fonts,
                font: RefCell::new(font),
                system_family,
                formats: RefCell::new(HashMap::new()),
                symbols: RefCell::new(HashMap::new()),
            }))
        }
    }

    pub fn set_font(&self, f: FontChoice) {
        if *self.font.borrow() != f {
            *self.font.borrow_mut() = f;
            self.formats.borrow_mut().clear();
        }
    }

    /// The interface typeface, for printing away from the graphics card.
    pub fn caption(&self) -> Caption {
        let fonts = self.fonts.clone().filter(|_| *self.font.borrow() == FontChoice::Inter);
        let family = if fonts.is_some() { HSTRING::from("Inter") } else { self.system_family.clone() };
        Caption { dwrite: self.dwrite.clone(), family, fonts }
    }

    /// True when the GPU was reset or removed and every resource must be rebuilt.
    pub fn lost(&self) -> bool {
        unsafe { self.d3d.GetDeviceRemovedReason().is_err() }
    }

    /// Let the driver drop cached allocations once a burst of UI has closed.
    pub fn trim(&self) {
        unsafe {
            self.ctx.ClearState();
            self.ctx.Flush();
            if let Ok(d) = self.d3d.cast::<IDXGIDevice3>() {
                d.Trim();
            }
        }
    }
}

/// Set before the first `Gpu` is made in a process that plays films.
pub static FILMS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

unsafe fn create_device() -> Result<(ID3D11Device, ID3D11DeviceContext, bool)> {
    if FILMS.load(std::sync::atomic::Ordering::Relaxed) {
        // Not every graphics card can do this, and then the others below will do.
        if let Ok(d) = create_with(D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT) {
            return Ok(d);
        }
    }
    create_with(D3D11_CREATE_DEVICE_BGRA_SUPPORT)
}

unsafe fn create_with(flags: D3D11_CREATE_DEVICE_FLAG) -> Result<(ID3D11Device, ID3D11DeviceContext, bool)> {
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let mut last = Error::from(E_FAIL);
    for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
        // Older runtimes reject the whole list if they do not know 11.1.
        for skip in [0, 1] {
            let (mut dev, mut ctx) = (None, None);
            match D3D11CreateDevice(
                None,
                driver,
                HMODULE::default(),
                flags,
                Some(&levels[skip..]),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            ) {
                Ok(()) => return Ok((dev.unwrap(), ctx.unwrap(), driver == D3D_DRIVER_TYPE_WARP)),
                Err(e) => last = e,
            }
        }
    }
    Err(last)
}

/// A texture that can be both rendered to and sampled.
pub struct Tex {
    pub tex: ID3D11Texture2D,
    pub srv: ID3D11ShaderResourceView,
    pub rtv: ID3D11RenderTargetView,
    pub w: u32,
    pub h: u32,
}

impl Tex {
    pub fn new(d3d: &ID3D11Device, w: u32, h: u32) -> Result<Tex> {
        let (w, h) = (w.max(1), h.max(1));
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            ..Default::default()
        };
        unsafe {
            let (mut tex, mut srv, mut rtv) = (None, None, None);
            d3d.CreateTexture2D(&desc, None, Some(&mut tex))?;
            let tex: ID3D11Texture2D = tex.unwrap();
            d3d.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
            d3d.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
            Ok(Tex { tex, srv: srv.unwrap(), rtv: rtv.unwrap(), w, h })
        }
    }

    /// Copy the pixels back to the CPU as tightly packed BGRA.
    pub fn read(&self, gpu: &Gpu) -> Result<Vec<u8>> {
        read_texture(&gpu.d3d, &gpu.ctx, &self.tex, self.w, self.h)
    }
}

pub fn staging(d3d: &ID3D11Device, w: u32, h: u32) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w.max(1),
        Height: h.max(1),
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_STAGING,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        ..Default::default()
    };
    unsafe {
        let mut t = None;
        d3d.CreateTexture2D(&desc, None, Some(&mut t))?;
        Ok(t.unwrap())
    }
}

/// Map a staging texture and hand each row to `f`.
pub fn map_rows(ctx: &ID3D11DeviceContext, st: &ID3D11Texture2D, w: u32, h: u32, mut f: impl FnMut(usize, &[u8])) -> Result<()> {
    unsafe {
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(st, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        for y in 0..h as usize {
            let row = std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), w as usize * 4);
            f(y, row);
        }
        ctx.Unmap(st, 0);
    }
    Ok(())
}

pub fn read_texture(d3d: &ID3D11Device, ctx: &ID3D11DeviceContext, tex: &ID3D11Texture2D, w: u32, h: u32) -> Result<Vec<u8>> {
    let st = staging(d3d, w, h)?;
    unsafe { ctx.CopyResource(&st, tex) };
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    map_rows(ctx, &st, w, h, |_, row| out.extend_from_slice(row))?;
    Ok(out)
}
