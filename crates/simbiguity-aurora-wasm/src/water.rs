//! Calm icy arctic fjord water mesh, capillary-ripple normal map, and live
//! Fresnel-weighted spectral aurora water reflection baker.

use std::vec;
use std::vec::Vec;

use simbiguity_aurora::AuroraCurtainSim;
use simbiguity_core::Simulation;
use simbiguity_math::{float, Vec3};
use simbiguity_render::{Mesh, Texture};

use crate::spectral::{linear_to_srgb_u8, SpectralPrimaries};

/// Water reflection texture resolution.
pub(crate) const WATER_TEX_SIZE: u32 = 96;
/// Water ripple normal map resolution.
pub(crate) const WATER_NORM_SIZE: u32 = 64;

const WATER_X0: f64 = -48.0;
const WATER_X1: f64 = 48.0;
const WATER_Z0: f64 = -78.0;
const WATER_Z1: f64 = 46.0;

/// Builds the calm icy fjord water surface mesh at `y = 0.0`.
pub(crate) fn build_fjord_water_mesh() -> Mesh {
    let n = 48usize;
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    for iz in 0..n {
        let v = (iz as f64) / ((n - 1) as f64);
        let z = WATER_Z0 + v * (WATER_Z1 - WATER_Z0);
        for ix in 0..n {
            let u = (ix as f64) / ((n - 1) as f64);
            let x = WATER_X0 + u * (WATER_X1 - WATER_X0);
            vertices.extend_from_slice(&[x as f32, 0.0, z as f32, 0.0, 1.0, 0.0]);
            surface.extend_from_slice(&[u as f32, v as f32, 1.0, 0.0, 0.0, 1.0]);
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

/// Bakes a gentle icy-water tangent-space ripple normal map (`WATER_NORM_SIZE²`).
pub(crate) fn bake_water_normal_map() -> Texture {
    let s = WATER_NORM_SIZE as usize;
    let mut pixels = vec![128u8; s * s * 4];
    for iy in 0..s {
        let v = (iy as f64) / (s as f64) * core::f64::consts::TAU;
        for ix in 0..s {
            let u = (ix as f64) / (s as f64) * core::f64::consts::TAU;
            // Gentle calm-fjord capillary ripples (stronger across-fjord ridges).
            let dx = 0.032 * float::cos(u * 4.0 + v * 2.0) + 0.020 * float::sin(u * 9.0 - v * 5.0);
            let dz = 0.055 * float::cos(v * 7.0 + u * 1.0) + 0.030 * float::sin(v * 13.0 + u * 3.0);
            let inv = 1.0 / float::sqrt(dx * dx + dz * dz + 1.0);
            let nx = (-dx * inv) * 0.5 + 0.5;
            let ny = (-dz * inv) * 0.5 + 0.5;
            let nz = inv * 0.5 + 0.5;
            let idx = (iy * s + ix) * 4;
            pixels[idx] = float::clamp_f64(nx * 255.0, 0.0, 255.0) as u8;
            pixels[idx + 1] = float::clamp_f64(ny * 255.0, 0.0, 255.0) as u8;
            pixels[idx + 2] = float::clamp_f64(nz * 255.0, 0.0, 255.0) as u8;
            pixels[idx + 3] = 255;
        }
    }
    Texture {
        width: WATER_NORM_SIZE,
        height: WATER_NORM_SIZE,
        pixels,
        srgb: false,
    }
}

/// Bakes the live Fresnel-rippled aurora reflection onto the icy fjord water
/// surface texture (`WATER_TEX_SIZE²`), driven directly by `AuroraCurtainSim`'s
/// live fold geometry and altitude-layered spectral emission.
pub(crate) fn bake_water_reflection_texture(
    tex: &mut Texture,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
    eye: Vec3,
) {
    let s = WATER_TEX_SIZE as usize;
    if tex.pixels.len() != s * s * 4 {
        tex.pixels.resize(s * s * 4, 255);
        tex.width = WATER_TEX_SIZE;
        tex.height = WATER_TEX_SIZE;
    }

    let state = sim.state();
    let rays = &state.rays;
    let n_rays = rays.len();
    if n_rays < 2 {
        return;
    }
    let model = state.emission_model();
    let t = state.time_s;

    // Precompute column-integrated spectral colour along each curtain ray at
    // 3 altitude strata so water reflection stays fast (<0.5 ms) while
    // faithfully tracking every fold, green core, crimson crown, and violet fringe.
    let mut ray_rgb_low = Vec::with_capacity(n_rays);
    let mut ray_rgb_mid = Vec::with_capacity(n_rays);
    let mut ray_rgb_high = Vec::with_capacity(n_rays);
    for ray in rays {
        let boost = 1.0 + 0.45 * ray.fold_curl + 0.55 * state.substorm_pulse;
        let f = ray.flux * boost;
        ray_rgb_low.push(primaries.emission_to_linear_rgb(&model.sample(102.0, f)));
        ray_rgb_mid.push(primaries.emission_to_linear_rgb(&model.sample(126.0, f)));
        ray_rgb_high.push(primaries.emission_to_linear_rgb(&model.sample(235.0, f)));
    }

    let curtain_z0 = -26.0;
    let curtain_scale = 0.65;

    for iy in 0..s {
        let v = (iy as f64 + 0.5) / (s as f64);
        let wz = WATER_Z0 + v * (WATER_Z1 - WATER_Z0);
        for ix in 0..s {
            let u = (ix as f64 + 0.5) / (s as f64);
            let wx = WATER_X0 + u * (WATER_X1 - WATER_X0);

            // Reflected view ray off calm icy water with organic multi-scale ripple shimmer.
            let view = Vec3::new(wx - eye.x, -eye.y, wz - eye.z);
            let vlen = view.length().max(1e-6);
            let vdir = view * (1.0 / vlen);
            let cos_theta = (-vdir.y).clamp(0.02, 1.0);
            // Schlick Fresnel for calm icy water, luminous at fjord viewing angles.
            let fresnel = 0.22 + 0.78 * float::powf(1.0 - cos_theta, 2.2);

            let ripple_x = 1.4 * float::sin(wz * 0.47 + wx * 0.18 + t * 1.3)
                + 0.7 * float::cos(wx * 0.53 - wz * 0.31 - t * 1.1);
            let ripple_z = 2.0 * float::cos(wz * 0.72 + wx * 0.23 - t * 1.6)
                + 0.9 * float::sin(wx * 0.41 + wz * 1.17 + t * 0.9);

            // Intersect reflected ray with aurora sky altitude bands.
            let refl_y = (-vdir.y).max(0.11);
            let mut accum = [0.006, 0.012, 0.028]; // Deep dark icy arctic water base

            let sample_band =
                |sky_y: f64, palette: &[[f64; 3]], weight: f64, acc: &mut [f64; 3]| {
                    let dist = (sky_y / refl_y).min(125.0);
                    let hx = wx + vdir.x * dist + ripple_x;
                    let hz = wz + vdir.z * dist + ripple_z;
                    let cu = float::clamp_f64((hx / (state.span * curtain_scale)) + 0.5, 0.0, 1.0);
                    let ri = ((cu * ((n_rays - 1) as f64)) as usize).min(n_rays - 1);
                    let cz = curtain_z0 + rays[ri].z * curtain_scale;
                    let dz = hz - cz;
                    let env = float::exp(-(dz * dz) / (2.0 * 24.0 * 24.0));
                    let ri2 = (n_rays - 1 - ri).min(n_rays - 1);
                    let cz2 = -48.0 + rays[ri2].z * curtain_scale * 0.85;
                    let dz2 = hz - cz2;
                    let env2 = 0.82 * float::exp(-(dz2 * dz2) / (2.0 * 26.0 * 26.0));
                    let total_env = (env + env2) * weight;
                    let c = palette[ri];
                    acc[0] += c[0] * total_env;
                    acc[1] += c[1] * total_env;
                    acc[2] += c[2] * total_env;
                };

            sample_band(17.0, &ray_rgb_low, 0.55 * fresnel, &mut accum);
            sample_band(24.0, &ray_rgb_mid, 1.15 * fresnel, &mut accum);
            sample_band(34.0, &ray_rgb_high, 0.95 * fresnel, &mut accum);

            // Organic icy ripple shimmer breaking the aurora mirror reflection softly.
            let shimmer = 0.72
                + 0.16 * float::sin(wz * 1.35 + wx * 0.42 - t * 1.9)
                + 0.12 * float::cos(wz * 2.45 - wx * 0.71 + t * 1.3);
            let r = float::clamp_f64(accum[0] * shimmer * 0.55, 0.0, 1.0);
            let g = float::clamp_f64(accum[1] * shimmer * 0.55, 0.0, 1.0);
            let b = float::clamp_f64(accum[2] * shimmer * 0.55, 0.0, 1.0);

            let idx = (iy * s + ix) * 4;
            tex.pixels[idx] = linear_to_srgb_u8(r);
            tex.pixels[idx + 1] = linear_to_srgb_u8(g);
            tex.pixels[idx + 2] = linear_to_srgb_u8(b);
            tex.pixels[idx + 3] = 255;
        }
    }
}
