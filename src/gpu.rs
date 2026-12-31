//! Direct3D and Direct2D. Workers turn decoded pixels straight into textures, so the window's thread only has to draw them.
use crate::{bars::R, decode::Img, trace, view::Mat};
use std::{cell::RefCell, collections::HashMap, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE, HWND},
        Graphics::{
            Direct2D::{Common::*, *}, Direct3D::*, Direct3D11::*, DirectWrite::*,
            Dxgi::{Common::*, *},
        },
    },
    core::*,
};
use windows_numerics::Matrix3x2;

#[derive(Clone)]
pub struct Gpu { d3d: ID3D11Device, d2d: ID2D1Device }
// SAFETY: a D3D11 device made without D3D11_CREATE_DEVICE_SINGLETHREADED and a device of a multi-threaded D2D factory may be used from any thread.
unsafe impl Send for Gpu {}

static GPU: Mutex<Option<Gpu>> = Mutex::new(None);
static READY: AtomicBool = AtomicBool::new(false);

pub fn ready() -> bool { READY.load(Relaxed) }

/// The device; the first thread to ask makes it, the others wait.
pub fn gpu() -> Result<Gpu> {
    let mut g = GPU.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        *g = Some(make()?);
        READY.store(true, Relaxed);
        trace::event("device");
    }
    g.clone().ok_or_else(|| E_FAIL.into())
}

/// After the driver was reset or updated.
pub fn forget() {
    *GPU.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// For what makes textures of its own: videos.
pub fn device() -> Result<ID3D11Device> { gpu().map(|g| g.d3d) }

fn make() -> Result<Gpu> {
    unsafe {
        let mut d3d = None;
        let mut r = Err(E_FAIL.into());
        // able to decode videos, without that, without a graphics card
        for (kind, more) in [(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_VIDEO_SUPPORT), (D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_FLAG(0)), (D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_FLAG(0))] {
            r = D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | more,
                Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0]), D3D11_SDK_VERSION, Some(&mut d3d), None, None);
            if r.is_ok() { break }
        }
        r?;
        let d3d: ID3D11Device = d3d.ok_or(Error::from(E_FAIL))?;
        // the video engine works on it from threads of its own
        if let Ok(m) = d3d.cast::<ID3D11Multithread>() { let _ = m.SetMultithreadProtected(true); }
        let dxgi: IDXGIDevice1 = d3d.cast()?;
        let _ = dxgi.SetMaximumFrameLatency(1);
        let f: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
        Ok(Gpu { d2d: f.CreateDevice(&dxgi)?, d3d })
    }
}

/// A part of the picture: one texture. Pictures wider or higher than a texture may be have several.
struct Tile { tex: ID3D11Texture2D, x: u32, y: u32 }

pub struct Picture {
    tiles: Vec<Tile>,
    /// Stored size of these pixels, and of the picture they stand for (larger for a preview).
    pub w: u32,
    pub h: u32,
    pub full: (u32, u32),
    pub orientation: u8,
    pub preview: bool,
    /// Its pixels change: the frames of a video.
    video: bool,
}
// SAFETY: textures are free-threaded as their device is; they are only read after they were made.
unsafe impl Send for Picture {}
unsafe impl Sync for Picture {}

const TILE: u32 = 8192;

impl Picture {
    pub fn bytes(&self) -> usize { self.w as usize * self.h as usize * 4 }

    pub fn upload(img: &Img, full: Option<(u32, u32)>) -> Result<Picture> {
        let g = gpu()?;
        // 10_0 hardware takes 8192, 11_0 takes 16384
        let most = if unsafe { g.d3d.GetFeatureLevel() }.0 >= D3D_FEATURE_LEVEL_11_0.0 { 16384 } else { 8192 };
        let step = if img.w <= most && img.h <= most { most } else { TILE };
        let mut tiles = Vec::new();
        for y in (0..img.h).step_by(step as usize) {
            for x in (0..img.w).step_by(step as usize) {
                let (w, h) = (step.min(img.w - x), step.min(img.h - y));
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, CPUAccessFlags: 0, MiscFlags: 0,
                };
                let at = (y as usize * img.w as usize + x as usize) * 4;
                let data = D3D11_SUBRESOURCE_DATA { pSysMem: img.bgra[at..].as_ptr().cast(), SysMemPitch: img.w * 4, SysMemSlicePitch: 0 };
                let mut tex = None;
                unsafe { g.d3d.CreateTexture2D(&desc, Some(&data), Some(&mut tex))? };
                tiles.push(Tile { tex: tex.ok_or(Error::from(E_FAIL))?, x, y });
            }
        }
        Ok(Picture { tiles, w: img.w, h: img.h, full: full.unwrap_or((img.w, img.h)), orientation: img.orientation, preview: full.is_some(), video: false })
    }

    /// An empty picture for the frames of a video, and the texture they are put in.
    pub fn moving(w: u32, h: u32, full: (u32, u32)) -> Result<(ID3D11Texture2D, Arc<Picture>)> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32, CPUAccessFlags: 0, MiscFlags: 0,
        };
        let mut tex = None;
        unsafe { gpu()?.d3d.CreateTexture2D(&desc, None, Some(&mut tex))? };
        let tex = tex.ok_or(Error::from(E_FAIL))?;
        Ok((tex.clone(), Arc::new(Picture { tiles: vec![Tile { tex, x: 0, y: 0 }], w, h, full, orientation: 1, preview: false, video: true })))
    }
}

