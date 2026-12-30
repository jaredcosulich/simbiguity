//! Dynamic coastal ocean water PBR texture baking for `simbiguity-surf-wasm`:
//! Beer–Lambert depth absorption, backlit translucent turquoise subsurface
//! glow (`burley_profile`), lacy aerated whitewater foam, Rhodamine WT
//! rip-current dye, roughness map, and organic capillary-ripple normal map.

#[cfg(test)]
use std::vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::{cos, exp, sin};
use simbiguity_math::Vec3;
use simbiguity_render::subsurface::burley_profile;
use simbiguity_render::Scene;
use simbiguity_surf::{angular_frequency_from_period, SurfZone};

#[cfg(test)]
use crate::noise::{capillary_height, fbm2, linear_to_srgb_u8, value_noise};
use crate::noise::{lin_u8, srgb_lut, CellNoiseCache};
#[cfg(test)]
use crate::presets::{DOMAIN_X_M, DOMAIN_Z_M};
use crate::textures::{bilerp, three_tex_pixels_mut, SurfTexCache, SurfTextures, SURF_TEX_SIZE};

/// Pope & Fry (1997) pure seawater absorption coefficients `σ_a` (`m⁻¹`).
const WATER_SIGMA_A: [f64; 3] = [0.430_783, 0.072_571, 0.040_822];

const SAND_BED: [f64; 3] = [0.46, 0.42, 0.32];
const DEEP_SEA: [f64; 3] = [0.008, 0.062, 0.155];
const SHALLOW_TINT: [f64; 3] = [0.015, 0.25, 0.31];
const TURQ: [f64; 3] = [0.02, 0.76, 0.68];
const FOAM_COL: [f64; 3] = [0.93, 0.97, 1.0];
const DYE_COL: [f64; 3] = [1.0, 0.08, 0.44];

/// Precomputes per-grid-cell crest factor and backlit turquoise subsurface
/// glow once per simulation cell instead of once per 256×256 texel (16× fewer
/// trig and `burley_profile` evaluations).
pub(crate) fn precompute_cell_subsurface(sim: &SurfZone, sun_dir: Vec3, cache: &mut SurfTexCache) {
    let w_grid = sim.params().width;
    let h_grid = sim.params().height;
    let time = sim.state().time;
    let omega_t = angular_frequency_from_period(sim.params().wave_period) * time;
    let xi_term = 0.35 * (sim.state().iribarren / 1.3).clamp(0.0, 1.0);
    let burley_ref = burley_profile(0.22, 0.35).max(1e-6);
    let sun_backlight = ((-sun_dir.x).clamp(0.2, 1.0) * (1.30 - 0.50 * sun_dir.y.clamp(0.0, 1.0)))
        .clamp(0.45, 1.35);

    let phase = sim.phase();
    let curl = sim.curl_amount();
    let wh = sim.wave_height();
    for gidx in 0..(w_grid * h_grid) {
        let psi = phase[gidx] - omega_t;
        let crest = cos(psi).max(0.0);
        let front_face = sin(psi).max(0.0);
        let face_thinness = (0.14 + 0.52 * (1.0 - crest * 0.75)).clamp(0.12, 0.8);
        let sss_weight = (burley_profile(face_thinness, 0.35) / burley_ref).clamp(0.0, 1.8);
        let face_glow = ((0.44 * crest + 1.05 * front_face * (0.35 + 0.65 * crest))
            * (0.48 + 1.05 * curl[gidx] + xi_term)
            * (wh[gidx] / 1.25).clamp(0.25, 1.5)
            * sss_weight
            * sun_backlight)
            .clamp(0.0, 1.0);
        cache.cell_crest[gidx] = crest;
        cache.cell_face_glow[gidx] = face_glow;
    }
}

