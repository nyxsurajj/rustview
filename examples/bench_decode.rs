//! zune-jpeg against Windows' decoder, single picture at a time: bench_decode <jpegs...>
use rustview::{decode, preview};
use std::time::Instant;

fn main() {
    decode::com_init();
    for p in std::env::args().skip(1) {
        let b = std::fs::read(&p).unwrap();
        let time = |f: &dyn Fn() -> Option<decode::Img>| {
            let mut t: Vec<f64> = (0..10).map(|_| { let t = Instant::now(); assert!(f().is_some()); t.elapsed().as_secs_f64() * 1000.0 }).collect();
            t.sort_by(f64::total_cmp);
            t[5]
        };
        let zune = time(&|| decode::zune(&b, 1));
        let wic = time(&|| decode::wic_bytes(&b, decode::MAX_PIXELS).ok());
        print!("{p}: zune {zune:.1} ms, WIC {wic:.1} ms");
        if let Some(s) = preview::read(p.as_ref(), 960) { print!(", preview read+decode {:.1} ms", time(&|| preview::read(p.as_ref(), 960).and_then(|_| decode::zune(&s.jpeg, 1)))) }
        println!();
    }
}
