//! Dynamic per-texel snow-coverage mask and pond-ice texture baking.

use std::vec;

use simbiguity_math::float;
use simbiguity_render::{Scene, Texture, TextureId};

/// Resolution of each dynamic Rust-computed snow-mask texture (`metal_rough.r`).
pub(crate) const MASK_TEX_SIZE: u32 = 32;

/// Texture handles owned by [`crate::WinterView`] for snow masks and pond ice.
pub(crate) struct MaskTextures {
    pub(crate) ground_mr: TextureId,
    pub(crate) roof_south_mr: TextureId,
    pub(crate) roof_north_mr: TextureId,
    pub(crate) steep_south_mr: TextureId,
    pub(crate) steep_north_mr: TextureId,
    pub(crate) pond_albedo: TextureId,
    pub(crate) pond_mr: TextureId,
}

/// Allocates the blank linear/sRGB textures updated each step.
pub(crate) fn create_mask_textures(scene: &mut Scene) -> MaskTextures {
    let mut blank = |srgb: bool| {
        scene.add_texture(Texture {
            width: MASK_TEX_SIZE,
            height: MASK_TEX_SIZE,
            pixels: vec![255u8; (MASK_TEX_SIZE * MASK_TEX_SIZE * 4) as usize],
            srgb,
        })
    };
    MaskTextures {
        ground_mr: blank(false),
        roof_south_mr: blank(false),
        roof_north_mr: blank(false),
        steep_south_mr: blank(false),
        steep_north_mr: blank(false),
        pond_albedo: blank(true),
        pond_mr: blank(false),
    }
}

/// Bakes a per-texel linear `metal_rough` texture whose R channel carries the
/// Rust-computed snow-coverage mask (`0..=255`) with organic patchiness at
/// partial coverage, while G holds base roughness and B holds 0 metallic.
pub(crate) fn bake_snow_mask_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    coverage: f32,
    base_roughness: f32,
    seed: u32,
    garden_ground: bool,
) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let n = MASK_TEX_SIZE;
    let rough_u8 = (base_roughness.clamp(0.05, 1.0) * 255.0) as u8;
    let mut px = vec![0u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let u = (x as f64 + 0.5) / f64::from(n);
            let v = (y as f64 + 0.5) / f64::from(n);
            let wave = 0.5
                + 0.25 * float::sin(u * 9.42 + f64::from(seed))
                + 0.25 * float::cos(v * 7.85 - f64::from(seed) * 0.7);
            // Organic patchy snow threshold: 0 at cov=0, patchy mid-thaw, 1 at full cover.
            let mut m = if coverage <= 0.005 {
                0.0
            } else if coverage >= 0.98 {
                1.0
            } else {
                let threshold = 0.20 + 0.60 * wave;
                ((f64::from(coverage) - threshold * 0.55) / 0.45).clamp(0.0, 1.0)
            };
            // On the garden ground, slightly thin snow along the stepping path near the cottage door.
            if garden_ground && (u - 0.44).abs() < 0.045 && v > 0.52 && v < 0.78 {
                m *= 0.78;
            }
            let idx = ((y * n + x) * 4) as usize;
            px[idx] = (m * 255.0) as u8; // R: snow coverage mask read by pbr.frag!
            px[idx + 1] = rough_u8; // G: substrate roughness
            px[idx + 2] = 0; // B: dielectric
            px[idx + 3] = 255;
        }
    }
    tex.pixels = px;
}

/// Bakes the pond albedo + roughness/snow-mask textures as the pond transitions
/// from dark reflective open water to thick frosty blue-white Stefan lake ice.
pub(crate) fn bake_pond_textures(
    scene: &mut Scene,
    masks: &MaskTextures,
    ice_frac: f32,
    pond_snow_cov: f32,
) {
    let n = MASK_TEX_SIZE;
    let mut alb = vec![0u8; (n * n * 4) as usize];
    let mut mr = vec![0u8; (n * n * 4) as usize];

    for y in 0..n {
        for x in 0..n {
            let u = (x as f64 + 0.5) / f64::from(n) * 2.0 - 1.0;
            let v = (y as f64 + 0.5) / f64::from(n) * 2.0 - 1.0;
            let r = float::sqrt(u * u + v * v).clamp(0.0, 1.0);
            // Ice freezes thickest and frostiest from the pond rim inward!
            let edge_boost = 0.25 * r * r;
            let local_ice = (f64::from(ice_frac) * (1.0 + edge_boost)).clamp(0.0, 1.0);
            let crack = 0.5
                + 0.5
                    * float::sin(u * 14.0 + float::cos(v * 11.0))
                    * float::cos(v * 13.0 - u * 7.0);
            let frost_vein = if local_ice > 0.25 && crack > 0.88 {
                0.18 * local_ice
            } else {
                0.0
            };

            // Water linear RGB -> crystalline blue-white lake ice linear RGB.
            let lin_r = (0.025 + 0.56 * local_ice + frost_vein).clamp(0.0, 0.92);
            let lin_g = (0.055 + 0.70 * local_ice + frost_vein).clamp(0.0, 0.95);
            let lin_b = (0.095 + 0.78 * local_ice + frost_vein).clamp(0.0, 0.97);

            let idx = ((y * n + x) * 4) as usize;
            alb[idx] = to_srgb_u8(lin_r);
            alb[idx + 1] = to_srgb_u8(lin_g);
            alb[idx + 2] = to_srgb_u8(lin_b);
            alb[idx + 3] = 255;

            let rough = (0.06 + 0.26 * local_ice + 0.2 * frost_vein).clamp(0.05, 0.65);
            let snow_m = (f64::from(pond_snow_cov) * (0.65 + 0.35 * r)).clamp(0.0, 1.0);
            mr[idx] = (snow_m * 255.0) as u8;
            mr[idx + 1] = (rough * 255.0) as u8;
            mr[idx + 2] = 0;
            mr[idx + 3] = 255;
        }
    }

    if let Some(t) = scene.textures.get_mut(masks.pond_albedo.0 as usize) {
        t.pixels = alb;
    }
    if let Some(t) = scene.textures.get_mut(masks.pond_mr.0 as usize) {
        t.pixels = mr;
    }
}

/// Converts a linear RGB channel (`0..=1`) to 8-bit sRGB.
pub(crate) fn to_srgb_u8(lin: f64) -> u8 {
    let c = lin.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * float::powf(c, 1.0 / 2.4) - 0.055
    };
    (s.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}
