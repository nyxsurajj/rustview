//! Any picture Windows has a codec for, and JPEGs with zune-jpeg, as premultiplied BGRA in stored order (turning is the GPU's work).
//! The WIC part is derived from WinRust's photoview (MIT OR Apache-2.0).
use crate::{color, modern, preview, view};
use std::path::Path;
use windows::{
    Win32::{Foundation::{E_FAIL, E_OUTOFMEMORY, GENERIC_READ}, Graphics::Imaging::*, System::Com::{StructuredStorage::PROPVARIANT, *}},
    core::*,
};
use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

pub struct Img {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
    pub orientation: u8,
}

/// 1 GB of pixels, past any camera; also keeps the sizes from overflowing.
pub const MAX_PIXELS: u64 = 250_000_000;

/// COM for a worker thread; it stays for the thread's life.
pub fn com_init() {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// A large JPEG at a quarter of its size, for the moment until the whole is there: the decoder skips most of the work.
/// Also the whole picture's size. `first`: the space for the very first picture, when nothing is on the screen yet.
pub fn quarter(path: &Path, first: Option<(u32, u32)>) -> Option<(Img, (u32, u32))> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    if !["jpg", "jpeg", "jpe", "jfif"].contains(&ext.as_str()) { return None }
    let mut head = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(path).ok()?, 256 * 1024), &mut head).ok()?;
    let info = preview::jpeg_info(&head);
    let (w, h) = info.size?;
    let (n, up) = (w as u64 * h as u64, if info.orientation >= 5 { (h as f64, w as f64) } else { (w as f64, h as f64) });
    // then ten milliseconds count: from 20 megapixels on it is there sooner than the whole, and is as good where no more of it can be seen
    let worth = n >= LARGE || first.is_some_and(|a| n >= 20_000_000 && view::fit(up, (a.0 as f64, a.1 as f64)) < 0.28);
    if !worth || n > MAX_PIXELS || info.components == 4 { return None }
    unsafe {
        let f = factory().ok()?;
        let frame = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        let (sw, sh) = (w.div_ceil(4), h.div_ceil(4));
        let s = f.CreateBitmapScaler().ok()?;
        s.Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant).ok()?;
        let c = f.CreateFormatConverter().ok()?;
        c.Initialize(&s, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut bgra = vec![0u8; sw as usize * sh as usize * 4];
        c.CopyPixels(std::ptr::null(), sw * 4, &mut bgra).ok()?;
        if let Some(icc) = preview::jpeg_icc(&head) { color::to_srgb(&mut bgra, &icc); }
        Some((Img { w: sw, h: sh, bgra, orientation: info.orientation }, (w, h)))
    }
}

/// From here on a picture is worth showing small first (pixels).
pub const LARGE: u64 = 32_000_000;

/// The whole picture, unless it has more than `most` pixels.
pub fn whole(path: &Path, most: u64) -> Result<Img> {
    if preview::is_raw(path) {
        // the camera's own full-size rendering, when the file has one: as good as developing it, and many times faster
        if let Some(p) = preview::read(path, u32::MAX) && preview::jpeg_info(&p.jpeg).size.is_some_and(|(w, h)| w.max(h) >= 1600)
            && let Ok(img) = jpeg(&p.jpeg, most)
        {
            return Ok(Img { orientation: p.orientation, ..img });
        }
        return wic_file(path, most).or_else(|e| {
            let p = preview::read(path, u32::MAX).ok_or(e)?;
            Ok(Img { orientation: p.orientation, ..jpeg(&p.jpeg, most)? })
        });
    }
    let mut start = [0u8; 32];
    let _ = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut start));
    let is_jpeg = start[..2] == [0xFF, 0xD8];
    if start.starts_with(b"\x89PNG") && let Some(img) = png(&std::fs::read(path)?, most) { return Ok(img) }
    if is_jpeg { return jpeg(&std::fs::read(path)?, most) }
    if let Some(k) = modern::kind(&start) {
        let b = std::fs::read(path)?;
        // what these do not know (an AVIF made of tiles) Windows may, when it has the codec
        if let Some(img) = if k == modern::Kind::Avif { modern::avif(&b, most) } else { modern::jxl(&b, most) } { return Ok(img) }
    }
    wic_file(path, most).or_else(|e| {
        // Windows refuses icons whose PNG has no alpha: the PNG alone is fine
        let b = if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("ico")) { std::fs::read(path)? } else { return Err(e) };
        wic_bytes(icon_png(&b).ok_or(e)?, most)
    })
}

