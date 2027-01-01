//! Direct3D and Direct2D. Workers turn decoded pixels straight into textures, so the window's thread only has to draw them.
use crate::{bars::R, decode::Img, look, trace, view::Mat};
use std::{cell::{Cell, RefCell}, collections::HashMap, mem::ManuallyDrop, sync::{Arc, Mutex, atomic::{AtomicBool, Ordering::Relaxed}}, time::{Duration, Instant}};
use windows::{
    Win32::{
        Foundation::{CloseHandle, DXGI_STATUS_OCCLUDED, E_FAIL, HANDLE, HMODULE, HWND},
        Graphics::{
            Direct2D::{Common::*, *}, Direct3D::*, Direct3D11::*, DirectWrite::*,
            Dxgi::{Common::*, *},
        },
        System::Threading::WaitForSingleObject,
    },
    core::*,
};
use windows_numerics::{Matrix3x2, Vector2};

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

/// How often each brightness is there, in 128 steps, 0 to 255: red, green, blue, and all together.
pub type Graph = Box<[[u8; 128]; 4]>;

pub struct Picture {
    tiles: Vec<Tile>,
    /// The same at a half, a quarter and so on. These are drawn while it moves: so a frame costs the same whatever the size of the photo.
    less: Vec<ID3D11Texture2D>,
    /// Of a picture, not of a video.
    pub graph: Option<Graph>,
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
/// Smaller than this, a photo is drawn as it is also while it moves.
const SMALL: u32 = 1600;

fn texture(g: &Gpu, (w, h): (u32, u32), drawn_on: bool, px: Option<(&[u8], u32)>) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | if drawn_on { D3D11_BIND_RENDER_TARGET.0 } else { 0 }) as u32, CPUAccessFlags: 0, MiscFlags: 0,
    };
    let data = px.map(|(b, row)| D3D11_SUBRESOURCE_DATA { pSysMem: b.as_ptr().cast(), SysMemPitch: row, SysMemSlicePitch: 0 });
    let mut tex = None;
    unsafe { g.d3d.CreateTexture2D(&desc, data.as_ref().map(|d| d as _), Some(&mut tex))? };
    tex.ok_or(Error::from(E_FAIL))
}

fn bitmap(ctx: &ID2D1DeviceContext, s: &IDXGISurface, options: D2D1_BITMAP_OPTIONS, alpha: D2D1_ALPHA_MODE) -> Result<ID2D1Bitmap1> {
    let p = D2D1_BITMAP_PROPERTIES1 {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: alpha }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: options, ..Default::default()
    };
    unsafe { ctx.CreateBitmapFromDxgiSurface(s, Some(&p)) }
}

