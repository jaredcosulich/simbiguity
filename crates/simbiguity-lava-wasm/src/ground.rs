//! Layered volcanic terrain heightfield adapter mapping `LavaFlow` bed and
//! lava thickness into `simbiguity_render::Clipmap` ground layers.

#[cfg(not(target_arch = "wasm32"))]
use core::f64::consts::PI;

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_core::Simulation;
use simbiguity_lava::LavaFlow;
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::float::{abs, copysign};
use simbiguity_math::float::{clamp_f64, sqrt};
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::F64x2;
use simbiguity_math::Vec3;
use simbiguity_render::{eval_ground_layers, GroundFieldSample, GroundLayerWeights, Heightfield};

use crate::presets::{CELL_SIZE_M, GRID_N, HORIZ_SCALE, VERT_SCALE};

#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::excessive_precision)]
const PIO2_1: f64 = 1.570_796_326_734_125_614_17e0;
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::excessive_precision)]
const PIO2_2: f64 = 6.077_100_506_303_965_976_60e-11;
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::excessive_precision)]
const PIO2_3: f64 = 2.022_266_248_711_166_455_80e-21;
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::excessive_precision)]
const HALF_MINUS_ULP: f64 = 0.499_999_999_999_999_94;

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn round_small(x: f64) -> f64 {
    ((x + copysign(HALF_MINUS_ULP, x)) as i64) as f64
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
#[allow(clippy::excessive_precision)]
fn sin_cos_poly_x2(xv: F64x2, qv: F64x2) -> (F64x2, F64x2) {
    let r =
        ((xv - qv * F64x2::splat(PIO2_1)) - qv * F64x2::splat(PIO2_2)) - qv * F64x2::splat(PIO2_3);
    let z = r * r;
    let s = r + r
        * z
        * (F64x2::splat(-1.666_666_666_666_663_243_48e-1)
            + z * (F64x2::splat(8.333_333_333_322_489_461_24e-3)
                + z * (F64x2::splat(-1.984_126_982_985_794_931_34e-4)
                    + z * (F64x2::splat(2.755_731_370_707_006_767_89e-6)
                        + z * (F64x2::splat(-2.505_076_025_340_686_341_95e-8)
                            + z * F64x2::splat(1.589_690_995_211_550_102_21e-10))))));
    let c = F64x2::splat(1.0) - F64x2::splat(0.5) * z
        + z * z
            * (F64x2::splat(4.166_666_666_666_660_190_37e-2)
                + z * (F64x2::splat(-1.388_888_888_887_410_957_49e-3)
                    + z * (F64x2::splat(2.480_158_728_947_672_941_78e-5)
                        + z * (F64x2::splat(-2.755_731_435_139_066_330_35e-7)
                            + z * (F64x2::splat(2.087_572_321_298_174_827_90e-9)
                                + z * F64x2::splat(-1.135_964_755_778_819_482_65e-11))))));
    (s, c)
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn pick_sin_cos(s: F64x2, c: F64x2, q0: f64, q1: f64) -> (f64, f64) {
    let [s0, s1] = s.to_array();
    let [c0, c1] = c.to_array();
    let sin_a = match (q0 as i64) & 3 {
        0 => s0,
        1 => c0,
        2 => -s0,
        _ => -c0,
    };
    let cos_b = match (q1 as i64) & 3 {
        0 => c1,
        1 => -s1,
        2 => -c1,
        _ => s1,
    };
    (sin_a, cos_b)
}

/// Evaluates `(sin(a), cos(b))` in one 2-lane SIMD polynomial pass matching
/// `simbiguity_math::float::{sin, cos}` bit for bit.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn sin_and_cos_pair(a: f64, b: f64) -> (f64, f64) {
    #[cfg(target_arch = "wasm32")]
    {
        return (
            simbiguity_math::float::sin(a),
            simbiguity_math::float::cos(b),
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let inv_pio2 = 2.0 / PI;
        let q0 = round_small(a * inv_pio2);
        let q1 = round_small(b * inv_pio2);
        let (s, c) = sin_cos_poly_x2(F64x2::new(a, b), F64x2::new(q0, q1));
        pick_sin_cos(s, c, q0, q1)
    }
}

/// Evaluates four `(sin(a_i), cos(b_i))` pairs simultaneously, overlapping
/// four `F64x2` polynomial evaluations bit-identically to scalar `sin`/`cos`.
#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn sin_and_cos_4pairs(pairs: [(f64, f64); 4]) -> [(f64, f64); 4] {
    let inv_pio2 = 2.0 / PI;
    let q0a = round_small(pairs[0].0 * inv_pio2);
    let q0b = round_small(pairs[0].1 * inv_pio2);
    let q1a = round_small(pairs[1].0 * inv_pio2);
    let q1b = round_small(pairs[1].1 * inv_pio2);
    let q2a = round_small(pairs[2].0 * inv_pio2);
    let q2b = round_small(pairs[2].1 * inv_pio2);
    let q3a = round_small(pairs[3].0 * inv_pio2);
    let q3b = round_small(pairs[3].1 * inv_pio2);
    let (s0, c0) = sin_cos_poly_x2(F64x2::new(pairs[0].0, pairs[0].1), F64x2::new(q0a, q0b));
    let (s1, c1) = sin_cos_poly_x2(F64x2::new(pairs[1].0, pairs[1].1), F64x2::new(q1a, q1b));
    let (s2, c2) = sin_cos_poly_x2(F64x2::new(pairs[2].0, pairs[2].1), F64x2::new(q2a, q2b));
    let (s3, c3) = sin_cos_poly_x2(F64x2::new(pairs[3].0, pairs[3].1), F64x2::new(q3a, q3b));
    [
        pick_sin_cos(s0, c0, q0a, q0b),
        pick_sin_cos(s1, c1, q1a, q1b),
        pick_sin_cos(s2, c2, q2a, q2b),
        pick_sin_cos(s3, c3, q3a, q3b),
    ]
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn sample_bed_clamped(bed: &[f64], cx: f64, cz: f64, domain: f64) -> f64 {
    let max_idx = (GRID_N - 1) as f64;
    if (cx == 0.0 || cx == domain) && (cz == 0.0 || cz == domain) {
        let x0 = if cx == 0.0 { 0 } else { GRID_N - 1 };
        let z0 = if cz == 0.0 { 0 } else { GRID_N - 1 };
        return bed[z0 * GRID_N + x0];
    }
    let gx = clamp_f64(cx / CELL_SIZE_M - 0.5, 0.0, max_idx);
    let gz = clamp_f64(cz / CELL_SIZE_M - 0.5, 0.0, max_idx);
    let x0 = gx as usize;
    let z0 = gz as usize;
    let x1 = (x0 + 1).min(GRID_N - 1);
    let z1 = (z0 + 1).min(GRID_N - 1);
    let fx = gx - x0 as f64;
    let fz = gz - z0 as f64;
    let i00 = z0 * GRID_N + x0;
    let i10 = z0 * GRID_N + x1;
    let i01 = z1 * GRID_N + x0;
    let i11 = z1 * GRID_N + x1;
    bilerp(bed, i00, i10, i01, i11, fx, fz)
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(always)]
fn bilerp(field: &[f64], i00: usize, i10: usize, i01: usize, i11: usize, fx: f64, fz: f64) -> f64 {
    let v00 = field[i00];
    let v10 = field[i10];
    let v01 = field[i01];
    let v11 = field[i11];
    let top = v00 + (v10 - v00) * fx;
    let bot = v01 + (v11 - v01) * fx;
    top + (bot - top) * fz
}

/// `Heightfield` adapter combining the primary (and optional comparison)
/// lava flow thickness with a smooth volcanic flank continuation beyond the
/// 264 m simulation window.
pub(crate) struct LavaGroundHeightfield<'a> {
    pub(crate) primary: &'a LavaFlow,
    pub(crate) secondary: Option<&'a LavaFlow>,
}

impl LavaGroundHeightfield<'_> {
    #[cfg_attr(not(target_arch = "wasm32"), inline)]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn sample_sim(&self, rx: f64, rz: f64) -> (f64, f64, bool) {
        let domain = (GRID_N as f64) * CELL_SIZE_M;
        let half = 0.5 * domain;
        let wx = rx / HORIZ_SCALE + half;
        let wz = rz / HORIZ_SCALE + half;
        let inside = (0.0..=domain).contains(&wx) && (0.0..=domain).contains(&wz);
        let cx = clamp_f64(wx, 0.0, domain);
        let cz = clamp_f64(wz, 0.0, domain);

        #[cfg(target_arch = "wasm32")]
        let bed = self.primary.bed_at(cx, cz);
        #[cfg(target_arch = "wasm32")]
        if inside {
            let h1 = self.primary.thickness_at(cx, cz);
            let h = if let Some(sec) = self.secondary {
                h1.max(sec.thickness_at(cx, cz))
            } else {
                h1
            };
            return ((bed + h * 1.65) * VERT_SCALE, h, true);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let bed = {
            let ps = self.primary.state();
            let max_idx = (GRID_N - 1) as f64;
            let gx = clamp_f64(cx / CELL_SIZE_M - 0.5, 0.0, max_idx);
            let gz = clamp_f64(cz / CELL_SIZE_M - 0.5, 0.0, max_idx);
            let x0 = gx as usize;
            let z0 = gz as usize;
            let x1 = (x0 + 1).min(GRID_N - 1);
            let z1 = (z0 + 1).min(GRID_N - 1);
            let fx = gx - x0 as f64;
            let fz = gz - z0 as f64;
            let i00 = z0 * GRID_N + x0;
            let i10 = z0 * GRID_N + x1;
            let i01 = z1 * GRID_N + x0;
            let i11 = z1 * GRID_N + x1;
            let bed = bilerp(ps.bed(), i00, i10, i01, i11, fx, fz);
            if inside {
                let h1 = bilerp(ps.thickness(), i00, i10, i01, i11, fx, fz);
                let h = if let Some(sec) = self.secondary {
                    h1.max(bilerp(sec.state().thickness(), i00, i10, i01, i11, fx, fz))
                } else {
                    h1
                };
                return ((bed + h * 1.65) * VERT_SCALE, h, true);
            }
            bed
        };
        // Smooth volcanic flank continuation beyond the 264 m simulation window.
        let ox = (wx - cx) * HORIZ_SCALE;
        let oz = (wz - cz) * HORIZ_SCALE;
        let dist2 = ox * ox + oz * oz;
        let atten = if dist2 >= 36.0 {
            1.0
        } else {
            clamp_f64(sqrt(dist2) / 6.0, 0.0, 1.0)
        };
        let flank_slope = -ox * 0.08;
        let (s_val, c_val) = sin_and_cos_pair(rx * 0.07 + rz * 0.05, rx * 0.13 - rz * 0.09);
        let ridges = (0.75 * s_val + 0.45 * c_val) * atten;
        let y = (bed * VERT_SCALE + flank_slope + ridges).clamp(-2.8, 12.0);
        (y, 0.0, false)
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[inline]
    fn outside_height_with_wx_wz(
        &self,
        wx: f64,
        wz: f64,
        bed_override: Option<f64>,
        s_val: f64,
        c_val: f64,
    ) -> f64 {
        let domain = (GRID_N as f64) * CELL_SIZE_M;
        let cx = clamp_f64(wx, 0.0, domain);
        let cz = clamp_f64(wz, 0.0, domain);
        let bed = bed_override
            .unwrap_or_else(|| sample_bed_clamped(self.primary.state().bed(), cx, cz, domain));
        let ox = (wx - cx) * HORIZ_SCALE;
        let oz = (wz - cz) * HORIZ_SCALE;
        let dist2 = ox * ox + oz * oz;
        let atten = if dist2 >= 36.0 {
            1.0
        } else {
            clamp_f64(sqrt(dist2) / 6.0, 0.0, 1.0)
        };
        let flank_slope = -ox * 0.08;
        let ridges = (0.75 * s_val + 0.45 * c_val) * atten;
        (bed * VERT_SCALE + flank_slope + ridges).clamp(-2.8, 12.0)
    }
}

impl Heightfield for LavaGroundHeightfield<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_sim(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        #[cfg(target_arch = "wasm32")]
        let (y, h, inside, h_xp, h_xm, h_zp, h_zm) = {
            let (y, h, inside) = self.sample_sim(x, z);
            (
                y,
                h,
                inside,
                self.height_at(x + s, z),
                self.height_at(x - s, z),
                self.height_at(x, z + s),
                self.height_at(x, z - s),
            )
        };
        #[cfg(not(target_arch = "wasm32"))]
        let (y, h, inside, h_xp, h_xm, h_zp, h_zm) = {
            let half_r = 0.5 * (GRID_N as f64) * CELL_SIZE_M * HORIZ_SCALE;
            let far_x = abs(x) - s > half_r + 1.0e-6;
            let far_z = abs(z) - s > half_r + 1.0e-6;
            if far_x || far_z {
                let domain = (GRID_N as f64) * CELL_SIZE_M;
                let half_v = F64x2::splat(0.5 * domain);
                let hs_v = F64x2::splat(HORIZ_SCALE);
                let [wx_c, wz_c] = (F64x2::new(x, z) / hs_v + half_v).to_array();
                let [wx_p, wx_m] = (F64x2::new(x + s, x - s) / hs_v + half_v).to_array();
                let [wz_p, wz_m] = (F64x2::new(z + s, z - s) / hs_v + half_v).to_array();
                let corner_bed = if far_x && far_z {
                    let x0 = if x < 0.0 { 0 } else { GRID_N - 1 };
                    let z0 = if z < 0.0 { 0 } else { GRID_N - 1 };
                    Some(self.primary.state().bed()[z0 * GRID_N + x0])
                } else {
                    None
                };
                let (sc_c0, sc_c1) = sin_and_cos_pair(x * 0.07 + z * 0.05, x * 0.13 - z * 0.09);
                let y_c = self.outside_height_with_wx_wz(wx_c, wz_c, corner_bed, sc_c0, sc_c1);
                let pts = [(x + s, z), (x - s, z), (x, z + s), (x, z - s)];
                let sc = sin_and_cos_4pairs([
                    (
                        pts[0].0 * 0.07 + pts[0].1 * 0.05,
                        pts[0].0 * 0.13 - pts[0].1 * 0.09,
                    ),
                    (
                        pts[1].0 * 0.07 + pts[1].1 * 0.05,
                        pts[1].0 * 0.13 - pts[1].1 * 0.09,
                    ),
                    (
                        pts[2].0 * 0.07 + pts[2].1 * 0.05,
                        pts[2].0 * 0.13 - pts[2].1 * 0.09,
                    ),
                    (
                        pts[3].0 * 0.07 + pts[3].1 * 0.05,
                        pts[3].0 * 0.13 - pts[3].1 * 0.09,
                    ),
                ]);
                (
                    y_c,
                    0.0,
                    false,
                    self.outside_height_with_wx_wz(wx_p, wz_c, corner_bed, sc[0].0, sc[0].1),
                    self.outside_height_with_wx_wz(wx_m, wz_c, corner_bed, sc[1].0, sc[1].1),
                    self.outside_height_with_wx_wz(wx_c, wz_p, corner_bed, sc[2].0, sc[2].1),
                    self.outside_height_with_wx_wz(wx_c, wz_m, corner_bed, sc[3].0, sc[3].1),
                )
            } else {
                let (y, h, inside) = self.sample_sim(x, z);
                (
                    y,
                    h,
                    inside,
                    self.height_at(x + s, z),
                    self.height_at(x - s, z),
                    self.height_at(x, z + s),
                    self.height_at(x, z - s),
                )
            }
        };
        let hx = (h_xp - h_xm) / (2.0 * s);
        let hz = (h_zp - h_zm) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let basalt_cover = if inside && h > 0.008 {
            0.98
        } else {
            (0.76 + 0.18 * slope).clamp(0.72, 0.94)
        };
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: (y as f32) * 35.0 + 90.0,
            slope,
            moisture: 0.12,
            lava_thickness_m: h as f32,
            basalt_cover,
            sediment: 0.45,
            ..GroundFieldSample::default()
        }))
    }
}

