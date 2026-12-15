//! Dynamic coastal PBR texture baking for `simbiguity-surf-wasm`:
//! - Sloped sandy beach albedo & roughness using `simbiguity_render::rain::wet_material`
//!   so receding swash sand darkens and gleams with low roughness.
//! - Translucent backlit turquoise water albedo (`burley_profile` subsurface
//!   transmission cue), lacy whitewater foam, Rhodamine WT rip-current dye,
//!   foam-vs-glassy roughness map, and organic capillary-ripple normal map.

use std::vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::{cos, exp, sin};
use simbiguity_math::Vec3;
use simbiguity_render::catalog_material::{catalog_material, Finish};
use simbiguity_render::rain::wet_material;
use simbiguity_render::subsurface::burley_profile;
use simbiguity_render::{Scene, Texture, TextureId};
use simbiguity_surf::{angular_frequency_from_period, SurfZone};

use crate::noise::{capillary_height, fbm2, lin_u8, linear_to_srgb_u8, value_noise};
use crate::presets::{DOMAIN_X_M, DOMAIN_Z_M};

/// Resolution of baked coastal albedo, roughness, and normal maps (`256 × 256`).
pub const SURF_TEX_SIZE: u32 = 256;

/// Pope & Fry (1997) pure seawater absorption coefficients `σ_a` (`m⁻¹`).
const WATER_SIGMA_A: [f64; 3] = [0.430_783, 0.072_571, 0.040_822];

/// Texture IDs owned by the coastal scene.
#[derive(Debug, Clone, Copy)]
pub struct SurfTextures {
    /// Sandy beach albedo (sRGB, darkened in wet swash zone via `wet_material`).
    pub beach_albedo: TextureId,
    /// Sandy beach metallic/roughness map (linear, low roughness on wet sand).
    pub beach_mr: TextureId,
    /// Ocean surf albedo (sRGB: Beer-Lambert water + backlit turquoise SSS + foam + dye).
    pub water_albedo: TextureId,
    /// Ocean surf metallic/roughness map (linear: glossy water vs matte aerated foam).
    pub water_mr: TextureId,
    /// Ocean surf tangent-space normal map (linear: organic capillary ripples & foam).
    pub water_normal: TextureId,
}

/// Registers blank `SURF_TEX_SIZE × SURF_TEX_SIZE` textures on `scene`.
pub(crate) fn create_surf_textures(scene: &mut Scene) -> SurfTextures {
    let bytes = (SURF_TEX_SIZE * SURF_TEX_SIZE * 4) as usize;
    let make = |srgb: bool| Texture {
        width: SURF_TEX_SIZE,
        height: SURF_TEX_SIZE,
        pixels: vec![0u8; bytes],
        srgb,
    };
    SurfTextures {
        beach_albedo: scene.add_texture(make(true)),
        beach_mr: scene.add_texture(make(false)),
        water_albedo: scene.add_texture(make(true)),
        water_mr: scene.add_texture(make(false)),
        water_normal: scene.add_texture(make(false)),
    }
}