/// Evaluates Beer–Lambert depth-dependent coastal water color with fast paths
/// for clamped shallow (`<= 0.06 m`) and deep (`>= 4.75 m`) depths.
#[inline(always)]
pub(crate) fn water_depth_color(water_depth: f64, dry_col: [f64; 3]) -> [f64; 3] {
    if water_depth <= 0.06 {
        return dry_col;
    }
    if water_depth >= 4.75 {
        return DEEP_SEA;
    }
    let optical_d = (water_depth * 2.0).clamp(0.12, 16.0);
    let shallow_t = (1.0 - (water_depth - 0.35) / 4.4).clamp(0.0, 1.0);
    let mut c = [0.0_f64; 3];
    for ch in 0..3 {
        let trans = exp(-WATER_SIGMA_A[ch] * optical_d);
        let shoal = SAND_BED[ch] * trans * 0.65 + SHALLOW_TINT[ch] * (1.0 - trans);
        c[ch] = DEEP_SEA[ch] + (shoal - DEEP_SEA[ch]) * shallow_t;
    }
    c
}

/// Stack-resident lattice-cell caches carried along each scanline of
/// [`bake_water_textures_cached`] to avoid re-hashing unchanged noise cells.
pub(crate) struct WaterNoiseCaches {
    lace_o1: CellNoiseCache,
    lace_o2: CellNoiseCache,
    fine: CellNoiseCache,
    cap_c1: CellNoiseCache,
    cap_c2: CellNoiseCache,
    cap_x1: CellNoiseCache,
    cap_x2: CellNoiseCache,
    cap_z1: CellNoiseCache,
    cap_z2: CellNoiseCache,
}

impl WaterNoiseCaches {
    pub(crate) const fn new() -> Self {
        Self {
            lace_o1: CellNoiseCache::EMPTY,
            lace_o2: CellNoiseCache::EMPTY,
            fine: CellNoiseCache::EMPTY,
            cap_c1: CellNoiseCache::EMPTY,
            cap_c2: CellNoiseCache::EMPTY,
            cap_x1: CellNoiseCache::EMPTY,
            cap_x2: CellNoiseCache::EMPTY,
            cap_z1: CellNoiseCache::EMPTY,
            cap_z2: CellNoiseCache::EMPTY,
        }
    }

    #[inline(always)]
    fn capillary_pair(
        c1: &mut CellNoiseCache,
        c2: &mut CellNoiseCache,
        x: f64,
        z: f64,
        time: f64,
    ) -> f64 {
        let rx = x * 0.866 + z * 0.500 - time * 0.65;
        let rz = -x * 0.500 + z * 0.866 + time * 0.35;
        0.65 * c1.eval(rx * 0.55, rz * 0.55) + 0.35 * c2.eval(rx * 1.25 + 11.4, rz * 1.25 - 6.7)
    }
}