/// What the window draws on.
pub struct Surface {
    swap: IDXGISwapChain1,
    ctx: ID2D1DeviceContext,
    size: (u32, u32),
    target: bool,
    /// The bitmaps of the picture drawn last.
    shown: RefCell<Option<(Arc<Picture>, Vec<ID2D1Bitmap1>)>>,
    text: Option<Text>,
    thumbs: RefCell<HashMap<usize, (Arc<Picture>, ID2D1Bitmap1)>>,
}

pub const BACKGROUND: D2D1_COLOR_F = D2D1_COLOR_F { r: 22.0 / 255.0, g: 22.0 / 255.0, b: 24.0 / 255.0, a: 1.0 };

impl Surface {
    pub fn new(hwnd: HWND, size: (u32, u32)) -> Result<Surface> {
        let g = gpu()?;
        unsafe {
            let dxgi: IDXGIDevice1 = g.d3d.cast()?;
            let f: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0.max(1), Height: size.1.max(1), Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_NONE,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, AlphaMode: DXGI_ALPHA_MODE_IGNORE, ..Default::default()
            };
            let swap = f.CreateSwapChainForHwnd(&g.d3d, hwnd, &desc, None, None)?;
            let _ = f.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            let ctx = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            ctx.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            Ok(Surface { swap, ctx, size, target: false, shown: RefCell::new(None), text: None, thumbs: RefCell::default() })
        }
    }

    pub fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if size == self.size || size.0 == 0 || size.1 == 0 { return Ok(()) }
        unsafe {
            self.ctx.SetTarget(None);
            self.target = false;
            self.swap.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.size = size;
        Ok(())
    }

    fn bitmap(&self, s: &IDXGISurface, options: D2D1_BITMAP_OPTIONS, alpha: D2D1_ALPHA_MODE) -> Result<ID2D1Bitmap1> {
        let p = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: alpha }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: options, ..Default::default()
        };
        unsafe { self.ctx.CreateBitmapFromDxgiSurface(s, Some(&p)) }
    }

    /// Draws the scene and shows it at the next refresh of the screen.
    pub fn draw(&mut self, scene: Scene) -> Result<()> {
        unsafe {
            if !self.target {
                let back: IDXGISurface = self.swap.GetBuffer(0)?;
                self.ctx.SetTarget(&self.bitmap(&back, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_ALPHA_MODE_IGNORE)?);
                self.target = true;
            }
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.ctx.Clear(Some(&BACKGROUND));
            let area = rect(scene.area);
            if let Some((p, m)) = scene.pic {
                let mut shown = self.shown.borrow_mut();
                if !shown.as_ref().is_some_and(|(s, _)| Arc::ptr_eq(s, p)) {
                    let alpha = if p.video { D2D1_ALPHA_MODE_IGNORE } else { D2D1_ALPHA_MODE_PREMULTIPLIED };
                    let bitmaps = p.tiles.iter().map(|t| self.bitmap(&t.tex.cast()?, D2D1_BITMAP_OPTIONS_NONE, alpha)).collect::<Result<_>>()?;
                    *shown = Some((p.clone(), bitmaps));
                }
                self.ctx.PushAxisAlignedClip(&area, D2D1_ANTIALIAS_MODE_ALIASED);
                if let Some(r) = scene.check { self.squares(r)? }
                self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED); // no seams between tiles
                let m = Mat::scale(p.full.0 as f64 / p.w as f64, p.full.1 as f64 / p.h as f64).then(m);
                self.ctx.SetTransform(&Matrix3x2 { M11: m.a as f32, M12: m.b as f32, M21: m.c as f32, M22: m.d as f32, M31: m.e as f32, M32: m.f as f32 });
                let zoom = (m.a * m.a + m.b * m.b).sqrt();
                // smooth when shrunk or a little enlarged, plain squares when single pixels are looked at
                let how = if p.video && (zoom - 1.0).abs() > 1e-9 { D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR } else if (zoom - 1.0).abs() < 1e-9 || zoom >= 4.0 { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
                for (t, b) in p.tiles.iter().zip(shown.as_ref().map_or(&[][..], |s| &s.1)) {
                    let s = b.GetPixelSize();
                    let (x, y) = (t.x as f32, t.y as f32);
                    if let Some(c) = scene.colours {
                        let e = self.ctx.CreateEffect(&CLSID_D2D1ColorMatrix)?;
                        e.SetInput(0, b, false);
                        // columns are the results, rows what they are made of
                        let mut v = [0f32; 20];
                        for (o, row) in c.iter().enumerate() { for i in 0..3 { v[i * 4 + o] = row[i] } v[16 + o] = row[3] }
                        v[15] = 1.0;
                        e.SetValue(D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, std::slice::from_raw_parts(v.as_ptr().cast(), 80))?;
                        e.SetValue(D2D1_COLORMATRIX_PROP_CLAMP_OUTPUT.0 as u32, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_le_bytes())?;
                        self.ctx.DrawImage(&e.GetOutput()?, Some(&windows_numerics::Vector2 { X: x, Y: y }), None, how, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                        continue;
                    }
                    let r = D2D_RECT_F { left: x, top: y, right: x + s.width as f32, bottom: y + s.height as f32 };
                    self.ctx.DrawBitmap(b, Some(&r), 1.0, how, None, None);
                }
                self.ctx.SetTransform(&Matrix3x2::identity());
                self.ctx.PopAxisAlignedClip();
            } else {
                *self.shown.borrow_mut() = None;
            }
            self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if self.text.is_none() { self.text = Some(Text::new(&self.ctx)?) }
            if let Some(text) = &self.text { (scene.over)(&Painter { s: self, t: text }) }
            self.ctx.EndDraw(None, None)?;
            self.swap.Present(1, DXGI_PRESENT(0)).ok()
        }
    }
}

