//! Deterministic light-space caustic photon map for directional sun lighting.
//!
//! Both live rendering (WebGPU compute / WebGL2 CPU fallback) and photo mode
//! share this single estimator:
//!
//! 1. [`CausticFrame::fit`] builds an orthonormal light basis around the sun
//!    direction, projects the world AABBs of every transmissive caster onto
//!    the light plane, pads the footprint by `caster_height · tan(45°)` so
//!    focused rays falling beside the caster shadow are captured, and hashes
//!    sun direction + caster transforms + dielectric parameters into a
//!    deterministic `revision: u64`.
//! 2. [`CausticMap::trace_cpu`] emits photons on a regular (or deterministically
//!    jittered) light-space grid, walks each photon across up to
//!    [`CAUSTIC_MAX_INTERFACES`] dielectric boundaries using exact Fresnel
//!    transmittance `(1 − F)` ([`crate::brdf::fresnel_dielectric_exact`]),
//!    Beer–Lambert volumetric absorption ([`crate::brdf::beer_lambert`]),
//!    total internal reflection, and optional Cauchy RGB dispersion, then
//!    bilinearly splats its transmitted weight into a fixed-point `u32`
//!    accumulator ([`CAUSTIC_ACCUM_SCALE`]) at the light-space `(u, v)` of the
//!    first opaque receiver hit.
//! 3. [`CausticMap::ratio_at`] bilinearly samples the resulting RGB
//!    transmittance-ratio texture `E_through_glass / E_unobstructed`,
//!    returning `[1.0, 1.0, 1.0]` outside the fitted map.
//!
//! Because fixed-point `u32` addition is associative and commutative, CPU and
//! WebGPU atomic accumulation produce deterministic, dispatch-order-independent
//! results.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{float, Vec3};

use crate::brdf::{beer_lambert, dispersed_ior, fresnel_dielectric_exact, refract};
use crate::pathtrace::MAX_DISTANCE;
use crate::probes::EPSILON;
use crate::trace::bsdf::Bsdf;
use crate::trace::photo::pixel_seed_with;
use crate::trace::scene::TraceScene;

pub use crate::trace::caustic_frame::{
    caustic_texture_slot, find_sun_direction, format_caustics_hud, CausticConfig, CausticFrame,
    CausticTextureSlot,
};

/// Fixed-point quantization scale (`2^16`) matching `site/js/shaders/wgsl/caustics.wgsl`
/// and `site/js/shaders/wgsl/caustic_photons.wgsl` so integer atomic accumulation is
/// independent of GPU thread execution order.
pub const CAUSTIC_ACCUM_SCALE: u32 = 65_536;

/// Maximum dielectric interface crossings followed per photon (including
/// internal reflections and air-gap walls such as glass → air → water → air → glass).
pub const CAUSTIC_MAX_INTERFACES: usize = 8;

/// Representative R/G/B wavelengths (nm) matching the peaks of
/// [`crate::trace::wavelength_rgb`] (`u = 0.80, 0.50, 0.15` over `420..680 nm`).
pub const DISPERSION_WAVELENGTHS_NM: [f64; 3] = [628.0, 550.0, 459.0];

/// Power accounting collected during [`CausticMap::trace_cpu`] for conservation tests.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CausticPowerStats {
    /// Total light-plane footprint area (`span_u * span_v`, m²).
    pub footprint_area: f64,
    /// Power lost to Fresnel reflection at dielectric interfaces (m²-equivalent RGB).
    pub reflected: [f64; 3],
    /// Power lost to Beer–Lambert absorption inside dielectrics (m²-equivalent RGB).
    pub absorbed: [f64; 3],
    /// Power carried by refracted photons that exited the map or hit sky (m²-equivalent RGB).
    pub escaped: [f64; 3],
    /// Power deposited into the ratio map (m²-equivalent RGB).
    pub deposited: [f64; 3],
}

/// Traced light-space caustic transmittance-ratio map (`E_through_glass / E_unobstructed`).
#[derive(Debug, Clone, PartialEq)]
pub struct CausticMap {
    /// Light-space projection frame and revision.
    pub frame: CausticFrame,
    /// Photons emitted per texel during construction.
    pub photons_per_texel: u32,
    /// Fixed-point `u32` RGB accumulator words (`texels * texels * 3`, stride 3).
    pub accum: Vec<u32>,
    /// Resolved linear RGB ratio per texel (`texels * texels`).
    pub ratio: Vec<[f32; 3]>,
    /// Energy-conservation bookkeeping across the entire footprint.
    pub stats: CausticPowerStats,
}

