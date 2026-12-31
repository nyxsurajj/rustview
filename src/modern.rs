//! AVIF and JPEG XL, without the codecs of the Microsoft Store.
//! rav1d (behind avif-decode) reads the first, the JPEG XL project's own Rust decoder the second.
use crate::{color, decode::Img};
use avif_decode::Image;
use jxl::api::{AlphaMode, Event, JxlColorType, JxlDataFormat, JxlDecoder, JxlDecoderOptions, JxlOutputBuffer, JxlParallelRunner, JxlParallelRunnerFun, JxlPixelFormat, ProfileLevel};
use rayon::prelude::*;
use std::{cell::Cell, sync::{Mutex, Once, mpsc::{Sender, channel}}, time::Duration};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Avif, Jxl }

/// What a file is, by its first bytes.
pub fn kind(b: &[u8]) -> Option<Kind> {
    if b.starts_with(&[0xFF, 0x0A]) || b.starts_with(b"\0\0\0\x0CJXL \r\n\x87\n") { return Some(Kind::Jxl) }
    if b.get(4..8)? != b"ftyp" { return None }
    // the main brand, or one of those it is compatible with
    let end = u32::from_be_bytes(b[..4].try_into().ok()?) as usize;
    b.get(8..end.min(b.len()))?.chunks_exact(4).any(|k| k == b"avif" || k == b"avis").then_some(Kind::Avif)
}

