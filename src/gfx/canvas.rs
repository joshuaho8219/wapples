//! Drawing helpers over Direct2D, in DIPs. A `Canvas` lives for one frame.

use super::*;
use crate::geom::{rect, Color, Rect};
use std::mem::ManuallyDrop;
use windows_numerics::{Matrix3x2, Vector2};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
    Semi,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub size: f32,
    pub weight: Weight,
    pub align: Align,
    /// Wrap to several lines instead of trimming one line with an ellipsis.
    pub wrap: bool,
    /// Fixed-width digits, so clocks and counters do not jitter.
    pub tabular: bool,
}

impl Style {
    pub const fn new(size: f32) -> Style {
        Style { size, weight: Weight::Regular, align: Align::Left, wrap: false, tabular: false }
    }
    pub const fn medium(mut self) -> Style {
        self.weight = Weight::Medium;
        self
    }
    pub const fn semi(mut self) -> Style {
        self.weight = Weight::Semi;
        self
    }
    pub const fn center(mut self) -> Style {
        self.align = Align::Center;
        self
    }
    pub const fn right(mut self) -> Style {
        self.align = Align::Right;
        self
    }
    pub const fn wrapped(mut self) -> Style {
        self.wrap = true;
        self
    }
    pub const fn tabular(mut self) -> Style {
        self.tabular = true;
        self
    }
}

pub type FormatKey = (u32, Weight, Align, bool);

pub struct Canvas<'a> {
    pub gpu: &'a Gpu,
    scale: f32,
    opacity: f32,
    clips: u32,
}

