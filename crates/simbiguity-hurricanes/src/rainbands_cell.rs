//! Per-row scratch buffers, scalar cell evaluators, and fast inverse square-root
//! helpers shared by [`crate::rainbands_grid`].

use alloc::vec::Vec;

use simbiguity_math::float;
use simbiguity_math::simd::F32x4;

use crate::rainbands::{RadialLutEntry, RADIAL_LUT_LEN};

pub(crate) const MAX_LUT_IDX: usize = RADIAL_LUT_LEN - 1;
pub(crate) const INV_SPIRAL_SPAN: f32 = 1.0 / (0.76 - 0.14);

/// Reusable per-row `dx` / `dx²` scratch tables owned by [`crate::Storm`] so
/// `refresh_grids` hoists column offsets out of the row loop with zero heap
/// allocations per step.
#[derive(Debug, Clone, Default)]
pub(crate) struct StormGridScratch {
    pub(crate) row_dx: Vec<f32>,
    pub(crate) row_dx2: Vec<f32>,
    last_x0_bits: u32,
    last_cell_dx_bits: u32,
    valid: bool,
}

impl PartialEq for StormGridScratch {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl StormGridScratch {
    pub(crate) fn new(grid_width: usize) -> Self {
        Self {
            row_dx: alloc::vec![0.0; grid_width],
            row_dx2: alloc::vec![0.0; grid_width],
            last_x0_bits: 0,
            last_cell_dx_bits: 0,
            valid: false,
        }
    }

    pub(crate) fn ensure_row_width(&mut self, w: usize) {
        if self.row_dx.len() != w {
            self.row_dx.resize(w, 0.0);
            self.row_dx2.resize(w, 0.0);
            self.valid = false;
        }
    }