/// Every thread there is works on the picture.
struct Threads;
impl JxlParallelRunner for Threads {
    fn run(&mut self, n: usize, f: &JxlParallelRunnerFun<'_>) -> jxl::error::Result<()> { (0..n).into_par_iter().try_for_each(f) }
    fn num_threads(&self) -> usize { rayon::current_num_threads() }
}

/// None for what cannot be read. A file that was cut off gives what there is of it.
pub fn jxl(b: &[u8], most: u64) -> Option<Img> {
    let mut o = JxlDecoderOptions::default();
    o.alpha_mode = AlphaMode::Unpremultiplied;
    o.max_profile_level = ProfileLevel::Main10;
    o.sample_limit = Some(most as usize * 6);
    let mut d = JxlDecoder::new(o);
    let mut input = b;
    if d.process(&mut input, None, Some(&mut Threads)).ok()? != Event::BasicInfo { return None }
    let info = d.basic_info()?.clone();
    let (w, h) = info.size;
    if w == 0 || h == 0 || w as u64 * h as u64 > most || w > i32::MAX as usize || h > i32::MAX as usize { return None }
    d.set_pixel_format(JxlPixelFormat { color_type: JxlColorType::Bgra, color_data_format: Some(JxlDataFormat::U8 { bit_depth: 8 }), extra_channel_format: vec![None; info.extra_channels.len()] }).ok()?;
    let profile = d.output_color_profile()?;
    if profile.is_cmyk() { return None }
    let icc = profile.try_as_icc().map(|p| p.into_owned());
    let mut bgra = vec![0u8; w * h * 4];
    loop {
        let mut out = [JxlOutputBuffer::new(&mut bgra, h, w * 4)];
        match d.process(&mut input, Some(&mut out), Some(&mut Threads)) {
            Ok(Event::FrameHeader) => {}
            Ok(Event::FrameComplete { .. }) => break,
            // the end is missing, or damaged
            _ => if matches!(d.flush_pixels(&mut out, Some(&mut Threads)), Ok(true)) { break } else { return None },
        }
    }
    finish(bgra, w as u32, h as u32, icc, 1)
}

pub fn avif(b: &[u8], most: u64) -> Option<Img> {
    let about = About::read(b);
    if about.size.is_some_and(|(w, h)| w as u64 * h as u64 > most) { return None }
    let img = trapped(b.to_vec())?;
    let (w, h) = match &img {
        Image::Rgb8(i) => (i.width(), i.height()), Image::Rgba8(i) => (i.width(), i.height()), Image::Gray8(i) => (i.width(), i.height()),
        Image::Rgb16(i) => (i.width(), i.height()), Image::Rgba16(i) => (i.width(), i.height()), Image::Gray16(i) => (i.width(), i.height()),
    };
    if w == 0 || h == 0 || w as u64 * h as u64 > most { return None }
    let mut bgra = vec![0u8; w * h * 4];
    let hdr = about.colours.and_then(|(p, t)| color::Hdr::new(p, t));
    // row by row: the pixel of a source, as blue, green, red and alpha
    fn rows<P: Copy + Sync>(out: &mut [u8], from: &imgref::ImgVec<P>, f: impl Fn(P) -> [u8; 4] + Sync) {
        let (w, stride, buf) = (from.width(), from.stride(), from.buf());
        out.par_chunks_exact_mut(w * 4).enumerate().for_each(|(y, row)| for (o, p) in row.as_chunks_mut::<4>().0.iter_mut().zip(&buf[y * stride..][..w]) { *o = f(*p) });
    }
    let eight = |v: u16| (v >> 8) as u8;
    match &img {
        Image::Rgb8(i) => rows(&mut bgra, i, |p| [p.b, p.g, p.r, 255]),
        Image::Rgba8(i) => rows(&mut bgra, i, |p| [p.b, p.g, p.r, p.a]),
        Image::Gray8(i) => rows(&mut bgra, i, |p| { let v = p.value(); [v, v, v, 255] }),
        Image::Gray16(i) => rows(&mut bgra, i, |p| { let v = eight(p.value()); [v, v, v, 255] }),
        Image::Rgb16(i) => match &hdr { Some(t) => rows(&mut bgra, i, |p| t.bgra(p.r, p.g, p.b, 65535)), None => rows(&mut bgra, i, |p| [eight(p.b), eight(p.g), eight(p.r), 255]) },
        Image::Rgba16(i) => match &hdr { Some(t) => rows(&mut bgra, i, |p| t.bgra(p.r, p.g, p.b, p.a)), None => rows(&mut bgra, i, |p| [eight(p.b), eight(p.g), eight(p.r), eight(p.a)]) },
    }
    let icc = if hdr.is_some() { None } else { about.icc.or_else(|| about.colours.and_then(|(p, t)| color::known_profile(p, t))) };
    finish(bgra, w as u32, h as u32, icc, about.orientation)
}

/// rav1d over a damaged file ends the whole program: its panics may not leave the C functions they happen in. So it works on a thread of
/// its own, and a thread of it that is about to do that is stopped for good, on its way there.
fn trapped(b: Vec<u8>) -> Option<Image> {
    static ONE: Mutex<()> = Mutex::new(()); // it uses every core anyway, and so a panic is known to be of this file
    static WAITS: Mutex<Option<Sender<Option<Image>>>> = Mutex::new(None);
    static TRAP: Once = Once::new();
    thread_local! { static INSIDE: Cell<bool> = const { Cell::new(false) } }
    TRAP.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if INSIDE.get() || std::thread::current().name().is_some_and(|n| n.starts_with("rav1d")) {
                if let Some(s) = WAITS.lock().unwrap_or_else(|e| e.into_inner()).take() { let _ = s.send(None); }
                loop { std::thread::park() }
            }
            before(info)
        }));
    });
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let (tell, told) = channel();
    *WAITS.lock().unwrap_or_else(|e| e.into_inner()) = Some(tell.clone());
    std::thread::spawn(move || {
        INSIDE.set(true);
        let _ = tell.send(avif_decode::Decoder::from_avif(&b).ok().and_then(|d| d.to_image().ok()));
    });
    told.recv_timeout(Duration::from_secs(20)).ok().flatten()
}