impl Surface {
    unsafe fn squares(&self, r: R) -> Result<()> {
        unsafe {
            const LIGHT: [u8; 4] = [0x66, 0x66, 0x66, 0xFF];
            const DARK: [u8; 4] = [0x48, 0x48, 0x48, 0xFF];
            let px = [LIGHT, DARK, DARK, LIGHT].concat();
            let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let b = self.ctx.CreateBitmap(D2D_SIZE_U { width: 2, height: 2 }, Some(px.as_ptr().cast()), 8, &p)?;
            let how = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
            let brush = self.ctx.CreateBitmapBrush(&b, Some(&how), None)?;
            brush.SetTransform(&Matrix3x2 { M11: 10.0, M12: 0.0, M21: 0.0, M22: 10.0, M31: r.x as f32, M32: r.y as f32 });
            self.ctx.FillRectangle(&rect(r), &brush);
            Ok(())
        }
    }
}

pub struct Scene<'a> {
    /// The picture and where its stored pixels go in the window.
    pub pic: Option<(&'a Arc<Picture>, Mat)>,
    pub area: R,
    pub colours: Option<[[f32; 4]; 3]>,
    /// Where squares are drawn under it, so that one sees where it is clear.
    pub check: Option<R>,
    /// Drawn over it: the bars.
    pub over: &'a dyn Fn(&Painter),
}

fn rect(r: R) -> D2D_RECT_F { D2D_RECT_F { left: r.x as f32, top: r.y as f32, right: (r.x + r.w) as f32, bottom: (r.y + r.h) as f32 } }

struct Text {
    f: IDWriteFactory,
    brush: ID2D1SolidColorBrush,
    icons: IDWriteFontCollection,
    formats: RefCell<HashMap<(u32, u8), IDWriteTextFormat>>,
}

