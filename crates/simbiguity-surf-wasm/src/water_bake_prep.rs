//! Per-frame stencil classification, noise-lattice window preparation, and
//! two-texel row-shading helpers composed by `bake_water_textures_cached`.

use simbiguity_math::simd::F64x2;
use simbiguity_surf::SurfZone;

use crate::noise::{lin_u8, SrgbLut};
use crate::presets::{DOMAIN_X_M, DOMAIN_Z_M};
use crate::tex_cache::{
    AxisLut, SurfTexCache, LAT_CAP_1, LAT_CAP_2, LAT_FINE, LAT_LACE_1, LAT_LACE_2,
};
use crate::water_kernels::{
    bilerp_x2, eval_foam_and_dye_pair, water_depth_color_x2, CapillaryPair, FoamDyePair,
    FoamDyeRow, CALM_MR_PAIR, FAST_CALM_MASK, FLAG_DEEP, FLAG_DRY, FLAG_HAS_BRK, FLAG_NO_DYE,
    FLAG_NO_FOAM, FLAG_NO_SWASH, TURQ,
};

/// Classifies each 2×2 bilinear simulation stencil into fast-path flags
/// (`FLAG_DRY`, `FLAG_DEEP`, `FLAG_NO_FOAM`, `FLAG_NO_DYE`, `FLAG_NO_SWASH`)
/// and tracks velocity bounds for the cached foam noise lattices.
#[inline(never)]
pub(crate) fn classify_cells_and_vel_bounds(
    sim: &SurfZone,
    has_dye: bool,
    cache: &mut SurfTexCache,
) -> (f64, f64, f64, f64) {
    let w = sim.params().width;
    let h = sim.params().height;
    let bed = sim.bed();
    let eta = sim.surface_elevation();
    let foam = sim.foam();
    let dye = sim.dye();
    let vel_x = sim.vel_x();
    let vel_z = sim.vel_z();

    let mut min_ux = 0.0_f64;
    let mut max_ux = 0.0_f64;
    let mut min_uz = 0.0_f64;
    let mut max_uz = 0.0_f64;

    for iz in 0..h {
        let r0 = iz * w;
        let r1 = ((iz + 1) % h) * w;
        for ix in 0..w {
            let c00 = r0 + ix;
            let ix1 = (ix + 1).min(w - 1);
            let c01 = r0 + ix1;
            let c10 = r1 + ix;
            let c11 = r1 + ix1;

            let ux = vel_x[c00];
            let uz = vel_z[c00];
            if ux < min_ux {
                min_ux = ux;
            }
            if ux > max_ux {
                max_ux = ux;
            }
            if uz < min_uz {
                min_uz = uz;
            }
            if uz > max_uz {
                max_uz = uz;
            }

            let d00 = eta[c00] - bed[c00];
            let d01 = eta[c01] - bed[c01];
            let d10 = eta[c10] - bed[c10];
            let d11 = eta[c11] - bed[c11];
            let d_min = d00.min(d01).min(d10).min(d11);
            let d_max = d00.max(d01).max(d10).max(d11);

            let has_brk = cache.cell_flags[c00] & FLAG_HAS_BRK;
            let mut flags = has_brk;
            if d_max <= -0.001 {
                flags |= FLAG_DRY | FLAG_NO_SWASH;
            } else if d_min >= 4.76 {
                flags |= FLAG_DEEP | FLAG_NO_SWASH;
            } else if d_max <= 0.005 || d_min >= 0.225 {
                flags |= FLAG_NO_SWASH;
            }

            if has_brk == 0
                && foam[c00] <= 0.0
                && foam[c01] <= 0.0
                && foam[c10] <= 0.0
                && foam[c11] <= 0.0
            {
                flags |= FLAG_NO_FOAM;
            }

            if !has_dye
                || (dye[c00] <= 0.012
                    && dye[c01] <= 0.012
                    && dye[c10] <= 0.012
                    && dye[c11] <= 0.012)
            {
                flags |= FLAG_NO_DYE;
            }

            cache.cell_flags[c00] = flags;
        }
    }

    (min_ux, max_ux, min_uz, max_uz)
}

