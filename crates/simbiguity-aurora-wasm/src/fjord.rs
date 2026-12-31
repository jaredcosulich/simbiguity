//! Procedural nocturnal arctic fjord terrain, snow/granite PBR textures,
//! and starry arctic night sky dome positions.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};
use simbiguity_render::{Mesh, Texture};

use crate::spectral::linear_to_srgb_u8;

/// Terrain grid resolution along each axis.
pub(crate) const TERRAIN_N: usize = 64;
/// Terrain albedo texture resolution.
pub(crate) const TERRAIN_TEX_SIZE: u32 = 128;

const X_MIN: f64 = -76.0;
const X_MAX: f64 = 76.0;
const Z_MIN: f64 = -96.0;
const Z_MAX: f64 = 46.0;

/// Deterministic 2D hash in `[0, 1]`.
#[inline]
fn hash2(ix: i32, iz: i32) -> f64 {
    let mut n = (ix.wrapping_mul(374_761_393)) ^ (iz.wrapping_mul(668_265_263)) ^ 0x5bf0_3635;
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    let u = (n ^ (n >> 16)) as u32;
    f64::from(u) / f64::from(u32::MAX)
}

/// Smooth value noise in `[0, 1]`.
fn value_noise(x: f64, z: f64) -> f64 {
    let fx = float::floor(x);
    let fz = float::floor(z);
    let ix = fx as i32;
    let iz = fz as i32;
    let tx = x - fx;
    let tz = z - fz;
    let ux = tx * tx * (3.0 - 2.0 * tx);
    let uz = tz * tz * (3.0 - 2.0 * tz);

    let a = hash2(ix, iz);
    let b = hash2(ix + 1, iz);
    let c = hash2(ix, iz + 1);
    let d = hash2(ix + 1, iz + 1);
    let ab = a + (b - a) * ux;
    let cd = c + (d - c) * ux;
    ab + (cd - ab) * uz
}

/// Multi-octave ridged mountain noise in `[0, 1]`.
fn ridged_fbm(x: f64, z: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 0.55;
    let mut freq = 1.0;
    let mut norm = 0.0;
    for _ in 0..4 {
        let n = value_noise(x * freq, z * freq);
        let ridge = 1.0 - float::abs(2.0 * n - 1.0);
        sum += amp * ridge * ridge;
        norm += amp;
        freq *= 2.07;
        amp *= 0.48;
    }
    sum / norm
}

