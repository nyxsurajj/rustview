//! Two things a trained model does better than arithmetic: taking away the background of a picture, and enlarging it. Both run on this
//! computer, in the engine that is a part of Windows (Windows ML, which is ONNX Runtime and DirectML). No picture leaves it.
use crate::{color, data_dir, decode::Img, edit::{self, Edit}, net::{self, Said}};
use rayon::prelude::*;
use std::{path::PathBuf, sync::{Mutex, atomic::AtomicU32}};
use windows::{
    AI::MachineLearning::*,
    Storage::Streams::{DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference},
    core::*,
};

/// Goes up when the picture is left: work for the one before is given up.
pub static JOB: AtomicU32 = AtomicU32::new(0);

/// Real-ESRGAN's realesr-general-x4v3, made by tools/make_upscaler.py.
static LARGER: &[u8] = include_bytes!("../assets/models/upscale-x4.onnx");

/// IS-Net for general use, from the releases of rembg. Too large to be a part of the program.
const MODEL: &str = "isnet-general-use.onnx";
const MODEL_AT: &str = "https://github.com/danielgatis/rembg/releases/download/v0.0.0/isnet-general-use.onnx";
const SIZE: u64 = 178_648_008;
const SHA256: &str = "60920e99c45464f2ba57bee2ad08c919a52bbf852739e96947fbb4358c0d964a";

fn model_file() -> Option<PathBuf> {
    Some(data_dir()?.join("models").join(MODEL))
}

/// The model for backgrounds is on this computer.
pub fn ready() -> bool { model_file().and_then(|f| std::fs::metadata(f).ok()).is_some_and(|m| m.len() == SIZE) }

fn session(model: &LearningModel, kind: LearningModelDeviceKind, dims: &[(&str, u32)]) -> Result<LearningModelSession> {
    let o = LearningModelSessionOptions::new()?;
    for (name, n) in dims { o.OverrideNamedDimension(&HSTRING::from(*name), *n)?; }
    LearningModelSession::CreateFromModelOnDeviceWithSessionOptions(model, &LearningModelDevice::Create(kind)?, &o)
}

fn run(s: &LearningModelSession, shape: &[i64], data: &[f32]) -> Result<Vec<f32>> {
    let m = s.Model()?;
    let (from, to) = (m.InputFeatures()?.GetAt(0)?.Name()?, m.OutputFeatures()?.GetAt(0)?.Name()?);
    let b = LearningModelBinding::CreateFromSession(s)?;
    b.Bind(&from, &TensorFloat::CreateFromShapeArrayAndDataArray(shape, data)?)?;
    let y: TensorFloat = s.Evaluate(&b, &HSTRING::new())?.Outputs()?.Lookup(&to)?.cast()?;
    let v = y.GetAsVectorView()?;
    let mut out = vec![0f32; v.Size()? as usize];
    v.GetMany(0, &mut out)?;
    Ok(out)
}

/// The picture as it is seen, on nothing.
pub fn cut_out(i: &Img, turns: u8, said: Said) -> std::result::Result<Img, String> {
    let err = |e: Error| e.message();
    const N: usize = 1024;
    let mut i = edit::render(i, &Edit { turns, ..Default::default() });
    let small = edit::resize(&i, N as u32, N as u32).map_err(err)?;
    let px = small.bgra.as_chunks::<4>().0;
    let top = px.iter().flat_map(|p| &p[..3]).max().copied().unwrap_or(255).max(1) as f32;
    let mut x = vec![0f32; 3 * N * N];
    for (c, plane) in x.chunks_exact_mut(N * N).enumerate() { for (v, p) in plane.iter_mut().zip(px) { *v = p[2 - c] as f32 / top - 0.5 } }
    said(5);
    let file = model_file().ok_or("There is no folder for the model.")?;
    let model = LearningModel::LoadFromFilePath(&HSTRING::from(file.as_path())).map_err(err)?;
    // one picture: the processor is done before the graphics card is ready to begin (measured: 2.4 s against 3.8 s)
    let s = session(&model, LearningModelDeviceKind::Cpu, &[]).map_err(err)?;
    if !said(20) { return Err(String::new()) }
    let y = run(&s, &[1, 3, N as i64, N as i64], &x).map_err(err)?;
    if y.len() < N * N { return Err("The model gave no answer.".into()) }
    said(90);
    let (least, most) = y[..N * N].iter().fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let mask: Vec<u8> = y[..N * N].iter().flat_map(|v| { let v = ((v - least) / (most - least).max(1e-6) * 255.0 + 0.5) as u8; [v, v, v, 255] }).collect();
    let mask = edit::resize(&Img { w: N as u32, h: N as u32, bgra: mask, orientation: 1 }, i.w, i.h).map_err(err)?;
    i.bgra.par_chunks_mut(1 << 18).zip(mask.bgra.par_chunks(1 << 18)).for_each(|(p, m)| {
        for (p, m) in p.as_chunks_mut::<4>().0.iter_mut().zip(m.as_chunks::<4>().0) { p[3] = (p[3] as u32 * m[0] as u32 / 255) as u8 }
        color::premultiply(p);
    });
    Ok(i)
}

