//! Calm icy arctic fjord water mesh, capillary-ripple normal map, and live
//! Fresnel-weighted spectral aurora water reflection baker.

use std::vec;
use std::vec::Vec;

use simbiguity_aurora::{AuroraCurtainSim, CurtainRay};
use simbiguity_core::Simulation;
use simbiguity_math::{float, Vec3};
use simbiguity_render::{Mesh, Texture};

use crate::spectral::SpectralPrimaries;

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
    let mut px_chunks = pixels.chunks_exact_mut(4);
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
            if let Some(px) = px_chunks.next() {
                px[0] = float::clamp_f64(nx * 255.0, 0.0, 255.0) as u8;
                px[1] = float::clamp_f64(ny * 255.0, 0.0, 255.0) as u8;
                px[2] = float::clamp_f64(nz * 255.0, 0.0, 255.0) as u8;
                px[3] = 255;
            }
        }
    }
    Texture {
        width: WATER_NORM_SIZE,
        height: WATER_NORM_SIZE,
        pixels,
        srgb: false,
    }
}

/// Reusable per-ray flux scratch buffer for [`bake_water_reflection_texture`].
#[derive(Default)]
pub(crate) struct WaterBakeScratch {
    ray_flux: Vec<f64>,
}

impl WaterBakeScratch {
    pub(crate) fn with_capacity(n_rays: usize) -> Self {
        Self {
            ray_flux: Vec::with_capacity(n_rays),
        }
    }
}

/// Populates `out` with per-ray substorm- and curl-boosted non-negative flux
/// weights without reallocating once warmed.
#[inline]
pub(crate) fn fill_water_ray_flux(rays: &[CurtainRay], substorm_pulse: f64, out: &mut Vec<f64>) {
    out.clear();
    for ray in rays {
        let boost = 1.0 + 0.45 * ray.fold_curl + 0.55 * substorm_pulse;
        out.push((ray.flux * boost).max(0.0));
    }
}

/// Evaluates the linear RGB aurora reflection radiance for one water surface
/// texel at world `(wx, wz)` viewed from `eye`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(crate) fn sample_water_reflection_rgb(
    wx: f64,
    wz: f64,
    eye: Vec3,
    t: f64,
    span: f64,
    rays: &[CurtainRay],
    ray_flux: &[f64],
    unit_strata: &[[f64; 3]; 3],
) -> [f64; 3] {
    let n_rays = rays.len();
    let curtain_z0 = -26.0;
    let curtain_scale = 0.65;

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

    let sample_band = |sky_y: f64, unit_c: [f64; 3], weight: f64, acc: &mut [f64; 3]| {
        let dist = (sky_y / refl_y).min(125.0);
        let hx = wx + vdir.x * dist + ripple_x;
        let hz = wz + vdir.z * dist + ripple_z;
        let cu = float::clamp_f64((hx / (span * curtain_scale)) + 0.5, 0.0, 1.0);
        let ri = ((cu * ((n_rays - 1) as f64)) as usize).min(n_rays - 1);
        let cz = curtain_z0 + rays[ri].z * curtain_scale;
        let dz = hz - cz;
        let env = float::exp(-(dz * dz) / (2.0 * 24.0 * 24.0));
        let ri2 = (n_rays - 1 - ri).min(n_rays - 1);
        let cz2 = -48.0 + rays[ri2].z * curtain_scale * 0.85;
        let dz2 = hz - cz2;
        let env2 = 0.82 * float::exp(-(dz2 * dz2) / (2.0 * 26.0 * 26.0));
        let scale = (env + env2) * weight * ray_flux[ri];
        acc[0] += unit_c[0] * scale;
        acc[1] += unit_c[1] * scale;
        acc[2] += unit_c[2] * scale;
    };

    sample_band(17.0, unit_strata[0], 0.55 * fresnel, &mut accum);
    sample_band(24.0, unit_strata[1], 1.15 * fresnel, &mut accum);
    sample_band(34.0, unit_strata[2], 0.95 * fresnel, &mut accum);

    // Organic icy ripple shimmer breaking the aurora mirror reflection softly.
    let shimmer = 0.72
        + 0.16 * float::sin(wz * 1.35 + wx * 0.42 - t * 1.9)
        + 0.12 * float::cos(wz * 2.45 - wx * 0.71 + t * 1.3);
    [
        float::clamp_f64(accum[0] * shimmer * 0.55, 0.0, 1.0),
        float::clamp_f64(accum[1] * shimmer * 0.55, 0.0, 1.0),
        float::clamp_f64(accum[2] * shimmer * 0.55, 0.0, 1.0),
    ]
}

