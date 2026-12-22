//! Procedural `simbiguity-texture` baking for clear black ice (bubble strings,
//! thermal cracks, white snow-ice patches), crack normal maps, and rocky boreal
//! shoreline.

use std::vec;

use simbiguity_core::Simulation;
use simbiguity_ice::{IceColumn, IcePack};
use simbiguity_math::float::{abs, exp, powf, sqrt};
use simbiguity_render::{Scene, Texture, TextureId};
use simbiguity_texture::Noise;

use crate::presets::PACK_N;

/// Square texture size for the ice surface albedo and crack normal maps.
pub const ICE_TEX_SIZE: u32 = 256;

/// Cutaway profile wall texture dimensions.
pub const CUTAWAY_W: u32 = 256;
/// Cutaway profile wall texture height.
pub const CUTAWAY_H: u32 = 128;

/// Bundle of scene texture IDs owned by `IceView`.
#[derive(Debug, Clone, Copy)]
pub struct IceTextures {
    /// Ice surface albedo (clear black ice, trapped bubbles, cracks, white snow-ice, or polar pack).
    pub ice_albedo: TextureId,
    /// Tangent-space normal map encoding thermal cracks and crystalline facets.
    pub ice_normal: TextureId,
    /// Front cutaway water-column temperature + brine-plume wall.
    pub cutaway_albedo: TextureId,
    /// Boreal granite / snow-dusted shoreline albedo.
    pub shore_albedo: TextureId,
}

#[inline]
pub(crate) fn to_u8(v: f64) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

#[inline]
pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
pub(crate) fn lerp3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let k = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

/// Allocates the four textures in `scene`.
#[cold]
#[inline(never)]
pub(crate) fn create_ice_textures(scene: &mut Scene) -> IceTextures {
    let ice_albedo = scene.add_texture(Texture {
        width: ICE_TEX_SIZE,
        height: ICE_TEX_SIZE,
        pixels: vec![0u8; (ICE_TEX_SIZE * ICE_TEX_SIZE * 4) as usize],
        srgb: true,
    });
    let ice_normal = scene.add_texture(Texture {
        width: ICE_TEX_SIZE,
        height: ICE_TEX_SIZE,
        pixels: vec![128u8; (ICE_TEX_SIZE * ICE_TEX_SIZE * 4) as usize],
        srgb: false,
    });
    let cutaway_albedo = scene.add_texture(Texture {
        width: CUTAWAY_W,
        height: CUTAWAY_H,
        pixels: vec![0u8; (CUTAWAY_W * CUTAWAY_H * 4) as usize],
        srgb: true,
    });
    let shore_albedo = scene.add_texture(Texture {
        width: 128,
        height: 128,
        pixels: vec![0u8; 128 * 128 * 4],
        srgb: true,
    });
    bake_shore_texture(scene, shore_albedo);
    IceTextures {
        ice_albedo,
        ice_normal,
        cutaway_albedo,
        shore_albedo,
    }
}

/// Evaluates a sharp crack ridge field (`0..=1`) using tileable Perlin gradient noise.
fn crack_field(noise: &Noise, u: f64, v: f64) -> f64 {
    let n1 = abs(noise.gradient(u * 5.0, v * 5.0, 5, 5));
    let n2 = abs(noise.gradient(u * 11.0 + 3.1, v * 11.0 - 1.7, 11, 11));
    let c1 = exp(-n1 * 28.0);
    let c2 = exp(-n2 * 36.0) * 0.65;
    (c1 + c2).clamp(0.0, 1.0)
}

