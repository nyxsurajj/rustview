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

/// The profile that belongs to the numbers of ITU-T H.273 for primaries and transfer curve. None: as good as sRGB, or not known.
pub fn known_profile(primaries: u16, transfer: u16) -> Option<Vec<u8>> {
    use moxcms::{CicpColorPrimaries as P, CicpProfile, MatrixCoefficients, TransferCharacteristics as T};
    let p = match primaries { 9 => P::Bt2020, 11 => P::Smpte431, 12 => P::Smpte432, _ => return None };
    let t = match transfer { 1 | 6 | 14 | 15 => T::Bt709, 4 => T::Bt470M, 5 => T::Bt470Bg, 8 => T::Linear, _ => T::Srgb };
    ColorProfile::new_from_cicp(CicpProfile { color_primaries: p, transfer_characteristics: t, matrix_coefficients: MatrixCoefficients::Identity, full_range: true }).encode().ok()
}

/// Pictures with more light than a usual screen has (HDR10, HLG) brought down to it: what is as bright as paper or darker stays as it
/// is, and only the lights above are pressed together, without changing their hue.
pub struct Hdr { linear: Vec<f32>, encode: Vec<u8>, to_srgb: [[f32; 3]; 3], hlg: bool }

/// Light of white paper, in candela per square metre (ITU-R BT.2408).
const PAPER: f32 = 203.0;

impl Hdr {
    /// None when the transfer curve is not one of the two.
    pub fn new(primaries: u16, transfer: u16) -> Option<Hdr> {
        let hlg = match transfer { 16 => false, 18 => true, _ => return None };
        let linear = (0..=65535u32).map(|i| {
            let v = i as f32 / 65535.0;
            if hlg {
                let (a, b, c) = (0.17883277, 0.28466892, 0.559_910_7);
                if v <= 0.5 { v * v / 3.0 } else { (((v - c) / a as f32).exp() + b) / 12.0 }
            } else {
                let p = v.powf(1.0 / 78.84375);
                10_000.0 / PAPER * ((p - 0.835_937_5).max(0.0) / (18.851_562 - 18.6875 * p)).powf(1.0 / 0.159_301_76)
            }
        }).collect();
        let encode = (0..=4095).map(|i| { let v = i as f32 / 4095.0; ((if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0 + 0.5) as u8 }).collect();
        let to_srgb = match primaries {
            9 => [[1.660_491, -0.587_641, -0.072_850], [-0.124_550, 1.132_900, -0.008_349], [-0.018_151, -0.100_579, 1.118_730]],
            12 => [[1.224_940, -0.224_940, 0.0], [-0.042_057, 1.042_057, 0.0], [-0.019_638, -0.078_636, 1.098_274]],
            _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        };
        Some(Hdr { linear, encode, to_srgb, hlg })
    }

    pub fn bgra(&self, r: u16, g: u16, b: u16, a: u16) -> [u8; 4] {
        let mut c = [r, g, b].map(|v| self.linear[v as usize]);
        if self.hlg {
            // a screen of 1000 candela makes the scene's light its own
            let y = 0.2627 * c[0] + 0.678 * c[1] + 0.0593 * c[2];
            c = c.map(|v| v * y.max(1e-6).powf(0.2) * 1000.0 / PAPER);
        }
        let mut c = self.to_srgb.map(|m| (m[0] * c[0] + m[1] * c[1] + m[2] * c[2]).max(0.0));
        const KNEE: f32 = 0.7;
        let top = c[0].max(c[1]).max(c[2]);
        if top > KNEE {
            let z = (KNEE + (1.0 - KNEE) * (1.0 - (-(top - KNEE) / (1.0 - KNEE) / 2.5).exp())) / top;
            c = c.map(|v| v * z);
        }
        let [r, g, b] = c.map(|v| self.encode[(v * 4095.0 + 0.5).min(4095.0) as usize]);
        [b, g, r, (a >> 8) as u8]
    }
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

    #[test]
    fn wide_colours_named_by_number() {
        let icc = known_profile(12, 13).unwrap();
        let mut p = vec![52, 136, 239, 255];
        assert!(to_srgb(&mut p, &icc) && p[2] > 249 && p[1].abs_diff(128) < 6 && p[0] < 8, "{p:?}");
        assert!(known_profile(1, 13).is_none() && known_profile(2, 2).is_none());
    }

    #[test]
    fn bright_pictures_are_brought_down_and_dark_ones_kept() {
        let pq = Hdr::new(9, 16).unwrap();
        // the code of a light in candela: the curve the other way round
        let code = |l: f32| { let y = (l / 10_000.0).powf(0.159_301_76); (((0.835_937_5 + 18.851_562 * y) / (1.0 + 18.6875 * y)).powf(78.84375) * 65535.0).round() as u16 };
        let grey = |l: f32| pq.bgra(code(l), code(l), code(l), 65535);
        // a fifth of paper white: 0.2 is 124 in sRGB
        let g = grey(PAPER * 0.2);
        assert!(g[1].abs_diff(124) <= 2 && g[0].abs_diff(g[2]) <= 1, "{g:?}");
        let up: Vec<u8> = [0.0, 1.0, 50.0, 203.0, 400.0, 1000.0, 4000.0, 10_000.0].map(|l| grey(l)[1]).to_vec();
        assert!(up.windows(2).all(|w| w[0] <= w[1]) && up[0] == 0 && up[3] > 200 && up[3] < 245 && up[7] >= 254, "{up:?}");
        // a very bright red stays red
        let r = pq.bgra(code(2000.0), code(20.0), code(20.0), 32768);
        assert!(r[2] > 240 && r[1] < 80 && r[0] < 80 && r[3] == 128, "{r:?}");
        let hlg = Hdr::new(9, 18).unwrap();
        let w = hlg.bgra(49151, 49151, 49151, 65535)[1]; // 75 %: paper white
        assert!((200..245).contains(&w), "{w}");
        assert!(Hdr::new(1, 13).is_none());
    }
}