/// Smoothstep in `[0, 1]`.
#[inline]
fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = float::clamp_f64((x - edge0) / (edge1 - edge0), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Procedural arctic fjord elevation `y(x, z)` in scene units (water surface is `y = 0`).
pub(crate) fn fjord_height(x: f64, z: f64) -> f64 {
    // Gently meandering glacial fjord channel centreline.
    let channel_cx = 4.2 * float::sin(z * 0.042) - 2.5 * float::cos(z * 0.019);
    let dx = float::abs(x - channel_cx);

    // Channel opens wider near camera (z > 0) and narrows into a dramatic cirque near z = -62.
    let half_width = 12.5 + 5.0 * smoothstep(-58.0, 26.0, z);
    let wall = smoothstep(half_width * 0.72, half_width + 26.0, dx);

    // Distant fjord headwall / glacial mountain backdrop closing the far horizon.
    let headwall = smoothstep(-52.0, -86.0, z);

    // Keep immediate camera foreground open water so the fjord stretches away dramatically.
    let foreground_clear = 1.0 - 0.85 * smoothstep(22.0, 44.0, z);

    let ridge = ridged_fbm(x * 0.048 + 3.1, z * 0.048 - 1.7);
    let detail = value_noise(x * 0.14 - 5.2, z * 0.14 + 2.4);

    let flank_h = wall * (10.5 + 15.5 * ridge + 3.2 * detail) * foreground_clear;
    let back_h = headwall * (8.5 + 10.5 * ridge + 2.2 * detail);
    let mountain_h = flank_h.max(back_h);

    // Underwater fjord trough drops cleanly below y = 0 so water meets rocky cliffs crisply.
    if mountain_h < 0.35 {
        -2.8 + 3.0 * (mountain_h / 0.35)
    } else {
        mountain_h - 0.35
    }
}

/// Builds the snow-capped arctic fjord terrain mesh.
pub(crate) fn build_fjord_terrain_mesh() -> Mesh {
    let n = TERRAIN_N;
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let pos_at = |ix: usize, iz: usize| -> Vec3 {
        let u = (ix as f64) / ((n - 1) as f64);
        let v = (iz as f64) / ((n - 1) as f64);
        let x = X_MIN + u * (X_MAX - X_MIN);
        let z = Z_MIN + v * (Z_MAX - Z_MIN);
        Vec3::new(x, fjord_height(x, z), z)
    };

    for iz in 0..n {
        for ix in 0..n {
            let p = pos_at(ix, iz);
            let pl = pos_at(ix.saturating_sub(1), iz);
            let pr = pos_at((ix + 1).min(n - 1), iz);
            let pb = pos_at(ix, iz.saturating_sub(1));
            let pf = pos_at(ix, (iz + 1).min(n - 1));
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
            let v = (iz as f32) / ((n - 1) as f32);
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    for iz in 0..(n - 1) {
        for ix in 0..(n - 1) {
            let a = (iz * n + ix) as u32;
            let b = a + 1;
            let c = a + n as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Bakes the static arctic snow-and-granite albedo texture (`TERRAIN_TEX_SIZE²`).
pub(crate) fn bake_fjord_terrain_texture() -> Texture {
    let s = TERRAIN_TEX_SIZE as usize;
    let mut heights = vec![0.0_f64; s * s];
    let dx = (X_MAX - X_MIN) / (s as f64);
    let dz = (Z_MAX - Z_MIN) / (s as f64);

    for iy in 0..s {
        let z = Z_MIN + (iy as f64 + 0.5) * dz;
        for ix in 0..s {
            let x = X_MIN + (ix as f64 + 0.5) * dx;
            heights[iy * s + ix] = fjord_height(x, z);
        }
    }

    let mut pixels = vec![255u8; s * s * 4];
    let mut px_chunks = pixels.chunks_exact_mut(4);
    for iy in 0..s {
        let z = Z_MIN + (iy as f64 + 0.5) * dz;
        let iy0 = iy.saturating_sub(1);
        let iy1 = (iy + 1).min(s - 1);
        for ix in 0..s {
            let x = X_MIN + (ix as f64 + 0.5) * dx;
            let ix0 = ix.saturating_sub(1);
            let ix1 = (ix + 1).min(s - 1);

            let h = heights[iy * s + ix];
            let hx = (heights[iy * s + ix1] - heights[iy * s + ix0]) / (2.0 * dx);
            let hz = (heights[iy1 * s + ix] - heights[iy0 * s + ix]) / (2.0 * dz);
            let ny = 1.0 / float::sqrt(1.0 + hx * hx + hz * hz);
            let rock_grain = value_noise(x * 0.55, z * 0.55);
            let micro = value_noise(x * 1.4 + 9.0, z * 1.4 - 4.0);

            // Dark arctic basalt-granite exposed on steep cliffs & wet shoreline.
            let granite = [
                0.042 + 0.028 * rock_grain,
                0.052 + 0.032 * rock_grain,
                0.074 + 0.038 * rock_grain,
            ];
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

            let r = granite[0] * (1.0 - w_snow) + snow[0] * w_snow;
            let g = granite[1] * (1.0 - w_snow) + snow[1] * w_snow;
            let b = granite[2] * (1.0 - w_snow) + snow[2] * w_snow;

            if let Some(px) = px_chunks.next() {
                px[0] = linear_to_srgb_u8(r);
                px[1] = linear_to_srgb_u8(g);
                px[2] = linear_to_srgb_u8(b);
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
