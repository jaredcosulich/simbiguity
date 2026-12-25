//! Procedural lichen-to-soot bark albedo and mossy woodland floor textures
//! baked with `simbiguity_texture::Noise` (`fbm`, `warped`) and
//! `simbiguity_plants::SpeciesKind` bark colours.

use std::vec;

use simbiguity_math::float::{clamp_f64, powf};
use simbiguity_plants::SpeciesKind;
use simbiguity_render::{Scene, Texture, TextureId};
use simbiguity_texture::Noise;

/// Dynamic bark texture resolution (`128 × 128` RGBA8 sRGB).
pub const BARK_TEX_SIZE: u32 = 128;

/// Woodland ground texture resolution (`128 × 128` RGBA8 sRGB).
pub const FLOOR_TEX_SIZE: u32 = 128;

/// Allocates a `size × size` sRGB texture pre-filled with a uniform linear RGB
/// colour, used for instanced moth wings (tinted per instance) and subtle
/// shader-lit foliage materials.
pub(crate) fn create_solid_srgb_texture(scene: &mut Scene, linear_rgb: [f64; 3]) -> TextureId {
    let r = linear_to_srgb_u8(linear_rgb[0]);
    let g = linear_to_srgb_u8(linear_rgb[1]);
    let b = linear_to_srgb_u8(linear_rgb[2]);
    let mut pixels = vec![0u8; 4 * 4 * 4];
    for chunk in pixels.chunks_exact_mut(4) {
        chunk[0] = r;
        chunk[1] = g;
        chunk[2] = b;
        chunk[3] = 255;
    }
    scene.add_texture(Texture {
        width: 4,
        height: 4,
        pixels,
        srgb: true,
    })
}

/// Bakes a symmetric `64 × 64` sRGB *Biston betularia* peppered wing pattern
/// (pale ivory wing membrane dappled with irregular charcoal speckles and wavy
/// dark crosslines). Multiplied by each morph's instance tint, *typica* blends
/// naturally against lichen bark while *carbonaria* reads velvety melanic.
#[inline(never)]
pub(crate) fn create_peppered_moth_wing_texture(scene: &mut Scene, seed: u64) -> TextureId {
    let size = 64usize;
    let mut pixels = vec![0u8; size * size * 4];
    for py in 0..size {
        let v = py as f32 / size as f32;
        for px in 0..size {
            let u = px as f32 / size as f32;
            let du = (u - 0.5).abs() * 2.0;
            let sym_x = (du * 31.0) as u64;
            let mut h = sym_x.wrapping_mul(0x9e37_79b9_7f4a_7c15)
                ^ (py as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9)
                ^ seed;
            h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            let rnd = ((h >> 40) as f32) / 16_777_215.0;
            let wave = ((v * 18.85 + du * core::f32::consts::TAU).sin()) * 0.05;
            let b1 = (1.0 - ((du - 0.38 + wave).abs() / 0.065).min(1.0)) * 0.52;
            let b2 = (1.0 - ((du - 0.72 - wave).abs() / 0.055).min(1.0)) * 0.44;
            let body = ((0.12 - du) / 0.12).clamp(0.0, 1.0) * 0.30;
            let speck = if rnd > 0.74 { (rnd - 0.74) * 2.6 } else { 0.0 };
            let dark = (speck + b1 + b2 + body).clamp(0.0, 0.84);
            let tone = (242.0 - dark * 195.0) as u8;
            let idx = (py * size + px) * 4;
            pixels[idx] = tone;
            pixels[idx + 1] = tone.saturating_sub(3);
            pixels[idx + 2] = tone.saturating_sub(9);
            pixels[idx + 3] = 255;
        }
    }
    scene.add_texture(Texture {
        width: size as u32,
        height: size as u32,
        pixels,
        srgb: true,
    })
}

/// Allocates and bakes a dappled birch or oak woodland canopy foliage texture.
pub(crate) fn create_foliage_texture(
    scene: &mut Scene,
    species: SpeciesKind,
    seed: u64,
) -> TextureId {
    let size = 32usize;
    let noise = Noise::new(seed);
    let (light, dark) = if species == SpeciesKind::Birch {
        ([0.28, 0.43, 0.20], [0.16, 0.28, 0.12])
    } else {
        ([0.21, 0.35, 0.16], [0.11, 0.22, 0.09])
    };
    let mut pixels = vec![0u8; size * size * 4];
    for py in 0..size {
        let v = py as f64 / size as f64;
        for px in 0..size {
            let u = px as f64 / size as f64;
            let f = clamp_f64(0.5 + 0.55 * noise.fbm(u, v, 6, 6, 3, 0.5), 0.0, 1.0);
            let col = lerp_rgb(dark, light, f);
            let idx = (py * size + px) * 4;
            pixels[idx] = linear_to_srgb_u8(col[0]);
            pixels[idx + 1] = linear_to_srgb_u8(col[1]);
            pixels[idx + 2] = linear_to_srgb_u8(col[2]);
            pixels[idx + 3] = 255;
        }
    }
    scene.add_texture(Texture {
        width: size as u32,
        height: size as u32,
        pixels,
        srgb: true,
    })
}

/// Allocates a blank `size × size` sRGB texture in `scene`.
pub(crate) fn create_srgb_texture(scene: &mut Scene, size: u32) -> TextureId {
    let pixels = vec![128u8; (size * size * 4) as usize];
    scene.add_texture(Texture {
        width: size,
        height: size,
        pixels,
        srgb: true,
    })
}

