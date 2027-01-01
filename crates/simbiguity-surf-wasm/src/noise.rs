//! Deterministic procedural noise, capillary ripple fields, and sRGB / linear
//! byte encoding helpers for coastal PBR texture baking and sea-spray jitter.

use std::sync::OnceLock;

use simbiguity_math::float::powf;

/// Exact threshold lookup table for [`linear_to_srgb_u8`], calibrated once per
/// process against [`linear_to_srgb_u8`] so every `f64` maps bit-identically
/// without per-texel `powf` calls.
pub(crate) struct SrgbLut {
    thresholds: [f64; 255],
    bucket_lo: [u8; 513],
}

impl SrgbLut {
    fn build() -> Self {
        let mut thresholds = [0.0_f64; 255];
        for (k, slot) in thresholds.iter_mut().enumerate() {
            let target = k as u8;
            let mut lo = 0.0_f64.to_bits();
            let mut hi = 1.0_f64.to_bits();
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if linear_to_srgb_u8(f64::from_bits(mid)) > target {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            *slot = f64::from_bits(lo);
        }
        let mut bucket_lo = [0u8; 513];
        for (b, slot) in bucket_lo.iter_mut().enumerate() {
            *slot = linear_to_srgb_u8(b as f64 / 512.0);
        }
        Self {
            thresholds,
            bucket_lo,
        }
    }

    /// Encodes a linear light component (`0..=1`) to an sRGB `u8`, matching
    /// [`linear_to_srgb_u8`] bit-for-bit.
    #[inline(always)]
    pub(crate) fn encode(&self, v: f64) -> u8 {
        if v <= 0.0 || v.is_nan() {
            return 0;
        }
        if v >= 1.0 {
            return 255;
        }
        let b = (v * 512.0) as usize;
        let mut idx = self.bucket_lo[b.min(512)] as usize;
        while idx < 255 && v >= self.thresholds[idx] {
            idx += 1;
        }
        idx as u8
    }
}

/// Returns the process-wide exact sRGB threshold table (zero allocations after init).
#[inline]
pub(crate) fn srgb_lut() -> &'static SrgbLut {
    static LUT: OnceLock<SrgbLut> = OnceLock::new();
    LUT.get_or_init(SrgbLut::build)
}

/// Deterministic pseudo-random hash in `0..1` for subtle sand/spray variation.
#[inline]
pub(crate) fn hash01(ix: u32, iz: u32, salt: u32) -> f64 {
    let mut x = ix
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(iz.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(salt.wrapping_mul(0xC2B2_AE35));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    f64::from(x) / 4_294_967_296.0
}

/// Linear `0..=1` channel to sRGB byte.
#[inline]
pub(crate) fn linear_to_srgb_u8(v: f64) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * powf(c, 1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Linear `0..=1` scalar to linear byte.
#[inline]
pub(crate) fn lin_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline(always)]
fn value_hash_u16(ix: i32, iy: i32) -> f64 {
    let mut n = (ix as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u32).wrapping_mul(668_265_263));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    n ^= n >> 16;
    f64::from(n & 0xFFFF)
}

/// Smooth deterministic 2D value noise in `0..1` for organic sand grain and foam lace.
#[inline]
pub(crate) fn value_noise(x: f64, y: f64) -> f64 {
    let xi = x.floor();
    let yi = y.floor();
    let xf = x - xi;
    let yf = y - yi;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);

    let ix = xi as i32;
    let iy = yi as i32;
    let a = value_hash_u16(ix, iy) / 65535.0;
    let b = value_hash_u16(ix + 1, iy) / 65535.0;
    let c = value_hash_u16(ix, iy + 1) / 65535.0;
    let d = value_hash_u16(ix + 1, iy + 1) / 65535.0;
    let top = a + (b - a) * u;
    let bot = c + (d - c) * u;
    top + (bot - top) * v
}

/// Single-cell value-noise cache reusing the 4 integer lattice corner hashes
/// across adjacent texels in a scanline while remaining bit-identical to
/// [`value_noise`].
#[derive(Clone, Copy)]
pub(crate) struct CellNoiseCache {
    ix: i32,
    iy: i32,
    a: f64,
    b: f64,
    c: f64,
    d: f64,
}