/// Reference pre-change `LavaGroundHeightfield` using scalar `sin`/`cos` and
/// separate `bed_at`/`thickness_at` queries, used by parity tests and legacy
/// boot cost baselines.
#[cfg(test)]
pub(crate) struct LavaGroundHeightfieldLegacy<'a> {
    pub(crate) primary: &'a LavaFlow,
    pub(crate) secondary: Option<&'a LavaFlow>,
}

#[cfg(test)]
impl LavaGroundHeightfieldLegacy<'_> {
    fn sample_sim(&self, rx: f64, rz: f64) -> (f64, f64, bool) {
        use simbiguity_math::float::{cos, sin};
        let domain = (GRID_N as f64) * CELL_SIZE_M;
        let half = 0.5 * domain;
        let wx = rx / HORIZ_SCALE + half;
        let wz = rz / HORIZ_SCALE + half;
        let inside = (0.0..=domain).contains(&wx) && (0.0..=domain).contains(&wz);
        let cx = clamp_f64(wx, 0.0, domain);
        let cz = clamp_f64(wz, 0.0, domain);
        let bed = self.primary.bed_at(cx, cz);
        if inside {
            let h1 = self.primary.thickness_at(cx, cz);
            let h = if let Some(sec) = self.secondary {
                h1.max(sec.thickness_at(cx, cz))
            } else {
                h1
            };
            return ((bed + h * 1.65) * VERT_SCALE, h, true);
        }
        let ox = (wx - cx) * HORIZ_SCALE;
        let oz = (wz - cz) * HORIZ_SCALE;
        let dist = sqrt(ox * ox + oz * oz);
        let flank_slope = -ox * 0.08;
        let ridges = (0.75 * sin(rx * 0.07 + rz * 0.05) + 0.45 * cos(rx * 0.13 - rz * 0.09))
            * clamp_f64(dist / 6.0, 0.0, 1.0);
        let y = (bed * VERT_SCALE + flank_slope + ridges).clamp(-2.8, 12.0);
        (y, 0.0, false)
    }
}

