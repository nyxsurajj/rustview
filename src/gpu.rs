//! Direct3D and Direct2D. Workers turn decoded pixels straight into textures, so the window's thread only has to draw them.
use crate::{decode::Img, trace, view::Mat};
use std::{cell::RefCell, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}};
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

fn make() -> Result<Gpu> {
    unsafe {
        let mut d3d = None;
        let mut r = Err(E_FAIL.into());
        for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
            r = D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0]), D3D11_SDK_VERSION, Some(&mut d3d), None, None);
            if r.is_ok() { break }
        }
        r?;
        let d3d: ID3D11Device = d3d.ok_or(Error::from(E_FAIL))?;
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
        Ok(Picture { tiles, w: img.w, h: img.h, full: full.unwrap_or((img.w, img.h)), orientation: img.orientation, preview: full.is_some() })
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
    text: Option<(IDWriteTextFormat, ID2D1SolidColorBrush)>,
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
            ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED); // no seams between tiles
            Ok(Surface { swap, ctx, size, target: false, shown: RefCell::new(None), text: None })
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

    /// Draws `pic` by `m` (stored pixels of the full picture to the window), or `note`, and shows it at the next refresh of the screen.
    pub fn draw(&mut self, pic: Option<(&Arc<Picture>, Mat)>, note: &str) -> Result<()> {
        unsafe {
            if !self.target {
                let back: IDXGISurface = self.swap.GetBuffer(0)?;
                self.ctx.SetTarget(&self.bitmap(&back, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_ALPHA_MODE_IGNORE)?);
                self.target = true;
            }
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.ctx.Clear(Some(&BACKGROUND));
            if let Some((p, m)) = pic {
                let mut shown = self.shown.borrow_mut();
                if !shown.as_ref().is_some_and(|(s, _)| Arc::ptr_eq(s, p)) {
                    let bitmaps = p.tiles.iter().map(|t| self.bitmap(&t.tex.cast()?, D2D1_BITMAP_OPTIONS_NONE, D2D1_ALPHA_MODE_PREMULTIPLIED)).collect::<Result<_>>()?;
                    *shown = Some((p.clone(), bitmaps));
                }
                let m = Mat::scale(p.full.0 as f64 / p.w as f64, p.full.1 as f64 / p.h as f64).then(m);
                self.ctx.SetTransform(&Matrix3x2 { M11: m.a as f32, M12: m.b as f32, M21: m.c as f32, M22: m.d as f32, M31: m.e as f32, M32: m.f as f32 });
                let zoom = (m.a * m.a + m.b * m.b).sqrt();
                // smooth when shrunk or a little enlarged, plain squares when single pixels are looked at
                let how = if (zoom - 1.0).abs() < 1e-9 || zoom >= 4.0 { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
                for (t, b) in p.tiles.iter().zip(shown.as_ref().map_or(&[][..], |s| &s.1)) {
                    let s = b.GetPixelSize();
                    let (x, y) = (t.x as f32, t.y as f32);
                    let r = D2D_RECT_F { left: x, top: y, right: x + s.width as f32, bottom: y + s.height as f32 };
                    self.ctx.DrawBitmap(b, Some(&r), 1.0, how, None, None);
                }
            } else {
                *self.shown.borrow_mut() = None;
                if !note.is_empty() { self.note(note)? }
            }
            self.ctx.EndDraw(None, None)?;
            self.swap.Present(1, DXGI_PRESENT(0)).ok()
        }
    }

    unsafe fn note(&mut self, note: &str) -> Result<()> {
        unsafe {
            if self.text.is_none() {
                let f: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
                let t = f.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, 20.0, w!("en-us"))?;
                t.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
                t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                self.text = Some((t, self.ctx.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.62, g: 0.62, b: 0.64, a: 1.0 }, None)?));
            }
            let Some((t, brush)) = &self.text else { return Ok(()) };
            let text: Vec<u16> = note.encode_utf16().collect();
            let r = D2D_RECT_F { left: 20.0, top: 0.0, right: self.size.0 as f32 - 20.0, bottom: self.size.1 as f32 };
            self.ctx.DrawText(&text, t, &r, brush, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            Ok(())
        }
    }
}
