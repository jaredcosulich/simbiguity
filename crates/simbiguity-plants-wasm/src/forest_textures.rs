//! Procedural foliage textures and Beer–Lambert forest-floor light/albedo bakers
//! for [`crate::forest_scene::ForestScene`].

use std::vec;
use std::vec::Vec;

use simbiguity_math::{float, Vec3};
use simbiguity_plants::Forest;
use simbiguity_render::Texture;

/// Deterministic integer hash mapped uniformly into `[0, 1)`.
pub(crate) fn hash_unit(mut x: u32) -> f64 {
    x = x.wrapping_mul(0x9E37_79B1);
    x ^= x >> 16;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    f64::from(x) / 4_294_967_296.0
}

/// Converts a linear reflectance component in `[0, 1]` to an sRGB `u8` texel.
pub(crate) fn linear_to_srgb_u8(v: f64) -> u8 {
    let c = v.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        12.92 * c
    } else {
        1.055 * float::powf(c, 1.0 / 2.4) - 0.055
    };
    (s * 255.0 + 0.5).floor().clamp(0.0, 255.0) as u8
}

/// Periodic bilinear value noise in `[0, 1]` on a `period × period` grid.
fn tile_value_noise(u: f64, v: f64, period: usize, seed: u32) -> f64 {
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

/// Bakes a tileable organic fBm leaf-cluster albedo (`srgb: true`, mean ≈ 0.92
/// so species `Material::color` from PROSPECT leaf optics stays accurate) and a
/// matching tangent-space leaf-cluster normal map (`srgb: false`).
pub(crate) fn build_foliage_textures(size: u32) -> (Texture, Texture) {
    let n = size.max(16) as usize;
    let mut heights = vec![0.0_f64; n * n];
    for y in 0..n {
        let v = y as f64 / n as f64;
        for x in 0..n {
            let u = x as f64 / n as f64;
            let o1 = tile_value_noise(u, v, 6, 0x1A2B_3C4D) - 0.5;
            let o2 = tile_value_noise(u, v, 13, 0x5E6F_7081) - 0.5;
            let o3 = tile_value_noise(u, v, 24, 0x92A3_B4C5) - 0.5;
            heights[y * n + x] = o1 * 0.55 + o2 * 0.30 + o3 * 0.15;
        }
    }
    let mut albedo = Vec::with_capacity(n * n * 4);
    let mut normal = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        let ym = (y + n - 1) % n;
        let yp = (y + 1) % n;
        for x in 0..n {
            let xm = (x + n - 1) % n;
            let xp = (x + 1) % n;
            let h = heights[y * n + x];
            let v = (0.92 + 0.34 * h).clamp(0.58, 1.0);
            let srgb = linear_to_srgb_u8(v);
            albedo.extend_from_slice(&[srgb, srgb, srgb, 255]);

            let dx = (heights[y * n + xp] - heights[y * n + xm]) * 2.4;
            let dy = (heights[yp * n + x] - heights[ym * n + x]) * 2.4;
            let nrm = Vec3::new(-dx, -dy, 1.0).normalize().unwrap_or(Vec3::Z);
            let nx = ((nrm.x * 127.0 + 128.0).round().clamp(0.0, 255.0)) as u8;
            let ny = ((nrm.y * 127.0 + 128.0).round().clamp(0.0, 255.0)) as u8;
            let nz = ((nrm.z * 127.0 + 128.0).round().clamp(0.0, 255.0)) as u8;
            normal.extend_from_slice(&[nx, ny, nz, 255]);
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
            pixels: normal,
            srgb: false,
        },
    )
}

/// Bakes `(width, height, linear_light_rgba, srgb_albedo_rgba)` from
/// [`Forest::floor_light_grid`] and the current `day_of_year`.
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
        ([0.48_f64, 0.38, 0.16], [0.26_f64, 0.18, 0.10])
    } else {
        ([0.28_f64, 0.44, 0.16], [0.19_f64, 0.16, 0.11])
    };

    let mut light_px = Vec::with_capacity(n_cells * 4);
    let mut albedo_px = Vec::with_capacity(n_cells * 4);
    for iz in 0..h as usize {
        for ix in 0..w as usize {
            let idx = iz * (w as usize) + ix;
            let light = grid.get(idx).copied().unwrap_or(1.0).clamp(0.0, 1.0);
            // Exact linear Beer-Lambert I/I0 encoded in R8 (error <= 0.5/255 < 0.002).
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
