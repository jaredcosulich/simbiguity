//! Procedural furrowed bark textures, shared deterministic noise/sRGB
//! helpers, and Beer–Lambert forest-floor light/albedo bakers for
//! [`crate::forest_scene::ForestScene`].
//!
//! Botanical leaf-card texture bakers live in [`crate::forest_foliage_tex`].

use std::vec::Vec;

use simbiguity_math::float;
use simbiguity_plants::Forest;
use simbiguity_render::Texture;

use crate::forest_foliage_tex::build_neutral_detail_texture;

/// Deterministic integer hash mapped uniformly into `[0, 1)`.
pub(crate) fn hash_unit(mut x: u32) -> f64 {
    x = x.wrapping_mul(0x9E37_79B1);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    f64::from(x) / 4_294_967_296.0
}

/// Converts a linear reflectance component in `[0, 1]` to an sRGB `u8` texel.
#[inline(never)]
pub(crate) fn linear_to_srgb_u8(v: f64) -> u8 {
    (simbiguity_render::tonemap::srgb_encode(v).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Periodic bilinear value noise in `[0, 1]` on a `period × period` grid.
#[inline(never)]
pub(crate) fn tile_value_noise(u: f64, v: f64, period: usize, seed: u32) -> f64 {
    let p = period.max(2);
    let gx = u * p as f64;
    let gy = v * p as f64;
    let ix = float::floor(gx) as usize % p;
    let iy = float::floor(gy) as usize % p;
    let fx = gx - float::floor(gx);
    let fy = gy - float::floor(gy);
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let ix1 = (ix + 1) % p;
    let iy1 = (iy + 1) % p;
    let h = |x: usize, y: usize| {
        hash_unit(
            ((x as u32).wrapping_mul(374761393)) ^ ((y as u32).wrapping_mul(668265263)) ^ seed,
        )
    };
    let n00 = h(ix, iy);
    let n10 = h(ix1, iy);
    let n01 = h(ix, iy1);
    let n11 = h(ix1, iy1);
    let nx0 = n00 + (n10 - n00) * sx;
    let nx1 = n01 + (n11 - n01) * sx;
    nx0 + (nx1 - nx0) * sy
}

/// Bakes a packed 3-texture furrowed tree bark set (`albedo+height`,
/// `packed_surface NxyRAO`, `detail`) matching `site/assets/materials/bark.*.sbtex`.
#[inline(never)]
pub(crate) fn build_bark_packed_textures(size: u32) -> (Texture, Texture, Texture) {
    let n = size.max(32) as usize;
    let mut albedo = Vec::with_capacity(n * n * 4);
    let mut surface = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        let v = y as f64 / n as f64;
        for x in 0..n {
            let u = x as f64 / n as f64;
            let warp = (tile_value_noise(u, v, 6, 0xBA2C_0001) - 0.5) * 0.08;
            let phi = ((u + warp) * 14.0) * core::f64::consts::TAU;
            let (sp, cp) = float::sin_cos(phi);
            let fine = tile_value_noise(u, v, 24, 0xBA2C_0003);
            let h = ((0.5 + 0.5 * cp) * 0.65 + fine * 0.35).clamp(0.0, 1.0);
            let lum = (0.36 + 0.42 * h).clamp(0.18, 0.88);
            albedo.extend_from_slice(&[
                linear_to_srgb_u8(lum * 1.04),
                linear_to_srgb_u8(lum * 0.96),
                linear_to_srgb_u8(lum * 0.86),
                (h * 255.0 + 0.5) as u8,
            ]);
            let nx = (128.5 + sp * 78.0).clamp(0.0, 255.0) as u8;
            let ny = (128.5 + (fine - 0.5) * 44.0).clamp(0.0, 255.0) as u8;
            let rough = ((0.94 - 0.14 * h) * 255.0) as u8;
            let ao = ((0.55 + 0.45 * h) * 255.0) as u8;
            surface.extend_from_slice(&[nx, ny, rough, ao]);
        }
    }
    (
        Texture {
            width: n as u32,
            height: n as u32,
            pixels: albedo,
            srgb: true,
        },
        Texture {
            width: n as u32,
            height: n as u32,
            pixels: surface,
            srgb: false,
        },
        build_neutral_detail_texture(0xBA2C_DE7A),
    )
}

/// Bakes `(width, height, linear_light_rgba, srgb_albedo_rgba)` from
/// [`Forest::floor_light_grid`] and the current `day_of_year`.
#[inline(never)]
pub(crate) fn bake_floor_textures(
    forest: &Forest,
    day_of_year: f64,
) -> (u32, u32, Vec<u8>, Vec<u8>) {
    let (nx, nz) = forest.grid_dims();
    let grid = forest.floor_light_grid();
    let w = (nx as u32).max(1);
    let h = (nz as u32).max(1);
    let n_cells = (w as usize) * (h as usize);

    let is_autumn = (255.0..=330.0).contains(&day_of_year);
    let is_winter = !(80.0..=330.0).contains(&day_of_year);

    let (sunlit_rgb, shaded_rgb) = if is_winter {
        ([0.42_f64, 0.40, 0.34], [0.22_f64, 0.21, 0.18])
    } else if is_autumn {
        ([0.46_f64, 0.34, 0.14], [0.24_f64, 0.16, 0.09])
    } else {
        ([0.24_f64, 0.39, 0.13], [0.16_f64, 0.14, 0.09])
    };

    let mut light_px = Vec::with_capacity(n_cells * 4);
    let mut albedo_px = Vec::with_capacity(n_cells * 4);
    for iz in 0..h as usize {
        for ix in 0..w as usize {
            let idx = iz * (w as usize) + ix;
            let light = grid.get(idx).copied().unwrap_or(1.0).clamp(0.0, 1.0);
            let l_u8 = (light * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8;
            let rough_u8 = (232.0 - 24.0 * (1.0 - light)).round().clamp(160.0, 250.0) as u8;
            light_px.extend_from_slice(&[l_u8, rough_u8, 0, 255]);

            let n = (hash_unit(((ix as u32) * 73856093) ^ ((iz as u32) * 19349663)) - 0.5) * 0.06;
            let t = float::sqrt(light);
            let r = (shaded_rgb[0] + (sunlit_rgb[0] - shaded_rgb[0]) * t + n).clamp(0.04, 0.95);
            let g = (shaded_rgb[1] + (sunlit_rgb[1] - shaded_rgb[1]) * t + n).clamp(0.04, 0.95);
            let b =
                (shaded_rgb[2] + (sunlit_rgb[2] - shaded_rgb[2]) * t + n * 0.5).clamp(0.03, 0.95);
            albedo_px.extend_from_slice(&[
                linear_to_srgb_u8(r),
                linear_to_srgb_u8(g),
                linear_to_srgb_u8(b),
                255,
            ]);
        }
    }
    (w, h, light_px, albedo_px)
}
