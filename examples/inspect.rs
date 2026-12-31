//! What the decoder makes of files, how long it takes, and optionally a small BMP to look at: inspect [--out folder] <files...>
use rustview::{decode, preview, view};
use std::{path::PathBuf, time::Instant};

fn main() {
    decode::com_init();
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let out = (a.first().map(String::as_str) == Some("--out")).then(|| { a.remove(0); PathBuf::from(a.remove(0)) });
    if a.first().map(String::as_str) == Some("--p3") {
        // a Display P3 profile for the checks
        return std::fs::write(&a[1], moxcms::ColorProfile::new_display_p3().encode().unwrap()).unwrap();
    }
    if a.first().map(String::as_str) == Some("--same") {
        // our PNG decoder against Windows', pixel by pixel
        for p in &a[1..] {
            let (x, y) = (decode::png(&std::fs::read(p).unwrap(), decode::MAX_PIXELS), decode::wic_file(p.as_ref(), decode::MAX_PIXELS).unwrap());
            let most = x.map(|x| { assert_eq!((x.w, x.h), (y.w, y.h)); x.bgra.iter().zip(&y.bgra).map(|(a, b)| a.abs_diff(*b)).max().unwrap() });
            println!("{p}: {}", most.map_or("left to Windows".into(), |m| format!("largest difference {m}")));
        }
        return;
    }
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;
    for p in a.iter().map(PathBuf::from) {
        let t = Instant::now();
        let small = preview::read(&p, 800).map(|s| preview::jpeg_info(&s.jpeg).size);
        let head = ms(t);
        let big = preview::read(&p, u32::MAX).and_then(|s| preview::jpeg_info(&s.jpeg).size);
        let mut times = Vec::new();
        for _ in 0..3 { let t = Instant::now(); let _ = decode::whole(&p, decode::MAX_PIXELS); times.push(ms(t)); }
        times.sort_by(f64::total_cmp);
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        match decode::whole(&p, decode::MAX_PIXELS) {
            Ok(i) => {
                println!("{name}: {}x{} orientation {} in {:.0} ms; preview {small:?} ({head:.1} ms), largest {big:?}", i.w, i.h, i.orientation, times[1]);
                if let Some(d) = &out {
                    let k = (i.w.max(i.h) / 600).max(1) as usize;
                    let (m, (w, h)) = view::upright(i.orientation, i.w as f64, i.h as f64);
                    let (w, h) = (w as usize / k, h as usize / k);
                    let mut b = b"BM".to_vec();
                    for v in [(54 + w * h * 4) as u32, 0, 54, 40, w as u32, (h as u32).wrapping_neg(), 1 | 32 << 16, 0, 0, 0, 0, 0, 0] { b.extend(v.to_le_bytes()) }
                    b.resize(54 + w * h * 4, 0);
                    for y in 0..i.h as usize { for x in 0..i.w as usize {
                        let (u, v) = m.at(x as f64 + 0.5, y as f64 + 0.5);
                        let (u, v) = (u as usize, v as usize);
                        if u % k == 0 && v % k == 0 && u / k < w && v / k < h {
                            let (s, d) = ((y * i.w as usize + x) * 4, 54 + (v / k * w + u / k) * 4);
                            b[d..d + 4].copy_from_slice(&i.bgra[s..s + 4]);
                        }
                    } }
                    std::fs::write(d.join(name + ".bmp"), b).unwrap();
                }
            }
            Err(e) => println!("{name}: {e}; preview {small:?}, largest {big:?}"),
        }
    }
}
