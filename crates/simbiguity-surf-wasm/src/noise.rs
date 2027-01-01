//! Deterministic procedural noise, capillary ripple fields, and sRGB / linear
//! byte encoding helpers for coastal PBR texture baking and sea-spray jitter.

use std::sync::OnceLock;
use std::vec;
use std::vec::Vec;

use simbiguity_math::float::powf;
use simbiguity_math::simd::F64x2;

/// Exact threshold lookup table for [`linear_to_srgb_u8`], calibrated once per
/// process against [`linear_to_srgb_u8`] so every `f64` maps bit-identically
/// without per-texel `powf` calls.
pub(crate) struct SrgbLut {
    thresholds: [f64; 256],
    bucket_lo: [u8; 4096],
}

impl SrgbLut {
    fn build() -> Self {
        let mut thresholds = [0.0_f64; 256];
        thresholds[255] = f64::INFINITY;
        for (k, slot) in thresholds[..255].iter_mut().enumerate() {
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
        let mut bucket_lo = [0u8; 4096];
        for (b, slot) in bucket_lo.iter_mut().enumerate() {
            *slot = linear_to_srgb_u8(b as f64 / 4096.0);
        }
        Self {
            thresholds,
            bucket_lo,
        }
    }

    /// Encodes a linear light component (`0..=1`) to an sRGB `u8`, matching
    /// [`linear_to_srgb_u8`] bit-for-bit.
    ///
    /// Above the sRGB linear segment (`v > 0.003_130_8`), every `1/4096` bucket
    /// spans less than the narrowest sRGB step (`~1/3236`), so at most one
    /// threshold comparison is needed — zero loop and zero bounds checks.
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn encode(&self, v: f64) -> u8 {
        #[cfg(not(target_arch = "wasm32"))]
        {
            if v > 0.003_130_8 && v < 1.0 {
                let b = ((v * 4096.0) as i32 as usize) & 4095;
                let idx = usize::from(self.bucket_lo[b]);
                return (idx + usize::from(v >= self.thresholds[idx])) as u8;
            }
            if v <= 0.0 || v.is_nan() {
                0
            } else if v >= 1.0 {
                255
            } else {
                ((12.92 * v) * 255.0 + 0.5) as u8
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            if v <= 0.0 || v.is_nan() {
                return 0;
            }
            if v >= 1.0 {
                return 255;
            }
            let b = ((v * 4096.0) as i32 as usize) & 4095;
            let mut idx = usize::from(self.bucket_lo[b]);
            while idx < 255 && v >= self.thresholds[idx] {
                idx += 1;
            }
            idx as u8
        }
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
#[inline(never)]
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
#[cfg(any(test, not(target_arch = "wasm32")))]
#[derive(Clone, Copy)]
pub(crate) struct CellNoiseCache {
    ix: i32,
    iy: i32,
    a: f64,
    b: f64,
    c: f64,
    d: f64,
}

#[cfg(any(test, not(target_arch = "wasm32")))]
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
    #[cfg(test)]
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

    /// Evaluates [`value_noise`] for non-negative monotonically advancing `x`
    /// along a row with fixed integer `iy` and smoothstep `v`, shifting cached
    /// right-hand corners into left-hand corners on unit `ix` steps.
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn eval_nonneg_row(&mut self, x: f64, iy: i32, v: f64) -> f64 {
        let ix = x as i32;
        let xf = x - f64::from(ix);
        let u = xf * xf * (3.0 - 2.0 * xf);
        if ix != self.ix || iy != self.iy {
            if iy == self.iy && ix == self.ix.wrapping_add(1) {
                self.ix = ix;
                self.a = self.b;
                self.c = self.d;
                self.b = value_hash_u16(ix + 1, iy) / 65535.0;
                self.d = value_hash_u16(ix + 1, iy + 1) / 65535.0;
            } else {
                self.ix = ix;
                self.iy = iy;
                self.a = value_hash_u16(ix, iy) / 65535.0;
                self.b = value_hash_u16(ix + 1, iy) / 65535.0;
                self.c = value_hash_u16(ix, iy + 1) / 65535.0;
                self.d = value_hash_u16(ix + 1, iy + 1) / 65535.0;
            }
        }
        let top = self.a + (self.b - self.a) * u;
        let bot = self.c + (self.d - self.c) * u;
        top + (bot - top) * v
    }
}

/// Pre-allocated 2D integer lattice cell table storing `[a, b - a, c, d - c]`
/// over a padded bounding box so warm water-texture bakes evaluate
/// [`value_noise`] with zero per-texel hashing, zero `floor()` emulation, zero
/// divisions, and zero heap allocations.
pub(crate) struct NoiseLattice {
    min_x: i32,
    min_y: i32,
    min_x_f: f64,
    min_y_f: f64,
    width: usize,
    height: usize,
    max_cap: usize,
    #[cfg(not(target_arch = "wasm32"))]
    mask: usize,
    cells: Vec<[f64; 4]>,
    valid: bool,
}

impl NoiseLattice {
    /// Pre-allocates a fixed-capacity lattice table for up to `max_w × max_h`
    /// integer lattice vertices.
    pub(crate) fn new(max_w: usize, max_h: usize) -> Self {
        let max_cap = max_w * max_h;
        #[cfg(not(target_arch = "wasm32"))]
        let alloc_cap = max_cap.next_power_of_two().max(4);
        #[cfg(target_arch = "wasm32")]
        let alloc_cap = max_cap;
        Self {
            min_x: 0,
            min_y: 0,
            min_x_f: 0.0,
            min_y_f: 0.0,
            width: 0,
            height: 0,
            max_cap,
            #[cfg(not(target_arch = "wasm32"))]
            mask: alloc_cap - 1,
            cells: vec![[0.0; 4]; alloc_cap],
            valid: false,
        }
    }

    /// Ensures the cached lattice covers every integer cell `(ix, iy)` with
    /// `lo_x <= ix <= hi_x` and `lo_y <= iy <= hi_y` (including its `+1` upper
    /// corners), refilling in place only when the window drifts outside the
    /// padded bounds. Returns `false` (without allocating) if the requested
    /// span exceeds the pre-allocated capacity.
    #[inline(never)]
    pub(crate) fn ensure_covers(
        &mut self,
        lo_x: i32,
        hi_x: i32,
        lo_y: i32,
        hi_y: i32,
        prefer_neg_x: bool,
        prefer_pos_y: bool,
    ) -> bool {
        if self.valid
            && lo_x >= self.min_x
            && hi_x + 1 < self.min_x + self.width as i32
            && lo_y >= self.min_y
            && hi_y + 1 < self.min_y + self.height as i32
        {
            return true;
        }
        let need_w = (hi_x - lo_x + 2).max(2) as usize;
        let need_h = (hi_y - lo_y + 2).max(2) as usize;
        if need_w.saturating_mul(need_h) > self.max_cap {
            return false;
        }
        let width = (self.max_cap / need_h).min(need_w + 28).max(need_w);
        let height = (self.max_cap / width).min(need_h + 20).max(need_h);
        let slack_x = (width - need_w) as i32;
        let slack_y = (height - need_h) as i32;
        let pad_left = if prefer_neg_x {
            slack_x - slack_x / 8
        } else {
            slack_x / 2
        };
        let pad_bot = if prefer_pos_y {
            slack_y / 8
        } else {
            slack_y / 2
        };
        self.min_x = lo_x - pad_left;
        self.min_y = lo_y - pad_bot;
        self.min_x_f = self.min_x as f64;
        self.min_y_f = self.min_y as f64;
        self.width = width;
        self.height = height;
        for dy in 0..height {
            let iy = self.min_y + dy as i32;
            let row = dy * width;
            for dx in 0..width {
                self.cells[row + dx][0] = value_hash_u16(self.min_x + dx as i32, iy) / 65535.0;
            }
        }
        for dy in 0..(height - 1) {
            let row0 = dy * width;
            let row1 = row0 + width;
            for dx in 0..(width - 1) {
                let a = self.cells[row0 + dx][0];
                let b = self.cells[row0 + dx + 1][0];
                let c = self.cells[row1 + dx][0];
                let d = self.cells[row1 + dx + 1][0];
                self.cells[row0 + dx] = [a, b - a, c, d - c];
            }
        }
        self.valid = true;
        true
    }

    /// Evaluates [`value_noise`] for a single coordinate inside the covered
    /// lattice bounds using direct non-negative truncation (no `floor()`).
    #[cfg(test)]
    #[inline(always)]
    pub(crate) fn eval(&self, x: f64, y: f64) -> f64 {
        let sx = x - self.min_x_f;
        let sy = y - self.min_y_f;
        let dx = sx as usize;
        let dy = sy as usize;
        let xf = sx - dx as f64;
        let yf = sy - dy as f64;
        let u = xf * xf * (3.0 - 2.0 * xf);
        let v = yf * yf * (3.0 - 2.0 * yf);
        let [a, ba, c, dc] = self.cells[(dy * self.width + dx) & self.mask];
        let top = a + ba * u;
        let bot = c + dc * u;
        top + (bot - top) * v
    }

    /// Evaluates [`value_noise`] for two lanes in parallel inside the covered
    /// lattice bounds using branchless `[a, b-a, c, d-c]` cell lookups and
    /// signed `i32` truncation instead of `F64x2::floor()`.
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub(crate) fn eval_x2(&self, x: F64x2, y: F64x2) -> F64x2 {
        let sx = x - F64x2::splat(self.min_x_f);
        let sy = y - F64x2::splat(self.min_y_f);
        let [sx0, sx1] = sx.to_array();
        let [sy0, sy1] = sy.to_array();
        let dx0 = sx0 as i32;
        let dx1 = sx1 as i32;
        let dy0 = sy0 as i32;
        let dy1 = sy1 as i32;
        let xf = sx - F64x2::new(f64::from(dx0), f64::from(dx1));
        let yf = sy - F64x2::new(f64::from(dy0), f64::from(dy1));
        let three = F64x2::splat(3.0);
        let two = F64x2::splat(2.0);
        let u = xf * xf * (three - two * xf);
        let v = yf * yf * (three - two * yf);
        let w = self.width;
        let cells = self.cells.as_slice();
        #[cfg(not(target_arch = "wasm32"))]
        let (idx0, idx1) = {
            let mask = self.mask;
            (
                ((dy0 as usize).wrapping_mul(w).wrapping_add(dx0 as usize)) & mask,
                ((dy1 as usize).wrapping_mul(w).wrapping_add(dx1 as usize)) & mask,
            )
        };
        #[cfg(target_arch = "wasm32")]
        let (idx0, idx1) = (
            dy0 as usize * w + dx0 as usize,
            dy1 as usize * w + dx1 as usize,
        );
        let [a0, ba0, c0, dc0] = cells[idx0];
        let [a1, ba1, c1, dc1] = cells[idx1];
        let top = F64x2::new(a0, a1) + F64x2::new(ba0, ba1) * u;
        let bot = F64x2::new(c0, c1) + F64x2::new(dc0, dc1) * u;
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
        for &t in &lut.thresholds[..255] {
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

    /// Verifies `NoiseLattice::eval` and `NoiseLattice::eval_x2` match
    /// `value_noise` within 1e-14 across initial fill, window hit, and drift refill.
    #[test]
    fn noise_lattice_matches_value_noise_scalar_and_x2() {
        let mut lat = NoiseLattice::new(32, 32);
        assert!(lat.ensure_covers(-6, 8, -4, 6, true, true));
        for i in 0..24 {
            let x0 = -5.5 + i as f64 * 0.53;
            let y0 = -3.4 + (i % 7) as f64 * 1.1;
            let x1 = x0 + 0.37;
            let y1 = y0 + 0.29;
            assert!((lat.eval(x0, y0) - value_noise(x0, y0)).abs() < 1e-14);
            let [e0, e1] = lat
                .eval_x2(F64x2::new(x0, x1), F64x2::new(y0, y1))
                .to_array();
            assert!((e0 - value_noise(x0, y0)).abs() < 1e-14);
            assert!((e1 - value_noise(x1, y1)).abs() < 1e-14);
        }
        // Drift far enough to force an in-place refill without reallocating
        let ptr_before = lat.cells.as_ptr();
        assert!(lat.ensure_covers(-40, -25, 20, 32, true, true));
        assert_eq!(lat.cells.as_ptr(), ptr_before);
        assert!((lat.eval(-32.4, 25.8) - value_noise(-32.4, 25.8)).abs() < 1e-14);
    }

    /// Verifies `NoiseLattice::ensure_covers` refuses spans larger than its
    /// pre-allocated capacity cleanly without allocating or panicking.
    #[test]
    fn noise_lattice_overflow_returns_false_without_allocating() {
        let mut lat = NoiseLattice::new(8, 8);
        let ptr_before = lat.cells.as_ptr();
        assert!(!lat.ensure_covers(0, 20, 0, 20, false, false));
        assert_eq!(lat.cells.as_ptr(), ptr_before);
    }
}