/// Blends backlit subsurface glow, lacy whitewater foam, and Rhodamine WT dye
/// into `base_col`, returning `(albedo_rgb, total_foam, lace, fine)`.
#[inline(always)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn water_foam_and_dye(
    base_col: [f64; 3],
    wx: f64,
    wz: f64,
    ux: f64,
    uz: f64,
    time_drift: f64,
    water_depth: f64,
    brk: f64,
    crest: f64,
    face_glow: f64,
    foam_sim: f64,
    dye: f64,
    noise: &mut WaterNoiseCaches,
) -> ([f64; 3], f64, f64, f64) {
    let mut col = base_col;
    let fg_scale = 0.86 * face_glow;
    let fg_inv = 1.0 - fg_scale;
    for ch in 0..3 {
        col[ch] = col[ch] * fg_inv + TURQ[ch] * fg_scale;
    }

    let in_swash = water_depth > 0.01 && water_depth < 0.22;
    let (total_foam, lace, fine) = if brk > 0.0 || foam_sim > 0.0 || in_swash {
        let drift_x = wx - ux * 0.40 - time_drift;
        let drift_z = wz - uz * 0.40;
        let lx = drift_x * 0.48;
        let lz = drift_z * 0.48;
        let lace = 0.65 * noise.lace_o1.eval(lx, lz)
            + 0.35 * noise.lace_o2.eval(lx * 2.13 + 17.3, lz * 2.17 - 9.1);
        let fine = noise.fine.eval(drift_x * 1.55, drift_z * 1.55);

        let crest_foam =
            (brk * (0.15 + 1.10 * crest * crest * crest) * (0.68 + 0.48 * fine)).clamp(0.0, 1.0);
        let swash_edge = if in_swash {
            ((1.0 - water_depth / 0.22) * (0.52 + 0.65 * lace)).clamp(0.0, 0.92)
        } else {
            0.0
        };
        let lace_mask = ((lace - 0.24) / 0.58).clamp(0.0, 1.0);
        let advected_foam =
            ((foam_sim * 0.95) * (0.38 + 0.72 * lace_mask) * (0.72 + 0.35 * fine)).clamp(0.0, 0.92);
        let total = crest_foam
            .max(advected_foam)
            .max(swash_edge)
            .clamp(0.0, 1.0);
        (total, lace, fine)
    } else {
        (0.0, 0.5, 0.5)
    };

    if total_foam > 0.0 {
        let foam_inv = 1.0 - total_foam;
        for ch in 0..3 {
            col[ch] = col[ch] * foam_inv + FOAM_COL[ch] * total_foam;
        }
    }

    if dye > 0.012 {
        let d_vis = (dye * 1.35).clamp(0.0, 0.96);
        let mix = (d_vis * (1.0 - 0.35 * total_foam)).clamp(0.0, 0.94);
        let mix_inv = 1.0 - mix;
        for ch in 0..3 {
            col[ch] = col[ch] * mix_inv + DYE_COL[ch] * mix;
        }
    }

    (col, total_foam, lace, fine)
}

/// Evaluates the tangent-space capillary ripple + foam normal at `(wx, wz)`.
#[inline(always)]
pub(crate) fn water_capillary_normal(
    wx: f64,
    wz: f64,
    time: f64,
    total_foam: f64,
    lace: f64,
    fine: f64,
    noise: &mut WaterNoiseCaches,
) -> Vec3 {
    let eps = 0.45;
    let hc = WaterNoiseCaches::capillary_pair(&mut noise.cap_c1, &mut noise.cap_c2, wx, wz, time);
    let hx =
        WaterNoiseCaches::capillary_pair(&mut noise.cap_x1, &mut noise.cap_x2, wx + eps, wz, time);
    let hz =
        WaterNoiseCaches::capillary_pair(&mut noise.cap_z1, &mut noise.cap_z2, wx, wz + eps, time);
    let rip_amp = 0.085 * (1.0 - 0.55 * total_foam);
    let foam_bump = 0.075 * total_foam;
    let nx = -((hx - hc) / eps) * rip_amp + foam_bump * (fine - 0.5);
    let ny = -((hz - hc) / eps) * rip_amp + foam_bump * (lace - 0.5);
    Vec3::new(nx, ny, 1.0).normalize().unwrap_or(Vec3::Z)
}

/// Precomputes the exact Beer–Lambert color at the `optical_d = 0.12, shallow_t = 1.0` floor.
fn dry_floor_color() -> [f64; 3] {
    let mut dry_col = [0.0_f64; 3];
    for ch in 0..3 {
        let trans = exp(-WATER_SIGMA_A[ch] * 0.12);
        let shoal = SAND_BED[ch] * trans * 0.65 + SHALLOW_TINT[ch] * (1.0 - trans);
        dry_col[ch] = DEEP_SEA[ch] + (shoal - DEEP_SEA[ch]) * 1.0;
    }
    dry_col
}

