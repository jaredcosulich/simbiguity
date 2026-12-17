//! D8 row-pair maximum slope reductions and deterministic two-lane SIMD cosine.

use core::f64::consts::PI;

use crate::float;
use crate::simd::F64x2;

use super::EdgeMode;

#[inline(always)]
fn max_d8_edges(
    top: &[f64],
    bot: &[f64],
    nx: usize,
    x_mode: EdgeMode,
    mut mc: f64,
    mut md: f64,
) -> (f64, f64) {
    let h0 = top[0];
    mc = mc.max(float::abs(h0 - top[1]).max(float::abs(h0 - bot[0])));
    md = md.max(float::abs(h0 - bot[1]));
    if x_mode == EdgeMode::Periodic {
        md = md.max(float::abs(h0 - bot[nx - 1]));
    }

    let last = nx - 1;
    let hl = top[last];
    mc = mc.max(float::abs(hl - bot[last]));
    md = md.max(float::abs(hl - bot[last - 1]));
    if x_mode == EdgeMode::Periodic {
        mc = mc.max(float::abs(hl - top[0]));
        md = md.max(float::abs(hl - bot[0]));
    }
    (mc, md)
}

/// Computes the maximum cardinal (`E`, `S`) and diagonal (`SE`, `SW`) absolute
/// height differences between two adjacent rows `top` and `bot` of equal length.
///
/// Covers columns `1..(len - 1)` in [`F64x2`] pairs and edges `0` / `len - 1`
/// according to `x_mode`.
#[inline]
pub fn max_d8_row_pair(top: &[f64], bot: &[f64], x_mode: EdgeMode) -> (f64, f64) {
    if !super::HAS_HW_SIMD {
        return max_d8_row_pair_scalar(top, bot, x_mode);
    }
    let nx = top.len().min(bot.len());
    if nx < 2 {
        if nx == 1 {
            return (float::abs(top[0] - bot[0]), 0.0);
        }
        return (0.0, 0.0);
    }

    let inner = nx - 2;
    let simd_len = inner & !1;
    let mut mc_v = F64x2::splat(0.0);
    let mut md_v = F64x2::splat(0.0);

    if simd_len > 0 {
        let top_c = &top[1..1 + simd_len];
        let top_r = &top[2..2 + simd_len];
        let bot_l = &bot[0..simd_len];
        let bot_c = &bot[1..1 + simd_len];
        let bot_r = &bot[2..2 + simd_len];

        let mut i = 0;
        while i + 2 <= simd_len {
            let hi = F64x2::from_array([top_c[i], top_c[i + 1]]);
            let d_e = (hi - F64x2::from_array([top_r[i], top_r[i + 1]])).abs();
            let d_s = (hi - F64x2::from_array([bot_c[i], bot_c[i + 1]])).abs();
            let d_se = (hi - F64x2::from_array([bot_r[i], bot_r[i + 1]])).abs();
            let d_sw = (hi - F64x2::from_array([bot_l[i], bot_l[i + 1]])).abs();
            mc_v = mc_v.max(d_e.max(d_s));
            md_v = md_v.max(d_se.max(d_sw));
            i += 2;
        }
    }

    let [mc0, mc1] = mc_v.to_array();
    let [md0, md1] = md_v.to_array();
    let mut mc = if mc0 > mc1 { mc0 } else { mc1 };
    let mut md = if md0 > md1 { md0 } else { md1 };

    if simd_len < inner {
        let x = 1 + simd_len;
        let hi = top[x];
        mc = mc.max(float::abs(hi - top[x + 1]).max(float::abs(hi - bot[x])));
        md = md.max(float::abs(hi - bot[x + 1]).max(float::abs(hi - bot[x - 1])));
    }

    max_d8_edges(top, bot, nx, x_mode, mc, md)
}

/// Scalar reference twin of [`max_d8_row_pair`].
pub fn max_d8_row_pair_scalar(top: &[f64], bot: &[f64], x_mode: EdgeMode) -> (f64, f64) {
    let nx = top.len().min(bot.len());
    if nx < 2 {
        if nx == 1 {
            return (float::abs(top[0] - bot[0]), 0.0);
        }
        return (0.0, 0.0);
    }

    let mut mc = 0.0_f64;
    let mut md = 0.0_f64;
    for x in 1..(nx - 1) {
        let hi = top[x];
        let d_e = float::abs(hi - top[x + 1]);
        let d_s = float::abs(hi - bot[x]);
        let d_se = float::abs(hi - bot[x + 1]);
        let d_sw = float::abs(hi - bot[x - 1]);
        mc = mc.max(d_e.max(d_s));
        md = md.max(d_se.max(d_sw));
    }

    max_d8_edges(top, bot, nx, x_mode, mc, md)
}