/// The largest PNG inside an icon file.
fn icon_png(b: &[u8]) -> Option<&[u8]> {
    if !b.starts_with(&[0, 0, 1, 0]) { return None }
    let u32_at = |i: usize| b.get(i..i + 4).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as usize);
    (0..*b.get(4)? as usize).filter_map(|n| {
        let e = 6 + n * 16;
        let at = u32_at(e + 12)?;
        b.get(at..at.checked_add(u32_at(e + 8)?)?).filter(|p| p.starts_with(b"\x89PNG"))
    }).max_by_key(|p| p.get(16..20))
}

/// Why a file cannot be shown, and the codec in the Microsoft Store that would help.
#[derive(Clone, Debug, PartialEq)]
pub struct Trouble { pub why: String, pub codec: Option<&'static str> }

/// What went wrong, in words that help: of a text that is called a picture Windows says "The component cannot be found".
pub fn trouble(path: &Path, e: &Error) -> Trouble {
    let only = |why: &str| Trouble { why: why.into(), codec: None };
    match std::fs::metadata(path) {
        Err(m) if m.kind() == std::io::ErrorKind::NotFound => return only("It was moved, renamed or deleted."),
        Ok(m) if m.len() == 0 => return only("The file is empty."),
        _ => {}
    }
    let code = e.code().0 as u32;
    let mut b = [0u8; 12];
    let _ = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut b));
    // Windows knows nothing that reads this format; or it does, but not the codec inside of it
    let codec = match code {
        0xC00D_5212 if &b[4..8] == b"ftyp" => Some("9NMZLZ57R3T7"),
        0x8898_2F50 if preview::is_raw(path) => Some("9NCTDW2W1BH8"),
        0x8898_2F50 if &b[4..8] == b"ftyp" => Some("9PMMSR1CGPWG"),
        0x8898_2F50 if b.starts_with(b"RIFF") && &b[8..] == b"WEBP" => Some("9PG2DK419DRG"),
        _ => None,
    };
    if codec.is_some() { return Trouble { why: "Windows needs one more codec for this format.".into(), codec } }
    // everything WIC says about the contents of a file
    if code >> 12 == 0x8_8982 { return only("The file is damaged, or it is not a picture.") }
    if e.code() == too_big().code() { return only("It is too large.") }
    only(e.message().trim())
}

pub fn too_big() -> Error {
    E_OUTOFMEMORY.into()
}

/// zune-jpeg; what it does not take (CMYK, a damaged file) goes to Windows' decoder.
pub fn jpeg(b: &[u8], most: u64) -> Result<Img> {
    let info = preview::jpeg_info(b);
    if info.size.is_some_and(|(w, h)| w as u64 * h as u64 > most) {
        return Err(too_big());
    }
    // measured: zune-jpeg is a little faster up to about 30 megapixels, Windows above
    let large = info.size.is_some_and(|(w, h)| w as u64 * h as u64 > LARGE);
    if large && let Ok(img) = wic_bytes(b, most) {
        return Ok(img);
    }
    if matches!(info.components, 1 | 3) && let Some(img) = zune(b, info.orientation) {
        return Ok(img);
    }
    wic_bytes(b, most)
}

/// The usual PNGs (8-bit colour, with or without alpha) with zune-png, measured at a third of the time Windows takes.
/// None for the others and for damaged files: Windows' decoder knows them all.
pub fn png(b: &[u8], most: u64) -> Option<Img> {
    let head = b.get(16..29)?;
    let size = |i: usize| u32::from_be_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
    let (w, h, alpha) = (size(0), size(4), head[9] == 6);
    if w == 0 || h == 0 || w as u64 * h as u64 > most || head[8] != 8 || !matches!(head[9], 2 | 6) || head[12] != 0 { return None }
    // what comes before the pixels: one clear colour, an animation and a turned picture are left to Windows
    let mut at = 8;
    loop {
        let len = u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize;
        match b.get(at + 4..at + 8)? { b"IDAT" => break, b"tRNS" | b"acTL" | b"eXIf" => return None, _ => at = at.checked_add(len)?.checked_add(12)? }
    }
    let options = DecoderOptions::new_fast().png_set_add_alpha_channel(true).set_max_width(w as usize).set_max_height(h as usize);
    let mut d = zune_png::PngDecoder::new_with_options(ZCursor::new(b), options);
    let mut bgra = d.decode_raw().ok()?;
    if bgra.len() != w as usize * h as usize * 4 { return None }
    let icc = d.info().and_then(|i| i.icc_profile.clone());
    let part = (h as usize).div_ceil(6) * w as usize * 4;
    let each = |bgra: &mut [u8], f: fn(&mut [u8])| std::thread::scope(|s| for p in bgra.chunks_mut(part) { s.spawn(move || f(p)); });
    each(&mut bgra, |p| for c in p.as_chunks_mut::<4>().0 { c.swap(0, 2) });
    if let Some(icc) = icc { color::to_srgb(&mut bgra, &icc); }
    if alpha { each(&mut bgra, color::premultiply) }
    Some(Img { w, h, bgra, orientation: 1 })
}