/// Evaluates frozen trapped methane-bubble strings (`0..=1`).
fn bubble_field(noise: &Noise, u: f64, v: f64) -> f64 {
    let mut sum = 0.0_f64;
    for k in 0..18 {
        let fk = k as f64;
        let cx = 0.12 + 0.76 * ((fk * 0.618_033_988_7) % 1.0);
        let cy = 0.12 + 0.76 * (((fk * 0.381_966_011_3) + 0.17) % 1.0);
        for s in 0..3 {
            let fs = s as f64;
            let dx = u - (cx + (fs - 1.0) * 0.008);
            let dy = v - (cy + (fs - 1.0) * 0.010);
            let rad = 0.015 - fs * 0.0035;
            let d2 = dx * dx + dy * dy;
            if d2 < rad * rad {
                let r = sqrt(d2) / rad;
                let disc = (1.0 - r * r) * (0.95 - fs * 0.22);
                if disc > sum {
                    sum = disc;
                }
            }
        }
    }
    let micro = noise.value(u * 36.0, v * 36.0, 36, 36);
    if micro > 0.87 {
        sum = sum.max((micro - 0.87) * 5.2);
    }
    sum.clamp(0.0, 1.0)
}

/// Bakes the ice surface albedo and tangent-space crack normal map.
#[inline(never)]
pub(crate) fn bake_ice_surface_textures(
    scene: &mut Scene,
    textures: IceTextures,
    col: &IceColumn,
    pack: &IcePack,
    is_polar: bool,
    noise: &Noise,
) {
    let s = col.state();
    let total_ice = s.total_ice_m();
    let snow_ice_frac = if total_ice > 1e-4 {
        (s.snow_ice_m / total_ice).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let snow_cover = (s.snow_depth_m / 0.18).clamp(0.0, 1.0);
    let crack_intensity = if total_ice > 0.02 {
        (0.35 + (total_ice / 0.35).min(1.0) * 0.65).clamp(0.0, 1.0)
    } else {
        0.0
    };

    let n = ICE_TEX_SIZE as usize;
    let mut albedo = vec![0u8; n * n * 4];
    let mut height = vec![0.0_f64; n * n];
    let ps = pack.state();

    for py in 0..n {
        let v = py as f64 / (n - 1) as f64;
        for px in 0..n {
            let u = px as f64 / (n - 1) as f64;
            let idx = py * n + px;

            let crack = crack_field(noise, u, v) * crack_intensity;
            let bubbles = bubble_field(noise, u, v);
            let patch_noise = 0.5 + 0.5 * noise.gradient(u * 4.0 + 1.3, v * 4.0 + 0.7, 4, 4);
            let fine = noise.value(u * 16.0, v * 16.0, 16, 16);

            let rgb = if is_polar {
                let gx = ((u * (PACK_N - 1) as f64) as usize).min(PACK_N - 1);
                let gy = ((v * (PACK_N - 1) as f64) as usize).min(PACK_N - 1);
                let pidx = gy * PACK_N + gx;
                let a = ps.concentration[pidx];
                let ridge = ps.ridge_thickness[pidx];
                let is_land = ps.land[pidx];

                if is_land {
                    lerp3([0.24, 0.27, 0.31], [0.90, 0.94, 0.98], 0.65 + 0.25 * fine)
                } else if a < 0.45 {
                    lerp3(
                        [0.025, 0.075, 0.145],
                        [0.16, 0.30, 0.44],
                        (a / 0.45) * 0.55 + fine * 0.08,
                    )
                } else {
                    let floe = lerp3(
                        [0.56, 0.72, 0.84],
                        [0.85, 0.91, 0.96],
                        0.45 + 0.35 * patch_noise,
                    );
                    let ridge_t = (ridge / 0.35).clamp(0.0, 1.0);
                    let ridged = lerp3(floe, [0.76, 0.91, 1.0], ridge_t * 0.65);
                    let ridged = lerp3(ridged, [0.96, 0.98, 1.0], powf(ridge_t, 1.5) * 0.7);
                    lerp3(ridged, [0.92, 0.97, 1.0], crack * 0.55)
                }
            } else if total_ice < 0.004 {
                lerp3(
                    [0.03, 0.085, 0.155],
                    [0.06, 0.14, 0.23],
                    0.35 * fine + 0.25 * patch_noise,
                )
            } else {
                let depth_tint = (total_ice / 0.40).clamp(0.0, 1.0);
                let base_black = lerp3([0.035, 0.095, 0.16], [0.07, 0.18, 0.27], depth_tint);
                let clarity_var = lerp3(base_black, [0.11, 0.24, 0.35], 0.35 * patch_noise);
                let with_bubbles = lerp3(clarity_var, [0.84, 0.93, 0.98], bubbles * 0.88);
                let with_cracks = lerp3(with_bubbles, [0.86, 0.95, 1.0], crack * 0.85);
                let si_mask = if snow_ice_frac > 0.02 {
                    (snow_ice_frac * 1.45 + (patch_noise - 0.45) * 0.65).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let snow_ice_col = lerp3([0.76, 0.83, 0.89], [0.91, 0.94, 0.97], fine);
                let with_si = lerp3(with_cracks, snow_ice_col, si_mask);
                let drift_mask =
                    ((snow_cover * 1.25 + (patch_noise - 0.5) * 0.7).clamp(0.0, 1.0)) * 0.9;
                lerp3(with_si, [0.93, 0.96, 0.99], drift_mask)
            };

            let off = idx * 4;
            albedo[off] = to_u8(rgb[0]);
            albedo[off + 1] = to_u8(rgb[1]);
            albedo[off + 2] = to_u8(rgb[2]);
            albedo[off + 3] = 255;

            height[idx] = -crack * 0.8 + fine * 0.12 + bubbles * 0.15;
        }
    }

    let mut normals = vec![0u8; n * n * 4];
    let strength = 2.6;
    for py in 0..n {
        let ym = py.saturating_sub(1);
        let yp = (py + 1).min(n - 1);
        for px in 0..n {
            let xm = px.saturating_sub(1);
            let xp = (px + 1).min(n - 1);
            let dx = (height[py * n + xp] - height[py * n + xm]) * strength;
            let dy = (height[yp * n + px] - height[ym * n + px]) * strength;
            let nx = -dx;
            let ny = -dy;
            let nz = 1.0;
            let inv = 1.0 / sqrt(nx * nx + ny * ny + nz * nz);
            let off = (py * n + px) * 4;
            normals[off] = to_u8(0.5 + 0.5 * nx * inv);
            normals[off + 1] = to_u8(0.5 + 0.5 * ny * inv);
            normals[off + 2] = to_u8(0.5 + 0.5 * nz * inv);
            normals[off + 3] = 255;
        }
    }

    if let Some(tex) = scene.textures.get_mut(textures.ice_albedo.0 as usize) {
        tex.pixels = albedo;
    }
    if let Some(tex) = scene.textures.get_mut(textures.ice_normal.0 as usize) {
        tex.pixels = normals;
    }
}

#[cold]
#[inline(never)]
fn bake_shore_texture(scene: &mut Scene, tex_id: TextureId) {
    let noise = Noise::new(909);
    let n = 128usize;
    let mut pixels = vec![0u8; n * n * 4];
    for py in 0..n {
        let v = py as f64 / (n - 1) as f64;
        for px in 0..n {
            let u = px as f64 / (n - 1) as f64;
            let g = 0.5 + 0.5 * noise.gradient(u * 6.0, v * 6.0, 6, 6);
            let f = noise.value(u * 16.0, v * 16.0, 16, 16);
            let rock = lerp3([0.22, 0.24, 0.27], [0.40, 0.43, 0.47], g * 0.7 + f * 0.3);
            let snow = [0.91, 0.95, 0.99];
            let snow_t = (v * 0.8 + g * 0.5 - 0.35).clamp(0.0, 1.0);
            let rgb = lerp3(rock, snow, snow_t * 0.75);
            let off = (py * n + px) * 4;
            pixels[off] = to_u8(rgb[0]);
            pixels[off + 1] = to_u8(rgb[1]);
            pixels[off + 2] = to_u8(rgb[2]);
            pixels[off + 3] = 255;
        }
    }
    if let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) {
        tex.pixels = pixels;
    }
}