/// Ensures the cached 2D noise lattices cover the current frame's rotated
/// capillary and velocity-drifted foam coordinate windows without allocating.
#[inline(never)]
pub(crate) fn prepare_noise_lattices(
    time: f64,
    time_drift: f64,
    vel_bounds: (f64, f64, f64, f64),
    cache: &mut SurfTexCache,
) -> (bool, bool) {
    let time_x = time * 0.65;
    let time_z = time * 0.35;
    let max_wx = DOMAIN_X_M + 0.45;
    let max_wz = DOMAIN_Z_M + 0.45;
    let min_rx = -time_x;
    let max_rx = max_wx * 0.866 + max_wz * 0.500 - time_x;
    let min_rz = -max_wx * 0.500 + time_z;
    let max_rz = max_wz * 0.866 + time_z;

    let cap1_ok = cache.lattices[LAT_CAP_1].ensure_covers(
        (min_rx * 0.55).floor() as i32 - 1,
        (max_rx * 0.55).floor() as i32 + 1,
        (min_rz * 0.55).floor() as i32 - 1,
        (max_rz * 0.55).floor() as i32 + 1,
        true,
        true,
    );
    let cap2_ok = cache.lattices[LAT_CAP_2].ensure_covers(
        (min_rx * 1.25 + 11.4).floor() as i32 - 1,
        (max_rx * 1.25 + 11.4).floor() as i32 + 1,
        (min_rz * 1.25 - 6.7).floor() as i32 - 1,
        (max_rz * 1.25 - 6.7).floor() as i32 + 1,
        true,
        true,
    );

    let (min_ux, max_ux, min_uz, max_uz) = vel_bounds;
    let min_dx = -max_ux * 0.40 - time_drift;
    let max_dx = DOMAIN_X_M - min_ux * 0.40 - time_drift;
    let min_dz = -max_uz * 0.40;
    let max_dz = DOMAIN_Z_M - min_uz * 0.40;

    let lace1_ok = cache.lattices[LAT_LACE_1].ensure_covers(
        (min_dx * 0.48).floor() as i32 - 1,
        (max_dx * 0.48).floor() as i32 + 1,
        (min_dz * 0.48).floor() as i32 - 1,
        (max_dz * 0.48).floor() as i32 + 1,
        true,
        false,
    );
    let lace2_ok = cache.lattices[LAT_LACE_2].ensure_covers(
        (min_dx * 0.48 * 2.13 + 17.3).floor() as i32 - 1,
        (max_dx * 0.48 * 2.13 + 17.3).floor() as i32 + 1,
        (min_dz * 0.48 * 2.17 - 9.1).floor() as i32 - 1,
        (max_dz * 0.48 * 2.17 - 9.1).floor() as i32 + 1,
        true,
        false,
    );
    let fine_ok = cache.lattices[LAT_FINE].ensure_covers(
        (min_dx * 1.55).floor() as i32 - 1,
        (max_dx * 1.55).floor() as i32 + 1,
        (min_dz * 1.55).floor() as i32 - 1,
        (max_dz * 1.55).floor() as i32 + 1,
        true,
        false,
    );

    (cap1_ok && cap2_ok, lace1_ok && lace2_ok && fine_ok)
}

/// Immutable per-frame context borrowed by row-pair water-shading helpers.
pub(crate) struct WaterBakeCtx<'a> {
    pub(crate) eta: &'a [f64],
    pub(crate) foam: &'a [f64],
    pub(crate) dye: &'a [f64],
    pub(crate) vel_x: &'a [f64],
    pub(crate) vel_z: &'a [f64],
    pub(crate) cache: &'a SurfTexCache,
    pub(crate) lut: &'a SrgbLut,
    pub(crate) exp_lut: &'a [f64; 64],
    pub(crate) foam_ok: bool,
    pub(crate) time_drift: f64,
    pub(crate) time_x_v: F64x2,
    pub(crate) time_z_v: F64x2,
}

/// Row-level coordinates and grid row offsets shared across one scanline.
#[derive(Clone, Copy)]
pub(crate) struct WaterRow<'a> {
    pub(crate) r0: usize,
    pub(crate) r1: usize,
    pub(crate) g_row: usize,
    pub(crate) row_off: usize,
    pub(crate) foam_row: FoamDyeRow<'a>,
    pub(crate) za_v: F64x2,
    pub(crate) zb_v: F64x2,
    pub(crate) zea_v: F64x2,
    pub(crate) zeb_v: F64x2,
    pub(crate) ctx: &'a WaterBakeCtx<'a>,
}

