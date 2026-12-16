//! 3D beach heightfield mesh, asymmetric curling surf-zone water mesh,
//! and distant coastal horizon ocean apron.

use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_math::float::{cos, sin};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;
use simbiguity_surf::{angular_frequency_from_period, SurfZone};

use crate::presets::{world_to_render, CELL_SIZE_M, DOMAIN_X_M, DOMAIN_Z_M, GRID_H, GRID_W};

/// Shared visual beach elevation (including gentle dry-sand berm undulation)
/// so `build_beach_mesh` and `build_water_mesh` agree exactly on the sand
/// surface and water never pokes through dry dunes.
#[inline]
fn beach_surface_y(bed_y: f64, wx: f64, wz: f64) -> f64 {
    if bed_y > 0.28 {
        let dry = ((bed_y - 0.28) / 1.2).clamp(0.0, 1.0);
        bed_y + dry * (0.12 * sin(wz * 0.17) + 0.06 * cos(wz * 0.39 + wx * 0.14))
    } else {
        bed_y
    }
}

/// Builds a distant deep-ocean horizon apron framing the simulation patch on
/// the offshore (`-X`) and alongshore (`±Z`) sides — leaving an open cutout
/// under the active surf patch so wave troughs never intersect the apron.
pub(crate) fn build_horizon_ocean_mesh() -> Mesh {
    let y = -0.18_f32;
    let hx = (0.5 * DOMAIN_X_M * crate::presets::HORIZ_SCALE) as f32;
    let hz = (0.5 * DOMAIN_Z_M * crate::presets::HORIZ_SCALE) as f32;
    let x_far = -165.0_f32;
    let x_shore = hx * 0.52;
    let z_far = 165.0_f32;

    let mut vertices = Vec::with_capacity(12 * 6);
    let mut surface = Vec::with_capacity(12 * 6);
    let mut indices = Vec::with_capacity(18);

    let mut push_quad = |x0: f32, x1: f32, z0: f32, z1: f32| {
        let base = (vertices.len() / 6) as u32;
        for &(x, z, u, v) in &[
            (x0, z0, 0.0, 0.0),
            (x1, z0, 1.0, 0.0),
            (x0, z1, 0.0, 1.0),
            (x1, z1, 1.0, 1.0),
        ] {
            vertices.extend_from_slice(&[x, y, z, 0.0, 1.0, 0.0]);
            surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
        }
        indices.extend_from_slice(&[base, base + 2, base + 1, base + 1, base + 2, base + 3]);
    };

    push_quad(x_far, -hx + 0.15, -z_far, z_far);
    push_quad(-hx, x_shore, -z_far, -hz + 0.15);
    push_quad(-hx, x_shore, hz - 0.15, z_far);

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds the 3D sloped sandy beach and submerged seabed/sandbar heightfield mesh.
pub(crate) fn build_beach_mesh(sim: &SurfZone) -> Mesh {
    let w = GRID_W;
    let h = GRID_H;
    let bed = sim.bed();

    let mut vertices = Vec::with_capacity(w * h * 6);
    let mut surface = Vec::with_capacity(w * h * 6);
    let mut indices = Vec::with_capacity((w - 1) * (h - 1) * 6);

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let y = beach_surface_y(bed[iz * w + ix], wx, wz);
        world_to_render(wx, y, wz)
    };

    for iz in 0..h {
        for ix in 0..w {
            let p = sample_pos(ix, iz);
            let pl = sample_pos(ix.saturating_sub(1), iz);
            let pr = sample_pos((ix + 1).min(w - 1), iz);
            let pb = sample_pos(ix, iz.saturating_sub(1));
            let pf = sample_pos(ix, (iz + 1).min(h - 1));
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
            let u = ix as f32 / (w - 1) as f32;
            let v = iz as f32 / (h - 1) as f32;
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    for iz in 0..(h - 1) {
        for ix in 0..(w - 1) {
            let a = (iz * w + ix) as u32;
            let b = a + 1;
            let c = a + w as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds the dynamic 3D surf-zone water surface with asymmetric shoaling
/// crests and forward-pitched curling wave faces when plunging.
pub(crate) fn build_water_mesh(sim: &SurfZone) -> Mesh {
    let w = GRID_W;
    let h = GRID_H;
    let bed = sim.bed();
    let eta = sim.surface_elevation();
    let wh = sim.wave_height();
    let phase = sim.phase();
    let curl = sim.curl_amount();
    let omega = angular_frequency_from_period(sim.params().wave_period);
    let time = sim.state().time;

    let mut positions = Vec::with_capacity(w * h);
    for iz in 0..h {
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let row = iz * w;
        for ix in 0..w {
            let idx = row + ix;
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let b_raw = bed[idx];
            let b_vis = beach_surface_y(b_raw, wx, wz);
            let s = eta[idx];

            let (px, py) = if s > b_raw + 0.012 {
                let psi = phase[idx] - omega * time;
                let crest = cos(psi).max(0.0);
                let c_loc = curl[idx];
                let h_loc = wh[idx];
                let pitch_x = (0.35 + 1.55 * c_loc) * h_loc * crest * crest;
                let lift_y = (0.12 + 0.34 * c_loc) * h_loc * crest * crest * crest;
                (
                    (wx + pitch_x).min(DOMAIN_X_M - 0.5 * CELL_SIZE_M),
                    (s + lift_y).max(b_vis + 0.015),
                )
            } else {
                (wx, b_vis - 0.38)
            };
            positions.push(world_to_render(px, py, wz));
        }
    }

    let mut vertices = Vec::with_capacity(w * h * 6);
    let mut surface = Vec::with_capacity(w * h * 6);
    let mut indices = Vec::with_capacity((w - 1) * (h - 1) * 6);

    for iz in 0..h {
        for ix in 0..w {
            let p = positions[iz * w + ix];
            let pl = positions[iz * w + ix.saturating_sub(1)];
            let pr = positions[iz * w + (ix + 1).min(w - 1)];
            let pb = positions[iz.saturating_sub(1) * w + ix];
            let pf = positions[(iz + 1).min(h - 1) * w + ix];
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
            let u = ix as f32 / (w - 1) as f32;
            let v = iz as f32 / (h - 1) as f32;
            surface.extend_from_slice(&[u, v, tang.x as f32, tang.y as f32, tang.z as f32, 1.0]);
        }
    }

    for iz in 0..(h - 1) {
        for ix in 0..(w - 1) {
            let a = (iz * w + ix) as u32;
            let b = a + 1;
            let c = a + w as u32;
            let d = c + 1;
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}