pub fn zune(b: &[u8], orientation: u8) -> Option<Img> {
    let options = DecoderOptions::new_fast().jpeg_set_out_colorspace(ColorSpace::BGRA).set_max_width(65_535).set_max_height(65_535);
    let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(b), options);
    d.decode_headers().ok()?;
    let (w, h) = d.dimensions()?;
    let mut bgra = d.decode().ok()?;
    if let Some(icc) = d.icc_profile() { color::to_srgb(&mut bgra, &icc); }
    (bgra.len() == w * h * 4).then_some(Img { w: w as u32, h: h as u32, bgra, orientation })
}

fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

pub fn wic_file(path: &Path, most: u64) -> Result<Img> {
    unsafe {
        let f = factory()?;
        let dec = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        wic(&f, &dec, most, webp_icc(path))
    }
}

pub fn wic_bytes(b: &[u8], most: u64) -> Result<Img> {
    unsafe {
        let f = factory()?;
        let s = f.CreateStream()?;
        s.InitializeFromMemory(b)?;
        let dec = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        wic(&f, &dec, most, None)
    }
}

/// A WebP's colour profile, which Windows' codec does not hand out: it comes first in the file, right after the header.
fn webp_icc(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = [0u8; 38];
    f.read_exact(&mut h).ok()?;
    if &h[..4] != b"RIFF" || &h[8..16] != b"WEBPVP8X" || &h[30..34] != b"ICCP" { return None }
    let len = u32::from_le_bytes([h[34], h[35], h[36], h[37]]) as u64;
    let mut icc = Vec::new();
    f.take(len.min(4 << 20)).read_to_end(&mut icc).ok()?;
    (icc.len() as u64 == len).then_some(icc)
}