#[inline]
fn lerp_rgb(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    let u = clamp_f64(t, 0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * u,
        a[1] + (b[1] - a[1]) * u,
        a[2] + (b[2] - a[2]) * u,
    ]
}

#[inline]
fn linear_to_srgb_u8(linear: f64) -> u8 {
    let c = clamp_f64(linear, 0.0, 1.0);
    let srgb = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * powf(c, 1.0 / 2.4) - 0.055
    };
    (clamp_f64(srgb, 0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Bakes a birch or oak bark texture whose pale foliose-lichen patches shrink
/// and blacken under coal `soot ∈ [0, 1]`.
pub(crate) fn bake_bark_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    species: SpeciesKind,
    soot: f64,
    seed: u64,
) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let n = BARK_TEX_SIZE as usize;
    let soot = clamp_f64(soot, 0.0, 1.0);
    let noise_grain = Noise::new(seed);
    let noise_lichen = Noise::new(seed ^ 0x51a7_9b3d);

    let sp = species.species();
    let base_bark = [
        f64::from(sp.bark_color[0]),
        f64::from(sp.bark_color[1]),
        f64::from(sp.bark_color[2]),
    ];

    // Clean pale bark & foliose lichen palette vs soot-coated coal bark.
    let clean_base = if species == SpeciesKind::Birch {
        lerp_rgb(base_bark, [0.56, 0.55, 0.50], 0.35)
    } else {
        lerp_rgb(base_bark, [0.36, 0.35, 0.31], 0.55)
    };
    let lichen_color = [0.60, 0.63, 0.54]; // pale sage-cream foliose lichen
    let fissure_color = [0.07, 0.065, 0.06];
    let soot_black = [0.032, 0.032, 0.036];
    let soot_highlight = [0.085, 0.082, 0.085];

    let lichen_health = clamp_f64(1.0 - soot * 1.45, 0.0, 1.0);

    for py in 0..n {
        let v = py as f64 / n as f64;
        for px in 0..n {
            let u = px as f64 / n as f64;

            // Vertical bark ridges (oak) or horizontal lenticels (birch).
            let grain = if species == SpeciesKind::Birch {
                noise_grain.warped(u, v, 3, 14, 3, 0.5, 0.14)
            } else {
                noise_grain.warped(u, v, 10, 4, 4, 0.52, 0.18)
            };
            let fine = noise_grain.fbm(u, v, 16, 16, 3, 0.5);
            let ridge = clamp_f64(0.5 + 0.45 * grain + 0.15 * fine, 0.0, 1.0);

            let mut col = lerp_rgb(fissure_color, clean_base, 0.35 + 0.65 * ridge);

            // Foliose lichen rosettes flourish on clean bark and vanish under soot.
            let lichen_n = noise_lichen.fbm(u, v, 6, 6, 4, 0.55);
            let lichen_mask = clamp_f64((lichen_n + 0.18) * 2.2, 0.0, 1.0) * lichen_health;
            col = lerp_rgb(col, lichen_color, lichen_mask * 0.82);

            // Soot deposition darkens both ridges and crevices toward coal-black.
            let soot_var = clamp_f64(0.5 + 0.5 * fine, 0.0, 1.0);
            let soot_col = lerp_rgb(soot_black, soot_highlight, soot_var * (0.4 + 0.6 * ridge));
            let soot_cover = clamp_f64(powf(soot, 0.85), 0.0, 1.0);
            col = lerp_rgb(col, soot_col, soot_cover * 0.94);

            let idx = (py * n + px) * 4;
            tex.pixels[idx] = linear_to_srgb_u8(col[0]);
            tex.pixels[idx + 1] = linear_to_srgb_u8(col[1]);
            tex.pixels[idx + 2] = linear_to_srgb_u8(col[2]);
            tex.pixels[idx + 3] = 255;
        }
    }
}

/// Bakes a dappled English woodland floor texture (moss + leaf litter) that
/// subtly darkens under heavy industrial soot fallout.
pub(crate) fn bake_floor_texture(scene: &mut Scene, tex_id: TextureId, soot: f64, seed: u64) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let n = FLOOR_TEX_SIZE as usize;
    let soot = clamp_f64(soot, 0.0, 1.0);
    let noise = Noise::new(seed);

    let moss = [0.16, 0.27, 0.11];
    let litter = [0.24, 0.19, 0.11];
    let soot_soil = [0.06, 0.055, 0.052];

    for py in 0..n {
        let v = py as f64 / n as f64;
        for px in 0..n {
            let u = px as f64 / n as f64;
            let f = clamp_f64(0.5 + 0.55 * noise.fbm(u, v, 8, 8, 4, 0.52), 0.0, 1.0);
            let mut col = lerp_rgb(litter, moss, f);
            col = lerp_rgb(col, soot_soil, soot * 0.68);
            let idx = (py * n + px) * 4;
            tex.pixels[idx] = linear_to_srgb_u8(col[0]);
            tex.pixels[idx + 1] = linear_to_srgb_u8(col[1]);
            tex.pixels[idx + 2] = linear_to_srgb_u8(col[2]);
            tex.pixels[idx + 3] = 255;
        }
    }
}