/// Each out of the one before, by the graphics card itself.
fn halves(g: &Gpu, tex: &ID3D11Texture2D, mut w: u32, mut h: u32) -> Result<Vec<ID3D11Texture2D>> {
    let mut v: Vec<ID3D11Texture2D> = Vec::new();
    if w.max(h) <= SMALL || w.min(h) < 8 { return Ok(v) }
    unsafe {
        let ctx = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
        ctx.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
        ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
        ctx.SetPrimitiveBlend(D2D1_PRIMITIVE_BLEND_COPY);
        while w.max(h) > SMALL {
            (w, h) = ((w / 2).max(1), (h / 2).max(1));
            let to = texture(g, (w, h), true, None)?;
            let from = bitmap(&ctx, &v.last().unwrap_or(tex).cast()?, D2D1_BITMAP_OPTIONS_NONE, D2D1_ALPHA_MODE_PREMULTIPLIED)?;
            ctx.SetTarget(&bitmap(&ctx, &to.cast()?, D2D1_BITMAP_OPTIONS_TARGET, D2D1_ALPHA_MODE_PREMULTIPLIED)?);
            ctx.BeginDraw();
            ctx.DrawBitmap(&from, Some(&rect(R::new(0.0, 0.0, w as f64, h as f64))), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            ctx.EndDraw(None, None)?;
            v.push(to);
        }
        ctx.SetTarget(None);
    }
    Ok(v)
}

fn graph(i: &Img) -> Graph {
    // a hundred thousand points say the same as all of them
    let step = ((i.w as f64 * i.h as f64 / 100_000.0).sqrt().ceil() as usize).max(1);
    let mut n = [[0u32; 128]; 4];
    for row in i.bgra.chunks_exact(i.w as usize * 4).step_by(step) {
        for p in row.as_chunks::<4>().0.iter().step_by(step).filter(|p| p[3] != 0) {
            for (c, v) in [p[2] as usize, p[1] as usize, p[0] as usize, (54 * p[2] as usize + 183 * p[1] as usize + 19 * p[0] as usize) >> 8].into_iter().enumerate() { n[c][v >> 1] += 1 }
        }
    }
    let even = n.map(|a| { let at = |k: i32| a[k.clamp(0, 127) as usize]; std::array::from_fn::<u32, 128, _>(|k| { let k = k as i32; at(k - 2) + 2 * at(k - 1) + 3 * at(k) + 2 * at(k + 1) + at(k + 2) }) });
    // pure black and pure white may be much more than the rest: they do not count for the height
    let most = even.iter().flat_map(|a| &a[3..125]).copied().max().unwrap_or(0).max(1);
    Box::new(even.map(|a| a.map(|v| (v as u64 * 250 / most as u64).min(255) as u8)))
}

impl Picture {
    pub fn bytes(&self) -> usize { let n = self.w as usize * self.h as usize * 4; if self.less.is_empty() { n } else { n + n / 3 } }

    pub fn upload(img: &Img, full: Option<(u32, u32)>) -> Result<Picture> {
        let g = gpu()?;
        // 10_0 hardware takes 8192, 11_0 takes 16384
        let most = if unsafe { g.d3d.GetFeatureLevel() }.0 >= D3D_FEATURE_LEVEL_11_0.0 { 16384 } else { 8192 };
        let step = if img.w <= most && img.h <= most { most } else { TILE };
        let mut tiles = Vec::new();
        for y in (0..img.h).step_by(step as usize) {
            for x in (0..img.w).step_by(step as usize) {
                let (w, h) = (step.min(img.w - x), step.min(img.h - y));
                let at = (y as usize * img.w as usize + x as usize) * 4;
                tiles.push(Tile { tex: texture(&g, (w, h), false, Some((&img.bgra[at..], img.w * 4)))?, x, y });
            }
        }
        let less = if let [one] = &tiles[..] { halves(&g, &one.tex, img.w, img.h).unwrap_or_default() } else { Vec::new() };
        Ok(Picture { tiles, less, graph: Some(graph(img)), w: img.w, h: img.h, full: full.unwrap_or((img.w, img.h)), orientation: img.orientation, preview: full.is_some(), video: false })
    }

    /// Of this size and without a pixel: for what only asks where it would be.
    #[cfg(test)]
    pub fn blank(w: u32, h: u32) -> Picture { Picture { tiles: Vec::new(), less: Vec::new(), graph: None, w, h, full: (w, h), orientation: 1, preview: false, video: false } }

    /// An empty picture for the frames of a video, and the texture they are put in.
    pub fn moving(w: u32, h: u32, full: (u32, u32)) -> Result<(ID3D11Texture2D, Arc<Picture>)> {
        let tex = texture(&gpu()?, (w, h), true, None)?;
        Ok((tex.clone(), Arc::new(Picture { tiles: vec![Tile { tex, x: 0, y: 0 }], less: Vec::new(), graph: None, w, h, full, orientation: 1, preview: false, video: true })))
    }
}

/// A picture as Direct2D takes it: its tiles, and its halves.
type Ready = (Arc<Picture>, Vec<ID2D1Bitmap1>, Vec<ID2D1Bitmap1>);

/// Everything that makes the photo on the screen look as it does. Twice the same: it is kept, and only what floats over it is drawn anew.
#[derive(Clone)]
struct Key { pic: Arc<Picture>, m: Mat, area: R, colours: Option<Colours>, check: Option<R> }
impl PartialEq for Key {
    fn eq(&self, o: &Key) -> bool { Arc::ptr_eq(&self.pic, &o.pic) && (self.m, self.area, self.colours, self.check) == (o.m, o.area, o.colours, o.check) }
}

pub type Colours = [[f32; 4]; 3];

const WAITS: DXGI_SWAP_CHAIN_FLAG = DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

/// What the window draws on.
pub struct Surface {
    swap: IDXGISwapChain1,
    /// Set when the screen has taken the frame before; and whether that was waited for already.
    gate: HANDLE,
    taken: bool,
    /// Somebody can see the last frame: the screen is not locked, and it is the desktop that is shown.
    pub seen: bool,
    ctx: ID2D1DeviceContext,
    size: (u32, u32),
    target: Option<ID2D1Bitmap1>,
    /// The bitmaps of the pictures drawn last: one, or two while one melts into the other.
    shown: RefCell<Vec<Ready>>,
    was: Option<Key>,
    still: Option<(Key, ID2D1Bitmap1)>,
    text: Option<Text>,
    thumbs: RefCell<HashMap<usize, (Arc<Picture>, ID2D1Bitmap1)>>,
}

impl Drop for Surface { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.gate); } } }