impl CausticMap {
    /// Traces sun photons through `scene` across `frame` on the CPU and builds
    /// a deterministic light-space transmittance-ratio map.
    #[inline(never)]
    pub fn trace_cpu(
        scene: &TraceScene,
        frame: &CausticFrame,
        photons_per_texel: u32,
        seed: u64,
    ) -> CausticMap {
        let n = frame.texels.max(1) as usize;
        let ppt = photons_per_texel.max(1);
        let mut accum = vec![0u32; n * n * 3];
        #[cfg(not(target_arch = "wasm32"))]
        let mut stats = CausticPowerStats {
            footprint_area: frame.span_u * frame.span_v,
            ..CausticPowerStats::default()
        };
        #[cfg(target_arch = "wasm32")]
        let stats = CausticPowerStats::default();
        let inv_n = 1.0 / (n as f64);
        let mut ctx = TraceCtx {
            scene,
            frame,
            n,
            accum: &mut accum,
            #[cfg(not(target_arch = "wasm32"))]
            photon_area: frame.cell_area() / f64::from(ppt),
            #[cfg(not(target_arch = "wasm32"))]
            stats: &mut stats,
        };
        let jitter = ppt > 1 || seed != 0;

        for iy in 0..n {
            for ix in 0..n {
                let texel_idx = iy * n + ix;
                for pass in 0..ppt {
                    let (jx, jy) = if jitter {
                        let mut rng = Rng::new(pixel_seed_with(texel_idx, pass, seed));
                        (rng.next_f64(), rng.next_f64())
                    } else {
                        (0.5, 0.5)
                    };
                    let u = (ix as f64 + jx) * inv_n;
                    let v = (iy as f64 + jy) * inv_n;
                    let origin = frame.uv_to_emit_origin(u, v);
                    trace_glass_walk(
                        &mut ctx,
                        Ray::new(origin, -frame.sun_dir),
                        [1.0; 3],
                        [0.0; 3],
                        -1,
                        texel_idx,
                    );
                }
            }
        }

        let inv_scale = 1.0 / (f64::from(CAUSTIC_ACCUM_SCALE) * f64::from(ppt));
        let mut ratio = Vec::with_capacity(n * n);
        for chunk in accum.chunks_exact(3) {
            ratio.push([
                (f64::from(chunk[0]) * inv_scale) as f32,
                (f64::from(chunk[1]) * inv_scale) as f32,
                (f64::from(chunk[2]) * inv_scale) as f32,
            ]);
        }

        CausticMap {
            frame: *frame,
            photons_per_texel: ppt,
            accum,
            ratio,
            stats,
        }
    }

    /// Bilinearly samples the RGB transmittance ratio at `world_pos`.
    /// Returns `[1.0, 1.0, 1.0]` outside the fitted light-space map.
    #[allow(clippy::manual_clamp)]
    #[inline(never)]
    pub fn ratio_at(&self, world_pos: Vec3) -> [f32; 3] {
        let (u, v) = self.frame.world_to_uv(world_pos);
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return [1.0, 1.0, 1.0];
        }
        let n = self.frame.texels.max(1) as usize;
        let last = n - 1;
        let nf = n as f32;
        let fx = (u as f32 * nf - 0.5).max(0.0).min(last as f32);
        let fy = (v as f32 * nf - 0.5).max(0.0).min(last as f32);
        let x0 = fx as usize;
        let y0 = fy as usize;
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;

