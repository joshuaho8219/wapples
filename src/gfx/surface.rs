//! A window's drawable contents. On Windows this is a DirectComposition swap chain with
//! per-pixel alpha; where that is unavailable it falls back to a layered window.

use super::*;
use crate::geom::IRect;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Set when the graphics driver was reset or updated and everything on the GPU is gone.
pub static LOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

enum Out {
    Comp { swap: IDXGISwapChain1, _target: IDCompositionTarget, visual: IDCompositionVisual },
    Layered { staging: ID3D11Texture2D, dib: Dib },
    Offscreen,
}

pub struct Surface {
    pub w: u32,
    pub h: u32,
    /// Device pixels per DIP.
    pub scale: f32,
    hwnd: HWND,
    tex: ID3D11Texture2D,
    pub rtv: ID3D11RenderTargetView,
    pub bmp: ID2D1Bitmap1,
    out: Out,
}

impl Surface {
    pub fn new(gpu: &Gpu, hwnd: HWND, w: u32, h: u32, scale: f32) -> Result<Surface> {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            if let Some(dcomp) = &gpu.dcomp {
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: w,
                    Height: h,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                    AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                    ..Default::default()
                };
                let swap = gpu.factory.CreateSwapChainForComposition(&gpu.d3d, &desc, None)?;
                let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
                let visual = dcomp.CreateVisual()?;
                visual.SetContent(&swap)?;
                target.SetRoot(&visual)?;
                dcomp.Commit()?;
                let tex: ID3D11Texture2D = swap.GetBuffer(0)?;
                return Self::finish(gpu, hwnd, w, h, scale, tex, Out::Comp { swap, _target: target, visual });
            }
        }
        let tex = Tex::new(&gpu.d3d, w, h)?.tex;
        let out = Out::Layered { staging: staging(&gpu.d3d, w, h)?, dib: Dib::new(w as i32, h as i32)? };
        Self::finish(gpu, hwnd, w, h, scale, tex, out)
    }

    pub fn offscreen(gpu: &Gpu, w: u32, h: u32, scale: f32) -> Result<Surface> {
        let tex = Tex::new(&gpu.d3d, w, h)?.tex;
        Self::finish(gpu, HWND::default(), w, h, scale, tex, Out::Offscreen)
    }

    fn finish(gpu: &Gpu, hwnd: HWND, w: u32, h: u32, scale: f32, tex: ID3D11Texture2D, out: Out) -> Result<Surface> {
        unsafe {
            let mut rtv = None;
            gpu.d3d.CreateRenderTargetView(&tex, None, Some(&mut rtv))?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut desc);
            // What is shown by the compositor can only be drawn on, and the rest can be drawn with as well.
            let canvas = desc.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32 == 0;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: if canvas {
                    D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW
                } else {
                    D2D1_BITMAP_OPTIONS_TARGET
                },
                ..Default::default()
            };
            let bmp = gpu.dc.CreateBitmapFromDxgiSurface(&tex.cast::<IDXGISurface>()?, Some(&props))?;
            Ok(Surface { w, h, scale, hwnd, tex, rtv: rtv.unwrap(), bmp, out })
        }
    }

    /// Change size in place, which unlike starting over never leaves the window empty for a moment.
    pub fn resize(&mut self, gpu: &Gpu, w: u32, h: u32, scale: f32) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        match &self.out {
            Out::Comp { swap, .. } => unsafe {
                let swap = swap.clone();
                // Every reference to the old buffers has to go before they can be replaced.
                let spare = Tex::new(&gpu.d3d, 1, 1)?;
                let Surface { bmp, .. } = Self::finish(gpu, self.hwnd, 1, 1, 1.0, spare.tex.clone(), Out::Offscreen)?;
                (self.tex, self.rtv, self.bmp) = (spare.tex.clone(), spare.rtv.clone(), bmp);
                gpu.ctx.ClearState();
                gpu.ctx.Flush();
                swap.ResizeBuffers(0, w, h, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
                let tex: ID3D11Texture2D = swap.GetBuffer(0)?;
                let s = Self::finish(gpu, self.hwnd, w, h, scale, tex, Out::Offscreen)?;
                (self.tex, self.rtv, self.bmp) = (s.tex.clone(), s.rtv.clone(), s.bmp.clone());
                (self.w, self.h, self.scale) = (w, h, scale);
                Ok(())
            },
            _ => {
                *self = Surface::new(gpu, self.hwnd, w, h, scale)?;
                Ok(())
            }
        }
    }

    /// Show it this far from the corner of its window that the compositor counts from.
    pub fn shift(&self, gpu: &Gpu, by: (i32, i32)) {
        if let (Out::Comp { visual, .. }, Some(dcomp)) = (&self.out, &gpu.dcomp) {
            unsafe {
                let _ = visual.SetOffsetX2(by.0 as f32);
                let _ = visual.SetOffsetY2(by.1 as f32);
                let _ = dcomp.Commit();
            }
        }
    }

    /// All of it in one colour.
    pub fn fill(&self, gpu: &Gpu, c: [f32; 4]) {
        unsafe { gpu.ctx.ClearRenderTargetView(&self.rtv, &c) };
    }

    pub fn clear(&self, gpu: &Gpu) {
        unsafe { gpu.ctx.ClearRenderTargetView(&self.rtv, &[0.0; 4]) };
    }

    /// Start drawing content in DIPs on top of whatever the surface already holds.
    pub fn canvas<'a>(&self, gpu: &'a Gpu) -> Canvas<'a> {
        Canvas::begin(gpu, &self.bmp, self.scale)
    }

    pub fn present(&self, gpu: &Gpu) -> Result<()> {
        match &self.out {
            // Pacing is done once per frame by the main loop, so several windows never queue behind each other.
            Out::Comp { swap, .. } => unsafe {
                let r = swap.Present(0, DXGI_PRESENT(0));
                if r == DXGI_ERROR_DEVICE_REMOVED || r == DXGI_ERROR_DEVICE_RESET {
                    LOST.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                r.ok()
            },
            Out::Layered { staging, dib } => {
                unsafe { gpu.ctx.CopyResource(staging, &self.tex) };
                let stride = self.w as usize * 4;
                map_rows(&gpu.ctx, staging, self.w, self.h, |y, row| dib.row(y, stride).copy_from_slice(row))?;
                dib.push_to_layered(self.hwnd, 255)
            }
            Out::Offscreen => Ok(()),
        }
    }

    pub fn read(&self, gpu: &Gpu) -> Result<Vec<u8>> {
        read_texture(&gpu.d3d, &gpu.ctx, &self.tex, self.w, self.h)
    }
}