impl Surface {
    pub fn new(hwnd: HWND, size: (u32, u32)) -> Result<Surface> {
        let g = gpu()?;
        unsafe {
            let dxgi: IDXGIDevice1 = g.d3d.cast()?;
            let f: IDXGIFactory2 = dxgi.GetAdapter()?.GetParent()?;
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: size.0.max(1), Height: size.1.max(1), Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, Scaling: DXGI_SCALING_NONE,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD, AlphaMode: DXGI_ALPHA_MODE_IGNORE, Flags: WAITS.0 as u32, ..Default::default()
            };
            let swap = f.CreateSwapChainForHwnd(&g.d3d, hwnd, &desc, None, None)?;
            let paced: IDXGISwapChain2 = swap.cast()?;
            paced.SetMaximumFrameLatency(1)?;
            let gate = paced.GetFrameLatencyWaitableObject();
            let _ = f.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER);
            let ctx = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            ctx.SetUnitMode(D2D1_UNIT_MODE_PIXELS);
            // over photos, and while it comes and goes: coloured edges would be seen
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            Ok(Surface { swap, gate, taken: false, seen: true, ctx, size, target: None, shown: RefCell::default(), was: None, still: None, text: None, thumbs: RefCell::default() })
        }
    }

    pub fn resize(&mut self, size: (u32, u32)) -> Result<()> {
        if size == self.size || size.0 == 0 || size.1 == 0 { return Ok(()) }
        unsafe {
            self.ctx.SetTarget(None);
            (self.target, self.was, self.still) = (None, None, None);
            self.swap.ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, WAITS)?;
        }
        self.size = size;
        Ok(())
    }

    /// Before a frame: the screen has taken the one before.
    pub fn ready(&mut self) { if !std::mem::take(&mut self.taken) && self.seen { unsafe { WaitForSingleObject(self.gate, 100); } } }
    /// After a frame that is followed by another. That one begins as soon as the screen has taken this one: so each refresh gets one, drawn as late as
    /// can be. Where nobody sees them none is taken, and the clock sets the pace: `frame` seconds after this one was `begun`.
    pub fn pace(&mut self, begun: Instant, frame: f64) {
        if self.seen { self.ready() } else { std::thread::sleep(Duration::from_secs_f64(frame).saturating_sub(begun.elapsed())) }
        self.taken = true;
    }

    /// Draws the scene and shows it at the next refresh of the screen; `at_once`: without waiting for that, to measure.
    pub fn draw(&mut self, scene: Scene, at_once: bool) -> Result<()> {
        unsafe {
            if self.target.is_none() {
                let back: IDXGISurface = self.swap.GetBuffer(0)?;
                self.target = Some(bitmap(&self.ctx, &back, D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_ALPHA_MODE_IGNORE)?);
            }
            let key = scene.pic.filter(|p| !p.0.video && !scene.moves && scene.before.is_none()).map(|(p, m)| Key { pic: p.clone(), m, area: scene.area, colours: scene.colours, check: scene.check });
            let same = key.is_some() && key == self.was;
            if same && self.still.as_ref().is_none_or(|s| Some(&s.0) != key.as_ref()) { self.keep(&scene, key.clone())? }
            self.was = key;
            if scene.pic.is_none() { self.shown.borrow_mut().clear() }
            if let Some(t) = &self.target { self.ctx.SetTarget(t) }
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            match &self.still {
                Some((_, b)) if same => { self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED); self.ctx.DrawBitmap(b, None, 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None) }
                _ => self.photos(&scene)?,
            }
            self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            if self.text.is_none() { self.text = Some(Text::new(&self.ctx)?) }
            if let Some(text) = &self.text { (scene.over)(&Painter { s: self, t: text, at: Cell::new(Mat::scale(1.0, 1.0)) }) }
            self.ctx.EndDraw(None, None)?;
            let shown = self.swap.Present(if at_once { 0 } else { 1 }, DXGI_PRESENT(0));
            self.seen = shown != DXGI_STATUS_OCCLUDED;
            shown.ok()
        }
    }

    /// The photo as it is now, for the frames in which only something over it changes.
    unsafe fn keep(&mut self, scene: &Scene, key: Option<Key>) -> Result<()> {
        unsafe {
            let b = match self.still.take() { Some((_, b)) => b, None => {
                let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET, ..Default::default() };
                self.ctx.CreateBitmap(D2D_SIZE_U { width: self.size.0, height: self.size.1 }, None, 0, &p)?
            } };
            self.ctx.SetTarget(&b);
            self.ctx.BeginDraw();
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.photos(scene)?;
            self.ctx.EndDraw(None, None)?;
            self.still = key.map(|k| (k, b));
        }
        Ok(())
    }

    unsafe fn photos(&self, scene: &Scene) -> Result<()> {
        unsafe {
            self.ctx.Clear(Some(&colour(look::CANVAS)));
            self.ctx.PushAxisAlignedClip(&rect(scene.area), D2D1_ANTIALIAS_MODE_ALIASED);
            if let Some(r) = scene.check { self.squares(r)? }
            if let Some((p, m)) = scene.pic { self.photo(p, m, scene.colours, 1.0, scene.moves)? }
            if let Some((p, m, seen)) = scene.before { self.photo(p, m, None, seen, true)? }
            self.ctx.SetTransform(&Matrix3x2::identity());
            self.ctx.PopAxisAlignedClip();
        }
        Ok(())
    }

    /// `seen` of it: 1 is all.
    unsafe fn photo(&self, p: &Arc<Picture>, m: Mat, colours: Option<Colours>, seen: f64, moves: bool) -> Result<()> {
        unsafe {
            let mut shown = self.shown.borrow_mut();
            let at = match shown.iter().position(|(s, ..)| Arc::ptr_eq(s, p)) { Some(n) => n, None => {
                let alpha = if p.video { D2D1_ALPHA_MODE_IGNORE } else { D2D1_ALPHA_MODE_PREMULTIPLIED };
                let ready = |t: &ID3D11Texture2D| bitmap(&self.ctx, &t.cast()?, D2D1_BITMAP_OPTIONS_NONE, alpha);
                let new = (p.clone(), p.tiles.iter().map(|t| ready(&t.tex)).collect::<Result<_>>()?, p.less.iter().map(ready).collect::<Result<_>>()?);
                if shown.len() > 1 { shown.remove(0); }
                shown.push(new);
                shown.len() - 1
            } };
            let (_, tiles, less) = &shown[at];
            // from its own pixels to those of the screen
            let m = Mat::scale(p.full.0 as f64 / p.w as f64, p.full.1 as f64 / p.h as f64).then(m);
            let zoom = (m.a * m.a + m.b * m.b).sqrt();
            let turned = m.a.abs().min(m.b.abs()) > 1e-6;
            self.ctx.SetAntialiasMode(if turned && p.tiles.len() == 1 { D2D1_ANTIALIAS_MODE_PER_PRIMITIVE } else { D2D1_ANTIALIAS_MODE_ALIASED }); // no seams between tiles
            // while it moves, the smallest one that still has a pixel for each of the screen
            let n = if moves { less.iter().take_while(|b| p.w as f64 / b.GetPixelSize().width as f64 * zoom <= 1.0).count() } else { 0 };
            let (b, m) = if n > 0 { let s = less[n - 1].GetPixelSize(); (Some(&less[n - 1]), Mat::scale(p.w as f64 / s.width as f64, p.h as f64 / s.height as f64).then(m)) } else { (None, m) };
            self.ctx.SetTransform(&matrix(m));
            // smooth when shrunk or a little enlarged, plain squares when single pixels are looked at
            let how = if p.video && (zoom - 1.0).abs() > 1e-9 { D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR } else if ((zoom - 1.0).abs() < 1e-9 && !turned) || zoom >= 4.0 { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR }
                else if n > 0 || (moves && zoom > 0.5) { D2D1_INTERPOLATION_MODE_CUBIC } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let parts: Vec<_> = match b { Some(b) => vec![(0.0, 0.0, b)], None => p.tiles.iter().zip(tiles).map(|(t, b)| (t.x as f32, t.y as f32, b)).collect() };
            for (x, y, b) in parts {
                let s = b.GetPixelSize();
                if let Some(c) = colours {
                    let e = self.ctx.CreateEffect(&CLSID_D2D1ColorMatrix)?;
                    e.SetInput(0, b, false);
                    // columns are the results, rows what they are made of
                    let mut v = [0f32; 20];
                    for (o, row) in c.iter().enumerate() { for i in 0..3 { v[i * 4 + o] = row[i] } v[16 + o] = row[3] }
                    v[15] = 1.0;
                    e.SetValue(D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_5X4, std::slice::from_raw_parts(v.as_ptr().cast(), 80))?;
                    e.SetValue(D2D1_COLORMATRIX_PROP_CLAMP_OUTPUT.0 as u32, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_le_bytes())?;
                    self.ctx.DrawImage(&e.GetOutput()?, Some(&Vector2 { X: x, Y: y }), None, how, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                    continue;
                }
                let r = D2D_RECT_F { left: x, top: y, right: x + s.width as f32, bottom: y + s.height as f32 };
                self.ctx.DrawBitmap(b, Some(&r), seen as f32, how, None, None);
            }
        }
        Ok(())
    }

    unsafe fn squares(&self, r: R) -> Result<()> {
        unsafe {
            const LIGHT: [u8; 4] = [0x63, 0x63, 0x63, 0xFF];
            const DARK: [u8; 4] = [0x4A, 0x4A, 0x4A, 0xFF];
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
    /// The one that was there, and how much of it is still seen.
    pub before: Option<(&'a Arc<Picture>, Mat, f64)>,
    pub area: R,
    pub colours: Option<Colours>,
    /// Where squares are drawn under it, so that one sees where it is clear.
    pub check: Option<R>,
    /// This is one frame of a movement: it has to be quick, and nobody looks at it for long.
    pub moves: bool,
    /// Drawn over it: everything that floats.
    pub over: &'a dyn Fn(&Painter),
}

fn rect(r: R) -> D2D_RECT_F { D2D_RECT_F { left: r.x as f32, top: r.y as f32, right: (r.x + r.w) as f32, bottom: (r.y + r.h) as f32 } }
fn matrix(m: Mat) -> Matrix3x2 { Matrix3x2 { M11: m.a as f32, M12: m.b as f32, M21: m.c as f32, M22: m.d as f32, M31: m.e as f32, M32: m.f as f32 } }
fn colour(c: u32) -> D2D1_COLOR_F { let p = |n: u32| (c >> n & 255) as f32 / 255.0; D2D1_COLOR_F { r: p(16), g: p(8), b: p(0), a: p(24) } }
fn point(x: f64, y: f64) -> Vector2 { Vector2 { X: x as f32, Y: y as f32 } }

struct Text {
    f: IDWriteFactory,
    /// Windows 11 has a newer one, drawn for small sizes.
    face: PCWSTR,
    brush: ID2D1SolidColorBrush,
    /// From the colour of the film to nothing: what comes in and goes out at the ends of the strip.
    fade: ID2D1LinearGradientBrush,
    icons: IDWriteFontCollection,
    formats: RefCell<HashMap<(u32, u8), IDWriteTextFormat>>,
    shadows: RefCell<HashMap<(u32, u32), ID2D1Bitmap1>>,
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
            let (mut all, mut n, mut there) = (None, 0, BOOL(0));
            f.GetSystemFontCollection(&mut all, false)?;
            let newer = all.is_some_and(|all| all.FindFamilyName(w!("Segoe UI Variable Text"), &mut n, &mut there).is_ok() && there.as_bool());
            let stops = [(0.0, look::FILM), (1.0, look::FILM & 0xFF_FFFF)].map(|(at, c)| D2D1_GRADIENT_STOP { position: at, color: colour(c) });
            let fade = ctx.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default(), None, &ID2D1RenderTarget::CreateGradientStopCollection(ctx, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?)?;
            Ok(Text { f, face: if newer { w!("Segoe UI Variable Text") } else { w!("Segoe UI") }, brush: ctx.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None)?, fade, icons, formats: RefCell::default(), shadows: RefCell::default() })
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align { Left, Centre, Right, Lines, /** Lines, each in the middle. */ Middle, /** One line; what does not fit is left out in the middle, before the ending. */ Name }

/// Draws in pixels of the window. Colours are 0xAARRGGBB. What cannot be drawn is left out.
pub struct Painter<'a> { s: &'a Surface, t: &'a Text, at: Cell<Mat> }

impl Painter<'_> {
    fn brush(&self, c: u32) -> &ID2D1SolidColorBrush {
        unsafe { self.t.brush.SetColor(&colour(c)) };
        &self.t.brush
    }
    pub fn fill(&self, r: R, round: f64, c: u32) {
        let r = D2D1_ROUNDED_RECT { rect: rect(r), radiusX: round as f32, radiusY: round as f32 };
        unsafe { self.s.ctx.FillRoundedRectangle(&r, self.brush(c)) }
    }
    pub fn frame(&self, r: R, round: f64, width: f64, c: u32) {
        let round = (round - width / 2.0).max(0.0) as f32;
        let r = D2D1_ROUNDED_RECT { rect: rect(r.inset(width / 2.0)), radiusX: round, radiusY: round };
        unsafe { self.s.ctx.DrawRoundedRectangle(&r, self.brush(c), width as f32, None) }
    }
    pub fn icon(&self, i: char, r: R, size: f64, c: u32) { self.write(&i.to_string(), r, size, Align::Centre, c, 2) }
    pub fn text(&self, s: &str, r: R, size: f64, a: Align, c: u32) { self.write(s, r, size, a, c, 0) }
    pub fn bold(&self, s: &str, r: R, size: f64, a: Align, c: u32) { self.write(s, r, size, a, c, 1) }

    /// `kind`: 0 as usual, 1 bold, 2 an icon.
    fn format(&self, size: f64, a: Align, kind: u8) -> Result<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, a as u8 + 8 * kind);
        if let Some(f) = self.t.formats.borrow().get(&key) { return Ok(f.clone()) }
        unsafe {
            let (face, from) = if kind == 2 { (w!("Phosphor"), Some(&self.t.icons)) } else { (self.t.face, None) };
            let t = self.t.f.CreateTextFormat(face, from, if kind == 1 { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL }, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size as f32, w!("en-us"))?;
            t.SetTextAlignment(match a { Align::Centre | Align::Middle => DWRITE_TEXT_ALIGNMENT_CENTER, Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING, _ => DWRITE_TEXT_ALIGNMENT_LEADING })?;
            if matches!(a, Align::Lines | Align::Middle) {
                t.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
                t.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, (size * 18.0 / 13.0) as f32, (size * 13.5 / 13.0) as f32)?;
            } else {
                t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let how = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: if a == Align::Name { '.' as u32 } else { 0 }, delimiterCount: u32::from(a == Align::Name) };
                if kind != 2 { t.SetTrimming(&how, &self.t.f.CreateEllipsisTrimmingSign(&t)?)? }
            }
            self.t.formats.borrow_mut().insert(key, t.clone());
            Ok(t)
        }
    }
    fn write(&self, s: &str, r: R, size: f64, a: Align, c: u32, kind: u8) {
        let Ok(f) = self.format(size, a, kind) else { return };
        let s: Vec<u16> = s.encode_utf16().collect();
        unsafe { self.s.ctx.DrawText(&s, &f, &rect(r), self.brush(c), if kind == 2 { D2D1_DRAW_TEXT_OPTIONS_NONE } else { D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT }, DWRITE_MEASURING_MODE_NATURAL) }
    }
    /// Lines of text that can be clicked.
    pub fn link(&self, s: &str, r: R, size: f64, c: u32) {
        let s: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let Ok(l) = self.format(size, Align::Lines, 0).and_then(|f| self.t.f.CreateTextLayout(&s, &f, r.w as f32, r.h as f32)) else { return };
            let _ = l.SetUnderline(true, DWRITE_TEXT_RANGE { startPosition: 0, length: s.len() as u32 });
            self.s.ctx.DrawTextLayout(point(r.x, r.y), &l, self.brush(c), D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
    }
    /// Width and height `s` takes, in lines no longer than `most`.
    pub fn measure(&self, s: &str, size: f64, bold: bool, a: Align, most: f64) -> (f64, f64) {
        let get = || -> Result<(f64, f64)> { unsafe {
            let l = self.t.f.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &self.format(size, a, u8::from(bold))?, most.max(1.0) as f32, 10_000.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m)?;
            Ok((m.widthIncludingTrailingWhitespace as f64, m.height as f64))
        } };
        get().unwrap_or((most, size * 1.4))
    }

    /// What `f` draws, as one thing: `seen` of it, `large` as it is about a point, and moved. `r`: where it is, with its shadow.
    pub fn group(&self, seen: f64, large: f64, about: (f64, f64), by: (f64, f64), r: R, f: impl FnOnce()) {
        if seen <= 0.0 { return }
        let was = self.at.get();
        let m = Mat::shift(-about.0, -about.1).then(Mat::scale(large, large)).then(Mat::shift(about.0 + by.0, about.1 + by.1)).then(was);
        self.at.set(m);
        unsafe {
            self.s.ctx.SetTransform(&matrix(m));
            let layer = seen < 1.0;
            if layer {
                let p = D2D1_LAYER_PARAMETERS1 { contentBounds: rect(r), geometricMask: ManuallyDrop::new(None), maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED, maskTransform: Matrix3x2::identity(), opacity: seen as f32, opacityBrush: ManuallyDrop::new(None), layerOptions: D2D1_LAYER_OPTIONS1_NONE };
                self.s.ctx.PushLayer(&p, None);
            }
            f();
            if layer { self.s.ctx.PopLayer() }
            self.s.ctx.SetTransform(&matrix(was));
        }
        self.at.set(was);
    }

    /// Something that floats: its shadow, its ground and its edge.
    pub fn sheet(&self, r: R, round: f64, s: f64) {
        self.shadow(R::new(r.x, r.y + 12.0 * s, r.w, r.h), round, 16.0 * s, 0.36);
        self.shadow(R::new(r.x, r.y + s, r.w, r.h), round, s, 0.3);
        self.fill(r, round, look::SHEET);
        self.frame(r, round, s, look::LINE);
    }

    /// Made once for each roundness and softness, and drawn in nine parts, of which the middle ones are stretched.
    fn shadow(&self, r: R, round: f64, soft: f64, dark: f64) {
        let out = (soft * 2.5).ceil();
        let n = round.ceil() + out;
        let key = ((round * 4.0) as u32, (soft * 4.0) as u32);
        let mut all = self.t.shadows.borrow_mut();
        if let std::collections::hash_map::Entry::Vacant(v) = all.entry(key) {
            let side = n as usize * 2 + 1;
            let px: Vec<u8> = blurred(side, out, round, soft).iter().flat_map(|a| [0, 0, 0, (a * 255.0).round() as u8]).collect();
            let p = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
            let Ok(b) = (unsafe { self.s.ctx.CreateBitmap(D2D_SIZE_U { width: side as u32, height: side as u32 }, Some(px.as_ptr().cast()), side as u32 * 4, &p) }) else { return };
            v.insert(b);
        }
        let Some(b) = all.get(&key) else { return };
        // the corners keep their size; on what is smaller than they are, they meet in the middle
        let ends = |at: f64, len: f64| { let c = n.min((len + 2.0 * out) / 2.0); [(at - out, c, 0.0, c), (at - out + c, len + 2.0 * out - 2.0 * c, n, 1.0), (at + len + out - c, c, 2.0 * n + 1.0 - c, c)] };
        for (x, w, u, uw) in ends(r.x, r.w) { for (y, h, v, vh) in ends(r.y, r.h) {
            if w > 0.0 && h > 0.0 { unsafe { self.s.ctx.DrawBitmap(b, Some(&rect(R::new(x, y, w, h))), dark as f32, D2D1_INTERPOLATION_MODE_LINEAR, Some(&rect(R::new(u, v, uw, vh))), None) } }
        } }
    }

    /// The film goes out of sight at this end of `r`.
    pub fn fade(&self, r: R, left: bool) {
        let (from, to) = if left { (r.x, r.x + r.w) } else { (r.x + r.w, r.x) };
        unsafe {
            self.t.fade.SetStartPoint(point(from, 0.0));
            self.t.fade.SetEndPoint(point(to, 0.0));
            self.s.ctx.FillRectangle(&rect(r), &self.t.fade);
        }
    }

    /// The middle of a small picture, filling `r`; `light` of it: 1 as it is.
    pub fn thumb(&self, p: &Arc<Picture>, r: R, round: f64) {
        let mut all = self.s.thumbs.borrow_mut();
        if all.len() > 600 { all.clear() }
        let key = Arc::as_ptr(p) as usize;
        if !all.get(&key).is_some_and(|(q, _)| Arc::ptr_eq(p, q)) {
            let Some(Ok(b)) = p.tiles.first().map(|t| t.tex.cast().and_then(|s| bitmap(&self.s.ctx, &s, D2D1_BITMAP_OPTIONS_NONE, D2D1_ALPHA_MODE_PREMULTIPLIED))) else { return };
            all.insert(key, (p.clone(), b));
        }
        let Some((_, b)) = all.get(&key) else { return };
        let k = (r.w / p.w as f64).max(r.h / p.h as f64);
        let m = Mat::scale(k, k).then(Mat::shift(r.x + (r.w - p.w as f64 * k) / 2.0, r.y + (r.h - p.h as f64 * k) / 2.0));
        let how = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR };
        unsafe {
            let Ok(brush) = self.s.ctx.CreateBitmapBrush(b, Some(&how), Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: matrix(m) })) else { return };
            self.s.ctx.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r), radiusX: round as f32, radiusY: round as f32 }, &brush);
        }
    }

    /// A shape through these points: filled, and drawn along its points but not along its way back.
    pub fn shape(&self, points: &[(f64, f64)], ground: u32, line: u32, width: f64) {
        let Some((first, rest)) = points.split_first() else { return };
        let rest: Vec<_> = rest.iter().map(|p| point(p.0, p.1)).collect();
        let make = |from: Vector2, more: &[Vector2], closed: bool| -> Result<ID2D1PathGeometry> { unsafe {
            let g = self.s.ctx.GetFactory()?.CreatePathGeometry()?;
            let k = g.Open()?;
            k.BeginFigure(from, if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            k.AddLines(more);
            k.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
            k.Close()?;
            Ok(g)
        } };
        unsafe {
            if ground >> 24 > 0 && let Ok(g) = make(point(first.0, first.1), &rest, true) { self.s.ctx.FillGeometry(&g, self.brush(ground), None) }
            if line >> 24 > 0 && rest.len() > 2 && let Ok(g) = make(point(first.0, first.1), &rest, false) { self.s.ctx.DrawGeometry(&g, self.brush(line), width as f32, None) }
        }
    }

    pub fn clip(&self, r: R, f: impl FnOnce()) {
        unsafe { self.s.ctx.PushAxisAlignedClip(&rect(r), D2D1_ANTIALIAS_MODE_ALIASED) };
        f();
        unsafe { self.s.ctx.PopAxisAlignedClip() }
    }
}

