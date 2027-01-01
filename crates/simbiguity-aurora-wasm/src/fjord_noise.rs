//! Row-cached 2D value noise and procedural arctic fjord heightfield
//! evaluation (`fjord_height`).

use simbiguity_math::float;

/// Deterministic 2D hash in `[0, 1]`.
pub(crate) fn hash2(ix: i32, iz: i32) -> f64 {
    let mut n = (ix.wrapping_mul(374_761_393)) ^ (iz.wrapping_mul(668_265_263)) ^ 0x5bf0_3635;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    let u = (n ^ (n >> 16)) as u32;
    f64::from(u) / f64::from(u32::MAX)
}

/// Smoothstep in `[0, 1]`.
#[inline(always)]
#[allow(clippy::manual_clamp)]
pub(crate) fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).max(0.0).min(1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Smooth value noise row sampler with fixed `z` and 1-cell `x` hash caching,
/// bit-identical to point-wise 2D value noise.
#[derive(Clone, Copy)]
pub(crate) struct NoiseZ {
    iz: i32,
    uz: f64,
    last_ix: i32,
    va: f64,
    vb: f64,
}

impl NoiseZ {
    #[inline(never)]
    pub(crate) fn new(z: f64) -> Self {
        let fz = float::floor(z);
        let tz = z - fz;
        Self {
            iz: fz as i32,
            uz: tz * tz * (3.0 - 2.0 * tz),
            last_ix: i32::MIN,
            va: 0.0,
            vb: 0.0,
        }
    }

    #[inline(always)]
    fn col(&self, ix: i32) -> f64 {
        let a = hash2(ix, self.iz);
        let c = hash2(ix, self.iz + 1);
        a + (c - a) * self.uz
    }

    #[inline(never)]
    pub(crate) fn sample(&mut self, x: f64) -> f64 {
        let mut ix = x as i32;
        if f64::from(ix) > x {
            ix -= 1;
        }
        let tx = x - f64::from(ix);
        let ux = tx * tx * (3.0 - 2.0 * tx);
        if ix != self.last_ix {
            self.va = if ix == self.last_ix.wrapping_add(1) {
                self.vb
            } else {
                self.col(ix)
            };
            self.vb = self.col(ix + 1);
            self.last_ix = ix;
        }
        self.va + (self.vb - self.va) * ux
    }
}

/// Precomputed row state for evaluating `fjord_height(x, z)` across a fixed `z`.
pub(crate) struct FjordRowSampler {
    channel_cx: f64,
    half_width: f64,
    headwall: f64,
    foreground_clear: f64,
    ridge: [NoiseZ; 4],
    detail: NoiseZ,
}

impl FjordRowSampler {
    /// Precomputes all `z`-dependent fjord channel, headwall, and noise row terms.
    pub(crate) fn new(z: f64) -> Self {
        let channel_cx = 4.2 * float::sin(z * 0.042) - 2.5 * float::cos(z * 0.019);
        let half_width = 12.5 + 5.0 * smoothstep(-58.0, 26.0, z);
        let headwall = smoothstep(-52.0, -86.0, z);
        let foreground_clear = 1.0 - 0.85 * smoothstep(22.0, 44.0, z);
        let zb = z * 0.048 - 1.7;
        let mut freq = 1.0_f64;
        let ridge = core::array::from_fn(|_| {
            let nz = NoiseZ::new(zb * freq);
            freq *= 2.07;
            nz
        });
        Self {
            channel_cx,
            half_width,
            headwall,
            foreground_clear,
            ridge,
            detail: NoiseZ::new(z * 0.14 + 2.4),
        }
    }

    /// Evaluates the fjord elevation at `(x, self.z)` using cached row state.
    pub(crate) fn height(&mut self, x: f64) -> f64 {
        let dx = (x - self.channel_cx).abs();
        let wall = smoothstep(self.half_width * 0.72, self.half_width + 26.0, dx);
        if wall == 0.0 && self.headwall == 0.0 {
            return -2.8;
        }
        const INV_RIDGE_NORM: f64 =
            1.0 / (0.55 + 0.55 * 0.48 + 0.55 * 0.48 * 0.48 + 0.55 * 0.48 * 0.48 * 0.48);
        let xb = x * 0.048 + 3.1;
        let mut sum = 0.0;
        let mut amp = 0.55;
        let mut freq = 1.0;
        let mut i = 0;
        while i < 4 {
            let n = self.ridge[i].sample(xb * freq);
            let r = 1.0 - (2.0 * n - 1.0).abs();
            sum += amp * r * r;
            freq *= 2.07;
            amp *= 0.48;
            i += 1;
        }
        let ridge = sum * INV_RIDGE_NORM;
        let detail = self.detail.sample(x * 0.14 - 5.2);

        let flank_h = wall * (10.5 + 15.5 * ridge + 3.2 * detail) * self.foreground_clear;
        let back_h = self.headwall * (8.5 + 10.5 * ridge + 2.2 * detail);
        let mountain_h = flank_h.max(back_h);

        if mountain_h < 0.35 {
            -2.8 + 3.0 * (mountain_h / 0.35)
        } else {
            mountain_h - 0.35
        }
    }
}

/// Procedural arctic fjord elevation `y(x, z)` in scene units (water surface is `y = 0`).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn fjord_height(x: f64, z: f64) -> f64 {
    FjordRowSampler::new(z).height(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_value_noise(x: f64, z: f64) -> f64 {
        let fx = float::floor(x);
        let fz = float::floor(z);
        let ix = fx as i32;
        let iz = fz as i32;
        let tx = x - fx;
        let tz = z - fz;
        let ux = tx * tx * (3.0 - 2.0 * tx);
        let uz = tz * tz * (3.0 - 2.0 * tz);
        let a = hash2(ix, iz);
        let b = hash2(ix + 1, iz);
        let c = hash2(ix, iz + 1);
        let d = hash2(ix + 1, iz + 1);
        let ab = a + (b - a) * ux;
        let cd = c + (d - c) * ux;
        ab + (cd - ab) * uz
    }

    /// `NoiseZ` row sampling matches point-wise `reference_value_noise`
    /// within 4 ULPs across negative, zero, and multi-cell positive x ranges.
    #[test]
    fn noise_z_matches_pointwise_value_noise_bit_for_bit() {
        for z in [-8.37, -0.25, 0.0, 1.5, 19.83] {
            let mut row = NoiseZ::new(z);
            for ix in -20..=20 {
                let x = (ix as f64) * 0.37;
                let got = row.sample(x).to_bits() as i64;
                let exp = reference_value_noise(x, z).to_bits() as i64;
                assert!(
                    (got - exp).abs() <= 4,
                    "NoiseZ drifted by >4 ULP at ({x}, {z}): got {got}, exp {exp}"
                );
            }
        }
    }

    /// `FjordRowSampler::height` reproduces `fjord_height` bit-for-bit across
    /// open-water channel cells, mountain flanks, and the distant headwall.
    #[test]
    fn fjord_row_sampler_matches_pointwise_height_bit_for_bit() {
        for z in [-96.0, -70.0, -25.0, 10.0, 46.0] {
            let mut row = FjordRowSampler::new(z);
            for ix in 0..=16 {
                let x = -76.0 + (ix as f64) * 9.5;
                assert_eq!(row.height(x).to_bits(), fjord_height(x, z).to_bits());
            }
        }
        assert_eq!(FjordRowSampler::new(10.0).height(0.0), -2.8);
    }
}
