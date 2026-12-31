//! Changes to a picture: turned, flipped, cropped, its light and colours; and writing the result to a file.
use crate::{bars::R, color, decode::{self, Img}, preview, view::{self, Mat}, wide};
use std::path::Path;
use windows::{
    Win32::{Foundation::GENERIC_WRITE, Graphics::Imaging::*, System::Com::{StructuredStorage::{IPropertyBag2, PROPBAG2, PROPVARIANT}, *}, System::Variant::VARIANT},
    core::*,
};

pub const NAMES: [&str; 4] = ["Brightness", "Contrast", "Saturation", "Warmth"];

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Edit {
    pub turns: u8,
    pub flip: bool, // left to right, after the turns
    pub cropping: bool,
    /// Left, top, right, bottom as parts of the picture as it is seen.
    pub crop: [f64; 4],
    /// -1 to 1 each, in the order of NAMES.
    pub adjust: [f32; 4],
    pub grab: u8, // which sides of the crop are being dragged: 1 left, 2 top, 4 right, 8 bottom
}
impl Default for Edit {
    fn default() -> Self { Edit { turns: 0, flip: false, cropping: false, crop: [0.0, 0.0, 1.0, 1.0], adjust: [0.0; 4], grab: 0 } }
}

impl Edit {
    pub fn turn(&mut self, right: bool) {
        // seen through a flip, right is left
        self.turns = (self.turns + if right != self.flip { 1 } else { 3 }) % 4;
        let [l, t, r, b] = self.crop;
        self.crop = if right { [1.0 - b, l, 1.0 - t, r] } else { [t, 1.0 - r, b, 1.0 - l] };
    }
    pub fn flip_h(&mut self) {
        self.flip = !self.flip;
        let [l, t, r, b] = self.crop;
        self.crop = [1.0 - r, t, 1.0 - l, b];
    }
    pub fn flip_v(&mut self) {
        (self.flip, self.turns) = (!self.flip, (self.turns + 2) % 4);
        let [l, t, r, b] = self.crop;
        self.crop = [l, 1.0 - b, r, 1.0 - t];
    }
    pub fn changed(&self) -> bool { Edit { cropping: false, grab: 0, ..*self } != Edit::default() }

    /// Which sides are near a point; all of them inside, to move the whole.
    pub fn sides(&self, pic: R, x: f64, y: f64, near: f64) -> u8 {
        let c = self.crop_on(pic);
        let grown = c.inset(-near);
        if !grown.has(x, y) { return 0 }
        let mut g = 0;
        if (x - c.x).abs() <= near { g |= 1 } else if (x - c.x - c.w).abs() <= near { g |= 4 }
        if (y - c.y).abs() <= near { g |= 2 } else if (y - c.y - c.h).abs() <= near { g |= 8 }
        if g == 0 { 15 } else { g }
    }
    pub fn crop_on(&self, pic: R) -> R {
        let [l, t, r, b] = self.crop;
        R::new(pic.x + l * pic.w, pic.y + t * pic.h, (r - l) * pic.w, (b - t) * pic.h)
    }
    /// Moves the grabbed sides by a part of the picture.
    pub fn drag(&mut self, dx: f64, dy: f64) {
        const LEAST: f64 = 0.02;
        let c = &mut self.crop;
        if self.grab == 15 {
            let (dx, dy) = (dx.clamp(-c[0], 1.0 - c[2]), dy.clamp(-c[1], 1.0 - c[3]));
            *c = [c[0] + dx, c[1] + dy, c[2] + dx, c[3] + dy];
            return;
        }
        if self.grab & 1 != 0 { c[0] = (c[0] + dx).clamp(0.0, c[2] - LEAST) }
        if self.grab & 4 != 0 { c[2] = (c[2] + dx).clamp(c[0] + LEAST, 1.0) }
        if self.grab & 2 != 0 { c[1] = (c[1] + dy).clamp(0.0, c[3] - LEAST) }
        if self.grab & 8 != 0 { c[3] = (c[3] + dy).clamp(c[1] + LEAST, 1.0) }
    }
}