/// How dark the shadow of a rounded square is, 0 to 1, in a picture of `side` x `side` points; the square begins `out` from its edge.
fn blurred(side: usize, out: f64, round: f64, soft: f64) -> Vec<f32> {
    let (half, c) = ((side as f64 - 2.0 * out) / 2.0, side as f64 / 2.0);
    let mut a: Vec<f32> = (0..side * side).map(|i| {
        let (x, y) = (((i % side) as f64 + 0.5 - c).abs() - half + round, ((i / side) as f64 + 0.5 - c).abs() - half + round);
        (0.5 - (x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - round)).clamp(0.0, 1.0) as f32
    }).collect();
    // three times evened out over a short way is nearly the bell curve
    let r = ((soft * soft * 4.0 + 1.0).sqrt() / 2.0 - 0.5).round() as i32;
    for _ in 0..3 { for down in [false, true] {
        let b = a.clone();
        let at = |line: usize, k: i32| if (0..side as i32).contains(&k) { b[if down { k as usize * side + line } else { line * side + k as usize }] } else { 0.0 };
        for line in 0..side {
            let mut sum: f32 = (-r..=r).map(|k| at(line, k)).sum();
            for k in 0..side as i32 {
                a[if down { k as usize * side + line } else { line * side + k as usize }] = sum / (2 * r + 1) as f32;
                sum += at(line, k + r + 1) - at(line, k - r);
            }
        }
    } }
    a
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shadow_is_dark_inside_and_fades_evenly() {
        let (round, soft) = (16.0, 16.0);
        let out = 40.0;
        let side = 2 * (16 + 40) + 1;
        let a = blurred(side, out, round, soft);
        let at = |x: usize, y: usize| a[y * side + x];
        assert!(at(0, side / 2) < 0.02 && at(side / 2, side / 2) > 0.3, "{} {}", at(0, side / 2), at(side / 2, side / 2));
        assert!((0..side / 2).all(|x| at(x + 1, side / 2) >= at(x, side / 2) - 1e-6));
        assert!((at(20, 30) - at(30, 20)).abs() < 1e-6 && (at(20, 30) - at(side - 21, 30)).abs() < 1e-5);
        assert!(blurred(19, 3.0, 6.0, 1.0)[19 * 9 + 9] > 0.99);
    }

    #[test]
    fn the_graph_counts_what_is_there() {
        // half of it pure red, half grey, and a clear corner that is no colour
        let mut bgra = [[0u8, 0, 200, 255], [100, 100, 100, 255]].concat().repeat(50 * 100);
        bgra[..4].fill(0);
        let g = graph(&Img { w: 100, h: 100, bgra, orientation: 1 });
        assert!(g[0][100] == 249 && g[0][50] == 250 && g[1][50] == 250 && g[1][100] == 0, "{:?}", g[0]);
        assert!(g[3][21] > 200 && g[3][50] > 200 && g[3][100] == 0);
    }
}