/// Two-lane deterministic cosine bit-identical to calling [`float::cos`] on
/// each lane independently.
#[allow(clippy::excessive_precision)]
#[inline]
pub fn cos_x2(x: F64x2) -> F64x2 {
    const PIO2_1: f64 = 1.570_796_326_734_125_614_17e0;
    const PIO2_2: f64 = 6.077_100_506_303_965_976_60e-11;
    const PIO2_3: f64 = 2.022_266_248_711_166_455_80e-21;

    const S1: f64 = -1.666_666_666_666_663_243_48e-1;
    const S2: f64 = 8.333_333_333_322_489_461_24e-3;
    const S3: f64 = -1.984_126_982_985_794_931_34e-4;
    const S4: f64 = 2.755_731_370_707_006_767_89e-6;
    const S5: f64 = -2.505_076_025_340_686_341_95e-8;
    const S6: f64 = 1.589_690_995_211_550_102_21e-10;

    const C1: f64 = 4.166_666_666_666_660_190_37e-2;
    const C2: f64 = -1.388_888_888_887_410_957_49e-3;
    const C3: f64 = 2.480_158_728_947_672_941_78e-5;
    const C4: f64 = -2.755_731_435_139_066_330_35e-7;
    const C5: f64 = 2.087_572_321_298_174_827_90e-9;
    const C6: f64 = -1.135_964_755_778_819_482_65e-11;

    let [x0, x1] = x.to_array();
    if !x0.is_finite() || !x1.is_finite() {
        return F64x2::new(float::cos(x0), float::cos(x1));
    }

    let inv_pio2 = 2.0 / PI;
    let q0_f = float::round(x0 * inv_pio2);
    let q1_f = float::round(x1 * inv_pio2);
    let q = F64x2::new(q0_f, q1_f);

    let r = ((x - q * F64x2::splat(PIO2_1)) - q * F64x2::splat(PIO2_2)) - q * F64x2::splat(PIO2_3);
    let z = r * r;

    let sin_poly = F64x2::splat(S1)
        + z * (F64x2::splat(S2)
            + z * (F64x2::splat(S3)
                + z * (F64x2::splat(S4) + z * (F64x2::splat(S5) + z * F64x2::splat(S6)))));
    let s = r + r * z * sin_poly;

    let cos_poly = F64x2::splat(C1)
        + z * (F64x2::splat(C2)
            + z * (F64x2::splat(C3)
                + z * (F64x2::splat(C4) + z * (F64x2::splat(C5) + z * F64x2::splat(C6)))));
    let c = F64x2::splat(1.0) - F64x2::splat(0.5) * z + z * z * cos_poly;

    let [s0, s1] = s.to_array();
    let [c0, c1] = c.to_array();
    let pick = |q_i: i64, si: f64, ci: f64| match q_i & 3 {
        0 => ci,
        1 => -si,
        2 => -ci,
        _ => si,
    };
    F64x2::new(pick(q0_f as i64, s0, c0), pick(q1_f as i64, s1, c1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `max_d8_row_pair` agrees bit-for-bit with `max_d8_row_pair_scalar`
    /// for empty, length-1, even, and odd rows under both Clamp and Periodic modes.
    #[test]
    fn max_d8_row_pair_matches_scalar_bit_for_bit() {
        for mode in [EdgeMode::Clamp, EdgeMode::Periodic] {
            for len in [0usize, 1, 2, 3, 4, 5, 11, 16] {
                let top: alloc::vec::Vec<f64> = (0..len)
                    .map(|i| ((i * 29 + 5) % 41) as f64 * 0.25)
                    .collect();
                let bot: alloc::vec::Vec<f64> = (0..len)
                    .map(|i| ((i * 19 + 13) % 37) as f64 * 0.31)
                    .collect();
                let (mc_s, md_s) = max_d8_row_pair(&top, &bot, mode);
                let (mc_r, md_r) = max_d8_row_pair_scalar(&top, &bot, mode);
                assert_eq!(mc_s.to_bits(), mc_r.to_bits());
                assert_eq!(md_s.to_bits(), md_r.to_bits());
            }
        }
    }

    /// Verifies `cos_x2` matches `float::cos` bit-for-bit across all four
    /// quadrants, large positive/negative angles, zero, and non-finite inputs.
    #[test]
    fn cos_x2_matches_scalar_float_cos_bit_for_bit() {
        use core::f64::consts::{FRAC_PI_2, PI, TAU};
        let angles = [
            -100.5, -10.3, -PI, -1.57, -0.25, -0.0, 0.0, 0.37, FRAC_PI_2, PI, 4.71239, TAU, 42.125,
            1234.567,
        ];
        for pair in angles.chunks(2) {
            let [c0, c1] = cos_x2(F64x2::new(pair[0], pair[1])).to_array();
            assert_eq!(c0.to_bits(), float::cos(pair[0]).to_bits());
            assert_eq!(c1.to_bits(), float::cos(pair[1]).to_bits());
        }
        let non_finite = cos_x2(F64x2::new(f64::NAN, f64::INFINITY)).to_array();
        assert!(non_finite[0].is_nan());
        assert!(non_finite[1].is_nan());
    }
}