/// Bakes sandy beach albedo and wetness-driven roughness textures using
/// [`simbiguity_render::rain::wet_material`].
pub(crate) fn bake_beach_textures(scene: &mut Scene, ids: SurfTextures, sim: &SurfZone) {
    let res = SURF_TEX_SIZE as usize;
    let inv = 1.0 / (res - 1) as f64;
    let dry_base = catalog_material("dry-sand", Finish::Raw, 0.0, 0);

    let mut albedo_px = vec![0u8; res * res * 4];
    let mut mr_px = vec![0u8; res * res * 4];

    for iy in 0..res {
        let v = iy as f64 * inv;
        let wz = v * DOMAIN_Z_M;
        for ix in 0..res {
            let u = ix as f64 * inv;
            let wx = u * DOMAIN_X_M;
            let bed = sim.bed_at(wx, wz);
            let wet = sim.wetness_at(wx, wz);

            let grain = value_noise(wx * 2.6, wz * 2.6) * 0.08 - 0.04;
            let ripple = sin(wx * 1.8 + value_noise(wx * 0.35, wz * 0.35) * 2.8) * 0.02;
            let mut dry = dry_base;
            dry.color = [
                (0.76 + (grain + ripple) as f32).clamp(0.1, 0.95),
                (0.63 + (grain * 0.9 + ripple) as f32).clamp(0.1, 0.92),
                (0.44 + (grain * 0.8 + ripple * 0.8) as f32).clamp(0.08, 0.85),
            ];
            dry.roughness = 0.89;
            let m = wet_material(dry, wet);
            let mut r = f64::from(m.color[0]);
            let mut g = f64::from(m.color[1]);
            let mut b = f64::from(m.color[2]);
            let mut rough = f64::from(m.roughness);

            if bed < -0.05 {
                let d_fade = ((-bed) / 4.5).clamp(0.0, 1.0);
                r *= 1.0 - 0.45 * d_fade;
                g *= 1.0 - 0.32 * d_fade;
                b *= 1.0 - 0.22 * d_fade;
                rough = rough.max(0.55);
            }

            let off = (iy * res + ix) * 4;
            albedo_px[off] = linear_to_srgb_u8(r);
            albedo_px[off + 1] = linear_to_srgb_u8(g);
            albedo_px[off + 2] = linear_to_srgb_u8(b);
            albedo_px[off + 3] = 255;

            mr_px[off] = 0;
            mr_px[off + 1] = lin_u8(rough);
            mr_px[off + 2] = 0;
            mr_px[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(ids.beach_albedo.0 as usize) {
        tex.pixels = albedo_px;
    }
    if let Some(tex) = scene.textures.get_mut(ids.beach_mr.0 as usize) {
        tex.pixels = mr_px;
    }
}

struct WaterShadeCtx {
    time: f64,
    omega: f64,
    xi0: f64,
    burley_ref: f64,
    sun_backlight: f64,
}

/// Evaluates linear RGB albedo, roughness, and tangent-space normal for a
/// single ocean texel at world coordinates `(wx, wz)`.
#[allow(clippy::too_many_arguments)]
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

    // 1. Beer–Lambert depth-dependent coastal water color (sapphire -> emerald).
    let optical_d = (water_depth * 2.0).clamp(0.12, 16.0);
    let sand_bed = [0.46, 0.42, 0.32];
    let deep_sea = [0.008, 0.062, 0.155];
    let shallow_t = (1.0 - (water_depth - 0.35) / 4.4).clamp(0.0, 1.0);
    let mut col = [0.0_f64; 3];
    for ch in 0..3 {
        let trans = exp(-WATER_SIGMA_A[ch] * optical_d);
        let shoal = sand_bed[ch] * trans * 0.65 + [0.015, 0.25, 0.31][ch] * (1.0 - trans);
        col[ch] = deep_sea[ch] + (shoal - deep_sea[ch]) * shallow_t;
    }

    // 2. Backlit translucent turquoise subsurface glow on thin curling wave faces.
    let face_thinness = (0.14 + 0.52 * (1.0 - crest * 0.75)).clamp(0.12, 0.8);
    let sss_weight = (burley_profile(face_thinness, 0.35) / ctx.burley_ref).clamp(0.0, 1.8);
    let face_glow = ((0.44 * crest + 1.05 * front_face * (0.35 + 0.65 * crest))
        * (0.48 + 1.05 * c_loc + 0.35 * (ctx.xi0 / 1.3).clamp(0.0, 1.0))
        * (h_loc / 1.25).clamp(0.25, 1.5)
        * sss_weight
        * ctx.sun_backlight)
        .clamp(0.0, 1.0);
    let turq = [0.02, 0.76, 0.68];
    for ch in 0..3 {
        col[ch] = col[ch] * (1.0 - 0.86 * face_glow) + turq[ch] * (0.86 * face_glow);
    }

    // 3. Lacy aerated whitewater foam on breaking crests, bores & swash edge.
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

    let foam_col = [0.93, 0.97, 1.0];
    for ch in 0..3 {
        col[ch] = col[ch] * (1.0 - total_foam) + foam_col[ch] * total_foam;
    }

    // 4. Vivid Rhodamine WT fluorescent oceanographic dye tracer.
    if dye > 0.012 {
        let d_vis = (dye * 1.35).clamp(0.0, 0.96);
        let dye_col = [1.0, 0.08, 0.44];
        let mix = (d_vis * (1.0 - 0.35 * total_foam)).clamp(0.0, 0.94);
        for ch in 0..3 {
            col[ch] = col[ch] * (1.0 - mix) + dye_col[ch] * mix;
        }
    }

    // 5. Per-texel roughness and smooth organic capillary normal map.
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

/// Bakes coastal ocean water albedo (Beer–Lambert depth absorption, backlit
/// translucent turquoise wave faces via `burley_profile`, lacy whitewater foam,
/// and Rhodamine WT rip-current dye), roughness map, and organic capillary normal map.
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
