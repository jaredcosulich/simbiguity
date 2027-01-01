//! Procedural nocturnal arctic fjord terrain, snow/granite PBR textures,
//! and starry arctic night sky dome positions.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};
use simbiguity_render::{Mesh, Texture};

use crate::fjord_noise::{smoothstep, FjordRowSampler, NoiseZ};
use crate::spectral::SpectralPrimaries;

/// Terrain grid resolution along each axis.
pub(crate) const TERRAIN_N: usize = 64;
/// Terrain albedo texture resolution.
pub(crate) const TERRAIN_TEX_SIZE: u32 = 128;

pub(crate) const X_MIN: f64 = -76.0;
pub(crate) const X_MAX: f64 = 76.0;
pub(crate) const Z_MIN: f64 = -96.0;
pub(crate) const Z_MAX: f64 = 46.0;

#[cfg(test)]
pub(crate) use crate::fjord_noise::fjord_height;

/// Appends standard `n × n` grid triangle indices into `indices`.
pub(crate) fn push_grid_indices(indices: &mut Vec<u32>, n: usize) {
    for iz in 0..(n - 1) {
        for ix in 0..(n - 1) {
            let a = (iz * n + ix) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }
}

/// Builds the snow-capped arctic fjord terrain mesh.
pub(crate) fn build_fjord_terrain_mesh() -> Mesh {
    let n = TERRAIN_N;
    let inv_nm1 = (n - 1) as f64;
    let x_at = |ix: usize| X_MIN + ((ix as f64) / inv_nm1) * (X_MAX - X_MIN);
    let z_at = |iz: usize| Z_MIN + ((iz as f64) / inv_nm1) * (Z_MAX - Z_MIN);

    let mut heights = vec![0.0_f64; n * n];
    for iz in 0..n {
        let mut row = FjordRowSampler::new(z_at(iz));
        let row_off = iz * n;
        for ix in 0..n {
            heights[row_off + ix] = row.height(x_at(ix));
        }
    }

    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    #[inline(never)]
    fn grid_pos(heights: &[f64], ix: usize, iz: usize) -> Vec3 {
        let inv = (TERRAIN_N - 1) as f64;
        let x = X_MIN + ((ix as f64) / inv) * (X_MAX - X_MIN);
        let z = Z_MIN + ((iz as f64) / inv) * (Z_MAX - Z_MIN);
        Vec3::new(x, heights[iz * TERRAIN_N + ix], z)
    }

    for iz in 0..n {
        let v = (iz as f32) / ((n - 1) as f32);
        let iz0 = iz.saturating_sub(1);
        let iz1 = (iz + 1).min(n - 1);
        for ix in 0..n {
            let p = grid_pos(&heights, ix, iz);
            let pl = grid_pos(&heights, ix.saturating_sub(1), iz);
            let pr = grid_pos(&heights, (ix + 1).min(n - 1), iz);
            let pb = grid_pos(&heights, ix, iz0);
            let pf = grid_pos(&heights, ix, iz1);
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);
            let tang = tx.normalize().unwrap_or(Vec3::X);

            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            let u = (ix as f32) / ((n - 1) as f32);
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    push_grid_indices(&mut indices, n);

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Bakes the static arctic snow-and-granite albedo texture (`TERRAIN_TEX_SIZE²`).
pub(crate) fn bake_fjord_terrain_texture(primaries: &SpectralPrimaries) -> Texture {
    let s = TERRAIN_TEX_SIZE as usize;
    let mut heights = vec![0.0_f64; s * s];
    let dx = (X_MAX - X_MIN) / (s as f64);
    let dz = (Z_MAX - Z_MIN) / (s as f64);

    for iy in 0..s {
        let z = Z_MIN + (iy as f64 + 0.5) * dz;
        let mut row = FjordRowSampler::new(z);
        let row_off = iy * s;
        for ix in 0..s {
            let x = X_MIN + (ix as f64 + 0.5) * dx;
            heights[row_off + ix] = row.height(x);
        }
    }

    let mut pixels = vec![255u8; s * s * 4];
    let mut px_chunks = pixels.chunks_exact_mut(4);
    for iy in 0..s {
        let z = Z_MIN + (iy as f64 + 0.5) * dz;
        let iy0 = iy.saturating_sub(1);
        let iy1 = (iy + 1).min(s - 1);
        let mut rock_row = NoiseZ::new(z * 0.55);
        let mut micro_row = NoiseZ::new(z * 1.4 - 4.0);
        for ix in 0..s {
            let x = X_MIN + (ix as f64 + 0.5) * dx;
            let h = heights[iy * s + ix];
            let rock_grain = rock_row.sample(x * 0.55);

            // Dark arctic basalt-granite exposed on steep cliffs & wet shoreline.
            let granite = [
                0.042 + 0.028 * rock_grain,
                0.052 + 0.032 * rock_grain,
                0.074 + 0.038 * rock_grain,
            ];

            let (mut r, mut g, mut b) = (granite[0], granite[1], granite[2]);
            if h > -1.4 {
                let ix0 = ix.saturating_sub(1);
                let ix1 = (ix + 1).min(s - 1);
                let hx = (heights[iy * s + ix1] - heights[iy * s + ix0]) / (2.0 * dx);
                let hz = (heights[iy1 * s + ix] - heights[iy0 * s + ix]) / (2.0 * dz);
                let ny = 1.0 / float::sqrt(1.0 + hx * hx + hz * hz);
                let micro = micro_row.sample(x * 1.4 + 9.0);

                // Cold moonlit arctic snow on gentler slopes and elevated ridges.
                let snow = [
                    0.56 + 0.14 * micro,
                    0.65 + 0.14 * micro,
                    0.78 + 0.12 * micro,
                ];

                let elev_snow = smoothstep(1.2, 6.2, h);
                let slope_snow = smoothstep(0.68, 0.88, ny + 0.10 * (rock_grain - 0.5));
                let snow_blend = float::clamp_f64(elev_snow * (0.18 + 0.82 * slope_snow), 0.0, 1.0);

                // Icy frost rim along the fjord shoreline.
                let shore_ice = (1.0 - smoothstep(0.0, 1.4, float::abs(h))) * 0.45;
                let w_snow = (snow_blend + shore_ice).min(1.0);

                r = r * (1.0 - w_snow) + snow[0] * w_snow;
                g = g * (1.0 - w_snow) + snow[1] * w_snow;
                b = b * (1.0 - w_snow) + snow[2] * w_snow;
            }

            if let Some(px) = px_chunks.next() {
                px[0] = primaries.encode_srgb_u8(r);
                px[1] = primaries.encode_srgb_u8(g);
                px[2] = primaries.encode_srgb_u8(b);
                px[3] = 255;
            }
        }
    }

    Texture {
        width: TERRAIN_TEX_SIZE,
        height: TERRAIN_TEX_SIZE,
        pixels,
        srgb: true,
    }
}

/// Generates deterministic star positions on the upper nocturnal sky dome.
pub(crate) fn build_starfield_positions(seed: u64, count: usize, radius: f64) -> Vec<Vec3> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let az = rng.range(0.0, core::f64::consts::TAU);
        // Uniform on upper sky cap above 6° elevation.
        let sin_el = rng.range(0.10, 0.995);
        let cos_el = float::sqrt((1.0 - sin_el * sin_el).max(0.0));
        let (sa, ca) = float::sin_cos(az);
        out.push(Vec3::new(
            radius * cos_el * ca,
            radius * sin_el,
            radius * cos_el * sa,
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `push_grid_indices` emits `6 * (n - 1)^2` counter-clockwise indices
    /// strictly within `0..n*n` for an `n × n` terrain or water grid.
    #[test]
    fn push_grid_indices_emits_expected_quad_triangles() {
        let mut idx = Vec::new();
        push_grid_indices(&mut idx, 3);
        assert_eq!(idx.len(), 2 * 2 * 6);
        assert!(idx.iter().all(|&i| i < 9));
        assert_eq!(&idx[0..6], &[0, 3, 1, 1, 3, 4]);
    }
}
