//! Gives damaged copies of files to the decoders that are inside this program: fuzz <seconds> <scratch folder> <files...>
//! A decoder that panics is counted (the viewer lives with that); one that crashes ends this program and leaves the file that did it.
use rustview::{decode, modern, preview};
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex, time::{Duration, Instant}};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (time, dir) = (Duration::from_secs(a[0].parse().unwrap()), PathBuf::from(&a[1]));
    let files: Vec<(String, Vec<u8>)> = a[2..].iter().map(|p| (p.clone(), std::fs::read(p).unwrap())).collect();
    std::panic::set_hook(Box::new(|_| {})); // the decoders put their own before it
    let all: Mutex<BTreeMap<String, [usize; 3]>> = Mutex::default();
    let begun = Instant::now();
    std::thread::scope(|s| for t in 0..6u64 {
        let (files, all, dir) = (&files, &all, &dir);
        s.spawn(move || {
            decode::com_init();
            let mut x = 0x9E37_79B9_7F4A_7C15u64 ^ (t + 1).wrapping_mul(0xD134_2543_DE82_EF95);
            let mut random = |n: usize| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x % n.max(1) as u64) as usize };
            while begun.elapsed() < time {
                let (name, whole) = &files[random(files.len())];
                let mut b = whole.clone();
                // mostly near the beginning, where the structure is
                for _ in 0..1 + random(12) { let n = if random(3) > 0 { b.len().min(600) } else { b.len() }; let at = random(n); b[at] = match random(4) { 0 => 0, 1 => 0xFF, 2 => b[at] ^ 1 << random(8), _ => random(256) as u8 } }
                if random(5) == 0 { b.truncate(random(b.len())) }
                let last = dir.join(format!("last-{t}.bin"));
                std::fs::write(&last, &b).unwrap();
                let r = std::panic::catch_unwind(|| {
                    preview::jpeg_info(&b);
                    match modern::kind(&b) {
                        Some(modern::Kind::Avif) => modern::avif(&b, 4_000_000).is_some(),
                        Some(modern::Kind::Jxl) => modern::jxl(&b, 4_000_000).is_some(),
                        None if b.starts_with(b"\x89PNG") => decode::png(&b, 4_000_000).is_some(),
                        None => decode::zune(&b, 1).is_some(),
                    }
                });
                let ext = name.rsplit('.').next().unwrap().to_string();
                all.lock().unwrap().entry(ext).or_default()[match r { Ok(true) => 0, Ok(false) => 1, Err(_) => 2 }] += 1;
            }
        });
    });
    for (k, [shown, refused, panicked]) in all.into_inner().unwrap() { println!("{k}: {shown} still shown, {refused} refused, {panicked} panicked") }
}