/// Straight colours of any profile to what the window shows.
fn finish(mut bgra: Vec<u8>, w: u32, h: u32, icc: Option<Vec<u8>>, orientation: u8) -> Option<Img> {
    if let Some(icc) = icc { color::to_srgb(&mut bgra, &icc); }
    bgra.par_chunks_mut(1 << 20).for_each(color::premultiply);
    Some(Img { w, h, bgra, orientation })
}

/// What an AVIF says about its main picture outside of the coded pixels.
#[derive(Default, Debug)]
struct About {
    size: Option<(u32, u32)>,
    icc: Option<Vec<u8>>,
    /// The numbers of its primaries and its transfer curve (ITU-T H.273).
    colours: Option<(u16, u16)>,
    orientation: u8, // as EXIF counts
}

impl About {
    fn read(b: &[u8]) -> About {
        let mut a = About { orientation: 1, ..Default::default() };
        let _ = a.fill(b); // whatever was found before the file made no sense
        a
    }

    fn fill(&mut self, b: &[u8]) -> Option<()> {
        let meta = boxes(b).find(|x| x.0 == b"meta")?.1.get(4..)?;
        let main = boxes(meta).find(|x| x.0 == b"pitm").and_then(|x| if *x.1.first()? == 0 { be(x.1, 4, 2) } else { be(x.1, 4, 4) })?;
        let iprp = boxes(meta).find(|x| x.0 == b"iprp")?.1;
        let all: Vec<_> = boxes(boxes(iprp).find(|x| x.0 == b"ipco")?.1).collect();
        // which of them belong to the main picture
        let mut mine = Vec::new();
        for (_, m) in boxes(iprp).filter(|x| x.0 == b"ipma") {
            let (version, wide) = (*m.first()?, m.get(3)? & 1 != 0);
            let mut at = 8;
            for _ in 0..be(m, 4, 4)? {
                let id = if version == 0 { 2 } else { 4 };
                let item = be(m, at, id)?;
                at += id;
                let n = *m.get(at)?;
                at += 1;
                for _ in 0..n {
                    let i = if wide { be(m, at, 2)? & 0x7FFF } else { be(m, at, 1)? & 0x7F };
                    at += if wide { 2 } else { 1 };
                    if item == main { mine.push(i as usize) }
                }
            }
        }
        let (mut turn, mut mirror) = (0, None);
        for (kind, x) in mine.into_iter().filter_map(|i| all.get(i.checked_sub(1)?)) {
            match *kind {
                b"ispe" => self.size = Some((be(x, 4, 4)?, be(x, 8, 4)?)),
                b"irot" => turn = x.first()? & 3,
                b"imir" => mirror = Some(x.first()? & 1),
                b"colr" => match x.get(..4)? {
                    b"prof" | b"rICC" => self.icc = Some(x[4..].to_vec()),
                    b"nclx" => self.colours = Some((be(x, 4, 2)? as u16, be(x, 6, 2)? as u16)),
                    _ => {}
                },
                _ => {}
            }
        }
        // quarter turns to the left, then the mirror: 0 swaps top and bottom, 1 left and right
        self.orientation = match (turn, mirror) {
            (0, None) => 1, (0, Some(1)) | (2, Some(0)) => 2, (2, None) => 3, (0, Some(_)) | (2, Some(_)) => 4,
            (1, Some(0)) | (3, Some(1)) => 5, (3, None) => 6, (3, Some(_)) | (1, Some(_)) => 7, _ => 8,
        };
        Some(())
    }
}

fn be(b: &[u8], at: usize, n: usize) -> Option<u32> {
    Some(b.get(at..at.checked_add(n)?)?.iter().fold(0, |v, b| v << 8 | *b as u32))
}