        let mut out = [0.0f32; 3];
        for dy in 0..2usize {
            let wy = if dy == 0 { 1.0 - ty } else { ty };
            let row = (y0 + dy).min(last) * n;
            for dx in 0..2usize {
                let wt = wy * if dx == 0 { 1.0 - tx } else { tx };
                if let Some(&s) = self.ratio.get(row + (x0 + dx).min(last)) {
                    for c in 0..3 {
                        out[c] += s[c] * wt;
                    }
                }
            }
        }
        out
    }

    /// Packs the ratio map into a contiguous RGBA `f32` slice (`texels * texels * 4`)
    /// ready for WebGL2 `RGBA16F` or WebGPU texture upload.
    pub fn to_rgba_f32(&self) -> Vec<f32> {
        let mut out = Vec::with_capacity(self.ratio.len() * 4);
        for &[r, g, b] in &self.ratio {
            out.extend_from_slice(&[r, g, b, 1.0]);
        }
        out
    }

    /// Total power `Σ ratio · cell_area` integrated over the map, per RGB channel.
    pub fn integrated_power(&self) -> [f64; 3] {
        let cell = self.frame.cell_area();
        let inv_scale = 1.0 / (f64::from(CAUSTIC_ACCUM_SCALE) * f64::from(self.photons_per_texel));
        let mut sum = [0.0f64; 3];
        for chunk in self.accum.chunks_exact(3) {
            sum[0] += f64::from(chunk[0]) * inv_scale * cell;
            sum[1] += f64::from(chunk[1]) * inv_scale * cell;
            sum[2] += f64::from(chunk[2]) * inv_scale * cell;
        }
        sum
    }
}

struct TraceCtx<'a> {
    scene: &'a TraceScene,
    frame: &'a CausticFrame,
    n: usize,
    accum: &'a mut [u32],
    #[cfg(not(target_arch = "wasm32"))]
    photon_area: f64,
    #[cfg(not(target_arch = "wasm32"))]
    stats: &'a mut CausticPowerStats,
}

#[inline(never)]
fn deposit_uncovered_idx(ctx: &mut TraceCtx<'_>, texel_idx: usize) {
    let base = texel_idx * 3;
    for c in 0..3 {
        ctx.accum[base + c] = ctx.accum[base + c].saturating_add(CAUSTIC_ACCUM_SCALE);
        #[cfg(not(target_arch = "wasm32"))]
        {
            ctx.stats.deposited[c] += ctx.photon_area;
        }
    }
}

#[allow(clippy::manual_clamp)]
#[inline(never)]
fn trace_glass_walk(
    ctx: &mut TraceCtx<'_>,
    mut ray: Ray,
    mut weight: [f64; 3],
    mut sigma_in: [f64; 3],
    only_ch: i32,
    first_idx: usize,
) {
    for bounce in 0..=CAUSTIC_MAX_INTERFACES {
        let Some(hit) = ctx.scene.intersect(&ray, MAX_DISTANCE) else {
            if bounce == 0 && first_idx != usize::MAX {
                deposit_uncovered_idx(ctx, first_idx);
                return;
            }
            #[cfg(not(target_arch = "wasm32"))]
            add_masked(&mut ctx.stats.escaped, weight, ctx.photon_area, only_ch);
            return;
        };
        if sigma_in[0] > 0.0 || sigma_in[1] > 0.0 || sigma_in[2] > 0.0 {
            let t = beer_lambert(sigma_in, hit.distance);
            #[cfg(not(target_arch = "wasm32"))]
            {
                let lost = [
                    weight[0] * (1.0 - t[0]),
                    weight[1] * (1.0 - t[1]),
                    weight[2] * (1.0 - t[2]),
                ];
                add_masked(&mut ctx.stats.absorbed, lost, ctx.photon_area, only_ch);
            }
            for c in 0..3 {
                weight[c] *= t[c];
            }
        }
        let Some(mat) = ctx.scene.materials.get(hit.material) else {
            #[cfg(not(target_arch = "wasm32"))]
            add_masked(&mut ctx.stats.escaped, weight, ctx.photon_area, only_ch);
            return;
        };
        if let Bsdf::Dielectric {
            ior,
            sigma_a,
            dispersion,
            ..
        } = mat.bsdf
        {
            if only_ch < 0 && dispersion > 0.0 {
                for ch in 0..3 {
                    trace_glass_walk(ctx, ray, weight, sigma_in, ch, usize::MAX);
                }
                return;
            }
            let n_mat = if only_ch >= 0 && dispersion > 0.0 {
                dispersed_ior(ior, dispersion, DISPERSION_WAVELENGTHS_NM[only_ch as usize])
            } else {
                ior
            };
            let (eta_i, eta_t) = if hit.front_face {
                (1.0, n_mat)
            } else {
                (n_mat, 1.0)
            };
            let v_inc = -ray.dir;
            let cos_i = hit.normal.dot(v_inc).max(0.0).min(1.0);
            let f = fresnel_dielectric_exact(cos_i, eta_i, eta_t);
            if let Some(t_dir) = refract(v_inc, hit.normal, eta_i / eta_t) {
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let refl = [weight[0] * f, weight[1] * f, weight[2] * f];
                    add_masked(&mut ctx.stats.reflected, refl, ctx.photon_area, only_ch);
                }
                let trans = 1.0 - f;
                for w in &mut weight {
                    *w *= trans;
                }
                sigma_in = if hit.front_face { sigma_a } else { [0.0; 3] };
                ray = Ray::new(hit.point - hit.geo_normal * EPSILON, t_dir);
            } else {
                let r_dir = (hit.normal * (2.0 * hit.normal.dot(v_inc)) - v_inc)
                    .normalize()
                    .unwrap_or(hit.normal);
                ray = Ray::new(hit.point + hit.geo_normal * EPSILON, r_dir);
            }
            continue;
        }
        if bounce == 0 && first_idx != usize::MAX {
            deposit_uncovered_idx(ctx, first_idx);
            return;
        }

        let (uh, vh) = ctx.frame.world_to_uv(hit.point);
        if (0.0..=1.0).contains(&uh) && (0.0..=1.0).contains(&vh) {
            let (c0, c1) = if only_ch >= 0 {
                (only_ch as usize, only_ch as usize + 1)
            } else {
                (0, 3)
            };
            for (ch, &w) in weight.iter().enumerate().take(c1).skip(c0) {
                splat_bilinear_channel(ctx.accum, ctx.n, uh, vh, w, ch);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    ctx.stats.deposited[ch] += w * ctx.photon_area;
                }
            }
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            add_masked(&mut ctx.stats.escaped, weight, ctx.photon_area, only_ch);
        }
        return;
    }

    #[cfg(not(target_arch = "wasm32"))]
    add_masked(&mut ctx.stats.escaped, weight, ctx.photon_area, only_ch);
}

