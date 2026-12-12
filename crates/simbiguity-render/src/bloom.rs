//! Bloom: the soft glow that spreads around bright light.
//!
//! No lens is perfect and neither is an eye: a little of every ray is
//! scattered sideways by dust, scratches and the lens glass itself. For an
//! ordinary surface the scattered light is too faint to notice, but around
//! a bulb or a sunlit window, which are thousands of times brighter, it
//! becomes a visible halo. Bloom imitates that scatter.
//!
//! It is **threshold-free**: *all* light scatters, not just light above
//! some brightness cut-off, so the effect is linear (twice the light gives
//! twice the halo) and nothing pops in or out as an exposure changes. It is
//! **energy-preserving**: scatter only moves light around. A fraction
//! `strength` of the image is taken out, spread, and put back, so the
//! picture as a whole gets no brighter.
//!
//! ## The dual-filter chain
//!
//! A wide blur at full resolution would be slow, so the image is blurred
//! while being shrunk (Marius Bjørge's "dual filter", SIGGRAPH 2015):
//!
//! ```text
//! source ─down→ D1 ─down→ D2 ─down→ D3 ─down→ D4 ─down→ D5   (each half the size)
//!                U1 ←up─  U2 ←up─  U3 ←up─  U4 ←up─  D5
//! ```
//!
//! Each `down` halves the size with a small blur ([`downsample`]); each
//! `up` doubles it again with a tent filter and mixes it with the level of
//! the same size ([`upsample_mix`]). The small levels carry the wide part
//! of the halo, the large levels the tight core, so the halo has a bright
//! centre and a long faint tail, as real lens scatter does. Both steps keep
//! the average brightness of an image, so the chain does too.
//!
//! These `f64` functions are the tested reference. The GPU runs the same
//! arithmetic in `site/js/shaders/bloom_down.frag`, `bloom_up.frag` and
//! `composite.frag`; [`crate::pipeline`] emits the commands that run them.

use alloc::vec;
use alloc::vec::Vec;

/// How many times the chain halves the image.
pub const LEVELS: usize = 5;

/// A single-channel image of `width × height` values, row by row.
/// (The GPU blurs red, green and blue identically, so one channel is
/// enough to test the arithmetic.)
#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    /// Pixels across.
    pub width: usize,
    /// Pixels down.
    pub height: usize,
    /// `width × height` values, row 0 first.
    pub pixels: Vec<f64>,
}

impl Image {
    /// A black image.
    pub fn new(width: usize, height: usize) -> Image {
        Image {
            width: width.max(1),
            height: height.max(1),
            pixels: vec![0.0; width.max(1) * height.max(1)],
        }
    }

    /// The pixel at column `x`, row `y`.
    pub fn get(&self, x: usize, y: usize) -> f64 {
        self.pixels[y * self.width + x]
    }

    /// Sets the pixel at column `x`, row `y`.
    pub fn set(&mut self, x: usize, y: usize, v: f64) {
        self.pixels[y * self.width + x] = v;
    }

    /// The sum of every pixel: the light in the image, in pixel units.
    pub fn total(&self) -> f64 {
        self.pixels.iter().sum()
    }

