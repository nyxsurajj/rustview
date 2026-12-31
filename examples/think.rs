//! The AI tools without the window: think cut|2|4 <picture> <out.png>, or think fetch
use rustview::{ai, decode, edit};
use std::time::Instant;

fn main() {
    decode::com_init();
    let a: Vec<String> = std::env::args().skip(1).collect();
    let t = Instant::now();
    if a[0] == "fetch" {
        println!("ready before: {}", ai::ready());
        let r = ai::download(&|p| { if p % 20 == 0 { eprint!("{p} % ") } true });
        return println!("\n{r:?} in {:.1} s, ready: {}", t.elapsed().as_secs_f64(), ai::ready());
    }
    let i = decode::whole(a[1].as_ref(), decode::MAX_PIXELS).unwrap();
    let r = match a[0].as_str() { "cut" => ai::cut_out(&i, 0, &|_| true), n => ai::enlarge(&i, 0, n.parse().unwrap(), &|_| true) };
    match r {
        Ok(o) => {
            println!("{} {}x{} -> {}x{} in {:.1} s", a[1], i.w, i.h, o.w, o.h, t.elapsed().as_secs_f64());
            std::fs::write(&a[2], edit::png(&edit::render(&o, &edit::Edit::default())).unwrap()).unwrap();
        }
        Err(e) => println!("{e}"),
    }
}
