//! Ocean IEEE-754 half-float encoding and persistent/decaying whitecap foam
//! accumulation field.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float::{exp, floor, sin_cos};
use simbiguity_math::{clamp_f32, clamp_f64};

/// Converts one IEEE-754 `f32` value into an IEEE-754 binary16 half-float bit
/// pattern (`u16`) matching WebGL2 `RGBA16F` / WebGPU `rgba16float`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
pub fn f32_to_f16(val: f32) -> u16 {
    let bits = val.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp_bits = ((bits >> 23) & 0xff) as i32;
    let mant = bits & 0x007f_ffff;

    if exp_bits == 0xff {
        let nan_mant = if mant != 0 {
            0x0200 | ((mant >> 13) as u16)
        } else {
            0
        };
        return sign | 0x7c00 | nan_mant;
    }
    let unbiased = exp_bits - 127;
    if unbiased > 15 {
        return sign | 0x7c00;
    }
    if unbiased < -14 {
        if unbiased < -24 {
            return sign;
        }
        let full = mant | 0x0080_0000;
        let shift = (-14 - unbiased + 13) as u32;
        let half_mant = full >> shift;
        let round_bit = 1u32 << (shift - 1);
        let rem = full & ((1u32 << shift) - 1);
        let round_up = rem > round_bit || (rem == round_bit && (half_mant & 1) != 0);
        return sign | ((half_mant + u32::from(round_up)) as u16);
    }
    let half_exp = ((unbiased + 15) as u32) << 10;
    let half_mant = mant >> 13;
    let rem = mant & 0x1fff;
    let round_up = rem > 0x1000 || (rem == 0x1000 && (half_mant & 1) != 0);
    sign | ((half_exp | half_mant).wrapping_add(u32::from(round_up)) as u16)
}

/// Decodes one IEEE-754 binary16 half-float bit pattern (`u16`) into `f32`.
#[inline]
pub fn f16_to_f32(bits: u16) -> f32 {
    let sign = (u32::from(bits & 0x8000)) << 16;
    let exp_bits = (bits >> 10) & 0x1f;
    let mant = u32::from(bits & 0x03ff);
    if exp_bits == 0 {
        if mant == 0 {
            return f32::from_bits(sign);
        }
        let mut m = mant;
        let mut e = -14i32;
        while (m & 0x0400) == 0 {
            m <<= 1;
            e -= 1;
        }
        m &= 0x03ff;
        let f_exp = ((e + 127) as u32) << 23;
        return f32::from_bits(sign | f_exp | (m << 13));
    }
    if exp_bits == 31 {
        return f32::from_bits(sign | 0x7f80_0000 | (mant << 13));
    }
    let f_exp = (u32::from(exp_bits) + 112) << 23;
    f32::from_bits(sign | f_exp | (mant << 13))
}

/// Persistent, wind-advected, exponentially decaying whitecap foam field for
/// one periodic ocean cascade (`resolution × resolution`).
///
/// Breaking wave crests inject instantaneous Jacobian foam (`inst_foam`),
/// while older bubble trails drift slowly downwind and decay with a
/// wind-dependent lifetime (`~3–6 s`) to form realistic foam streaks.
#[derive(Debug, Clone)]
pub struct OceanFoamField {
    resolution: usize,
    foam: Vec<f32>,
    scratch: Vec<f32>,
}