    pub(crate) fn populate_row_dx(&mut self, x0: f32, cell_dx: f32, w: usize) {
        self.ensure_row_width(w);
        let x0_bits = x0.to_bits();
        let cdx_bits = cell_dx.to_bits();
        if self.valid && self.last_x0_bits == x0_bits && self.last_cell_dx_bits == cdx_bits {
            return;
        }
        let mut dx = x0;
        for (dst_dx, dst_dx2) in self.row_dx.iter_mut().zip(self.row_dx2.iter_mut()) {
            *dst_dx = dx;
            *dst_dx2 = dx * dx;
            dx += cell_dx;
        }
        self.last_x0_bits = x0_bits;
        self.last_cell_dx_bits = cdx_bits;
        self.valid = true;
    }
}

pub(crate) struct RowEvalCtx {
    pub(crate) inv_dr: f32,
    pub(crate) sin_in: f32,
    pub(crate) cos_in: f32,
    pub(crate) spin: f32,
    pub(crate) band_coh: f32,
    pub(crate) one_minus_coh_03: f32,
    pub(crate) has_coriolis: bool,
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn store_f32x4_to_chunk(dst: &mut [f64], v: F32x4) {
    let [a0, a1, a2, a3] = v.to_array();
    dst[0] = f64::from(a0);
    dst[1] = f64::from(a1);
    dst[2] = f64::from(a2);
    dst[3] = f64::from(a3);
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn eval_coriolis_cell(
    ctx: &RowEvalCtx,
    dx: f32,
    dx2: f32,
    dy: f32,
    dy2: f32,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
) -> (f64, f64, f64, f64, f64, f64) {
    let r2 = dx2 + dy2;
    let inv_r = fast_inv_sqrt_f32(r2);
    let r = r2 * inv_r;
    let idx = ((r * ctx.inv_dr + 0.5) as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX;
    let e = &lut[idx];

    let rx = dx * inv_r;
    let ry = dy * inv_r;
    let tx = -ctx.spin * ry;
    let ty = ctx.spin * rx;
    let ux = e.v_sfc * (ctx.cos_in * tx - ctx.sin_in * rx) + e.trans_x;
    let vy = e.v_sfc * (ctx.cos_in * ty - ctx.sin_in * ry) + e.trans_y;
    let s2 = ux * ux + vy * vy + 1e-12;
    let spd = s2 * fast_inv_sqrt_f32(s2);

    let cos2t = rx * rx - ry * ry;
    let sin2t = 2.0 * ry * rx;
    let cos3t = cos2t * rx - sin2t * ry;
    let sin3t = sin2t * rx + cos2t * ry;

    let band2 = 0.5 + 0.5 * (cos2t * e.cos2 - ctx.spin * sin2t * e.sin2);
    let band3 = 0.5 + 0.5 * (cos3t * e.cos3 - ctx.spin * sin3t * e.sin3);
    let principal = band2 * band2 * band2;
    let secondary = band3 * band3;

    let spiral_raw = 0.68 * principal + 0.32 * secondary;
    let st = float::clamp_f32((spiral_raw - 0.14) * INV_SPIRAL_SPAN, 0.0, 1.0);
    let spiral_signal =
        st * st * (3.0 - 2.0 * st) * ctx.band_coh + spiral_raw * ctx.one_minus_coh_03;
    let cov = float::clamp_f32(
        e.eyewall_cov + e.outer_cov * (0.09 + 0.95 * spiral_signal),
        0.0,
        1.0,
    );
    let rain_mult = (0.35_f32 + 0.95 * (e.eyewall_cov + 0.65 * principal)).min(1.3);
    let rain = (e.rain_env * rain_mult).max(0.0);

    (
        f64::from(ux),
        f64::from(vy),
        f64::from(spd),
        f64::from(e.pressure_hpa),
        f64::from(rain),
        f64::from(cov),
    )
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn eval_equator_cell(
    ctx: &RowEvalCtx,
    dx: f32,
    dx2: f32,
    dy: f32,
    dy2: f32,
    lut: &[RadialLutEntry; RADIAL_LUT_LEN],
) -> (f64, f64, f64, f64, f64, f64) {
    let r2 = dx2 + dy2;
    let inv_r = fast_inv_sqrt_f32(r2);
    let r = r2 * inv_r;
    let idx = ((r * ctx.inv_dr + 0.5) as usize).min(MAX_LUT_IDX) & MAX_LUT_IDX;
    let e = &lut[idx];

    let rx = dx * inv_r;
    let ry = dy * inv_r;
    let ux = -e.v_sfc * ctx.sin_in * rx + e.trans_x;
    let vy = -e.v_sfc * ctx.sin_in * ry + e.trans_y;
    let s2 = ux * ux + vy * vy + 1e-12;
    let spd = s2 * fast_inv_sqrt_f32(s2);

    let cos2t = rx * rx - ry * ry;
    let sin2t = 2.0 * ry * rx;
    let cos3t = cos2t * rx - sin2t * ry;
    let band3 = 0.5 + 0.5 * (cos3t * e.cos3);
    let secondary = band3 * band3;

    (
        f64::from(ux),
        f64::from(vy),
        f64::from(spd),
        f64::from(e.pressure_hpa),
        f64::from((e.rain_env * 0.15 * secondary).max(0.0)),
        f64::from(float::clamp_f32(
            e.outer_cov * (0.08 + 0.36 * secondary),
            0.0,
            1.0,
        )),
    )
}

#[inline(always)]
pub(crate) fn fast_inv_sqrt_f32(x: f32) -> f32 {
    let half = 0.5 * x;
    let y = f32::from_bits(0x5f37_5a86 - (x.to_bits() >> 1));
    y * (1.5 - half * y * y)
}

#[inline(always)]
pub(crate) fn fast_inv_sqrt_f32_x4(x: F32x4) -> F32x4 {
    let [x0, x1, x2, x3] = x.to_array();
    let y = F32x4::new(
        f32::from_bits(0x5f37_5a86 - (x0.to_bits() >> 1)),
        f32::from_bits(0x5f37_5a86 - (x1.to_bits() >> 1)),
        f32::from_bits(0x5f37_5a86 - (x2.to_bits() >> 1)),
        f32::from_bits(0x5f37_5a86 - (x3.to_bits() >> 1)),
    );
    let half = F32x4::splat(0.5) * x;
    y * (F32x4::splat(1.5) - half * y * y)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `StormGridScratch` populates exact `dx`/`dx²` ramps, skips redundant
    /// recomputation on identical keys, rebuilds on shift or resize, and treats
    /// scratch contents as transparent in `PartialEq`.
    #[test]
    fn storm_grid_scratch_caches_and_rebuilds_on_shift_or_resize() {
        let mut a = StormGridScratch::new(4);
        a.populate_row_dx(-3.0, 2.0, 4);
        assert_eq!(a.row_dx, [-3.0, -1.0, 1.0, 3.0]);
        assert_eq!(a.row_dx2, [9.0, 1.0, 1.0, 9.0]);

        // Sentinel mutation confirms an identical key hits the cache early-return.
        a.row_dx[0] = 999.0;
        a.populate_row_dx(-3.0, 2.0, 4);
        assert_eq!(a.row_dx[0], 999.0);

        // Changing x0 invalidates the cache and repopulates.
        a.populate_row_dx(-2.0, 2.0, 4);
        assert_eq!(a.row_dx, [-2.0, 0.0, 2.0, 4.0]);
        assert_eq!(a.row_dx2, [4.0, 0.0, 4.0, 16.0]);

        // Resizing invalidates and updates width.
        a.populate_row_dx(-2.0, 2.0, 6);
        assert_eq!(a.row_dx.len(), 6);
        assert_eq!(a.row_dx[5], 8.0);
        assert_eq!(a.row_dx2[5], 64.0);

        // Scratch equality is intentionally transparent so Storm::PartialEq compares physics only.
        let b = StormGridScratch::default();
        assert_eq!(a, b);
    }

    /// Verifies `fast_inv_sqrt_f32_x4` matches `fast_inv_sqrt_f32` bit-for-bit across
    /// four positive magnitudes and stays within 0.2% of `1 / sqrt(x)`.
    #[test]
    fn fast_inv_sqrt_scalar_and_simd_match_bit_for_bit() {
        let xs = [1e-6_f32, 0.25, 1.0, 1.0e8];
        let simd = fast_inv_sqrt_f32_x4(F32x4::new(xs[0], xs[1], xs[2], xs[3])).to_array();
        for (i, &x) in xs.iter().enumerate() {
            let s = fast_inv_sqrt_f32(x);
            assert_eq!(simd[i].to_bits(), s.to_bits());
            let exact = 1.0_f64 / f64::from(x).sqrt();
            let rel_err = (f64::from(s) - exact).abs() / exact;
            assert!(rel_err < 2e-3, "x={x}: rel_err={rel_err}");
        }
    }

    /// Verifies `store_f32x4_to_chunk` widens all four `f32` lanes into `f64`
    /// without altering sign, zero, or finite magnitudes.
    #[test]
    fn store_f32x4_to_chunk_widens_all_four_lanes_bit_exact() {
        let mut dst = [0.0_f64; 4];
        let v = F32x4::new(-42.5, 0.0, 1.25, 1013.25);
        store_f32x4_to_chunk(&mut dst, v);
        assert_eq!(dst, [-42.5, 0.0, 1.25, 1013.25]);
    }

    /// Verifies `eval_coriolis_cell` and `eval_equator_cell` produce finite,
    /// physically bounded wind, pressure, rain, and cloud coverage values at
    /// both storm center (`r ≈ 0`) and outer radii.
    #[test]
    fn eval_coriolis_and_equator_cells_stay_finite_and_bounded() {
        let mut lut = [RadialLutEntry::default(); RADIAL_LUT_LEN];
        for entry in &mut lut {
            entry.pressure_hpa = 960.0;
            entry.v_sfc = 42.0;
            entry.trans_x = 3.0;
            entry.trans_y = 1.0;
            entry.eyewall_cov = 0.7;
            entry.outer_cov = 0.5;
            entry.rain_env = 45.0;
            entry.cos2 = 0.6;
            entry.sin2 = 0.8;
            entry.cos3 = -0.5;
            entry.sin3 = 0.5;
        }
        let ctx = RowEvalCtx {
            inv_dr: 1.0 / 4000.0,
            sin_in: 0.34,
            cos_in: 0.94,
            spin: 1.0,
            band_coh: 0.9,
            one_minus_coh_03: 0.03,
            has_coriolis: true,
        };
        for &(dx, dy) in &[
            (0.0_f32, 0.0_f32),
            (35_000.0, -20_000.0),
            (-400_000.0, 400_000.0),
        ] {
            let (u, v, spd, p, rain, cov) =
                eval_coriolis_cell(&ctx, dx, dx * dx, dy, dy * dy + 1e-6, &lut);
            assert!(u.is_finite() && v.is_finite() && spd >= 0.0);
            assert_eq!(p, 960.0);
            assert!(rain >= 0.0 && (0.0..=1.0).contains(&cov));

            let (eu, ev, espd, ep, erain, ecov) =
                eval_equator_cell(&ctx, dx, dx * dx, dy, dy * dy + 1e-6, &lut);
            assert!(eu.is_finite() && ev.is_finite() && espd >= 0.0);
            assert_eq!(ep, 960.0);
            assert!(erain >= 0.0 && (0.0..=1.0).contains(&ecov));
        }
    }
}