fn d2r(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

impl<'a> Canvas<'a> {
    pub fn begin(gpu: &'a Gpu, target: &ID2D1Bitmap1, scale: f32) -> Canvas<'a> {
        unsafe {
            gpu.dc.SetTarget(target);
            gpu.dc.BeginDraw();
        }
        let c = Canvas { gpu, scale, opacity: 1.0, clips: 0 };
        c.apply();
        c
    }

    fn apply(&self) {
        let m = Matrix3x2 { M11: self.scale, M12: 0.0, M21: 0.0, M22: self.scale, M31: 0.0, M32: 0.0 };
        unsafe { self.gpu.dc.SetTransform(&m) };
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// Multiplies the alpha of everything drawn afterwards.
    pub fn set_opacity(&mut self, o: f32) {
        self.opacity = o.clamp(0.0, 1.0);
    }

    pub fn end(mut self) -> Result<()> {
        while self.clips > 0 {
            self.pop_clip();
        }
        unsafe {
            let r = self.gpu.dc.EndDraw(None, None);
            self.gpu.dc.SetTarget(None);
            r
        }
    }

    fn ink(&self, c: Color) -> &ID2D1SolidColorBrush {
        let b = &self.gpu.brush;
        unsafe { b.SetColor(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a * self.opacity }) };
        b
    }

    pub fn fill(&self, r: Rect, c: Color) {
        unsafe { self.gpu.dc.FillRectangle(&d2r(r), self.ink(c)) };
    }

    pub fn fill_round(&self, r: Rect, rad: f32, c: Color) {
        let rad = rad.min(r.w * 0.5).min(r.h * 0.5);
        unsafe { self.gpu.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: d2r(r), radiusX: rad, radiusY: rad }, self.ink(c)) };
    }

    pub fn stroke_round(&self, r: Rect, rad: f32, width: f32, c: Color) {
        let i = r.inset(width * 0.5, width * 0.5);
        let rad = (rad - width * 0.5).max(0.0).min(i.w * 0.5).min(i.h * 0.5);
        unsafe {
            self.gpu.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: d2r(i), radiusX: rad, radiusY: rad }, self.ink(c), width, None)
        };
    }

    pub fn circle(&self, cx: f32, cy: f32, r: f32, c: Color) {
        unsafe { self.gpu.dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r }, self.ink(c)) };
    }

    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, c: Color) {
        unsafe { self.gpu.dc.DrawLine(Vector2 { X: x0, Y: y0 }, Vector2 { X: x1, Y: y1 }, self.ink(c), width, &self.gpu.round) };
    }

    /// Vertical fade between two colours, drawn as one-DIP bands. Meant for faint scrims.
    pub fn fade_down(&self, r: Rect, top: Color, bottom: Color) {
        let n = r.h.ceil().max(1.0) as i32;
        for i in 0..n {
            let band = rect(r.x, r.y + i as f32, r.w, 1.0f32.min(r.h - i as f32)).snap(self.scale);
            self.fill(band, top.mix(bottom, (i as f32 + 0.5) / n as f32));
        }
    }

    /// Leave nothing at all here, not even glass.
    pub fn punch(&self, r: Rect) {
        unsafe {
            self.gpu.dc.PushAxisAlignedClip(&d2r(r), D2D1_ANTIALIAS_MODE_ALIASED);
            self.gpu.dc.Clear(None);
            self.gpu.dc.PopAxisAlignedClip();
        }
    }

    pub fn push_clip(&mut self, r: Rect) {
        unsafe { self.gpu.dc.PushAxisAlignedClip(&d2r(r), D2D1_ANTIALIAS_MODE_ALIASED) };
        self.clips += 1;
    }

    pub fn pop_clip(&mut self) {
        if self.clips > 0 {
            unsafe { self.gpu.dc.PopAxisAlignedClip() };
            self.clips -= 1;
        }
    }

    pub fn bitmap(&self, b: &ID2D1Bitmap1, r: Rect, opacity: f32) {
        unsafe { self.gpu.dc.DrawBitmap(b, Some(&d2r(r)), opacity * self.opacity, D2D1_INTERPOLATION_MODE_LINEAR, None, None) };
    }

    /// Draw a picture turned, flipped or sized by `m`, which goes from its pixels to DIPs.
    pub fn picture(&self, b: &ID2D1Bitmap1, m: &[f32; 6]) {
        // Far apart pixels are to be seen as what they are, and everything else as smooth as can be.
        let big = (m[0] * m[3] - m[1] * m[2]).abs().sqrt() * self.scale;
        self.place(b, m, if big > 3.0 { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC });
    }

    /// The same for one that is gone in an instant, as in a film.
    pub fn live(&self, b: &ID2D1Bitmap1, m: &[f32; 6]) {
        self.place(b, m, D2D1_INTERPOLATION_MODE_LINEAR);
    }

    fn place(&self, b: &ID2D1Bitmap1, m: &[f32; 6], how: D2D1_INTERPOLATION_MODE) {
        let k = self.scale;
        unsafe {
            let t = Matrix3x2 { M11: m[0] * k, M12: m[1] * k, M21: m[2] * k, M22: m[3] * k, M31: m[4] * k, M32: m[5] * k };
            self.gpu.dc.SetTransform(&t);
            let s = b.GetPixelSize();
            let r = D2D_RECT_F { left: 0.0, top: 0.0, right: s.width as f32, bottom: s.height as f32 };
            self.gpu.dc.DrawBitmap(b, Some(&r), self.opacity, how, None, None);
        }
        self.apply();
    }

    /// A line through many points, as one piece even where it crosses itself.
    pub fn path(&self, points: &[(f32, f32)], width: f32, c: Color) {
        let Some(first) = points.first() else { return };
        if points.len() == 1 {
            return self.circle(first.0, first.1, width * 0.5, c);
        }
        let v = |p: &(f32, f32)| Vector2 { X: p.0, Y: p.1 };
        unsafe {
            let Ok(g) = self.gpu.d2d.CreatePathGeometry() else { return };
            let Ok(s) = g.Open() else { return };
            s.BeginFigure(v(first), D2D1_FIGURE_BEGIN_HOLLOW);
            // Through the middle between each two points, with the points themselves pulling at it.
            for w in points.windows(2).skip(1) {
                let mid = ((w[0].0 + w[1].0) * 0.5, (w[0].1 + w[1].1) * 0.5);
                s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(&w[0]), point2: v(&mid) });
            }
            s.AddLine(v(&points[points.len() - 1]));
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            if s.Close().is_ok() {
                self.gpu.dc.DrawGeometry(&g, self.ink(c), width, &self.gpu.round);
            }
        }
    }

    /// Take away what was drawn outside the round corners of `r`.
    pub fn cut_corners(&self, r: Rect, rad: f32) {
        let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
        unsafe {
            let dc = &self.gpu.dc;
            dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
            for (x, y, sx, sy) in
                [(r.x, r.y, 1.0, 1.0), (r.right(), r.y, -1.0, 1.0), (r.right(), r.bottom(), -1.0, -1.0), (r.x, r.bottom(), 1.0, -1.0)]
            {
                let Ok(g) = self.gpu.d2d.CreatePathGeometry() else { break };
                let Ok(s) = g.Open() else { break };
                // A little further out than the window, or a hair of it would stay along the edge.
                s.BeginFigure(v(x - sx, y - sy), D2D1_FIGURE_BEGIN_FILLED);
                s.AddLine(v(x + sx * rad, y - sy));
                s.AddLine(v(x + sx * rad, y));
                s.AddArc(&D2D1_ARC_SEGMENT {
                    point: v(x, y + sy * rad),
                    size: D2D_SIZE_F { width: rad, height: rad },
                    rotationAngle: 0.0,
                    sweepDirection: if sx * sy > 0.0 { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_CLOCKWISE },
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                s.AddLine(v(x - sx, y + sy * rad));
                s.EndFigure(D2D1_FIGURE_END_CLOSED);
                if s.Close().is_ok() {
                    dc.FillGeometry(&g, self.ink(Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }), None);
                }
            }
            dc.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_SOURCE_OVER);
        }
    }

    pub fn oval(&self, r: Rect, width: f32, c: Color) {
        let e = D2D1_ELLIPSE { point: Vector2 { X: r.cx(), Y: r.cy() }, radiusX: r.w * 0.5, radiusY: r.h * 0.5 };
        unsafe { self.gpu.dc.DrawEllipse(&e, self.ink(c), width, None) };
    }

    /// Fill a rounded rect with an image scaled to cover it.
    pub fn bitmap_round(&self, b: &ID2D1Bitmap1, r: Rect, rad: f32, opacity: f32) {
        unsafe {
            let s = b.GetSize();
            let k = (r.w / s.width.max(1.0)).max(r.h / s.height.max(1.0));
            let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: r.cx() - s.width * k * 0.5, M32: r.cy() - s.height * k * 0.5 };
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_INTERPOLATION_MODE_LINEAR,
            };
            let bp = D2D1_BRUSH_PROPERTIES { opacity: opacity * self.opacity, transform: m };
            if let Ok(br) = self.gpu.dc.CreateBitmapBrush(b, Some(&props), Some(&bp)) {
                let rad = rad.min(r.w * 0.5).min(r.h * 0.5);
                self.gpu.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: d2r(r), radiusX: rad, radiusY: rad }, &br);
            }
        }
    }

    pub fn symbol(&self, s: Sym, r: Rect, c: Color) {
        self.symbol_w(s, r, c, 1.0)
    }

    /// Draw a symbol with its line weight multiplied by `weight`.
    pub fn symbol_w(&self, s: Sym, r: Rect, c: Color, weight: f32) {
        let mut cache = self.gpu.symbols.borrow_mut();
        let g = cache.entry(s).or_insert_with(|| symbols::build(&self.gpu.d2d, s));
        let k = r.w.min(r.h) / 24.0;
        let (ox, oy) = (r.cx() - 12.0 * k, r.cy() - 12.0 * k);
        let sc = self.scale;
        let m = Matrix3x2 { M11: k * sc, M12: 0.0, M21: 0.0, M22: k * sc, M31: ox * sc, M32: oy * sc };
        unsafe {
            let dc = &self.gpu.dc;
            dc.SetTransform(&m);
            if let Some(f) = &g.fill {
                dc.FillGeometry(f, self.ink(c), None);
            }
            if let Some(l) = &g.line {
                dc.DrawGeometry(l, self.ink(c), g.width * weight, &self.gpu.round);
            }
        }
        self.apply();
    }

    fn format(&self, st: &Style) -> Result<IDWriteTextFormat> {
        let gpu = self.gpu;
        let key: FormatKey = ((st.size * 64.0) as u32, st.weight, st.align, st.wrap);
        if let Some(f) = gpu.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        let weight = match st.weight {
            Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
            Weight::Medium => DWRITE_FONT_WEIGHT_MEDIUM,
            Weight::Semi => DWRITE_FONT_WEIGHT_SEMI_BOLD,
        };
        let bundled = gpu.fonts.as_ref().filter(|_| *gpu.font.borrow() == FontChoice::Inter);
        let family = if bundled.is_some() { HSTRING::from("Inter") } else { gpu.system_family.clone() };
        unsafe {
            let f = gpu.dwrite.CreateTextFormat(
                &family,
                bundled,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                st.size,
                w!(""),
            )?;
            f.SetTextAlignment(match st.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            if st.wrap {
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                let _ = f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, st.size * 1.36, st.size * 1.08);
            } else {
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let dots = gpu.dwrite.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(
                    &DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 },
                    &dots,
                )?;
            }
            gpu.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }

    pub fn layout(&self, s: &str, st: &Style, w: f32, h: f32) -> Option<IDWriteTextLayout> {
        let u: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let f = self.format(st).ok()?;
            let l = self.gpu.dwrite.CreateTextLayout(&u, &f, w.max(0.0), h.max(0.0)).ok()?;
            if st.tabular {
                if let Ok(t) = self.gpu.dwrite.CreateTypography() {
                    let _ = t.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 });
                    let _ = l.SetTypography(&t, DWRITE_TEXT_RANGE { startPosition: 0, length: u.len() as u32 });
                }
            }
            Some(l)
        }
    }

    /// Draw text in `r`. Single lines are centred vertically and trimmed with an ellipsis.
    pub fn text(&self, s: &str, r: Rect, st: Style, c: Color) {
        if s.is_empty() || r.w <= 0.0 {
            return;
        }
        if let Some(l) = self.layout(s, &st, r.w, r.h) {
            unsafe { self.gpu.dc.DrawTextLayout(Vector2 { X: r.x, Y: r.y }, &l, self.ink(c), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) };
        }
    }

    pub fn measure(&self, s: &str, st: Style, max_w: f32) -> (f32, f32) {
        let Some(l) = self.layout(s, &st, max_w, 10000.0) else { return (0.0, 0.0) };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        (m.widthIncludingTrailingWhitespace, m.height)
    }
}

