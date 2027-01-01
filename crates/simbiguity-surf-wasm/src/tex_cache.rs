//! Reusable lookup tables, static-field caches, and pre-allocated noise
//! lattices for zero-allocation coastal texture baking.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::clamp_f64;
#[cfg(target_arch = "wasm32")]
use simbiguity_math::float::sin;
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::simd::F64x2;
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::stencil::cos_x2;
use simbiguity_render::catalog_material::{catalog_material, Finish};
use simbiguity_render::Material;
use simbiguity_surf::SurfZone;

#[cfg(target_arch = "wasm32")]
use crate::noise::value_noise;
#[cfg(not(target_arch = "wasm32"))]
use crate::noise::CellNoiseCache;
use crate::noise::{srgb_lut, NoiseLattice};
use crate::presets::{DOMAIN_X_M, DOMAIN_Z_M};
use crate::textures::{bilerp, SURF_TEX_SIZE};

/// Precomputed per-axis world coordinate, bilinear grid indices/weights, and
/// rotated capillary coordinate terms for one texel column or row.
#[derive(Clone, Copy)]
pub(crate) struct AxisLut {
    pub(crate) world: f64,
    pub(crate) grid: usize,
    pub(crate) i0: usize,
    pub(crate) i1: usize,
    pub(crate) t: f64,
    /// Precomputed static capillary rotation terms for `world` and `world + 0.45`.
    pub(crate) cap_a: f64,
    pub(crate) cap_b: f64,
    pub(crate) cap_ea: f64,
    pub(crate) cap_eb: f64,
}

/// Indices into [`SurfTexCache::lattices`].
pub(crate) const LAT_CAP_1: usize = 0;
pub(crate) const LAT_CAP_2: usize = 1;
pub(crate) const LAT_LACE_1: usize = 2;
pub(crate) const LAT_LACE_2: usize = 3;
pub(crate) const LAT_FINE: usize = 4;

/// Reusable precomputed tables and scratch buffers for allocation-free,
/// incremental coastal texture baking.
pub(crate) struct SurfTexCache {
    pub(crate) x_lut: Vec<AxisLut>,
    pub(crate) z_lut: Vec<AxisLut>,
    pub(crate) dry_base: Material,
    pub(crate) beach_dry_color: Vec<[f32; 3]>,
    pub(crate) bed_texel: Vec<f64>,
    pub(crate) brk_texel: Vec<f64>,
    pub(crate) last_wetness: Vec<f64>,
    pub(crate) beach_fingerprint: u64,
    pub(crate) beach_baked: bool,
    pub(crate) dirty_wet_cells: Vec<u8>,
    pub(crate) dirty_wet_rows: Vec<u8>,
    pub(crate) cell_crest: Vec<f64>,
    pub(crate) cell_face_glow: Vec<f64>,
    /// Packed `[dry_rgba (0..cells), deep_rgba (cells..2*cells)]`.
    pub(crate) cell_rgba: Vec<[u8; 4]>,
    pub(crate) cell_flags: Vec<u8>,
    /// Five pre-allocated 2D noise lattices indexed by `LAT_*` constants.
    pub(crate) lattices: Vec<NoiseLattice>,
}

/// Builds the cross-shore (`x`) texel-to-grid lookup table with static rotated
/// capillary coordinates.
#[inline(never)]
pub(crate) fn build_x_lut(res: usize, w: usize, inv_dx: f64) -> Vec<AxisLut> {
    let inv = 1.0 / (res - 1) as f64;
    let mut x_lut = Vec::with_capacity(res);
    for ix in 0..res {
        let wx = (ix as f64 * inv) * DOMAIN_X_M;
        let gx_f = clamp_f64(wx * inv_dx - 0.5, 0.0, (w - 1) as f64);
        let grid = (gx_f as usize).min(w - 1);
        let i0 = grid;
        let i1 = (i0 + 1).min(w - 1);
        let t = gx_f - i0 as f64;
        let wxe = wx + 0.45;
        x_lut.push(AxisLut {
            world: wx,
            grid,
            i0,
            i1,
            t,
            cap_a: wx * 0.866,
            cap_b: -wx * 0.500,
            cap_ea: wxe * 0.866,
            cap_eb: -wxe * 0.500,
        });
    }
    x_lut
}

