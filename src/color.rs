//! Pictures with a colour profile of their own (Display P3 of a phone, Adobe RGB of a camera) converted to sRGB, which is what the
//! window shows. Most pictures are sRGB already: finding that out costs next to nothing and their pixels are not touched.
use moxcms::{ColorProfile, DataColorSpace, Layout, RenderingIntent, TransformExecutor, TransformOptions};
use std::sync::Arc;

type Convert = Arc<dyn TransformExecutor<u8> + Send + Sync>;

/// None when the profile is unusable, not for RGB, or as good as sRGB.
fn converter(icc: &[u8]) -> Option<Convert> {
    let from = ColorProfile::new_from_slice(icc).ok()?;
    if from.color_space != DataColorSpace::Rgb { return None }
    let options = TransformOptions { rendering_intent: RenderingIntent::RelativeColorimetric, ..Default::default() };
    let t: Convert = from.create_transform_8bit(Layout::Rgba, &ColorProfile::new_srgb(), Layout::Rgba, options).ok()?;
    const STEPS: [u8; 5] = [0, 64, 128, 192, 255];
    let probe: Vec<u8> = STEPS.iter().flat_map(|&r| STEPS.iter().flat_map(move |&g| STEPS.iter().flat_map(move |&b| [r, g, b, 255]))).collect();
    let mut out = vec![0; probe.len()];
    t.transform(&probe, &mut out).ok()?;
    probe.iter().zip(&out).any(|(a, b)| a.abs_diff(*b) > 3).then_some(t)
}

/// Converts straight (not premultiplied) BGRA in place. True when something was changed.
pub fn to_srgb(bgra: &mut [u8], icc: &[u8]) -> bool {
    let Some(t) = converter(icc) else { return false };
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(8);
    let part = (bgra.len() / 4).div_ceil(threads).max(1) * 4;
    std::thread::scope(|s| {
        for part in bgra.chunks_mut(part) {
            let t = &t;
            s.spawn(move || {
                let mut rgba = [0u8; 4096];
                for px in part.chunks_mut(4096) {
                    let rgba = &mut rgba[..px.len()];
                    let swap = |from: &[u8], to: &mut [u8]| for (a, b) in from.as_chunks::<4>().0.iter().zip(to.as_chunks_mut::<4>().0) { *b = [a[2], a[1], a[0], a[3]] };
                    swap(px, rgba);
                    let mut out = [0u8; 4096];
                    let out = &mut out[..px.len()];
                    if t.transform(rgba, out).is_ok() { swap(out, px) }
                }
            });
        }
    });
    true
}

pub fn premultiply(bgra: &mut [u8]) {
    for p in bgra.as_chunks_mut::<4>().0 {
        if p[3] != 255 { for c in 0..3 { p[c] = ((p[c] as u32 * p[3] as u32 + 127) / 255) as u8 } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_and_broken_profiles_change_nothing() {
        let px = vec![10, 120, 250, 255];
        for icc in [ColorProfile::new_srgb().encode().unwrap(), vec![], vec![7; 500], ColorProfile::new_gray_with_gamma(2.2).encode().unwrap()] {
            let mut p = px.clone();
            assert!(!to_srgb(&mut p, &icc));
            assert_eq!(p, px);
        }
    }

    #[test]
    fn display_p3_becomes_srgb_with_blue_first() {
        let icc = ColorProfile::new_display_p3().encode().unwrap();
        // known pair: sRGB orange (255, 128, 0) is about (239, 136, 52) in Display P3; greys and alpha stay
        let mut p = vec![52, 136, 239, 200, 128, 128, 128, 255];
        assert!(to_srgb(&mut p, &icc));
        for (a, b) in p.iter().zip([0, 128, 255, 200, 128, 128, 128, 255]) { assert!(a.abs_diff(b) <= 6, "{p:?}") }
    }

    #[test]
    fn premultiplied() {
        let mut p = vec![255, 100, 0, 128, 9, 9, 9, 255];
        premultiply(&mut p);
        assert_eq!(p, [128, 50, 0, 128, 9, 9, 9, 255]);
    }
}