/// Red, green, blue out of red, green, blue and one, all 0 to 1. The same on screen (Direct2D) and in the file.
pub fn matrix(adjust: [f32; 4]) -> Option<[[f32; 4]; 3]> {
    if adjust == [0.0; 4] { return None }
    let [bright, contrast, sat, warm] = adjust;
    let (s, c) = (1.0 + sat, if contrast > 0.0 { 1.0 + contrast } else { 1.0 + contrast * 0.7 });
    let luma = [0.2126, 0.7152, 0.0722];
    let tint = [1.0 + 0.2 * warm, 1.0 + 0.03 * warm, 1.0 - 0.2 * warm];
    let mut m = [[0.0; 4]; 3];
    for (o, row) in m.iter_mut().enumerate() {
        for i in 0..3 { row[i] = (luma[i] * (1.0 - s) + if i == o { s } else { 0.0 }) * c * tint[o] }
        row[3] = (0.5 - 0.5 * c) * tint[o] + bright * 0.4;
    }
    Some(m)
}

/// The picture as edited, upright, straight alpha.
pub fn render(i: &Img, e: &Edit) -> Img {
    let (m, (w, h)) = view::placed(i.orientation, e.turns, e.flip, i.w as f64, i.h as f64);
    let [l, t, r, b] = e.crop;
    let (x0, y0) = ((l * w).round() as usize, (t * h).round() as usize);
    let (cw, ch) = ((((r * w).round() as usize) - x0).max(1), (((b * h).round() as usize) - y0).max(1));
    let back = m.inverse();
    let colours = matrix(e.adjust);
    let mut out = vec![0u8; cw * ch * 4];
    let rows = ch.div_ceil(std::thread::available_parallelism().map_or(4, |n| n.get()).min(12));
    std::thread::scope(|s| for (n, part) in out.chunks_mut(rows * cw * 4).enumerate() {
        s.spawn(move || for (y, row) in part.chunks_exact_mut(cw * 4).enumerate() {
            for (x, p) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (u, v) = back.at((x0 + x) as f64 + 0.5, (y0 + n * rows + y) as f64 + 0.5);
                let at = ((v as usize).min(i.h as usize - 1) * i.w as usize + (u as usize).min(i.w as usize - 1)) * 4;
                let mut q = [i.bgra[at], i.bgra[at + 1], i.bgra[at + 2], i.bgra[at + 3]];
                if q[3] != 255 && q[3] != 0 { for c in 0..3 { q[c] = (q[c] as u32 * 255 / q[3] as u32).min(255) as u8 } }
                if let Some(m) = &colours {
                    let (r, g, b) = (q[2] as f32, q[1] as f32, q[0] as f32);
                    for (o, row) in m.iter().enumerate() { q[2 - o] = (row[0] * r + row[1] * g + row[2] * b + row[3] * 255.0).round().clamp(0.0, 255.0) as u8 }
                }
                *p = q;
            }
        });
    });
    Img { w: cw as u32, h: ch as u32, bgra: out, orientation: 1 }
}