impl Text {
    fn new(ctx: &ID2D1DeviceContext) -> Result<Text> {
        unsafe {
            let f: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            // the icons are a font inside the program
            static ICONS: &[u8] = include_bytes!("../assets/fonts/phosphor-subset.ttf");
            let f5: IDWriteFactory5 = f.cast()?;
            let loader = f5.CreateInMemoryFontFileLoader()?;
            f5.RegisterFontFileLoader(&loader)?;
            let set = f5.CreateFontSetBuilder()?;
            set.AddFontFile(&loader.CreateInMemoryFontFileReference(&f5, ICONS.as_ptr().cast(), ICONS.len() as u32, None)?)?;
            let icons = f5.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?.cast()?;
            Ok(Text { f, brush: ctx.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?, icons, formats: RefCell::default() })
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align { Left, Centre, Right, Lines }

/// Draws in pixels of the window. Colours are 0xAARRGGBB. What cannot be drawn is left out.
pub struct Painter<'a> { s: &'a Surface, t: &'a Text }

impl Painter<'_> {
    fn brush(&self, c: u32) -> &ID2D1SolidColorBrush {
        let p = |n: u32| (c >> n & 255) as f32 / 255.0;
        unsafe { self.t.brush.SetColor(&D2D1_COLOR_F { r: p(16), g: p(8), b: p(0), a: p(24) }) };
        &self.t.brush
    }
    pub fn fill(&self, r: R, round: f64, c: u32) {
        let r = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: round as f32, radiusY: round as f32 };
        unsafe { self.s.ctx.FillRoundedRectangle(&r, self.brush(c)) }
    }
    pub fn frame(&self, r: R, round: f64, width: f64, c: u32) {
        let r = D2D1_ROUNDED_RECT { rect: rect(r.inset(width / 2.0)), radiusX: round as f32, radiusY: round as f32 };
        unsafe { self.s.ctx.DrawRoundedRectangle(&r, self.brush(c), width as f32, None) }
    }
    pub fn icon(&self, i: char, r: R, size: f64, c: u32) { self.write(&i.to_string(), r, size, Align::Centre, c, true) }
    pub fn text(&self, s: &str, r: R, size: f64, a: Align, c: u32) { self.write(s, r, size, a, c, false) }

    fn format(&self, size: f64, a: Align, icon: bool) -> Result<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, a as u8 + if icon { 8 } else { 0 });
        if let Some(f) = self.t.formats.borrow().get(&key) { return Ok(f.clone()) }
        unsafe {
            let t = self.t.f.CreateTextFormat(if icon { w!("Phosphor") } else { w!("Segoe UI") }, icon.then_some(&self.t.icons), DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size as f32, w!("en-us"))?;
            t.SetTextAlignment(match a { Align::Centre => DWRITE_TEXT_ALIGNMENT_CENTER, Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING, _ => DWRITE_TEXT_ALIGNMENT_LEADING })?;
            if a == Align::Lines { t.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)? } else {
                t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                if !icon { t.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.t.f.CreateEllipsisTrimmingSign(&t)?)? }
            }
            self.t.formats.borrow_mut().insert(key, t.clone());
            Ok(t)
        }
    }
    fn write(&self, s: &str, r: R, size: f64, a: Align, c: u32, icon: bool) {
        let Ok(f) = self.format(size, a, icon) else { return };
        let s: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.s.ctx.DrawText(&s, &f, &rect(r), self.brush(c), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL) }
    }
    /// Width and height `s` takes, in lines no longer than `most`.
    pub fn measure(&self, s: &str, size: f64, a: Align, most: f64) -> (f64, f64) {
        let get = || -> Result<(f64, f64)> { unsafe {
            let l = self.t.f.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &self.format(size, a, false)?, most as f32, 10_000.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m)?;
            Ok((m.width as f64, m.height as f64))
        } };
        get().unwrap_or((most, size * 1.4))
    }
    /// The middle of a small picture, filling `r`.
    pub fn thumb(&self, p: &Arc<Picture>, r: R) {
        let mut all = self.s.thumbs.borrow_mut();
        if all.len() > 600 { all.clear() }
        let key = Arc::as_ptr(p) as usize;
        if !all.get(&key).is_some_and(|(q, _)| Arc::ptr_eq(p, q)) {
            let Some(Ok(b)) = p.tiles.first().map(|t| t.tex.cast().and_then(|s| self.s.bitmap(&s, D2D1_BITMAP_OPTIONS_NONE, D2D1_ALPHA_MODE_PREMULTIPLIED))) else { return };
            all.insert(key, (p.clone(), b));
        }
        let Some((_, b)) = all.get(&key) else { return };
        let (w, h) = (p.w as f64, p.h as f64);
        let side = w.min(h);
        let from = rect(R::new((w - side) / 2.0, (h - side) / 2.0, side, side));
        unsafe { self.s.ctx.DrawBitmap(b, Some(&rect(r)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, Some(&from), None) }
    }
    pub fn clip(&self, r: R, f: impl FnOnce()) {
        unsafe { self.s.ctx.PushAxisAlignedClip(&rect(r), D2D1_ANTIALIAS_MODE_ALIASED) };
        f();
        unsafe { self.s.ctx.PopAxisAlignedClip() }
    }
}