/// So many times wider and higher: 2 or 4.
pub fn enlarge(i: &Img, turns: u8, by: usize, said: Said) -> std::result::Result<Img, String> {
    let i = edit::render(i, &Edit { turns, ..Default::default() });
    let (w, h) = (i.w as usize, i.h as usize);
    if (w * by) as u64 * (h * by) as u64 > MOST { return Err(format!("Enlarged {by} times this picture would have more than {} million pixels.", MOST / 1_000_000)) }
    // piece by piece, each with a border so that it knows what it is part of
    const PIECE: usize = 256;
    const BORDER: usize = 16;
    const N: usize = PIECE + 2 * BORDER;
    static KEPT: Mutex<Option<LearningModelSession>> = Mutex::new(None); // the graphics card takes a second to get ready
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if kept.is_none() {
        let make = || -> Result<LearningModelSession> {
            let (stream, w) = (InMemoryRandomAccessStream::new()?, DataWriter::new()?);
            w.WriteBytes(LARGER)?;
            stream.WriteAsync(&w.DetachBuffer()?)?.join()?;
            stream.Seek(0)?;
            let m = LearningModel::LoadFromStream(&RandomAccessStreamReference::CreateFromStream(&stream)?)?;
            let dims = [("h", N as u32), ("w", N as u32)];
            session(&m, LearningModelDeviceKind::DirectXHighPerformance, &dims).or_else(|_| session(&m, LearningModelDeviceKind::Cpu, &dims))
        };
        *kept = Some(make().map_err(|e| e.message())?);
    }
    let Some(s) = kept.as_ref() else { return Err(String::new()) };
    let mut out = vec![0u8; w * by * h * by * 4];
    let (nx, ny) = (w.div_ceil(PIECE), h.div_ceil(PIECE));
    let mut x = vec![0f32; 3 * N * N];
    for n in 0..nx * ny {
        if !said((n * 100 / (nx * ny)) as u32) { return Err(String::new()) }
        let (px, py) = (n % nx * PIECE, n / nx * PIECE);
        for ty in 0..N {
            let sy = (py + ty).saturating_sub(BORDER).min(h - 1);
            for tx in 0..N {
                let at = (sy * w + (px + tx).saturating_sub(BORDER).min(w - 1)) * 4;
                for c in 0..3 { x[c * N * N + ty * N + tx] = i.bgra[at + 2 - c] as f32 / 255.0 }
            }
        }
        let y = run(s, &[1, 3, N as i64, N as i64], &x).map_err(|e| e.message())?;
        let side = N * 4;
        if y.len() < 3 * side * side { return Err("The model gave no answer.".into()) }
        // of four times the size: as it is, or the middle of two by two
        let k = 4 / by;
        let (tw, th) = (PIECE.min(w - px) * by, PIECE.min(h - py) * by);
        let row = w * by * 4;
        out[py * by * row..].par_chunks_mut(row).take(th).enumerate().for_each(|(oy, line)| {
            for ox in 0..tw {
                let o = &mut line[(px * by + ox) * 4..][..4];
                for c in 0..3 {
                    let mut v = 0.0;
                    for dy in 0..k { for dx in 0..k { v += y[c * side * side + (BORDER * 4 + oy * k + dy) * side + BORDER * 4 + ox * k + dx] } }
                    o[2 - c] = (v / (k * k) as f32 * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
                }
                o[3] = 255;
            }
        });
    }
    let mut out = Img { w: (w * by) as u32, h: (h * by) as u32, bgra: out, orientation: 1 };
    if i.bgra.as_chunks::<4>().0.iter().any(|p| p[3] != 255) {
        // how clear it is is enlarged the usual way
        let clear = Img { bgra: i.bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[3], p[3], p[3], 255]).collect(), ..i };
        let clear = edit::resize(&clear, out.w, out.h).map_err(|e| e.message())?;
        for (o, a) in out.bgra.as_chunks_mut::<4>().0.iter_mut().zip(clear.bgra.as_chunks::<4>().0) { o[3] = a[0] }
        color::premultiply(&mut out.bgra);
    }
    Ok(out)
}
const MOST: u64 = 150_000_000;

/// Fetches the model for backgrounds, once. It is used only when it is, bit for bit, the one this program was made for.
pub fn download(said: Said) -> std::result::Result<(), String> {
    net::fetch_file(MODEL_AT, &model_file().ok_or("There is no folder for the model.")?, SIZE, SHA256, said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enlarging_keeps_the_picture_in_place() {
        crate::decode::com_init();
        // wider than one piece: left red, right blue, the lower half clear
        let (w, h) = (300u32, 40u32);
        let bgra = (0..w * h).flat_map(|n| { let a = if n / w < h / 2 { 255 } else { 0 }; if a == 0 { [0; 4] } else if n % w < 150 { [0, 0, 200, a] } else { [200, 0, 0, a] } }).collect();
        let i = Img { w, h, bgra, orientation: 1 };
        for by in [2usize, 4] {
            let mut told = Mutex::new(Vec::new());
            let o = enlarge(&i, 0, by, &|p| { told.lock().unwrap().push(p); true }).unwrap();
            assert_eq!((o.w, o.h), (w * by as u32, h * by as u32));
            let at = |x: f64, y: f64| { let n = ((y * o.h as f64) as usize * o.w as usize + (x * o.w as f64) as usize) * 4; <[u8; 4]>::try_from(&o.bgra[n..n + 4]).unwrap() };
            let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 24);
            // also where two pieces meet, at 256 of 300
            for x in [0.1, 0.4] { assert!(near(at(x, 0.2), [0, 0, 200, 255]), "{by} {x} {:?}", at(x, 0.2)) }
            for x in [0.6, 0.85, 0.8533, 0.86, 0.99] { assert!(near(at(x, 0.2), [200, 0, 0, 255]), "{by} {x} {:?}", at(x, 0.2)) }
            assert!(at(0.5, 0.9)[3] < 8);
            assert_eq!(told.get_mut().unwrap()[0], 0);
        }
        assert!(enlarge(&i, 0, 2, &|_| false).is_err(), "given up when nobody waits");
        let huge = Img { w: 10_000, h: 2_000, bgra: vec![255; 80_000_000], orientation: 1 };
        assert!(enlarge(&huge, 0, 4, &|_| true).err().unwrap().contains("million"));
    }
}