/// To another size, with Windows' best filter.
pub fn resize(i: &Img, w: u32, h: u32) -> Result<Img> {
    if w == 0 || h == 0 || w as u64 * h as u64 > decode::MAX_PIXELS { return Err(decode::too_big()) }
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        // clear pixels have no colour to give to their neighbours
        let from = f.CreateBitmapFromMemory(i.w, i.h, &GUID_WICPixelFormat32bppBGRA, i.w * 4, &i.bgra)?;
        let clear = f.CreateFormatConverter()?;
        clear.Initialize(&from, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let s = f.CreateBitmapScaler()?;
        s.Initialize(&clear, w, h, WICBitmapInterpolationModeHighQualityCubic)?;
        let back = f.CreateFormatConverter()?;
        back.Initialize(&s, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bgra = vec![0; w as usize * h as usize * 4];
        back.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        Ok(Img { w, h, bgra, orientation: 1 })
    }
}

/// Reads `from`, edits it and writes `to` (JPEG, PNG, TIFF or BMP by its name). The camera's details go along from JPEG to JPEG.
/// `base`: instead of what is in `from`, a picture that was made of it.
pub fn save(from: &Path, to: &Path, e: &Edit, size: Option<(u32, u32)>, base: Option<&Img>) -> Result<()> {
    let ext_of = |p: &Path| p.extension().unwrap_or_default().to_string_lossy().to_lowercase().replace("jpeg", "jpg");
    let ext = ext_of(to);
    if !e.changed() && size.is_none() && base.is_none() && ext == ext_of(from) {
        // nothing to change: the file itself, without another round of compression
        if from != to { std::fs::copy(from, to)?; }
        return Ok(());
    }
    let mut img = match base { Some(b) => render(b, e), None => render(&decode::whole(from, decode::MAX_PIXELS)?, e) };
    if let Some((w, h)) = size { img = resize(&img, w, h)? }
    let kind = match ext.as_str() {
        "png" => GUID_ContainerFormatPng,
        "tif" | "tiff" => GUID_ContainerFormatTiff,
        "bmp" => GUID_ContainerFormatBmp,
        _ => GUID_ContainerFormatJpeg,
    };
    // written beside it first: a full disk must not cost the picture that was there
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let r = unsafe { encode(&img, Path::new(&part), &kind, from) }.and_then(|()| Ok(std::fs::rename(&part, to)?));
    if r.is_err() { let _ = std::fs::remove_file(&part); }
    r
}

/// A PNG for the clipboard: programs that know it keep what is clear.
pub fn png(img: &Img) -> Result<Vec<u8>> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let memory = windows::Win32::UI::Shell::SHCreateMemStream(None).ok_or(Error::from(windows::Win32::Foundation::E_OUTOFMEMORY))?;
        let s = f.CreateStream()?;
        s.InitializeFromIStream(&memory)?;
        write(&f, &s, img, &GUID_ContainerFormatPng, Path::new(""))?;
        let mut n = 0;
        memory.Seek(0, STREAM_SEEK_END, Some(&mut n))?;
        memory.Seek(0, STREAM_SEEK_SET, None)?;
        let mut b = vec![0u8; n as usize];
        memory.Read(b.as_mut_ptr().cast(), n as u32, None).ok()?;
        Ok(b)
    }
}

unsafe fn encode(img: &Img, to: &Path, kind: &GUID, from: &Path) -> Result<()> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let s = f.CreateStream()?;
        s.InitializeFromFilename(PCWSTR(wide(to).as_ptr()), GENERIC_WRITE.0)?;
        write(&f, &s, img, kind, from)
    }
}

