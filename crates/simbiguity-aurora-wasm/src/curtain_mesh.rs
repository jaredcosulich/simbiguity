//! 3D folded HDR aurora curtain ribbon mesh builder and live CIE-spectral
//! emission texture baker.

use std::vec::Vec;

use simbiguity_aurora::AuroraCurtainSim;
use simbiguity_core::Simulation;
use simbiguity_math::{float, Vec3};
use simbiguity_render::{Mesh, Texture};

use crate::spectral::{linear_to_srgb_u8, SpectralPrimaries};

/// Spectral curtain texture width (horizontal arc rays).
pub(crate) const CURTAIN_TEX_W: u32 = 192;
/// Spectral curtain texture height (vertical thermosphere altitude 86–320 km).
pub(crate) const CURTAIN_TEX_H: u32 = 48;
/// Vertical subdivision rows along each 3D aurora curtain mesh.
const CURTAIN_ROWS: usize = 16;

/// Lowest thermospheric altitude mapped to curtain bottom (`v = 0`).
pub(crate) const ALT_MIN_KM: f64 = 86.0;
/// Highest thermospheric altitude mapped to curtain top (`v = 1`).
pub(crate) const ALT_MAX_KM: f64 = 320.0;

/// Placement parameters for one 3D aurora curtain ribbon above the fjord.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CurtainPlacement {
    /// Horizontal world scale applied to `sim` ray `(x, z)`.
    pub xz_scale: f64,
    /// World Z centreline offset (negative = northern sky over the fjord).
    pub z_offset: f64,
    /// World X offset.
    pub x_offset: f64,
    /// World Y height of curtain bottom (`ALT_MIN_KM`).
    pub y_bottom: f64,
    /// World Y height of curtain top (`ALT_MAX_KM`).
    pub y_top: f64,
    /// Magnetic field-line inclination tilt (radians from vertical, ~11° at 68° N).
    pub dip_tilt_z: f64,
    /// When `true`, reverses ray indexing for distinct secondary fold parallax.
    pub mirror_arc: bool,
}