/// Builds the [`CapillaryPair`] inputs for two adjacent texels `(x0, x1)` on `row`.
#[inline(always)]
pub(crate) fn capillary_pair_for<'a>(
    row: &WaterRow<'a>,
    x0: AxisLut,
    x1: AxisLut,
) -> CapillaryPair<'a> {
    CapillaryPair {
        lat1: &row.ctx.cache.lattices[LAT_CAP_1],
        lat2: &row.ctx.cache.lattices[LAT_CAP_2],
        xa: F64x2::new(x0.cap_a, x1.cap_a),
        xb: F64x2::new(x0.cap_b, x1.cap_b),
        xea: F64x2::new(x0.cap_ea, x1.cap_ea),
        xeb: F64x2::new(x0.cap_eb, x1.cap_eb),
        za: row.za_v,
        zb: row.zb_v,
        zea: row.zea_v,
        zeb: row.zeb_v,
        time_x: row.ctx.time_x_v,
        time_z: row.ctx.time_z_v,
    }
}

/// Writes two pre-encoded calm (dry or deep) albedo pixels and calm roughness.
#[inline(always)]
pub(crate) fn write_fast_albedo_pair(
    albedo_px: &mut [u8],
    mr_px: &mut [u8],
    off: usize,
    rgba0: [u8; 4],
    rgba1: [u8; 4],
) {
    albedo_px[off..off + 4].copy_from_slice(&rgba0);
    albedo_px[off + 4..off + 8].copy_from_slice(&rgba1);
    mr_px[off..off + 8].copy_from_slice(&CALM_MR_PAIR);
}

