//! What one frame costs the graphics card, for a picture of any size: bench_draw <width> <height of the window> <pictures...>
//! At rest the picture is made smaller with care; while it moves one of its halves is drawn. 75 frames a second leave 13.3 ms for each.
use rustview::{bars::R, decode, gpu::{self, Picture, Scene, Surface}, view::{self, Mat}};
use std::{sync::Arc, time::Instant};
use windows::{Win32::{Graphics::Direct3D11::*, UI::WindowsAndMessaging::*}, core::*};

fn main() { unsafe {
    decode::com_init();
    let a: Vec<String> = std::env::args().collect();
    let (w, h) = (a[1].parse::<u32>().unwrap(), a[2].parse::<u32>().unwrap());
    let hwnd = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("bench_draw"), WS_POPUP | WS_VISIBLE, 0, 0, w as i32, h as i32, None, None, None, None).unwrap();
    let mut s = Surface::new(hwnd, (w, h)).unwrap();
    let d = gpu::device().unwrap();
    let (c, mut q) = (d.GetImmediateContext().unwrap(), None);
    d.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 }, Some(&mut q)).unwrap();
    let q = q.unwrap();
    let wait = || { c.End(&q); let mut done = BOOL(0); while c.GetData(&q, Some((&raw mut done).cast()), 4, 0).is_err() || !done.as_bool() { std::hint::spin_loop() } };
    let area = R::new(0.0, 0.0, w as f64, h as f64);
    for file in &a[3..] {
        let i = decode::whole(file.as_ref(), decode::MAX_PIXELS).unwrap();
        let t = Instant::now();
        let p = Arc::new(Picture::upload(&i, None).unwrap());
        wait();
        println!("{} x {}, on the card after {:.1} ms", i.w, i.h, t.elapsed().as_secs_f64() * 1000.0);
        let least = view::fit((i.w as f64, i.h as f64), (area.w, area.h));
        // somebody looks at it for a while, and zooms: each half of it, and the whole, is drawn for the first time. Then once more
        let mut frame = |z: f64, moves: bool| {
            let m = Mat::scale(z, z).then(Mat::shift((area.w - i.w as f64 * z) / 2.0, (area.h - i.h as f64 * z) / 2.0));
            let t = Instant::now();
            s.draw(Scene { pic: Some((&p, m)), before: None, area, colours: None, check: None, moves, over: &|_| {} }, true).unwrap();
            wait();
            t.elapsed().as_secs_f64() * 1000.0
        };
        frame(least, false);
        for what in ["the first time", "once more     "] {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            let mut line = format!("   {what}");
            for z in [0.2, 0.3, 0.6].into_iter().filter(|z| *z > least) { line += &format!("   {:>3.0} %: {:>5.2} ms", z_percent(z), frame(z, true)); std::thread::sleep(std::time::Duration::from_millis(100)) }
            println!("{line}");
        }
        for (what, moves) in [("at rest", false), ("moving ", true)] {
            let mut line = format!("   {what}");
            for k in [1.0, 1.5, 3.0] {
                let n = 60;
                let mut frame = |f: usize| {
                    let z = least * k * (1.0 + f as f64 * 1e-4); // never twice the same: nothing is kept
                    let m = Mat::scale(z, z).then(Mat::shift((area.w - i.w as f64 * z) / 2.0, (area.h - i.h as f64 * z) / 2.0));
                    s.draw(Scene { pic: Some((&p, m)), before: None, area, colours: None, check: None, moves, over: &|_| {} }, true).unwrap();
                };
                frame(n);
                wait();
                let t = Instant::now();
                for f in 0..n { frame(f) }
                wait();
                line += &format!("   {:>3.0} %: {:>5.2} ms", z_percent(least * k), t.elapsed().as_secs_f64() * 1000.0 / n as f64);
            }
            println!("{line}");
        }
    }
} }

fn z_percent(z: f64) -> f64 { z * 100.0 }