/// Text width without a frame in progress, for sizing windows before they exist.
pub fn text_width(gpu: &Gpu, s: &str, st: Style) -> f32 {
    let c = ManuallyDrop::new(Canvas { gpu, scale: 1.0, opacity: 1.0, clips: 0 });
    c.measure(s, st, 10000.0).0
}

pub fn text_height(gpu: &Gpu, s: &str, st: Style, width: f32) -> f32 {
    let c = ManuallyDrop::new(Canvas { gpu, scale: 1.0, opacity: 1.0, clips: 0 });
    c.measure(s, st, width).1
}

/// The bundled Inter faces, registered privately so nothing is installed on the system.
pub fn load_bundled_fonts(dw: &IDWriteFactory) -> Result<IDWriteFontCollection> {
    static FACES: [&[u8]; 3] = [
        include_bytes!("../../assets/fonts/Inter-Regular.otf"),
        include_bytes!("../../assets/fonts/Inter-Medium.otf"),
        include_bytes!("../../assets/fonts/Inter-SemiBold.otf"),
    ];
    unsafe {
        let dw5: IDWriteFactory5 = dw.cast()?;
        let loader = dw5.CreateInMemoryFontFileLoader()?;
        dw5.RegisterFontFileLoader(&loader)?;
        let set = dw5.CreateFontSetBuilder()?;
        for f in FACES {
            let file = loader.CreateInMemoryFontFileReference(dw, f.as_ptr() as _, f.len() as u32, None)?;
            set.AddFontFile(&file)?;
        }
        let coll = dw5.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?;
        let coll: IDWriteFontCollection = coll.cast()?;
        let (mut idx, mut found) = (0, BOOL(0));
        coll.FindFamilyName(w!("Inter"), &mut idx, &mut found)?;
        if found.as_bool() {
            Ok(coll)
        } else {
            Err(E_FAIL.into())
        }
    }
}

/// Windows 11 ships a variable Segoe with an optical size axis; Windows 10 has the classic one.
pub fn system_family(dw: &IDWriteFactory) -> HSTRING {
    unsafe {
        let mut coll = None;
        if dw.GetSystemFontCollection(&mut coll, false).is_ok() {
            if let Some(c) = coll {
                for name in ["Segoe UI Variable Text", "Segoe UI"] {
                    let (mut idx, mut found) = (0, BOOL(0));
                    if c.FindFamilyName(&HSTRING::from(name), &mut idx, &mut found).is_ok() && found.as_bool() {
                        return HSTRING::from(name);
                    }
                }
            }
        }
    }
    HSTRING::from("Segoe UI")
}