/// A top-down 32-bit bitmap selected into its own memory DC.
pub struct Dib {
    pub dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    pub w: i32,
    pub h: i32,
}

impl Dib {
    pub fn new(w: i32, h: i32) -> Result<Dib> {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let bmp = match CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let old = SelectObject(dc, bmp.into());
            Ok(Dib { dc, bmp, old, bits: bits as *mut u8, w, h })
        }
    }

    pub fn pixels(&self) -> &[u8] {
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, self.w as usize * self.h as usize * 4)
        }
    }

    #[allow(clippy::mut_from_ref)]
    pub fn row(&self, y: usize, stride: usize) -> &mut [u8] {
        assert!(y < self.h as usize && stride == self.w as usize * 4);
        unsafe { std::slice::from_raw_parts_mut(self.bits.add(y * stride), stride) }
    }

    pub fn write(&self, bgra: &[u8]) {
        let n = self.w as usize * self.h as usize * 4;
        assert!(bgra.len() >= n);
        unsafe { std::ptr::copy_nonoverlapping(bgra.as_ptr(), self.bits, n) };
    }

    /// Show this bitmap as the contents of a layered window, keeping its position.
    pub fn push_to_layered(&self, hwnd: HWND, alpha: u8) -> Result<()> {
        unsafe {
            let size = SIZE { cx: self.w, cy: self.h };
            let src = POINT::default();
            let blend =
                BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, None, None, Some(&size), Some(self.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA)
        }
    }

    /// The same, moving the window as well. Contents, size and place all change in one step.
    pub fn push_at(&self, hwnd: HWND, at: (i32, i32)) -> Result<()> {
        unsafe {
            let (size, src) = (SIZE { cx: self.w, cy: self.h }, POINT::default());
            let to = POINT { x: at.0, y: at.1 };
            let blend =
                BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, None, Some(&to), Some(&size), Some(self.dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA)
        }
    }

    /// Copy a rectangle of the composited screen into this bitmap.
    pub fn grab_screen(&self, r: IRect) -> Result<()> {
        unsafe {
            let screen = GetDC(None);
            let ok = BitBlt(self.dc, 0, 0, self.w, self.h, Some(screen), r.l, r.t, SRCCOPY);
            ReleaseDC(None, screen);
            ok
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.dc);
        }
    }
}