/// Shades a pair of wet texels (shoaling Beer–Lambert depth, turquoise
/// subsurface glow, optional foam/dye, and roughness), returning
/// `(total_foam, lace, fine, calm)` for the shared capillary normal pass.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn shade_wet_texel_pair(
    row: &WaterRow<'_>,
    albedo_px: &mut [u8],
    mr_px: &mut [u8],
    x0: AxisLut,
    x1: AxisLut,
    tidx0: usize,
    f0: u8,
    f1: u8,
) -> (F64x2, F64x2, F64x2, bool) {
    let ctx = row.ctx;
    let cache = ctx.cache;
    let tidx1 = tidx0 + 1;
    let off = tidx0 * 4;
    let g0 = row.g_row + x0.grid;
    let g1 = row.g_row + x1.grid;

    let zero_v = F64x2::splat(0.0);
    let eta_v = bilerp_x2(ctx.eta, row.r0, row.r1, x0, x1, row.foam_row.tz_v);
    let depth_v = (eta_v - F64x2::new(cache.bed_texel[tidx0], cache.bed_texel[tidx1])).max(zero_v);
    let base_v = water_depth_color_x2(depth_v, ctx.exp_lut);
    let fg_scale =
        F64x2::splat(0.86) * F64x2::new(cache.cell_face_glow[g0], cache.cell_face_glow[g1]);
    let fg_inv = F64x2::splat(1.0) - fg_scale;
    let col_v = [
        base_v[0] * fg_inv + F64x2::splat(TURQ[0]) * fg_scale,
        base_v[1] * fg_inv + F64x2::splat(TURQ[1]) * fg_scale,
        base_v[2] * fg_inv + F64x2::splat(TURQ[2]) * fg_scale,
    ];

    let (out_v, tf_v, lace_v, fine_v) = if (f0 & f1) & FAST_CALM_MASK == FAST_CALM_MASK {
        (col_v, zero_v, F64x2::splat(0.5), F64x2::splat(0.5))
    } else {
        let pair = FoamDyePair {
            x0,
            x1,
            depth: depth_v,
            brk0: cache.brk_texel[tidx0],
            brk1: cache.brk_texel[tidx1],
            crest0: cache.cell_crest[g0],
            crest1: cache.cell_crest[g1],
            f0,
            f1,
        };
        eval_foam_and_dye_pair(col_v, pair, row.foam_row)
    };
    let [r0_c, r1_c] = out_v[0].to_array();
    let [g0_c, g1_c] = out_v[1].to_array();
    let [b0_c, b1_c] = out_v[2].to_array();
    let [tf0, tf1] = tf_v.to_array();

    let lut = ctx.lut;
    let apx = &mut albedo_px[off..off + 8];
    apx[0] = lut.encode(r0_c);
    apx[1] = lut.encode(g0_c);
    apx[2] = lut.encode(b0_c);
    apx[3] = 255;
    apx[4] = lut.encode(r1_c);
    apx[5] = lut.encode(g1_c);
    apx[6] = lut.encode(b1_c);
    apx[7] = 255;

    let calm = tf0 == 0.0 && tf1 == 0.0;
    let mpx = &mut mr_px[off..off + 8];
    if calm {
        mpx.copy_from_slice(&CALM_MR_PAIR);
    } else {
        mpx[0] = 0;
        mpx[1] = lin_u8(0.065 + 0.79 * tf0);
        mpx[2] = 0;
        mpx[3] = 255;
        mpx[4] = 0;
        mpx[5] = lin_u8(0.065 + 0.79 * tf1);
        mpx[6] = 0;
        mpx[7] = 255;
    }

    (tf_v, lace_v, fine_v, calm)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_surf, PresetKind};
    use simbiguity_core::Simulation;

    /// Verifies `classify_cells_and_vel_bounds` marks dry beach cells, calm
    /// cells, and deep offshore cells (on a deep/steep bathymetry) while
    /// tracking finite velocity bounds.
    #[test]
    fn classify_cells_identifies_dry_deep_and_vel_bounds() {
        let (mut sim, _) = build_preset_surf(PresetKind::Rip).expect("rip preset");
        let mut cache = SurfTexCache::new(&sim);
        let has_dye = sim.dye().iter().any(|&d| d > 0.012);
        let (min_ux, max_ux, min_uz, max_uz) =
            classify_cells_and_vel_bounds(&sim, has_dye, &mut cache);
        assert!(min_ux <= max_ux && min_uz <= max_uz);
        assert!(cache.cell_flags.iter().any(|&f| f & FLAG_DRY != 0));
        assert!(cache.cell_flags.iter().any(|&f| f & FLAG_NO_FOAM != 0));
        assert!(cache.cell_flags.iter().any(|&f| f & FLAG_NO_SWASH != 0));

        // On a steeper beach whose offshore depth exceeds 4.76 m, FLAG_DEEP fires.
        let steep_bed = crate::presets::build_bathymetry(PresetKind::Plunging, 0.11);
        sim.set_bathymetry(0.11, steep_bed).expect("steep bed");
        cache.refresh_static_fields(&sim, true);
        let _ = classify_cells_and_vel_bounds(&sim, false, &mut cache);
        assert!(cache.cell_flags.iter().any(|&f| f & FLAG_DEEP != 0));
    }

    /// Verifies `prepare_noise_lattices` covers both capillary and foam domains
    /// on normal coastal velocities and returns false cleanly if velocities blow up.
    #[test]
    fn prepare_noise_lattices_covers_normal_range_and_handles_overflow() {
        let (sim, _) = build_preset_surf(PresetKind::Rip).expect("rip preset");
        let mut cache = SurfTexCache::new(&sim);
        let time = sim.state().time;
        let (cap_ok, foam_ok) =
            prepare_noise_lattices(time, time * 0.50, (-3.0, 3.0, -3.0, 3.0), &mut cache);
        assert!(cap_ok && foam_ok);

        // Extreme synthetic velocity span exceeds fixed foam lattice capacity without panicking
        let (cap_ok2, foam_ok2) = prepare_noise_lattices(
            time,
            time * 0.50,
            (-500.0, 500.0, -500.0, 500.0),
            &mut cache,
        );
        assert!(cap_ok2);
        assert!(!foam_ok2);
    }

    /// Verifies `write_fast_albedo_pair` writes pre-encoded dry/deep RGBA pairs
    /// and calm roughness directly into the target slice.
    #[test]
    fn write_fast_albedo_pair_writes_expected_rgba_and_calm_mr() {
        let mut albedo = [0u8; 16];
        let mut mr = [0u8; 16];
        write_fast_albedo_pair(
            &mut albedo,
            &mut mr,
            8,
            [10, 20, 30, 255],
            [40, 50, 60, 255],
        );
        assert_eq!(&albedo[8..16], &[10, 20, 30, 255, 40, 50, 60, 255]);
        assert_eq!(&mr[8..16], &CALM_MR_PAIR);
        assert_eq!(&albedo[0..8], &[0u8; 8]);
    }
}