/// Kind and contents of each box of an ISO media file, up to the first whose size cannot be right.
fn boxes(mut b: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let (size, kind) = (be(b, 0, 4)? as usize, b.get(4..8)?.try_into().ok()?);
        let (head, size) = match size { 0 => (8, b.len()), 1 => (16, usize::try_from(u64::from_be_bytes(b.get(8..16)?.try_into().ok()?)).ok()?), n => (8, n) };
        let body = b.get(head..size)?;
        b = &b[size..];
        Some((kind, body))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> { [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat() }

    /// An AVIF's boxes for two pictures; the second is the main one and has the properties `props`.
    fn file(props: &[Vec<u8>]) -> Vec<u8> {
        let other = bx(b"irot", &[2]);
        let ipco = bx(b"ipco", &[other, props.concat()].concat());
        let mut ipma = vec![0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 1, 1, 0, 2, props.len() as u8];
        ipma.extend((0..props.len()).map(|i| i as u8 + 2 | 0x80));
        let meta = [vec![0; 4], bx(b"pitm", &[0, 0, 0, 0, 0, 2]), bx(b"iprp", &[ipco, bx(b"ipma", &ipma)].concat())].concat();
        [bx(b"ftyp", b"avif\0\0\0\0mif1"), bx(b"meta", &meta)].concat()
    }

    #[test]
    fn the_main_pictures_own_properties_are_read() {
        let ispe = bx(b"ispe", &[0, 0, 0, 0, 0, 0, 0x17, 0x70, 0, 0, 0x0F, 0xA0]);
        let a = About::read(&file(&[ispe, bx(b"colr", b"nclx\0\x0C\0\x0D\0\0\0"), bx(b"irot", &[3])]));
        assert_eq!((a.size, a.colours, a.orientation), (Some((6000, 4000)), Some((12, 13)), 6));
        let a = About::read(&file(&[bx(b"colr", b"profABC"), bx(b"irot", &[1]), bx(b"imir", &[0])]));
        assert_eq!((a.icc.as_deref(), a.orientation), (Some(&b"ABC"[..]), 5));
        assert_eq!(About::read(&file(&[])).orientation, 1);
    }

    #[test]
    fn turn_and_mirror_are_the_exif_orientation_they_say() {
        use crate::view::upright;
        for turn in 0..4u8 { for mirror in [None, Some(0u8), Some(1)] {
            let mut p = vec![bx(b"irot", &[turn])];
            p.extend(mirror.map(|m| bx(b"imir", &[m])));
            // where the stored corner (0, 0) of a 3 x 2 picture goes: turned left step by step, then mirrored
            let ((mut x, mut y), (mut w, mut h)) = ((0.5, 0.5), (3.0, 2.0));
            for _ in 0..turn { ((x, y), (w, h)) = ((y, w - x), (h, w)) }
            match mirror { Some(0) => y = h - y, Some(_) => x = w - x, None => {} }
            let (m, size) = upright(About::read(&file(&p)).orientation, 3.0, 2.0);
            assert_eq!((m.at(0.5, 0.5), size), ((x, y), (w, h)), "turn {turn} mirror {mirror:?}");
        } }
    }

    #[test]
    fn kinds_are_told_by_the_first_bytes() {
        assert_eq!(kind(&file(&[])), Some(Kind::Avif));
        assert_eq!(kind(&bx(b"ftyp", b"mif1\0\0\0\0mif1avif")), Some(Kind::Avif));
        assert_eq!(kind(&bx(b"ftyp", b"heic\0\0\0\0mif1heic")), None);
        assert_eq!((kind(&[0xFF, 0x0A, 1]), kind(b"\0\0\0\x0CJXL \r\n\x87\n\0"), kind(b"\xFF\xD8\xFF"), kind(b"")), (Some(Kind::Jxl), Some(Kind::Jxl), None, None));
    }

    #[test]
    fn broken_files_give_nothing() {
        let f = file(&[bx(b"irot", &[1])]);
        for n in 0..f.len() { About::read(&f[..n]); }
        for at in 0..f.len() { let mut g = f.clone(); g[at] ^= 0xFF; About::read(&g); }
        assert!(avif(&f, 1 << 20).is_none() && jxl(&[0xFF, 0x0A], 1 << 20).is_none() && jxl(b"", 1 << 20).is_none());
    }
}