/// Builds a double-sided 3D folded curtain ribbon mesh from `AuroraCurtainSim`'s
/// live Kelvin-Helmholtz rays, tilted along Earth's high-latitude magnetic dip
/// angle (~79° inclination) so rays stream convincingly along field lines.
pub(crate) fn build_curtain_mesh(sim: &AuroraCurtainSim, placement: CurtainPlacement) -> Mesh {
    let rays = &sim.state().rays;
    let cols = rays.len();
    let rows = CURTAIN_ROWS;
    if cols < 2 {
        return Mesh::default();
    }

    let side_verts = cols * rows;
    let mut vertices = Vec::with_capacity(side_verts * 2 * 6);
    let mut surface = Vec::with_capacity(side_verts * 2 * 6);
    let mut indices = Vec::with_capacity((cols - 1) * (rows - 1) * 12);

    // Precompute base ray world positions and horizontal tangents.
    let mut base_pos = Vec::with_capacity(cols);
    for i in 0..cols {
        let src_i = if placement.mirror_arc {
            cols - 1 - i
        } else {
            i
        };
        let r = &rays[src_i];
        let x = placement.x_offset + r.x * placement.xz_scale;
        let z = placement.z_offset + r.z * placement.xz_scale;
        base_pos.push((x, z, r.arc_u));
    }

    // Emit front side (side = 0) and back side (side = 1) so folded S-curls are
    // luminous from both sides regardless of camera orbit angle.
    for side in 0..2 {
        let sign = if side == 0 { 1.0_f64 } else { -1.0_f64 };
        for ir in 0..rows {
            let v = (ir as f64) / ((rows - 1) as f64);
            let y = placement.y_bottom + v * (placement.y_top - placement.y_bottom);
            // Magnetic field lines dip slightly southward as altitude rises.
            let dz_dip = v * (placement.y_top - placement.y_bottom) * placement.dip_tilt_z;
            // Subtle graceful outward flare at high altitudes (diverging dipole lines).
            let flare = 1.0 + 0.08 * v * v;

            for ic in 0..cols {
                let (bx, bz, u) = base_pos[ic];
                let (lx, lz, _) = base_pos[ic.saturating_sub(1)];
                let (rx, rz, _) = base_pos[(ic + 1).min(cols - 1)];
                let tx = (rx - lx) * flare;
                let tz = (rz - lz) * flare;
                let tlen = float::sqrt(tx * tx + tz * tz).max(1e-6);
                let tang = Vec3::new(tx / tlen, 0.0, tz / tlen);
                // Normal perpendicular to curtain tangent & vertical ray direction.
                let nx = (-tang.z) * sign;
                let nz = tang.x * sign;

                let px = bx * flare;
                let pz = bz + dz_dip;
                vertices.extend_from_slice(&[
                    px as f32, y as f32, pz as f32, nx as f32, 0.0, nz as f32,
                ]);
                surface.extend_from_slice(&[
                    u as f32,
                    v as f32,
                    tang.x as f32,
                    0.0,
                    tang.z as f32,
                    sign as f32,
                ]);
            }
        }

        let offset = (side * side_verts) as u32;
        for ir in 0..(rows - 1) {
            for ic in 0..(cols - 1) {
                let a = offset + (ir * cols + ic) as u32;
                let b = a + 1;
                let c = a + cols as u32;
                let d = c + 1;
                if side == 0 {
                    indices.extend_from_slice(&[a, b, c, b, d, c]);
                } else {
                    indices.extend_from_slice(&[a, c, b, b, c, d]);
                }
            }
        }
    }

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Bakes the live `CURTAIN_TEX_W × CURTAIN_TEX_H` spectral emission texture
/// from `AuroraCurtainSim` + `simbiguity-colour` CIE 1931 primaries.
///
/// Also returns the mean linear RGB aurora tint for dynamic mountain lighting
/// and `SkyIbl` updates.
pub(crate) fn bake_curtain_texture(
    tex: &mut Texture,
    sim: &AuroraCurtainSim,
    primaries: &SpectralPrimaries,
) -> [f32; 3] {
    let w = CURTAIN_TEX_W as usize;
    let h = CURTAIN_TEX_H as usize;
    if tex.pixels.len() != w * h * 4 {
        tex.pixels.resize(w * h * 4, 255);
        tex.width = CURTAIN_TEX_W;
        tex.height = CURTAIN_TEX_H;
    }

    let state = sim.state();
    let rays = &state.rays;
    let n_rays = rays.len();
    if n_rays < 2 {
        return [0.2, 1.0, 0.35];
    }
    let model = state.emission_model();
    let t = state.time_s;

    // Precompute vertical altitude profiles for unit flux so the 2D bake is
    // instantaneous (~0.15 ms) while keeping exact Chapman + quenching physics.
    let mut alt_samples = Vec::with_capacity(h);
    for iy in 0..h {
        let v = (iy as f64 + 0.5) / (h as f64);
        let alt_km = ALT_MIN_KM + v * (ALT_MAX_KM - ALT_MIN_KM);
        let sample = model.sample(alt_km, 1.0);
        // Smooth edge feathering at very bottom and very top so curtain quads
        // dissolve seamlessly into the starry midnight sky.
        let bottom_fade = float::clamp_f64((v / 0.11).min(1.0), 0.0, 1.0);
        let top_fade = float::clamp_f64(((1.0 - v) / 0.18).min(1.0), 0.0, 1.0);
        let edge_fade = bottom_fade * bottom_fade * bottom_fade * top_fade * top_fade;
        let rgb = primaries.emission_to_linear_rgb(&sample);
        alt_samples.push((rgb, edge_fade, v));
    }

    // Find peak channel across the curtain for clean HDR normalization into
    // the RGBA8 texture (absolute brightness is then carried by `Material::emissive`).
    let mut max_chan = 0.25_f64;
    let mut tint_sum = [0.0_f64; 3];
    let mut ray_weights = Vec::with_capacity(w);

    for ix in 0..w {
        let u = (ix as f64 + 0.5) / (w as f64);
        let rf = u * ((n_rays - 1) as f64);
        let i0 = (rf as usize).min(n_rays - 1);
        let i1 = (i0 + 1).min(n_rays - 1);
        let frac = rf - (i0 as f64);
        let r0 = &rays[i0];
        let r1 = &rays[i1];
        let flux = r0.flux + (r1.flux - r0.flux) * frac;
        let curl = r0.fold_curl + (r1.fold_curl - r0.fold_curl) * frac;
        let ph = r0.alfven_phase + (r1.alfven_phase - r0.alfven_phase) * frac;

        // Crisp vertical Alfvénic ray striations running along the field lines.
        let fine_beam = 0.55
            + 0.30 * float::sin(u * 110.0 + ph * 1.4 + t * 2.1)
            + 0.22 * float::sin(u * 235.0 - t * 3.4 + ph * 0.7);
        let end_taper = float::sin(u * core::f64::consts::PI);
        let smooth_end = end_taper * end_taper;
        let boost = (1.0 + 0.55 * curl + 0.5 * state.substorm_pulse) * fine_beam.max(0.15);
        let weight = flux * boost * smooth_end;
        ray_weights.push((weight, u, ph));
    }

    for &(rgb, fade, _) in &alt_samples {
        let peak_row = rgb[0].max(rgb[1]).max(rgb[2]) * fade;
        if peak_row * 1.6 > max_chan {
            max_chan = peak_row * 1.6;
        }
        tint_sum[0] += rgb[0] * fade;
        tint_sum[1] += rgb[1] * fade;
        tint_sum[2] += rgb[2] * fade;
    }

    let inv_norm = 1.0 / max_chan.max(1e-6);

    for (iy, &(rgb, fade, v)) in alt_samples.iter().enumerate() {
        for (ix, &(weight, u, ph)) in ray_weights.iter().enumerate() {
            // Subtle vertical scintillation wave climbing along each magnetic field line.
            let vertical_shimmer = 0.85 + 0.15 * float::sin(v * 14.0 - t * 3.2 + u * 30.0 + ph);
            let gain = weight * fade * vertical_shimmer * inv_norm;
            // Gentle nonlinear compression keeps bright cores vivid while preserving
            // delicate high-altitude crimson veils and lower violet fringes.
            let rr = float::clamp_f64(rgb[0] * gain, 0.0, 1.0);
            let gg = float::clamp_f64(rgb[1] * gain, 0.0, 1.0);
            let bb = float::clamp_f64(rgb[2] * gain, 0.0, 1.0);

            let idx = (iy * w + ix) * 4;
            tex.pixels[idx] = linear_to_srgb_u8(rr);
            tex.pixels[idx + 1] = linear_to_srgb_u8(gg);
            tex.pixels[idx + 2] = linear_to_srgb_u8(bb);
            tex.pixels[idx + 3] = 255;
        }
    }

    let max_t = tint_sum[0].max(tint_sum[1]).max(tint_sum[2]).max(1e-6);
    [
        (tint_sum[0] / max_t) as f32,
        (tint_sum[1] / max_t) as f32,
        (tint_sum[2] / max_t) as f32,
    ]
}
