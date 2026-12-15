//! Procedural PBR albedo and electrostatic potential (`φ`) texture bakers.

use alloc::vec;

use simbiguity_core::Simulation;
use simbiguity_lightning::Discharge;
use simbiguity_math::float::{cos, sin, sqrt};
use simbiguity_render::Texture;

use crate::geometry::{hash_u64, lerp_rgb, to_u8};

/// Procedural valley terrain texture resolution (pixels per side).
const TERRAIN_TEX_SIZE: u32 = 128;
/// Procedural oak plank texture resolution (pixels per side).
const WOOD_TEX_SIZE: u32 = 128;
/// Procedural electrostatic potential (`φ`) curtain texture resolution.
const FIELD_TEX_SIZE: u32 = 64;

/// Bakes a procedural sRGB storm-valley ground texture: dark rain-soaked meadow,
/// wet cobblestone village square around the church, winding wet road, and dark
/// woodland hillsides.
pub(crate) fn build_storm_terrain_texture(half_extent: f64) -> Texture {
    let size = TERRAIN_TEX_SIZE;
    let span = 2.0 * half_extent;
    let mut pixels = vec![0u8; (size * size * 4) as usize];

    let cobble_dark = [0.22, 0.24, 0.27];
    let cobble_light = [0.34, 0.36, 0.40];
    let grass_wet = [0.14, 0.21, 0.13];
    let meadow_wet = [0.19, 0.25, 0.14];
    let forest_dark = [0.09, 0.14, 0.10];

    for tz in 0..size {
        let v = tz as f64 / (size - 1) as f64;
        let z = -half_extent + v * span;
        for tx in 0..size {
            let u = tx as f64 / (size - 1) as f64;
            let x = -half_extent + u * span;
            let r = sqrt(x * x + z * z);
            let grain = 0.025 * hash_u64(u64::from(tx), u64::from(tz));
            let patch = 0.5 + 0.5 * sin(x * 0.06 + 0.4) * cos(z * 0.05 - 0.3);
            let mut rgb = lerp_rgb(grass_wet, meadow_wet, patch);

            let hill_mix = ((r - 58.0) / 55.0).clamp(0.0, 1.0);
            rgb = lerp_rgb(rgb, forest_dark, hill_mix * 0.75);

            let road_dist = (z - 12.0 * sin(x * 0.045)).abs();
            let in_square = r < 26.0;
            let on_road = road_dist < 4.5 && r < 95.0;
            if in_square || on_road {
                let stone_pat = 0.5 + 0.5 * sin(x * 2.1) * cos(z * 2.1);
                let cobble = lerp_rgb(cobble_dark, cobble_light, stone_pat);
                let blend = if in_square {
                    ((26.0 - r) / 5.0).clamp(0.0, 1.0)
                } else {
                    ((4.5 - road_dist) / 1.8).clamp(0.0, 1.0)
                };
                rgb = lerp_rgb(rgb, cobble, blend * 0.90);
            }

            let off = ((tz * size + tx) * 4) as usize;
            pixels[off] = to_u8(rgb[0] + grain);
            pixels[off + 1] = to_u8(rgb[1] + grain);
            pixels[off + 2] = to_u8(rgb[2] + grain);
            pixels[off + 3] = 255;
        }
    }

    Texture {
        width: size,
        height: size,
        pixels,
        srgb: true,
    }
}

/// Bakes a procedural sRGB oak timber plank texture for the Lichtenberg preset.
pub(crate) fn build_wood_texture() -> Texture {
    let size = WOOD_TEX_SIZE;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    let light_oak = [0.64, 0.44, 0.25];
    let dark_grain = [0.36, 0.22, 0.11];

    for tz in 0..size {
        let v = tz as f64 / (size - 1) as f64;
        for tx in 0..size {
            let u = tx as f64 / (size - 1) as f64;
            let wave = sin(
                (v * 26.0 + 0.35 * sin(u * 9.0) + 0.18 * cos(u * 21.0 + v * 4.0))
                    * core::f64::consts::PI,
            );
            let rings = 0.5 + 0.5 * wave;
            let fine = 0.03 * hash_u64(u64::from(tx), u64::from(tz));
            let rgb = lerp_rgb(dark_grain, light_oak, rings.powf(0.65));
            let off = ((tz * size + tx) * 4) as usize;
            pixels[off] = to_u8(rgb[0] + fine);
            pixels[off + 1] = to_u8(rgb[1] + fine);
            pixels[off + 2] = to_u8(rgb[2] + fine);
            pixels[off + 3] = 255;
        }
    }

    Texture {
        width: size,
        height: size,
        pixels,
        srgb: true,
    }
}

/// Bakes an electrostatic potential (`φ`) heatmap texture from the active discharge.
pub(crate) fn build_potential_texture(discharge: &Discharge) -> Texture {
    let size = FIELD_TEX_SIZE;
    let st = discharge.state();
    let w = st.width.max(1);
    let h = st.height.max(1);
    let d = st.depth.max(1);
    let pots = discharge.potentials();
    let mid_z = d / 2;
    let mut pixels = vec![0u8; (size * size * 4) as usize];

    for ty in 0..size {
        let gy = ((ty as usize * h) / size as usize).min(h - 1);
        for tx in 0..size {
            let gx = ((tx as usize * w) / size as usize).min(w - 1);
            let idx = (mid_z * h + gy) * w + gx;
            let phi = pots.get(idx).copied().unwrap_or(0.5).clamp(0.0, 1.0);
            let r = 0.08 + 0.88 * phi.powf(1.4);
            let g = 0.14 + 0.66 * sin(phi * core::f64::consts::PI * 0.85);
            let b = 0.38 + 0.58 * (1.0 - phi);
            let off = ((ty * size + tx) * 4) as usize;
            pixels[off] = to_u8(r);
            pixels[off + 1] = to_u8(g);
            pixels[off + 2] = to_u8(b);
            pixels[off + 3] = 255;
        }
    }

    Texture {
        width: size,
        height: size,
        pixels,
        srgb: true,
    }
}