impl CellNoiseCache {
    /// Empty sentinel guaranteed to miss on the first lookup.
    pub(crate) const EMPTY: Self = Self {
        ix: i32::MIN,
        iy: i32::MIN,
        a: 0.0,
        b: 0.0,
        c: 0.0,
        d: 0.0,
    };

    /// Evaluates [`value_noise`] at `(x, y)`, reusing cached lattice corners
    /// whenever `(floor(x), floor(y))` matches the previous lookup.
    #[inline(always)]
    pub(crate) fn eval(&mut self, x: f64, y: f64) -> f64 {
        let xi = x.floor();
        let yi = y.floor();
        let xf = x - xi;
        let yf = y - yi;
        let u = xf * xf * (3.0 - 2.0 * xf);
        let v = yf * yf * (3.0 - 2.0 * yf);
        let ix = xi as i32;
        let iy = yi as i32;
        if ix != self.ix || iy != self.iy {
            self.ix = ix;
            self.iy = iy;
            self.a = value_hash_u16(ix, iy) / 65535.0;
            self.b = value_hash_u16(ix + 1, iy) / 65535.0;
            self.c = value_hash_u16(ix, iy + 1) / 65535.0;
            self.d = value_hash_u16(ix + 1, iy + 1) / 65535.0;
        }
        let top = self.a + (self.b - self.a) * u;
        let bot = self.c + (self.d - self.c) * u;
        top + (bot - top) * v
    }
}

/// Two-octave fractal noise in `0..1` for lacy aerated whitewater foam.
#[cfg(test)]
#[inline]
pub(crate) fn fbm2(x: f64, y: f64) -> f64 {
    0.65 * value_noise(x, y) + 0.35 * value_noise(x * 2.13 + 17.3, y * 2.17 - 9.1)
}

/// Smooth organic capillary wave field (non-axis-aligned rotated value noise)
/// avoiding periodic grid/waffle specular aliasing.
#[cfg(test)]
#[inline]
pub(crate) fn capillary_height(x: f64, z: f64, time: f64) -> f64 {
    let rx = x * 0.866 + z * 0.500 - time * 0.65;
    let rz = -x * 0.500 + z * 0.866 + time * 0.35;
    0.65 * value_noise(rx * 0.55, rz * 0.55) + 0.35 * value_noise(rx * 1.25 + 11.4, rz * 1.25 - 6.7)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `SrgbLut::encode` matches `linear_to_srgb_u8` bit-for-bit across
    /// NaN, negative, out-of-range, threshold edges, and dense interior samples.
    #[test]
    fn srgb_lut_matches_linear_to_srgb_u8_bit_for_bit() {
        let lut = srgb_lut();
        for &edge in &[f64::NAN, -1.0, -0.0, 0.0, 0.003_130_8, 1.0, 2.5] {
            assert_eq!(lut.encode(edge), linear_to_srgb_u8(edge), "edge {edge:?}");
        }
        for i in 0..=10_000 {
            let v = i as f64 / 10_000.0;
            assert_eq!(lut.encode(v), linear_to_srgb_u8(v), "mismatch at {v}");
        }
        for &t in &lut.thresholds {
            let below = f64::from_bits(t.to_bits() - 1);
            assert_eq!(lut.encode(below), linear_to_srgb_u8(below));
            assert_eq!(lut.encode(t), linear_to_srgb_u8(t));
        }
    }

    /// Verifies `CellNoiseCache::eval` matches `value_noise` bit-for-bit across
    /// both cache hits (same integer lattice cell) and misses (cell crossings).
    #[test]
    fn cell_noise_cache_matches_value_noise_bit_for_bit() {
        let mut cache = CellNoiseCache::EMPTY;
        for i in 0..64 {
            let x = -3.2 + i as f64 * 0.17;
            let y = 1.4 - (i / 16) as f64 * 0.45;
            assert_eq!(cache.eval(x, y).to_bits(), value_noise(x, y).to_bits());
        }
    }
}