unsafe fn write(f: &IWICImagingFactory, s: &IWICStream, img: &Img, kind: &GUID, from: &Path) -> Result<()> {
    unsafe {
        let enc = f.CreateEncoder(kind, std::ptr::null())?;
        enc.Initialize(s, WICBitmapEncoderNoCache)?;
        let (mut frame, mut bag) = (None, None);
        enc.CreateNewFrame(&mut frame, &mut bag)?;
        let frame = frame.ok_or(Error::from(windows::Win32::Foundation::E_FAIL))?;
        let jpeg = *kind == GUID_ContainerFormatJpeg;
        if jpeg && let Some(bag) = &bag {
            let mut name = wide("ImageQuality");
            let o = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            let bag: &IPropertyBag2 = bag;
            let _ = bag.Write(1, &o, &VARIANT::from(0.95f32));
        }
        frame.Initialize(bag.as_ref())?;
        frame.SetSize(img.w, img.h)?;
        let mut format = if jpeg { GUID_WICPixelFormat24bppBGR } else { GUID_WICPixelFormat32bppBGRA };
        frame.SetPixelFormat(&mut format)?;
        if jpeg { let _ = details(f, &frame, from); }
        let mut over;
        let mut px = &img.bgra;
        if jpeg && px.as_chunks::<4>().0.iter().any(|p| p[3] != 255) {
            over = px.clone();
            color::premultiply(&mut over);
            for p in over.as_chunks_mut::<4>().0 { let white = 255 - p[3]; for c in 0..3 { p[c] = p[c].saturating_add(white) } p[3] = 255 }
            px = &over;
        }
        let bmp = f.CreateBitmapFromMemory(img.w, img.h, &GUID_WICPixelFormat32bppBGRA, img.w * 4, px)?;
        let conv = f.CreateFormatConverter()?;
        conv.Initialize(&bmp, &format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        frame.WriteSource(&conv, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()
    }
}

/// Date, camera, place: copied, except for what is no longer true.
unsafe fn details(f: &IWICImagingFactory, to: &IWICBitmapFrameEncode, from: &Path) -> Result<()> {
    unsafe {
        let mut start = [0u8; 2];
        std::io::Read::read_exact(&mut std::fs::File::open(from)?, &mut start)?;
        if start != [0xFF, 0xD8] { return Ok(()) }
        let b = std::fs::read(from)?;
        if preview::jpeg_info(&b).size.is_none() { return Ok(()) }
        let s = f.CreateStream()?;
        s.InitializeFromMemory(&b)?;
        let dec = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?;
        let q = dec.GetFrame(0)?.GetMetadataQueryReader()?;
        let w = to.GetMetadataQueryWriter()?;
        // field by field: whole blocks would bring the old size, preview and colour profile along
        const FIELDS: &[&str] = &[
            "271", "272", "306", "315", "33432", // maker, model, date, author, copyright
        ];
        const EXIF: &[&str] = &["33434", "33437", "34850", "34855", "36867", "36868", "36880", "36881", "36882", "37380", "37383", "37385", "37386", "41986", "41987", "41989", "42034", "42035", "42036"];
        let copy = |name: String| {
            let n = wide(&name);
            let mut v = PROPVARIANT::default();
            if q.GetMetadataByName(PCWSTR(n.as_ptr()), &mut v).is_ok() { let _ = w.SetMetadataByName(PCWSTR(n.as_ptr()), &v); }
        };
        for t in FIELDS { copy(format!("/app1/ifd/{{ushort={t}}}")) }
        for t in EXIF { copy(format!("/app1/ifd/exif/{{ushort={t}}}")) }
        for t in 0..=31 { copy(format!("/app1/ifd/gps/{{ushort={t}}}")) }
        Ok(())
    }
}

/// Where the pixels of the picture go in the window, for tests of both ways to draw it.
pub fn placed_mat(o: u8, e: &Edit, w: f64, h: f64) -> Mat { view::placed(o, e.turns, e.flip, w, h).0 }

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(w: u32, h: u32) -> Img { Img { w, h, bgra: (0..w * h).flat_map(|n| [n as u8 * 10, 0, 0, 255]).collect(), orientation: 1 } }
    fn seen(i: &Img) -> Vec<u8> { i.bgra.as_chunks::<4>().0.iter().map(|p| p[0] / 10).collect() }

    #[test]
    fn turns_and_flips_in_any_order_are_what_is_seen() {
        // 0 1 2
        // 3 4 5
        let i = letters(3, 2);
        let mut e = Edit::default();
        e.turn(true);
        assert_eq!(seen(&render(&i, &e)), [3, 0, 4, 1, 5, 2]);
        e.flip_h();
        assert_eq!(seen(&render(&i, &e)), [0, 3, 1, 4, 2, 5]);
        e.turn(true);
        assert_eq!(seen(&render(&i, &e)), [2, 1, 0, 5, 4, 3]);
        e.flip_v();
        assert_eq!(seen(&render(&i, &e)), [5, 4, 3, 2, 1, 0]);
        e.turn(false);
        e.turn(false);
        assert_eq!(seen(&render(&i, &e)), [0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn the_crop_stays_on_the_same_part() {
        let i = letters(4, 2);
        let mut e = Edit { crop: [0.0, 0.0, 0.25, 0.5], ..Default::default() }; // only 0
        for _ in 0..4 {
            e.turn(true);
            assert_eq!(seen(&render(&i, &e)), [0]);
            e.flip_h();
            assert_eq!(seen(&render(&i, &e)), [0]);
            e.flip_v();
            assert_eq!(seen(&render(&i, &e)), [0]);
        }
    }

    #[test]
    fn dragging_the_crop_keeps_it_inside() {
        let mut e = Edit { grab: 1 | 2, ..Default::default() };
        e.drag(0.5, 5.0);
        assert_eq!(e.crop, [0.5, 0.98, 1.0, 1.0]);
        e.grab = 15;
        e.drag(-9.0, -9.0);
        assert!(e.crop[0] == 0.0 && e.crop[1] == 0.0 && (e.crop[2] - 0.5).abs() < 1e-9);
        let pic = R::new(100.0, 100.0, 200.0, 200.0);
        let e = Edit::default();
        assert_eq!((e.sides(pic, 101.0, 299.0, 8.0), e.sides(pic, 200.0, 200.0, 8.0), e.sides(pic, 50.0, 200.0, 8.0)), (1 | 8, 15, 0));
    }

    #[test]
    fn colours() {
        assert!(matrix([0.0; 4]).is_none());
        let px = |a: [f32; 4]| { let i = Img { w: 1, h: 1, bgra: vec![50, 100, 200, 255], orientation: 1 }; render(&i, &Edit { adjust: a, ..Default::default() }).bgra };
        let grey = px([0.0, 0.0, -1.0, 0.0]);
        assert!(grey[0].abs_diff(grey[1]) <= 1 && grey[1].abs_diff(grey[2]) <= 1);
        assert!(px([0.5, 0.0, 0.0, 0.0])[1] > 140 && px([0.0, 0.0, 0.0, 1.0])[2] > 220 && px([0.0, 1.0, 0.0, 0.0])[0] == 0);
    }

    #[test]
    fn saved_files_come_back_and_failures_leave_the_old_file() {
        crate::decode::com_init();
        let dir = std::env::temp_dir().join(format!("rustview-edit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bmp = dir.join("a.bmp");
        let i = Img { w: 40, h: 20, bgra: (0..800).flat_map(|n| if n % 40 < 20 { [0, 0, 250, 255] } else { [250, 0, 0, 255] }).collect(), orientation: 1 };
        unsafe { encode(&i, &bmp, &GUID_ContainerFormatBmp, &bmp).unwrap() };
        let mut e = Edit { crop: [0.0, 0.0, 0.5, 1.0], ..Default::default() };
        e.turn(true);
        for name in ["b.jpg", "b.png", "b.tif", "a.bmp"] {
            let to = dir.join(name);
            save(&bmp, &to, &e, None, None).unwrap();
            let b = decode::whole(&to, 10_000).unwrap();
            assert_eq!((b.w, b.h), (20, 20), "{name}");
            assert!(b.bgra[2] > 240 && b.bgra[0] < 12, "{name}: the red half");
        }
        assert!(save(&dir.join("none.png"), &dir.join("b.png"), &e, None, None).is_err());
        assert!(decode::whole(&dir.join("b.png"), 10_000).is_ok());
        save(&bmp, &dir.join("small.png"), &Edit::default(), Some((10, 7)), None).unwrap();
        let s = decode::whole(&dir.join("small.png"), 10_000).unwrap();
        assert_eq!((s.w, s.h), (10, 7));
        assert!(save(&bmp, &dir.join("huge.png"), &Edit::default(), Some((60_000, 60_000)), None).is_err());
        // a picture made of the file is saved instead of it, and half clear stays half clear
        let made = Img { w: 2, h: 1, bgra: vec![0, 100, 0, 128, 0, 0, 0, 0], orientation: 1 };
        save(&bmp, &dir.join("made.png"), &Edit::default(), None, Some(&made)).unwrap();
        assert_eq!(decode::whole(&dir.join("made.png"), 100).unwrap().bgra, [0, 100, 0, 128, 0, 0, 0, 0]);
        assert!(png(&render(&made, &Edit::default())).unwrap().starts_with(b"\x89PNG"));
        save(&bmp, &dir.join("same.bmp"), &Edit::default(), None, None).unwrap();
        assert_eq!(std::fs::read(&bmp).unwrap(), std::fs::read(dir.join("same.bmp")).unwrap());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