/// Builds the periodic alongshore (`z`) texel-to-grid lookup table with static
/// rotated capillary coordinates.
#[inline(never)]
pub(crate) fn build_z_lut(res: usize, h: usize, inv_dx: f64) -> Vec<AxisLut> {
    let inv = 1.0 / (res - 1) as f64;
    let hf = h as f64;
    let mut z_lut = Vec::with_capacity(res);
    for iy in 0..res {
        let wz = (iy as f64 * inv) * DOMAIN_Z_M;
        let grid = (clamp_f64(wz * inv_dx - 0.5, 0.0, (h - 1) as f64) as usize).min(h - 1);
        let gz_raw = wz * inv_dx - 0.5;
        let gz = ((gz_raw % hf) + hf) % hf;
        let i0 = (gz as usize) % h;
        let i1 = (i0 + 1) % h;
        let t = gz - (gz as usize) as f64;
        let wze = wz + 0.45;
        z_lut.push(AxisLut {
            world: wz,
            grid,
            i0,
            i1,
            t,
            cap_a: wz * 0.500,
            cap_b: wz * 0.866,
            cap_ea: wze * 0.500,
            cap_eb: wze * 0.866,
        });
    }
    z_lut
}

/// Precomputes the static dry-sand procedural RGB albedo at every texel center.
#[inline(never)]
pub(crate) fn build_beach_dry_color(x_lut: &[AxisLut], z_lut: &[AxisLut]) -> Vec<[f32; 3]> {
    let mut beach_dry_color = Vec::with_capacity(x_lut.len() * z_lut.len());
    #[cfg(target_arch = "wasm32")]
    for z in z_lut {
        let wz = z.world;
        for x in x_lut {
            let wx = x.world;
            let grain = value_noise(wx * 2.6, wz * 2.6) * 0.08 - 0.04;
            let ripple = sin(wx * 1.8 + value_noise(wx * 0.35, wz * 0.35) * 2.8) * 0.02;
            beach_dry_color.push([
                (0.76 + (grain + ripple) as f32).clamp(0.1, 0.95),
                (0.63 + (grain * 0.9 + ripple) as f32).clamp(0.1, 0.92),
                (0.44 + (grain * 0.8 + ripple * 0.8) as f32).clamp(0.08, 0.85),
            ]);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut grain_cache = CellNoiseCache::EMPTY;
        let mut ripple_cache = CellNoiseCache::EMPTY;
        let half_pi = F64x2::splat(core::f64::consts::FRAC_PI_2);
        for z in z_lut {
            let wz = z.world;
            let wz_g = wz * 2.6;
            let iy_g = wz_g as i32;
            let yf_g = wz_g - f64::from(iy_g);
            let v_g = yf_g * yf_g * (3.0 - 2.0 * yf_g);
            let wz_r = wz * 0.35;
            let iy_r = wz_r as i32;
            let yf_r = wz_r - f64::from(iy_r);
            let v_r = yf_r * yf_r * (3.0 - 2.0 * yf_r);
            for chunk in x_lut.chunks(2) {
                let wx0 = chunk[0].world;
                let wx1 = chunk.get(1).map_or(wx0, |c| c.world);
                let g0 = grain_cache.eval_nonneg_row(wx0 * 2.6, iy_g, v_g) * 0.08 - 0.04;
                let a0 = wx0 * 1.8 + ripple_cache.eval_nonneg_row(wx0 * 0.35, iy_r, v_r) * 2.8;
                let g1 = if chunk.len() > 1 {
                    grain_cache.eval_nonneg_row(wx1 * 2.6, iy_g, v_g) * 0.08 - 0.04
                } else {
                    0.0
                };
                let a1 = if chunk.len() > 1 {
                    wx1 * 1.8 + ripple_cache.eval_nonneg_row(wx1 * 0.35, iy_r, v_r) * 2.8
                } else {
                    0.0
                };
                let [s0, s1] = cos_x2(F64x2::new(a0, a1) - half_pi).to_array();
                let r0 = s0 * 0.02;
                beach_dry_color.push([
                    (0.76 + (g0 + r0) as f32).clamp(0.1, 0.95),
                    (0.63 + (g0 * 0.9 + r0) as f32).clamp(0.1, 0.92),
                    (0.44 + (g0 * 0.8 + r0 * 0.8) as f32).clamp(0.08, 0.85),
                ]);
                if chunk.len() > 1 {
                    let r1 = s1 * 0.02;
                    beach_dry_color.push([
                        (0.76 + (g1 + r1) as f32).clamp(0.1, 0.95),
                        (0.63 + (g1 * 0.9 + r1) as f32).clamp(0.1, 0.92),
                        (0.44 + (g1 * 0.8 + r1 * 0.8) as f32).clamp(0.08, 0.85),
                    ]);
                }
            }
        }
    }
    beach_dry_color
}

/// Marks bit `FLAG_HAS_BRK` on each 2×2 bilinear stencil cell that touches any
/// positive wave-breaking intensity so foam-free regions can skip breaking checks.
pub(crate) fn refresh_cell_has_brk(brk: &[f64], w: usize, h: usize, flags: &mut [u8]) {
    let brk_bit = crate::water_kernels::FLAG_HAS_BRK;
    for iz in 0..h {
        let r0 = iz * w;
        let r1 = ((iz + 1) % h) * w;
        for ix in 0..w {
            let ix1 = (ix + 1).min(w - 1);
            let any_brk = brk[r0 + ix] > 0.0
                || brk[r0 + ix1] > 0.0
                || brk[r1 + ix] > 0.0
                || brk[r1 + ix1] > 0.0;
            if any_brk {
                flags[r0 + ix] |= brk_bit;
            } else {
                flags[r0 + ix] &= !brk_bit;
            }
        }
    }
}

#[inline(never)]
fn zero_f64_vec(n: usize) -> Vec<f64> {
    vec![0.0; n]
}

#[inline(never)]
fn zero_u8_vec(n: usize) -> Vec<u8> {
    vec![0u8; n]
}

#[inline(never)]
fn drop_f64_vec(v: &mut Vec<f64>) {
    *v = Vec::new();
}

#[inline(never)]
fn drop_u8_vec(v: &mut Vec<u8>) {
    *v = Vec::new();
}

impl Drop for SurfTexCache {
    #[inline(never)]
    fn drop(&mut self) {
        drop_f64_vec(&mut self.bed_texel);
        drop_f64_vec(&mut self.brk_texel);
        drop_f64_vec(&mut self.last_wetness);
        drop_f64_vec(&mut self.cell_crest);
        drop_f64_vec(&mut self.cell_face_glow);
        drop_u8_vec(&mut self.dirty_wet_cells);
        drop_u8_vec(&mut self.dirty_wet_rows);
        drop_u8_vec(&mut self.cell_flags);
    }
}

impl SurfTexCache {
    /// Allocates and precomputes static texel-to-grid lookup tables, dry-sand
    /// procedural albedo, and reusable per-frame scratch buffers.
    #[inline(never)]
    pub(crate) fn new(sim: &SurfZone) -> Self {
        let res = SURF_TEX_SIZE as usize;
        let w = sim.params().width;
        let h = sim.params().height;
        let inv_dx = 1.0 / sim.params().cell_size;

        let x_lut = build_x_lut(res, w, inv_dx);
        let z_lut = build_z_lut(res, h, inv_dx);
        let beach_dry_color = build_beach_dry_color(&x_lut, &z_lut);

        let mut dry_base = catalog_material("dry-sand", Finish::Raw, 0.0, 0);
        dry_base.roughness = 0.89;

        // Prime process-wide lookup tables before any warm frame runs.
        let _ = srgb_lut();
        let _ = crate::water_kernels::exp2_frac_lut();

        let total_texels = res * res;
        let cells = w * h;
        let mut lattices = Vec::with_capacity(5);
        for (mw, mh) in [(76, 66), (156, 136), (60, 48), (112, 88), (164, 124)] {
            lattices.push(NoiseLattice::new(mw, mh));
        }
        let mut cache = Self {
            x_lut,
            z_lut,
            dry_base,
            beach_dry_color,
            bed_texel: zero_f64_vec(total_texels),
            brk_texel: zero_f64_vec(total_texels),
            last_wetness: zero_f64_vec(cells),
            beach_fingerprint: 0,
            beach_baked: false,
            dirty_wet_cells: zero_u8_vec(cells),
            dirty_wet_rows: zero_u8_vec(h),
            cell_crest: zero_f64_vec(cells),
            cell_face_glow: zero_f64_vec(cells),
            cell_rgba: vec![[0; 4]; cells * 2],
            cell_flags: zero_u8_vec(cells),
            lattices,
        };
        cache.refresh_static_fields(sim, true);
        cache
    }

    /// Re-samples bathymetry (`bed`) and/or wave-breaking intensity (`brk`)
    /// onto texel centers in place when bathymetry or swell parameters change.
    #[inline(never)]
    pub(crate) fn refresh_static_fields(&mut self, sim: &SurfZone, bed_changed: bool) {
        let res = SURF_TEX_SIZE as usize;
        let w = sim.params().width;
        let h = sim.params().height;
        let bed = sim.bed();
        let brk = sim.breaker_intensity();
        if bed_changed {
            self.beach_baked = false;
        }
        refresh_cell_has_brk(brk, w, h, &mut self.cell_flags);
        for iy in 0..res {
            let z = self.z_lut[iy];
            let r0 = z.i0 * w;
            let r1 = z.i1 * w;
            let row_off = iy * res;
            for ix in 0..res {
                let x = self.x_lut[ix];
                let tidx = row_off + ix;
                if bed_changed {
                    self.bed_texel[tidx] = bilerp(bed, r0, r1, x.i0, x.i1, x.t, z.t);
                }
                self.brk_texel[tidx] = bilerp(brk, r0, r1, x.i0, x.i1, x.t, z.t);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_surf, PresetKind};

    /// Verifies `build_x_lut` and `build_z_lut` map domain endpoints and
    /// rotated capillary terms accurately while clamping x and wrapping z.
    #[test]
    fn axis_luts_cover_domain_and_capillary_terms() {
        let xl = build_x_lut(SURF_TEX_SIZE as usize, 64, 1.0 / 1.171_875);
        let zl = build_z_lut(SURF_TEX_SIZE as usize, 48, 1.0 / 1.171_875);
        assert_eq!(xl.len(), SURF_TEX_SIZE as usize);
        assert_eq!(zl.len(), SURF_TEX_SIZE as usize);
        assert_eq!(xl[0].world, 0.0);
        assert!((xl.last().unwrap().world - DOMAIN_X_M).abs() < 1e-12);
        assert_eq!(zl[0].world, 0.0);
        assert!((zl.last().unwrap().world - DOMAIN_Z_M).abs() < 1e-12);
        assert!((xl[10].cap_ea - (xl[10].world + 0.45) * 0.866).abs() < 1e-12);
        assert!((zl[10].cap_eb - (zl[10].world + 0.45) * 0.866).abs() < 1e-12);
        assert!(xl.iter().all(|a| a.i0 < 64 && a.i1 < 64));
        assert!(zl.iter().all(|a| a.i0 < 48 && a.i1 < 48));
    }

    /// Verifies `refresh_cell_has_brk` marks all four 2×2 stencils touching a
    /// non-zero breaking cell (including periodic z wrap) and leaves calm cells zero.
    #[test]
    fn refresh_cell_has_brk_marks_neighboring_stencils_with_z_wrap() {
        let w = 4;
        let h = 4;
        let mut brk = vec![0.0; w * h];
        let mut out = vec![0u8; w * h];
        refresh_cell_has_brk(&brk, w, h, &mut out);
        assert!(out.iter().all(|&f| f == 0));

        brk[2] = 0.5; // iz=0, ix=2 -> affects stencils (iz=0,ix=1), (iz=0,ix=2), (iz=3,ix=1), (iz=3,ix=2)
        refresh_cell_has_brk(&brk, w, h, &mut out);
        let bit = crate::water_kernels::FLAG_HAS_BRK;
        assert_eq!(out[1] & bit, bit);
        assert_eq!(out[2] & bit, bit);
        assert_eq!(out[3 * w + 1] & bit, bit);
        assert_eq!(out[3 * w + 2] & bit, bit);
        assert_eq!(out[0] & bit, 0);
        assert_eq!(out[w + 2] & bit, 0);
    }

    /// Verifies `build_beach_dry_color` and `SurfTexCache::new` populate finite
    /// in-range dry sand colors and static bed/breaker texel tables.
    #[test]
    fn surf_tex_cache_initializes_dry_sand_and_static_fields() {
        let (sim, _) = build_preset_surf(PresetKind::Rip).expect("rip preset");
        let cache = SurfTexCache::new(&sim);
        assert_eq!(
            cache.beach_dry_color.len(),
            (SURF_TEX_SIZE * SURF_TEX_SIZE) as usize
        );
        assert!(cache
            .beach_dry_color
            .iter()
            .all(|rgb| rgb.iter().all(|&c| (0.08..=0.95).contains(&c))));
        assert!(cache
            .cell_flags
            .iter()
            .any(|&f| f & crate::water_kernels::FLAG_HAS_BRK != 0));
        assert!(cache.brk_texel.iter().any(|&v| v > 0.0));
    }
}