#[cfg(not(target_arch = "wasm32"))]
#[inline(never)]
fn add_masked(dst: &mut [f64; 3], val: [f64; 3], scale: f64, only_ch: i32) {
    let (c0, c1) = if only_ch >= 0 {
        (only_ch as usize, only_ch as usize + 1)
    } else {
        (0, 3)
    };
    for c in c0..c1 {
        dst[c] += val[c] * scale;
    }
}

/// Energy-conserving fixed-point bilinear splat into `accum` matching
/// `site/js/shaders/wgsl/caustics.wgsl::atomic_splat_bilinear`.
#[allow(clippy::manual_clamp)]
#[inline(never)]
fn splat_bilinear_channel(accum: &mut [u32], n: usize, u: f64, v: f64, energy: f64, ch: usize) {
    if energy <= 0.0 || !energy.is_finite() {
        return;
    }
    let fx = u * (n as f64) - 0.5;
    let fy = v * (n as f64) - 0.5;
    let ix0 = float::floor(fx) as i32;
    let iy0 = float::floor(fy) as i32;
    let fu = (fx - f64::from(ix0)).max(0.0).min(1.0) as f32;
    let fv = (fy - f64::from(iy0)).max(0.0).min(1.0) as f32;

    let total_q = (energy * f64::from(CAUSTIC_ACCUM_SCALE) + 0.5) as u32;
    if total_q == 0 {
        return;
    }
    let tq = total_q as f32;
    let w00 = (tq * (1.0 - fu) * (1.0 - fv) + 0.5) as u32;
    let w10 = (tq * fu * (1.0 - fv) + 0.5) as u32;
    let w01 = (tq * (1.0 - fu) * fv + 0.5) as u32;
    let w11 = total_q.saturating_sub(w00.saturating_add(w10).saturating_add(w01));
    let ws = [[w00, w10], [w01, w11]];
    let max_i = (n as i32) - 1;
    for (dy, row_w) in ws.iter().enumerate() {
        let y = (iy0 + dy as i32).max(0).min(max_i) as usize;
        for (dx, &w) in row_w.iter().enumerate() {
            let x = (ix0 + dx as i32).max(0).min(max_i) as usize;
            if let Some(slot) = accum.get_mut((y * n + x) * 3 + ch) {
                *slot = slot.saturating_add(w);
            }
        }
    }
}