/// The colour profile inside the file.
unsafe fn profile(f: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<Vec<u8>> {
    unsafe {
        let mut n = 0;
        frame.GetColorContexts(&mut [], &mut n).ok()?;
        let mut all = (0..n.min(8)).map(|_| f.CreateColorContext().ok()).collect::<Vec<_>>();
        frame.GetColorContexts(&mut all, &mut n).ok()?;
        all.into_iter().flatten().find_map(|c| {
            if c.GetType().ok()? != WICColorContextProfile { return None }
            let mut len = 0;
            let _ = c.GetProfileBytes(&mut [], &mut len);
            let mut b = vec![0; len as usize];
            c.GetProfileBytes(&mut b, &mut len).ok()?;
            (!b.is_empty()).then_some(b)
        })
    }
}

unsafe fn wic(f: &IWICImagingFactory, dec: &IWICBitmapDecoder, most: u64, known: Option<Vec<u8>>) -> Result<Img> {
    unsafe {
        let kind = dec.GetContainerFormat()?;
        // an icon file holds the same picture in several sizes: the largest
        let mut frame = dec.GetFrame(0)?;
        let size = |fr: &IWICBitmapFrameDecode| -> Result<(u32, u32)> { let (mut w, mut h) = (0, 0); fr.GetSize(&mut w, &mut h)?; Ok((w, h)) };
        if kind == GUID_ContainerFormatIco {
            for i in 1..dec.GetFrameCount()? {
                let other = dec.GetFrame(i)?;
                if size(&other)?.0 > size(&frame)?.0 { frame = other }
            }
        }
        let (w, h) = size(&frame)?;
        if w == 0 || h == 0 { return Err(E_FAIL.into()) }
        if w as u64 * h as u64 > most { return Err(too_big()) }
        let orientation = frame.GetMetadataQueryReader().and_then(|q| {
            let mut v = PROPVARIANT::default();
            q.GetMetadataByName(if kind == GUID_ContainerFormatTiff { w!("/ifd/{ushort=274}") } else { w!("/app1/ifd/{ushort=274}") }, &mut v)?;
            u16::try_from(&v)
        }).unwrap_or(1) as u8;
        let conv = f.CreateFormatConverter()?;
        // colours are converted before they are multiplied by the alpha
        let icc = known.or_else(|| profile(f, &frame));
        let format = if icc.is_some() { &GUID_WICPixelFormat32bppBGRA } else { &GUID_WICPixelFormat32bppPBGRA };
        conv.Initialize(&frame, format, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut bgra)?;
        if let Some(icc) = icc {
            color::to_srgb(&mut bgra, &icc);
            color::premultiply(&mut bgra);
        }
        Ok(Img { w, h, bgra, orientation })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_wrong_is_said_in_words_that_help() {
        let d = std::env::temp_dir().join(format!("rustview-trouble-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let none = Error::from_hresult(windows::core::HRESULT(0x8898_2F50_u32 as i32));
        let of = |name: &str, b: Option<&[u8]>, e: &Error| { let f = d.join(name); if let Some(b) = b { std::fs::write(&f, b).unwrap() } let t = trouble(&f, e); (t.why, t.codec) };
        assert!(of("gone.jpg", None, &none).0.contains("deleted"));
        assert_eq!(of("empty.jpg", Some(b""), &none), ("The file is empty.".into(), None));
        assert!(of("text.png", Some(b"hello, this is a text"), &none).0.contains("not a picture"));
        assert_eq!(of("a.webp", Some(b"RIFF\x10\0\0\0WEBPVP8 "), &none).1, Some("9PG2DK419DRG"));
        assert_eq!(of("a.heic", Some(b"\0\0\0\x18ftypheic"), &none).1, Some("9PMMSR1CGPWG"));
        assert_eq!(of("b.heic", Some(b"\0\0\0\x18ftypheic"), &Error::from_hresult(windows::core::HRESULT(0xC00D_5212_u32 as i32))).1, Some("9NMZLZ57R3T7"));
        assert_eq!(of("a.cr2", Some(b"II*\0 and so on"), &none).1, Some("9NCTDW2W1BH8"));
        // damaged, and the codec is there
        assert_eq!(of("b.webp", Some(b"RIFF\x10\0\0\0WEBPVP8 "), &Error::from_hresult(windows::core::HRESULT(0x8898_2F60_u32 as i32))), ("The file is damaged, or it is not a picture.".into(), None));
        assert!(of("large.png", Some(b"\x89PNG\r\n\x1a\n and so on"), &too_big()).0.contains("too large"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A BMP of one row: blue-green-red triples.
    fn bmp(px: &[[u8; 3]]) -> Vec<u8> {
        let row = (px.len() * 3).next_multiple_of(4) as u32;
        let mut b = b"BM".to_vec();
        for v in [54 + row, 0, 54, 40, px.len() as u32, 1, 1 | 24 << 16, 0, row, 0, 0, 0, 0] { b.extend(v.to_le_bytes()) }
        b.extend(px.iter().flatten());
        b.resize(54 + row as usize, 0);
        b
    }

    #[test]
    fn wic_gives_bgra_and_refuses_what_is_too_big() {
        com_init();
        let b = bmp(&[[1, 2, 3], [4, 5, 6]]);
        let i = wic_bytes(&b, MAX_PIXELS).unwrap();
        assert_eq!((i.w, i.h, i.orientation, i.bgra), (2, 1, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]));
        assert_eq!(wic_bytes(&b, 1).err().map(|e| e.code()), Some(E_OUTOFMEMORY));
    }

    #[test]
    fn broken_files_are_errors() {
        com_init();
        for b in [&b""[..], b"\xFF\xD8", b"\xFF\xD8\xFF\xE0\0\x10JFIF", b"not a picture at all"] {
            assert!(jpeg(b, MAX_PIXELS).is_err());
        }
        assert!(whole(Path::new("Z:\\none.jpg"), MAX_PIXELS).is_err());
    }

    #[test]
    fn a_quarter_is_only_made_of_large_jpegs() {
        assert!(quarter(Path::new("Z:\\none.jpg"), None).is_none() && quarter(Path::new("a.png"), Some((800, 600))).is_none());
    }
}