/// Bakes the live Fresnel-rippled aurora reflection onto the icy fjord water
/// surface texture (`WATER_TEX_SIZE²`), reusing `scratch` to avoid heap
/// allocations on camera motion or parameter changes.
pub(crate) fn bake_water_reflection_texture(
    tex: &mut Texture,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
    eye: Vec3,
    scratch: &mut WaterBakeScratch,
) {
    let s = WATER_TEX_SIZE as usize;
    if tex.pixels.len() != s * s * 4 {
        tex.pixels.resize(s * s * 4, 255);
        tex.width = WATER_TEX_SIZE;
        tex.height = WATER_TEX_SIZE;
    }

    let state = sim.state();
    let rays = &state.rays;
    if rays.len() < 2 {
        return;
    }
    let model = state.emission_model();
    let t = state.time_s;

    // Emission is linear in flux: evaluate the 3 altitude strata once at unit
    // flux and scale per ray instead of repeating thermosphere quadrature 288x.
    let unit_strata = [
        primaries.emission_to_linear_rgb(&model.sample(102.0, 1.0)),
        primaries.emission_to_linear_rgb(&model.sample(126.0, 1.0)),
        primaries.emission_to_linear_rgb(&model.sample(235.0, 1.0)),
    ];

    fill_water_ray_flux(rays, state.substorm_pulse, &mut scratch.ray_flux);

    let mut px_chunks = tex.pixels.chunks_exact_mut(4);
    for iy in 0..s {
        let v = (iy as f64 + 0.5) / (s as f64);
        let wz = WATER_Z0 + v * (WATER_Z1 - WATER_Z0);
        for ix in 0..s {
            let u = (ix as f64 + 0.5) / (s as f64);
            let wx = WATER_X0 + u * (WATER_X1 - WATER_X0);
            let [r, g, b] = sample_water_reflection_rgb(
                wx,
                wz,
                eye,
                t,
                state.span,
                rays,
                &scratch.ray_flux,
                &unit_strata,
            );
            if let Some(px) = px_chunks.next() {
                px[0] = primaries.encode_srgb_u8(r);
                px[1] = primaries.encode_srgb_u8(g);
                px[2] = primaries.encode_srgb_u8(b);
                px[3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_aurora::{AuroraConfig, AuroraCurtainSim, AuroraInput};
    use simbiguity_core::{Seconds, Simulation};

    use super::*;

    fn test_sim() -> AuroraCurtainSim {
        let mut sim = AuroraCurtainSim::new(AuroraConfig {
            ray_count: 32,
            kp_index: 5.0,
            electron_energy_kev: 3.5,
            shear_rate: 1.5,
            span: 112.0,
            seed: 99,
        })
        .expect("valid aurora config");
        sim.step(Seconds(0.25));
        sim
    }

    /// `fill_water_ray_flux` produces non-negative boosted weights per ray and
    /// increases monotonically when a substorm pulse is active.
    #[test]
    fn fill_water_ray_flux_scales_with_substorm_pulse() {
        let mut sim = test_sim();
        let mut quiet = Vec::new();
        fill_water_ray_flux(&sim.state().rays, 0.0, &mut quiet);
        assert_eq!(quiet.len(), sim.state().rays.len());
        assert!(quiet.iter().all(|&f| f >= 0.0 && f.is_finite()));

        sim.apply(AuroraInput::TriggerSubstormPulse(1.8));
        let mut storm = Vec::new();
        fill_water_ray_flux(&sim.state().rays, sim.state().substorm_pulse, &mut storm);
        assert!(storm.iter().zip(quiet.iter()).all(|(s, q)| s >= q));
        assert!(storm.iter().sum::<f64>() > quiet.iter().sum::<f64>());
    }

    /// `sample_water_reflection_rgb` returns bounded `[0, 1]` linear RGB values
    /// that respond to camera elevation via Fresnel weighting.
    #[test]
    fn sample_water_reflection_rgb_is_bounded_and_view_dependent() {
        let sim = test_sim();
        let primaries = SpectralPrimaries::compute();
        let model = sim.state().emission_model();
        let unit_strata = [
            primaries.emission_to_linear_rgb(&model.sample(102.0, 1.0)),
            primaries.emission_to_linear_rgb(&model.sample(126.0, 1.0)),
            primaries.emission_to_linear_rgb(&model.sample(235.0, 1.0)),
        ];
        let mut flux = Vec::new();
        fill_water_ray_flux(&sim.state().rays, sim.state().substorm_pulse, &mut flux);

        let low_eye = sample_water_reflection_rgb(
            0.0,
            -10.0,
            Vec3::new(0.0, 6.0, 35.0),
            sim.state().time_s,
            sim.state().span,
            &sim.state().rays,
            &flux,
            &unit_strata,
        );
        let high_eye = sample_water_reflection_rgb(
            0.0,
            -10.0,
            Vec3::new(0.0, 48.0, 35.0),
            sim.state().time_s,
            sim.state().span,
            &sim.state().rays,
            &flux,
            &unit_strata,
        );
        for c in low_eye.into_iter().chain(high_eye) {
            assert!((0.0..=1.0).contains(&c));
        }
        assert_ne!(low_eye, high_eye);
    }

    /// `bake_water_reflection_texture` resizes an empty texture and produces
    /// distinct pixels when the camera eye moves.
    #[test]
    fn bake_water_reflection_texture_responds_to_eye_motion() {
        let sim = test_sim();
        let primaries = SpectralPrimaries::compute();
        let mut scratch = WaterBakeScratch::with_capacity(sim.state().rays.len());
        let mut tex_a = Texture {
            width: 0,
            height: 0,
            pixels: Vec::new(),
            srgb: true,
        };
        let mut tex_b = Texture {
            width: 0,
            height: 0,
            pixels: Vec::new(),
            srgb: true,
        };

        bake_water_reflection_texture(
            &mut tex_a,
            &sim,
            &primaries,
            Vec3::new(0.0, 12.0, 38.0),
            &mut scratch,
        );
        bake_water_reflection_texture(
            &mut tex_b,
            &sim,
            &primaries,
            Vec3::new(22.0, 18.0, 26.0),
            &mut scratch,
        );
        assert_eq!(
            tex_a.pixels.len(),
            (WATER_TEX_SIZE * WATER_TEX_SIZE * 4) as usize
        );
        assert_ne!(tex_a.pixels, tex_b.pixels);
    }
}