    /// The image sampled at normalised coordinates `(u, v)` (0..1 across
    /// the image) the way a GPU's `texture()` reads it with linear
    /// filtering and clamp-to-edge: the four nearest pixel centres,
    /// weighted by closeness.
    pub fn sample(&self, u: f64, v: f64) -> f64 {
        let (w, h) = (self.width as f64, self.height as f64);
        let x = simbiguity_math::clamp_f64(u * w - 0.5, 0.0, w - 1.0);
        let y = simbiguity_math::clamp_f64(v * h - 0.5, 0.0, h - 1.0);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let top = self.get(x0, y0) * (1.0 - fx) + self.get(x1, y0) * fx;
        let bottom = self.get(x0, y1) * (1.0 - fx) + self.get(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

/// The size of the next level down: half, rounded down, at least 1.
pub fn half(n: usize) -> usize {
    (n / 2).max(1)
}

/// Halves `src`, blurring as it goes: each output pixel is four times the
/// sample at its centre plus the four samples one source pixel away
/// diagonally, divided by eight. With linear filtering each sample is
/// itself the average of a 2×2 block, so every source pixel feeds the
/// output with the same total weight and the average brightness is kept.
pub fn downsample(src: &Image) -> Image {
    let mut out = Image::new(half(src.width), half(src.height));
    let (tx, ty) = (1.0 / src.width as f64, 1.0 / src.height as f64);
    for y in 0..out.height {
        for x in 0..out.width {
            let u = (x as f64 + 0.5) / out.width as f64;
            let v = (y as f64 + 0.5) / out.height as f64;
            let s = 4.0 * src.sample(u, v)
                + src.sample(u - tx, v - ty)
                + src.sample(u + tx, v - ty)
                + src.sample(u - tx, v + ty)
                + src.sample(u + tx, v + ty);
            out.set(x, y, s / 8.0);
        }
    }
    out
}

/// The 3×3 tent filter: samples of `low` at `(u, v)` and one `low` pixel
/// around it, weighted 1-2-1 along each axis (4 at the centre, 2 at the
/// sides, 1 at the corners, over 16).
pub fn tent(low: &Image, u: f64, v: f64) -> f64 {
    let (tx, ty) = (1.0 / low.width as f64, 1.0 / low.height as f64);
    let w = [1.0, 2.0, 1.0];
    let mut s = 0.0;
    for (j, wj) in w.iter().enumerate() {
        for (i, wi) in w.iter().enumerate() {
            let du = (i as f64 - 1.0) * tx;
            let dv = (j as f64 - 1.0) * ty;
            s += wi * wj * low.sample(u + du, v + dv);
        }
    }
    s / 16.0
}

/// One step back up the chain: `high · (1 − spread) + tent(low) · spread`,
/// at `high`'s size. `spread` (0..1) is how much of the light goes to the
/// wider, smaller levels: more spread, a wider and fainter halo.
pub fn upsample_mix(low: &Image, high: &Image, spread: f64) -> Image {
    let mut out = Image::new(high.width, high.height);
    for y in 0..out.height {
        for x in 0..out.width {
            let u = (x as f64 + 0.5) / out.width as f64;
            let v = (y as f64 + 0.5) / out.height as f64;
            let t = tent(low, u, v);
            out.set(x, y, high.get(x, y) * (1.0 - spread) + t * spread);
        }
    }
    out
}

/// The whole effect on one image: `strength` of the light is blurred
/// through [`LEVELS`] levels and added back to the remaining
/// `1 − strength`, at full size. This is what the tone-map pass sees.
pub fn bloom(image: &Image, strength: f64, spread: f64) -> Image {
    let mut source = image.clone();
    for p in &mut source.pixels {
        *p *= strength;
    }
    let mut down = Vec::with_capacity(LEVELS);
    down.push(downsample(&source));
    for i in 1..LEVELS {
        let next = downsample(&down[i - 1]);
        down.push(next);
    }
    let mut up = down[LEVELS - 1].clone();
    for i in (0..LEVELS - 1).rev() {
        up = upsample_mix(&up, &down[i], spread);
    }
    let mut out = Image::new(image.width, image.height);
    for y in 0..out.height {
        for x in 0..out.width {
            let u = (x as f64 + 0.5) / out.width as f64;
            let v = (y as f64 + 0.5) / out.height as f64;
            out.set(x, y, image.get(x, y) * (1.0 - strength) + tent(&up, u, v));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dark 128×128 image with one small bright bulb in the middle.
    fn bulb() -> Image {
        let mut img = Image::new(128, 128);
        for y in 62..66 {
            for x in 62..66 {
                img.set(x, y, 1000.0);
            }
        }
        img
    }

    /// Bloom moves light around but makes none: the total light in the
    /// picture after the whole five-level chain matches the total before,
    /// to within 2 %.
    #[test]
    fn bloom_preserves_energy() {
        let img = bulb();
        let after = bloom(&img, 0.2, 0.6);
        let ratio = after.total() / img.total();
        assert!((ratio - 1.0).abs() <= 0.02, "{ratio}");
    }

    /// A bright bulb's light reaches pixels well away from it (here 12
    /// pixels out, where the image was black), and the halo fades with
    /// distance.
    #[test]
    fn bloom_spreads_light_into_the_dark() {
        let after = bloom(&bulb(), 0.2, 0.6);
        let near = after.get(64 + 4, 64);
        let far = after.get(64 + 12, 64);
        assert!(far > 0.0, "{far}");
        assert!(near > far, "{near} vs {far}");
    }

    /// Threshold-free means linear: a bulb ten times dimmer makes a halo
    /// exactly ten times dimmer, rather than no halo at all.
    #[test]
    fn bloom_is_linear_in_light() {
        let bright = bloom(&bulb(), 0.2, 0.6);
        let mut dim = bulb();
        for p in &mut dim.pixels {
            *p /= 10.0;
        }
        let dim = bloom(&dim, 0.2, 0.6);
        for (b, d) in bright.pixels.iter().zip(&dim.pixels) {
            assert!((b / 10.0 - d).abs() <= 1e-9 * b.abs().max(1.0));
        }
    }

    /// Each step on its own keeps the average brightness: halving a 4×4
    /// image of a single bright pixel gives a 2×2 image whose total is a
    /// quarter of the original's (same average over a quarter of the
    /// pixels), and the tent of a flat image is that same flat value.
    #[test]
    fn steps_keep_the_average() {
        let mut img = Image::new(8, 8);
        img.set(3, 4, 64.0);
        let d = downsample(&img);
        assert_eq!((d.width, d.height), (4, 4));
        assert!(
            (d.total() - img.total() / 4.0).abs() < 1e-9,
            "{}",
            d.total()
        );
        let mut flat = Image::new(3, 3);
        flat.pixels.iter_mut().for_each(|p| *p = 2.5);
        assert!((tent(&flat, 0.5, 0.5) - 2.5).abs() < 1e-12);
    }

    /// With no strength, bloom leaves the image exactly as it was.
    #[test]
    fn zero_strength_is_identity() {
        let img = bulb();
        assert_eq!(bloom(&img, 0.0, 0.6), img);
    }

    /// One step up the chain is a weighted mix: over a flat level of 4
    /// and a flat level of 1, a spread of 0.25 gives 1·0.75 + 4·0.25 = 1.75
    /// everywhere, at the larger level's size. Spread 0 keeps the larger
    /// level untouched; spread 1 is the smaller level alone.
    #[test]
    fn upsample_mix_weights_the_two_levels() {
        let flat = |w: usize, h: usize, v: f64| {
            let mut i = Image::new(w, h);
            i.pixels.iter_mut().for_each(|p| *p = v);
            i
        };
        let low = flat(2, 2, 4.0);
        let high = flat(4, 4, 1.0);
        let mixed = upsample_mix(&low, &high, 0.25);
        assert_eq!((mixed.width, mixed.height), (4, 4));
        assert!(mixed.pixels.iter().all(|p| (p - 1.75).abs() < 1e-12));
        assert_eq!(upsample_mix(&low, &high, 0.0), high);
        let all_low = upsample_mix(&low, &high, 1.0);
        assert!(all_low.pixels.iter().all(|p| (p - 4.0).abs() < 1e-12));
    }
}