/// Bakes coastal ocean water albedo, roughness, and capillary normal textures
/// in place using precomputed grid lookup tables, per-cell subsurface shading,
/// and the exact sRGB threshold table — zero heap allocations and bit-identical
/// to [`bake_water_textures`].
pub(crate) fn bake_water_textures_cached(
    scene: &mut Scene,
    ids: SurfTextures,
    sim: &SurfZone,
    sun_dir: Vec3,
    cache: &mut SurfTexCache,
) {
    let Some((albedo_px, mr_px, norm_px)) = three_tex_pixels_mut(
        &mut scene.textures,
        ids.water_albedo,
        ids.water_mr,
        ids.water_normal,
    ) else {
        return;
    };

    precompute_cell_subsurface(sim, sun_dir, cache);

    let res = SURF_TEX_SIZE as usize;
    let w_grid = sim.params().width;
    let time = sim.state().time;
    let time_drift = time * 0.50;
    let dry_col = dry_floor_color();
    let eta_field = sim.surface_elevation();
    let foam_field = sim.foam();
    let dye_field = sim.dye();
    let vel_x_field = sim.vel_x();
    let vel_z_field = sim.vel_z();
    let has_dye = dye_field.iter().any(|&d| d > 0.0);
    let lut = srgb_lut();
    let mut noise = WaterNoiseCaches::new();

    for iy in 0..res {
        let z = cache.z_lut[iy];
        let wz = z.world;
        let r0 = z.i0 * w_grid;
        let r1 = z.i1 * w_grid;
        let g_row = z.grid * w_grid;
        let row_off = iy * res;

        for ix in 0..res {
            let x = cache.x_lut[ix];
            let wx = x.world;
            let tidx = row_off + ix;
            let gidx = g_row + x.grid;

            let eta = bilerp(eta_field, r0, r1, x.i0, x.i1, x.t, z.t);
            let water_depth = (eta - cache.bed_texel[tidx]).max(0.0);
            let foam_sim = bilerp(foam_field, r0, r1, x.i0, x.i1, x.t, z.t).clamp(0.0, 1.0);
            let dye = if has_dye {
                bilerp(dye_field, r0, r1, x.i0, x.i1, x.t, z.t).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let ux = bilerp(vel_x_field, r0, r1, x.i0, x.i1, x.t, z.t);
            let uz = bilerp(vel_z_field, r0, r1, x.i0, x.i1, x.t, z.t);

            let base_col = water_depth_color(water_depth, dry_col);
            let (col, total_foam, lace, fine) = water_foam_and_dye(
                base_col,
                wx,
                wz,
                ux,
                uz,
                time_drift,
                water_depth,
                cache.brk_texel[tidx],
                cache.cell_crest[gidx],
                cache.cell_face_glow[gidx],
                foam_sim,
                dye,
                &mut noise,
            );
            let rough = 0.065 + 0.79 * total_foam;
            let nrm = water_capillary_normal(wx, wz, time, total_foam, lace, fine, &mut noise);

            let off = tidx * 4;
            albedo_px[off] = lut.encode(col[0]);
            albedo_px[off + 1] = lut.encode(col[1]);
            albedo_px[off + 2] = lut.encode(col[2]);
            albedo_px[off + 3] = 255;

            mr_px[off] = 0;
            mr_px[off + 1] = lin_u8(rough);
            mr_px[off + 2] = 0;
            mr_px[off + 3] = 255;

            norm_px[off] = lin_u8(nrm.x * 0.5 + 0.5);
            norm_px[off + 1] = lin_u8(nrm.y * 0.5 + 0.5);
            norm_px[off + 2] = lin_u8(nrm.z * 0.5 + 0.5);
            norm_px[off + 3] = 255;
        }
    }
}

#[cfg(test)]
struct WaterShadeCtx {
    time: f64,
    omega: f64,
    xi0: f64,
    burley_ref: f64,
    sun_backlight: f64,
}

/// Evaluates linear RGB albedo, roughness, and tangent-space normal for a
/// single ocean texel at world coordinates `(wx, wz)`.
#[cfg(test)]
fn shade_water_texel(
    sim: &SurfZone,
    ctx: &WaterShadeCtx,
    wx: f64,
    wz: f64,
    gidx: usize,
) -> ([f64; 3], f64, Vec3) {
    let bed = sim.bed_at(wx, wz);
    let eta = sim.elevation_at(wx, wz);
    let water_depth = (eta - bed).max(0.0);
    let brk = sim.breaker_intensity_at(wx, wz);
    let foam_sim = sim.foam_at(wx, wz);
    let dye = sim.dye_at(wx, wz);
    let (ux, uz) = sim.velocity_at(wx, wz);

    let psi = sim.phase()[gidx] - ctx.omega * ctx.time;
    let crest = cos(psi).max(0.0);
    let front_face = sin(psi).max(0.0);
    let c_loc = sim.curl_amount()[gidx];
    let h_loc = sim.wave_height()[gidx];

    let optical_d = (water_depth * 2.0).clamp(0.12, 16.0);
    let shallow_t = (1.0 - (water_depth - 0.35) / 4.4).clamp(0.0, 1.0);
    let mut col = [0.0_f64; 3];
    for ch in 0..3 {
        let trans = exp(-WATER_SIGMA_A[ch] * optical_d);
        let shoal = SAND_BED[ch] * trans * 0.65 + SHALLOW_TINT[ch] * (1.0 - trans);
        col[ch] = DEEP_SEA[ch] + (shoal - DEEP_SEA[ch]) * shallow_t;
    }

    let face_thinness = (0.14 + 0.52 * (1.0 - crest * 0.75)).clamp(0.12, 0.8);
    let sss_weight = (burley_profile(face_thinness, 0.35) / ctx.burley_ref).clamp(0.0, 1.8);
    let face_glow = ((0.44 * crest + 1.05 * front_face * (0.35 + 0.65 * crest))
        * (0.48 + 1.05 * c_loc + 0.35 * (ctx.xi0 / 1.3).clamp(0.0, 1.0))
        * (h_loc / 1.25).clamp(0.25, 1.5)
        * sss_weight
        * ctx.sun_backlight)
        .clamp(0.0, 1.0);
    for ch in 0..3 {
        col[ch] = col[ch] * (1.0 - 0.86 * face_glow) + TURQ[ch] * (0.86 * face_glow);
    }

    let drift_x = wx - ux * 0.40 - ctx.time * 0.50;
    let drift_z = wz - uz * 0.40;
    let lace = fbm2(drift_x * 0.48, drift_z * 0.48);
    let fine = value_noise(drift_x * 1.55, drift_z * 1.55);

    let crest_foam =
        (brk * (0.15 + 1.10 * crest * crest * crest) * (0.68 + 0.48 * fine)).clamp(0.0, 1.0);
    let swash_edge = if water_depth > 0.01 && water_depth < 0.22 {
        ((1.0 - water_depth / 0.22) * (0.52 + 0.65 * lace)).clamp(0.0, 0.92)
    } else {
        0.0
    };
    let lace_mask = ((lace - 0.24) / 0.58).clamp(0.0, 1.0);
    let advected_foam =
        ((foam_sim * 0.95) * (0.38 + 0.72 * lace_mask) * (0.72 + 0.35 * fine)).clamp(0.0, 0.92);
    let total_foam = crest_foam
        .max(advected_foam)
        .max(swash_edge)
        .clamp(0.0, 1.0);

    for ch in 0..3 {
        col[ch] = col[ch] * (1.0 - total_foam) + FOAM_COL[ch] * total_foam;
    }

    if dye > 0.012 {
        let d_vis = (dye * 1.35).clamp(0.0, 0.96);
        let mix = (d_vis * (1.0 - 0.35 * total_foam)).clamp(0.0, 0.94);
        for ch in 0..3 {
            col[ch] = col[ch] * (1.0 - mix) + DYE_COL[ch] * mix;
        }
    }

    let rough = 0.065 + 0.79 * total_foam;
    let eps = 0.45;
    let hc = capillary_height(wx, wz, ctx.time);
    let hx = capillary_height(wx + eps, wz, ctx.time);
    let hz = capillary_height(wx, wz + eps, ctx.time);
    let rip_amp = 0.085 * (1.0 - 0.55 * total_foam);
    let foam_bump = 0.075 * total_foam;
    let nx = -((hx - hc) / eps) * rip_amp + foam_bump * (fine - 0.5);
    let ny = -((hz - hc) / eps) * rip_amp + foam_bump * (lace - 0.5);
    let nrm = Vec3::new(nx, ny, 1.0).normalize().unwrap_or(Vec3::Z);

    (col, rough, nrm)
}

/// Bakes coastal ocean water albedo, roughness, and capillary normal maps
/// from scratch into fresh pixel buffers (reference baseline for tests).
#[cfg(test)]
pub(crate) fn bake_water_textures(
    scene: &mut Scene,
    ids: SurfTextures,
    sim: &SurfZone,
    sun_dir: Vec3,
) {
    let res = SURF_TEX_SIZE as usize;
    let inv = 1.0 / (res - 1) as f64;
    let ctx = WaterShadeCtx {
        time: sim.state().time,
        omega: angular_frequency_from_period(sim.params().wave_period),
        xi0: sim.state().iribarren,
        burley_ref: burley_profile(0.22, 0.35).max(1e-6),
        sun_backlight: ((-sun_dir.x).clamp(0.2, 1.0) * (1.30 - 0.50 * sun_dir.y.clamp(0.0, 1.0)))
            .clamp(0.45, 1.35),
    };

    let mut albedo_px = vec![0u8; res * res * 4];
    let mut mr_px = vec![0u8; res * res * 4];
    let mut norm_px = vec![0u8; res * res * 4];

    let w_grid = sim.params().width;
    let h_grid = sim.params().height;
    let inv_dx = 1.0 / sim.params().cell_size;

    for iy in 0..res {
        let wz = (iy as f64 * inv) * DOMAIN_Z_M;
        let gz = ((wz * inv_dx - 0.5).clamp(0.0, (h_grid - 1) as f64) as usize).min(h_grid - 1);

        for ix in 0..res {
            let wx = (ix as f64 * inv) * DOMAIN_X_M;
            let gx = ((wx * inv_dx - 0.5).clamp(0.0, (w_grid - 1) as f64) as usize).min(w_grid - 1);
            let (col, rough, nrm) = shade_water_texel(sim, &ctx, wx, wz, gz * w_grid + gx);

            let off = (iy * res + ix) * 4;
            albedo_px[off] = linear_to_srgb_u8(col[0]);
            albedo_px[off + 1] = linear_to_srgb_u8(col[1]);
            albedo_px[off + 2] = linear_to_srgb_u8(col[2]);
            albedo_px[off + 3] = 255;

            mr_px[off] = 0;
            mr_px[off + 1] = lin_u8(rough);
            mr_px[off + 2] = 0;
            mr_px[off + 3] = 255;

            norm_px[off] = lin_u8(nrm.x * 0.5 + 0.5);
            norm_px[off + 1] = lin_u8(nrm.y * 0.5 + 0.5);
            norm_px[off + 2] = lin_u8(nrm.z * 0.5 + 0.5);
            norm_px[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(ids.water_albedo.0 as usize) {
        tex.pixels = albedo_px;
    }
    if let Some(tex) = scene.textures.get_mut(ids.water_mr.0 as usize) {
        tex.pixels = mr_px;
    }
    if let Some(tex) = scene.textures.get_mut(ids.water_normal.0 as usize) {
        tex.pixels = norm_px;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lighting::apply_coastal_lighting;
    use crate::presets::{build_preset_surf, PresetKind};
    use crate::textures::create_surf_textures;

    /// Verifies `water_depth_color` handles dry floor, deep ocean, and
    /// intermediate coastal shoaling depths continuously without NaNs.
    #[test]
    fn water_depth_color_clamps_dry_deep_and_shoaling_bands() {
        let dry = dry_floor_color();
        assert_eq!(water_depth_color(0.0, dry), dry);
        assert_eq!(water_depth_color(0.05, dry), dry);
        assert_eq!(water_depth_color(5.0, dry), DEEP_SEA);
        assert_eq!(water_depth_color(12.0, dry), DEEP_SEA);

        let mid = water_depth_color(1.2, dry);
        assert!(mid.iter().all(|v| v.is_finite() && *v > 0.0 && *v < 1.0));
        assert!(mid[1] > DEEP_SEA[1] && mid[2] > DEEP_SEA[2]);
    }

    /// Verifies `water_foam_and_dye` blends subsurface turquoise glow, breaking
    /// foam, and vivid Rhodamine WT dye, while `water_capillary_normal` emits
    /// unit-length tangent-space normals.
    #[test]
    fn water_foam_dye_and_capillary_normal_respond_to_inputs() {
        let base = water_depth_color(1.0, dry_floor_color());
        let mut noise = WaterNoiseCaches::new();
        let (clean_col, clean_foam, lace, fine) = water_foam_and_dye(
            base, 20.0, 15.0, 0.2, 0.1, 1.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, &mut noise,
        );
        assert_eq!(clean_foam, 0.0);
        assert_eq!(clean_col, base);

        let (dyed_col, _, _, _) = water_foam_and_dye(
            base, 20.0, 15.0, 0.2, 0.1, 1.5, 1.0, 0.0, 0.0, 0.0, 0.0, 0.9, &mut noise,
        );
        assert!(dyed_col[0] > clean_col[0] + 0.5);

        let (foamy_col, foam_val, flace, ffine) = water_foam_and_dye(
            base, 20.0, 15.0, 0.2, 0.1, 1.5, 0.1, 0.9, 0.95, 0.4, 0.8, 0.0, &mut noise,
        );
        assert!(foam_val > 0.5 && foamy_col[0] > 0.5);

        let n_calm = water_capillary_normal(20.0, 15.0, 3.0, 0.0, lace, fine, &mut noise);
        let n_foam = water_capillary_normal(20.0, 15.0, 3.0, foam_val, flace, ffine, &mut noise);
        assert!((n_calm.length() - 1.0).abs() < 1e-12 && n_calm.z > 0.9);
        assert!((n_foam.length() - 1.0).abs() < 1e-12 && n_foam.z > 0.9);
    }

    /// Verifies `bake_water_textures_cached` produces bit-identical albedo,
    /// roughness, and normal pixel buffers to the reference `bake_water_textures`
    /// while reusing the existing pixel allocations in place.
    #[test]
    fn bake_water_textures_cached_matches_reference_bit_for_bit() {
        let (sim, hour) = build_preset_surf(PresetKind::Rip).expect("rip preset");

        let mut scene_ref = Scene::new();
        let ids_ref = create_surf_textures(&mut scene_ref);
        let sun_dir = apply_coastal_lighting(&mut scene_ref, hour, 1);
        bake_water_textures(&mut scene_ref, ids_ref, &sim, sun_dir);

        let mut scene_fast = Scene::new();
        let ids_fast = create_surf_textures(&mut scene_fast);
        let _ = apply_coastal_lighting(&mut scene_fast, hour, 1);
        let mut cache = SurfTexCache::new(&sim);
        let ptr_before = scene_fast.textures[ids_fast.water_albedo.0 as usize]
            .pixels
            .as_ptr();
        bake_water_textures_cached(&mut scene_fast, ids_fast, &sim, sun_dir, &mut cache);
        let ptr_after = scene_fast.textures[ids_fast.water_albedo.0 as usize]
            .pixels
            .as_ptr();

        assert_eq!(ptr_before, ptr_after, "water bake must reuse pixel buffer");
        assert_eq!(
            scene_fast.textures[ids_fast.water_albedo.0 as usize].pixels,
            scene_ref.textures[ids_ref.water_albedo.0 as usize].pixels
        );
        assert_eq!(
            scene_fast.textures[ids_fast.water_mr.0 as usize].pixels,
            scene_ref.textures[ids_ref.water_mr.0 as usize].pixels
        );
        assert_eq!(
            scene_fast.textures[ids_fast.water_normal.0 as usize].pixels,
            scene_ref.textures[ids_ref.water_normal.0 as usize].pixels
        );
    }
}
