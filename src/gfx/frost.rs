//! A blurred view of whatever lies behind a window, for the glass in our apps' own windows.
//!
//! Windows' compositor draws it, from what is there at that moment: other programs, or a wallpaper that
//! moves. It stays in step while the window is dragged, costs this process nothing, and can be seen in
//! screenshots like any other part of the window. What it cannot do is bend the picture at the edges,
//! so the dock and the menus look at the screen themselves instead (see `live`).

use std::cell::OnceCell;
use windows::core::*;
use windows::Foundation::{IPropertyValue, PropertyValue};
use windows::Graphics::Effects::*;
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::*;
use windows::Win32::System::WinRT::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

crate::late! { "coremessaging.dll"
    fn CreateDispatcherQueueController(o: DispatcherQueueOptions, to: *mut *mut core::ffi::c_void) -> HRESULT = E_NOTIMPL;
}

/// What a thread needs once, however many windows it has.
struct Studio {
    compositor: Compositor,
    _queue: DispatcherQueueController,
}

thread_local! {
    static STUDIO: OnceCell<Option<Studio>> = const { OnceCell::new() };
}

/// Blur in DIPs. Windows blurs a little by itself before that.
const BLUR: f32 = 24.0;
const SATURATION: f32 = 1.5;

impl Studio {
    fn open() -> Result<Studio> {
        let options = DispatcherQueueOptions {
            dwSize: size_of::<DispatcherQueueOptions>() as u32,
            threadType: DQTYPE_THREAD_CURRENT,
            apartmentType: DQTAT_COM_NONE,
        };
        let mut queue = std::ptr::null_mut();
        let queue = unsafe {
            CreateDispatcherQueueController(options, &mut queue).ok()?;
            DispatcherQueueController::from_raw(queue)
        };
        Ok(Studio { compositor: Compositor::new()?, _queue: queue })
    }

    /// What is behind a window, in softer and stronger colours.
    fn brush(&self, scale: f32) -> Result<CompositionEffectBrush> {
        let behind: IGraphicsEffectSource = CompositionEffectSourceParameter::Create(&HSTRING::from("behind"))?.cast()?;
        let vivid = Effect::make(SATURATE, vec![Value::Number(SATURATION)], behind);
        // Deviation, a balance between speed and quality, and edges that do not fade to nothing.
        let soft = Effect::make(BLUR_ID, vec![Value::Number(BLUR * scale), Value::Choice(1), Value::Choice(1)], vivid.cast()?);
        let brush = self.compositor.CreateEffectFactory(&soft)?.CreateBrush()?;
        brush.SetSourceParameter(&HSTRING::from("behind"), &self.compositor.CreateHostBackdropBrush()?)?;
        Ok(brush)
    }
}

/// The pane behind one window's contents.
pub struct Frost {
    _target: DesktopWindowTarget,
    pane: SpriteVisual,
    shape: CompositionRoundedRectangleGeometry,
}

impl Frost {
    /// `scale` is the number of pixels per DIP.
    pub fn new(hwnd: HWND, scale: f32) -> Result<Frost> {
        STUDIO.with(|s| {
            let s = s.get_or_init(|| Studio::open().map_err(|e| crate::log!("no live backdrop here: {e}")).ok());
            let s = s.as_ref().ok_or(E_NOTIMPL)?;
            let compositor = &s.compositor;
            allow(hwnd)?;
            let interop: ICompositorDesktopInterop = compositor.cast()?;
            // Underneath the picture that the window's own contents are drawn in.
            let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false)? };
            let pane = compositor.CreateSpriteVisual()?;
            pane.SetBrush(&s.brush(scale)?)?;
            let shape = compositor.CreateRoundedRectangleGeometry()?;
            pane.SetClip(&compositor.CreateGeometricClipWithGeometry(&shape)?)?;
            target.SetRoot(&pane)?;
            Ok(Frost { _target: target, pane, shape })
        })
    }

    /// Fill a window of this size, whose corners are rounded, and whose inside begins here.
    pub fn fit(&self, at: (i32, i32), w: f32, h: f32, radius: f32) {
        let _ = self.pane.SetOffset(Vector3 { X: at.0 as f32, Y: at.1 as f32, Z: 0.0 });
        let size = Vector2 { X: w, Y: h };
        let _ = self.pane.SetSize(size);
        let _ = self.shape.SetSize(size);
        let _ = self.shape.SetCornerRadius(Vector2 { X: radius, Y: radius });
    }
}

/// Have Windows let this window see what is behind it.
fn allow(hwnd: HWND) -> Result<()> {
    if crate::sys::win::os_build() >= 22000 {
        let on = BOOL::from(true);
        return unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4) };
    }
    const HOST_BACKDROP: u32 = 5;
    const ACCENT_POLICY: u32 = 19;
    let policy = [HOST_BACKDROP, 0, 0, 0];
    crate::sys::win::set_composition(hwnd, ACCENT_POLICY, &policy).then_some(()).ok_or(E_FAIL.into())
}

// ---- Effects --------------------------------------------------------------------------------------

const BLUR_ID: GUID = GUID::from_u128(0x1feb6d69_2fe6_4ac9_8c58_1d7f93e7a6a5);
const SATURATE: GUID = GUID::from_u128(0x5cb2d9cf_327d_459f_a0ce_40c0b2086bf7);

enum Value {
    Number(f32),
    Choice(u32),
}

/// One of Direct2D's effects, described to the compositor.
#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    id: GUID,
    values: Vec<Value>,
    source: IGraphicsEffectSource,
}

impl Effect {
    fn make(id: GUID, values: Vec<Value>, source: IGraphicsEffectSource) -> IGraphicsEffect {
        Effect { id, values, source }.into()
    }
}

impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Ok(())
    }
}

impl IGraphicsEffectSource_Impl for Effect_Impl {}

impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(&self, _: &PCWSTR, _: *mut u32, _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING) -> Result<()> {
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, i: u32) -> Result<IPropertyValue> {
        match self.values.get(i as usize).ok_or(E_BOUNDS)? {
            Value::Number(n) => PropertyValue::CreateSingle(*n)?,
            Value::Choice(n) => PropertyValue::CreateUInt32(*n)?,
        }
        .cast()
    }
    fn GetSource(&self, i: u32) -> Result<IGraphicsEffectSource> {
        if i == 0 {
            Ok(self.source.clone())
        } else {
            Err(E_BOUNDS.into())
        }
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}