#[cfg(test)]
impl Heightfield for LavaGroundHeightfieldLegacy<'_> {
    fn height_at(&self, x: f64, z: f64) -> f64 {
        self.sample_sim(x, z).0
    }

    fn ground_layers_at(&self, x: f64, z: f64, spacing: f64) -> Option<GroundLayerWeights> {
        let s = spacing.max(0.05);
        let (y, h, inside) = self.sample_sim(x, z);
        let hx = (self.height_at(x + s, z) - self.height_at(x - s, z)) / (2.0 * s);
        let hz = (self.height_at(x, z + s) - self.height_at(x, z - s)) / (2.0 * s);
        let n = Vec3::new(-hx, 1.0, -hz).normalize().unwrap_or(Vec3::Y);
        let slope = sqrt((1.0 - n.y * n.y).max(0.0)) as f32;
        let basalt_cover = if inside && h > 0.008 {
            0.98
        } else {
            (0.76 + 0.18 * slope).clamp(0.72, 0.94)
        };
        Some(eval_ground_layers(&GroundFieldSample {
            elevation: (y as f32) * 35.0 + 90.0,
            slope,
            moisture: 0.12,
            lava_thickness_m: h as f32,
            basalt_cover,
            sediment: 0.45,
            ..GroundFieldSample::default()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_flows, SceneKind};
    use simbiguity_math::float::{cos, sin};

    /// Verifies `sin_and_cos_pair` matches `simbiguity_math::float::{sin, cos}`
    /// bit-for-bit across all four quadrants.
    #[test]
    fn sin_and_cos_pair_matches_scalar_bit_for_bit() {
        for i in -500..=500 {
            let a = (i as f64) * 0.073;
            let b = (i as f64) * -0.119 + 0.5;
            let (sa, cb) = sin_and_cos_pair(a, b);
            assert_eq!(sa.to_bits(), sin(a).to_bits(), "sin({a})");
            assert_eq!(cb.to_bits(), cos(b).to_bits(), "cos({b})");
        }
    }

    /// Verifies `LavaGroundHeightfield` returns finite heights and layered
    /// ground weights both inside the active flow window and on the surrounding
    /// volcanic flank continuation.
    #[test]
    fn lava_ground_heightfield_evaluates_inside_and_flank_continuation() {
        let (primary, secondary) =
            build_preset_flows(SceneKind::Compare).expect("compare preset flows");
        let hf = LavaGroundHeightfield {
            primary: &primary,
            secondary: secondary.as_ref(),
        };

        let h_in = hf.height_at(0.0, 0.0);
        let h_out = hf.height_at(40.0, -35.0);
        assert!(h_in.is_finite());
        assert!(h_out.is_finite() && (-2.8..=12.0).contains(&h_out));

        let gl_in = hf
            .ground_layers_at(0.0, 0.0, 0.48)
            .expect("ground layers inside");
        let gl_out = hf
            .ground_layers_at(40.0, -35.0, 1.92)
            .expect("ground layers outside");
        assert!(gl_in.splat.iter().all(|w| w.is_finite()));
        assert!(gl_out.splat.iter().all(|w| w.is_finite()));
    }

    /// Verifies optimized `LavaGroundHeightfield` matches
    /// `LavaGroundHeightfieldLegacy` bit-for-bit across interior, border,
    /// edge-strip, and far-corner clipmap samples.
    #[test]
    fn lava_ground_heightfield_matches_legacy_bit_for_bit() {
        let (primary, secondary) =
            build_preset_flows(SceneKind::Channel).expect("channel preset flows");
        let fast = LavaGroundHeightfield {
            primary: &primary,
            secondary: secondary.as_ref(),
        };
        let legacy = LavaGroundHeightfieldLegacy {
            primary: &primary,
            secondary: secondary.as_ref(),
        };
        for &(x, z, spacing) in &[
            (0.0, 0.0, 0.48),
            (-7.9, 7.9, 0.48),
            (8.0, 0.0, 0.96),
            (15.0, 2.0, 1.92),
            (-40.0, 35.0, 3.84),
            (95.0, -88.0, 7.68),
        ] {
            assert_eq!(
                fast.height_at(x, z).to_bits(),
                legacy.height_at(x, z).to_bits()
            );
            let fg = fast.ground_layers_at(x, z, spacing).expect("fast");
            let lg = legacy.ground_layers_at(x, z, spacing).expect("legacy");
            for (a, b) in fg.splat.iter().zip(lg.splat.iter()) {
                assert_eq!(a.to_bits(), b.to_bits(), "splat at ({x}, {z})");
            }
        }
    }
}