impl OceanFoamField {
    /// Creates an empty `resolution × resolution` persistent foam field.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn new(resolution: usize) -> OceanFoamField {
        let n = resolution.max(1);
        let len = n * n;
        OceanFoamField {
            resolution: n,
            foam: vec![0.0_f32; len],
            scratch: vec![0.0_f32; len],
        }
    }

    /// Resolution `N` along one side of the periodic foam grid.
    pub fn resolution(&self) -> usize {
        self.resolution
    }

    /// Clears accumulated foam back to zero.
    pub fn reset(&mut self) {
        self.foam.fill(0.0);
    }

    /// Advances persistent foam by `dt` seconds given instantaneous breaking
    /// Jacobian foam `inst_foam` (`N × N`), cascade `patch_size` (m), 10 m
    /// `wind_speed` (m/s), and `wind_dir` (radians in XZ).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn step(
        &mut self,
        inst_foam: &[f32],
        patch_size: f64,
        wind_speed: f64,
        wind_dir: f64,
        dt: f64,
    ) {
        let n = self.resolution;
        let len = n * n;
        if inst_foam.len() < len {
            return;
        }
        if dt <= 0.0 || patch_size <= 1e-3 {
            for (dst, &src) in self.foam.iter_mut().zip(inst_foam.iter()) {
                *dst = (*dst).max(clamp_f32(src, 0.0, 1.0));
            }
            return;
        }

        // Stronger winds sustain longer-lived bubble streaks (Monahan & Woolf).
        let tau = clamp_f64(2.6 + 0.18 * wind_speed, 2.5, 6.5);
        let decay = exp(-dt / tau) as f32;
        let (ws, wc) = sin_cos(wind_dir);
        let drift_m = wind_speed * 0.055 * dt;
        let texels_per_m = (n as f64) / patch_size;
        let shift_x = wc * drift_m * texels_per_m;
        let shift_z = ws * drift_m * texels_per_m;
        let mask = n - 1;
        let is_pow2 = (n & mask) == 0;
        let n_i = n as isize;

        for iz in 0..n {
            let sz = (iz as f64) - shift_z;
            let fz0 = floor(sz);
            let tz = (sz - fz0) as f32;
            let z0_i = fz0 as isize;
            let (z0, z1) = if is_pow2 {
                let a = (z0_i as usize) & mask;
                (a, (a + 1) & mask)
            } else {
                let a = z0_i.rem_euclid(n_i) as usize;
                (a, (a + 1) % n)
            };
            let row0 = z0 * n;
            let row1 = z1 * n;
            let out_row = iz * n;

            for ix in 0..n {
                let sx = (ix as f64) - shift_x;
                let fx0 = floor(sx);
                let tx = (sx - fx0) as f32;
                let x0_i = fx0 as isize;
                let (x0, x1) = if is_pow2 {
                    let a = (x0_i as usize) & mask;
                    (a, (a + 1) & mask)
                } else {
                    let a = x0_i.rem_euclid(n_i) as usize;
                    (a, (a + 1) % n)
                };

                let a = self.foam[row0 + x0];
                let b = self.foam[row0 + x1];
                let c = self.foam[row1 + x0];
                let d = self.foam[row1 + x1];
                let top = a + (b - a) * tx;
                let bot = c + (d - c) * tx;
                let advected = (top + (bot - top) * tz) * decay;

                let idx = out_row + ix;
                let fresh = clamp_f32(inst_foam[idx], 0.0, 1.0);
                // Active breaking crests inject bright foam while existing trails persist.
                let combined = advected.max(fresh) + fresh * 0.22 * (1.0 - advected);
                self.scratch[idx] = clamp_f32(combined, 0.0, 1.0);
            }
        }
        self.foam.copy_from_slice(&self.scratch);
    }

    /// Current persistent foam density in `[0, 1]` (`N × N`, row-major).
    pub fn values(&self) -> &[f32] {
        &self.foam
    }

    /// Fraction of texels carrying visible foam (`> 0.06`).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn coverage(&self) -> f64 {
        if self.foam.is_empty() {
            return 0.0;
        }
        let active = self.foam.iter().filter(|&&f| f > 0.06_f32).count();
        (active as f64) / (self.foam.len() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies IEEE-754 binary16 roundtrips across zero, negative zero, normal
    /// values, subnormals, overflow to infinity, infinities, and NaN.
    #[test]
    fn half_float_roundtrip_covers_normals_subnormals_and_specials() {
        assert_eq!(f32_to_f16(0.0), 0x0000);
        assert_eq!(f32_to_f16(-0.0), 0x8000);
        assert_eq!(f16_to_f32(0x0000).to_bits(), 0.0f32.to_bits());
        assert_eq!(f16_to_f32(0x8000).to_bits(), (-0.0f32).to_bits());

        for &v in &[1.0_f32, -1.0, 0.5, 2.5, -13.75, 0.000_244_140_62, 65504.0] {
            let h = f32_to_f16(v);
            let back = f16_to_f32(h);
            assert!(
                (back - v).abs() <= v.abs() * 1e-3 + 1e-6,
                "v={v} back={back}"
            );
        }

        // Subnormal values preserve sign and magnitude, and tiny values flush to signed zero.
        let sub = f32_to_f16(3.0e-5_f32);
        assert_eq!(sub & 0x7c00, 0);
        assert_ne!(sub & 0x03ff, 0);
        assert!((f16_to_f32(sub) - 3.0e-5_f32).abs() < 2e-6);
        assert_eq!(f32_to_f16(-1.0e-10_f32), 0x8000);

        // Overflow and infinities encode to binary16 ±inf; NaN stays NaN.
        assert_eq!(f32_to_f16(100_000.0), 0x7c00);
        assert_eq!(f32_to_f16(-100_000.0), 0xfc00);
        assert!(f16_to_f32(f32_to_f16(f32::INFINITY)).is_infinite());
        assert!(f16_to_f32(f32_to_f16(f32::NEG_INFINITY)).is_sign_negative());
        assert!(f16_to_f32(f32_to_f16(f32::NAN)).is_nan());
    }

    /// Verifies `OceanFoamField` injects breaking foam, advects downwind, decays
    /// exponentially across steps, handles non-pow2 grids and resets cleanly.
    #[test]
    fn ocean_foam_field_advects_decays_and_resets() {
        let mut field = OceanFoamField::new(8);
        assert_eq!(field.resolution(), 8);
        assert_eq!(field.coverage(), 0.0);

        // Short input slice is ignored safely.
        field.step(&[1.0; 4], 16.0, 12.0, 0.0, 0.1);
        assert_eq!(field.coverage(), 0.0);

        // dt == 0 seeds foam directly without decay.
        let mut impulse = vec![0.0_f32; 64];
        impulse[2 * 8 + 2] = 0.9;
        field.step(&impulse, 16.0, 12.0, 0.0, 0.0);
        assert!(field.values()[2 * 8 + 2] >= 0.89);
        assert!(field.coverage() > 0.0);

        // Stepping with zero fresh foam advects downwind (+X for wind_dir = 0) and decays.
        let zeros = vec![0.0_f32; 64];
        let sum_before: f32 = field.values().iter().sum();
        field.step(&zeros, 16.0, 14.0, 0.0, 0.5);
        let sum_after: f32 = field.values().iter().sum();
        assert!(sum_after > 0.1 && sum_after < sum_before);
        assert!(
            field.values()[2 * 8 + 3] > 0.0,
            "foam should drift downwind in +X"
        );

        // Non-power-of-two resolution wraps cleanly via rem_euclid.
        let mut non_pow2 = OceanFoamField::new(6);
        let mut src6 = vec![0.0_f32; 36];
        src6[0] = 0.8;
        non_pow2.step(&src6, 12.0, 10.0, 0.7, 0.2);
        assert!(non_pow2.coverage() > 0.0);

        field.reset();
        assert_eq!(field.coverage(), 0.0);
    }
}
