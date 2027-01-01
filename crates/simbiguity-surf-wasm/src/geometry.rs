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
#[inline(never)]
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

#[inline(never)]
fn beach_vertex_pos(bed: &[f64], ix: usize, iz: usize) -> Vec3 {
    let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
    let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
    let y = beach_surface_y(bed[iz * GRID_W + ix], wx, wz);
    world_to_render(wx, y, wz)
}

/// Builds the 3D sloped sandy beach and submerged seabed/sandbar heightfield mesh.
#[inline(never)]
pub(crate) fn build_beach_mesh(sim: &SurfZone) -> Mesh {
    let w = GRID_W;
    let h = GRID_H;
    let bed = sim.bed();

    let mut vertices = Vec::with_capacity(w * h * 6);
    let mut surface = Vec::with_capacity(w * h * 6);
    let mut indices = Vec::with_capacity((w - 1) * (h - 1) * 6);

    for iz in 0..h {
        for ix in 0..w {
            let p = beach_vertex_pos(bed, ix, iz);
            let pl = beach_vertex_pos(bed, ix.saturating_sub(1), iz);
            let pr = beach_vertex_pos(bed, (ix + 1).min(w - 1), iz);
            let pb = beach_vertex_pos(bed, ix, iz.saturating_sub(1));
            let pf = beach_vertex_pos(bed, ix, (iz + 1).min(h - 1));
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

/// Populates the cached visual beach elevation for every simulation cell so
/// [`update_water_mesh`] avoids recomputing dry-berm trigonometry each frame.
pub(crate) fn fill_beach_vis_y(sim: &SurfZone, out: &mut Vec<f64>) {
    let w = GRID_W;
    let h = GRID_H;
    let bed = sim.bed();
    out.resize(w * h, 0.0);
    for iz in 0..h {
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let row = iz * w;
        for ix in 0..w {
            let idx = row + ix;
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            out[idx] = beach_surface_y(bed[idx], wx, wz);
        }
    }
}

/// Computes displaced curling water vertex positions into `positions` in place.
fn compute_water_positions(sim: &SurfZone, beach_vis_y: &[f64], positions: &mut Vec<Vec3>) {
    let w = GRID_W;
    let h = GRID_H;
    let bed = sim.bed();
    let eta = sim.surface_elevation();
    let wh = sim.wave_height();
    let phase = sim.phase();
    let curl = sim.curl_amount();
    let omega = angular_frequency_from_period(sim.params().wave_period);
    let time = sim.state().time;

    positions.resize(w * h, Vec3::ZERO);
    for iz in 0..h {
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let row = iz * w;
        for ix in 0..w {
            let idx = row + ix;
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let b_raw = bed[idx];
            let b_vis = beach_vis_y[idx];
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
            positions[idx] = world_to_render(px, py, wz);
        }
    }
}

/// Ensures `mesh.vertices`, static UV slots in `mesh.surface`, and the fixed
/// triangle `mesh.indices` buffer are initialized once for `GRID_W × GRID_H`.
fn ensure_water_topology(mesh: &mut Mesh) {
    let w = GRID_W;
    let h = GRID_H;
    let expected_verts = w * h * 6;
    if mesh.vertices.len() != expected_verts {
        mesh.vertices.resize(expected_verts, 0.0);
    }
    if mesh.surface.len() != expected_verts {
        mesh.surface.resize(expected_verts, 0.0);
        for iz in 0..h {
            let v = iz as f32 / (h - 1) as f32;
            for ix in 0..w {
                let base = (iz * w + ix) * 6;
                mesh.surface[base] = ix as f32 / (w - 1) as f32;
                mesh.surface[base + 1] = v;
                mesh.surface[base + 5] = 1.0;
            }
        }
    }
    let expected_indices = (w - 1) * (h - 1) * 6;
    if mesh.indices.len() != expected_indices {
        mesh.indices.clear();
        mesh.indices.reserve(expected_indices);
        for iz in 0..(h - 1) {
            for ix in 0..(w - 1) {
                let a = (iz * w + ix) as u32;
                let b = a + 1;
                let c = a + w as u32;
                let d = c + 1;
                mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
    }
}

/// Writes positions, smooth finite-difference normals, and tangents into `mesh`.
fn write_water_normals_and_tangents(positions: &[Vec3], mesh: &mut Mesh) {
    let w = GRID_W;
    let h = GRID_H;
    for iz in 0..h {
        let row = iz * w;
        let row_b = iz.saturating_sub(1) * w;
        let row_f = (iz + 1).min(h - 1) * w;
        for ix in 0..w {
            let idx = row + ix;
            let p = positions[idx];
            let pl = positions[row + ix.saturating_sub(1)];
            let pr = positions[row + (ix + 1).min(w - 1)];
            let pb = positions[row_b + ix];
            let pf = positions[row_f + ix];
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);
            let tang = tx.normalize().unwrap_or(Vec3::X);

            let base = idx * 6;
            mesh.vertices[base] = p.x as f32;
            mesh.vertices[base + 1] = p.y as f32;
            mesh.vertices[base + 2] = p.z as f32;
            mesh.vertices[base + 3] = norm.x as f32;
            mesh.vertices[base + 4] = norm.y as f32;
            mesh.vertices[base + 5] = norm.z as f32;

            mesh.surface[base + 2] = tang.x as f32;
            mesh.surface[base + 3] = tang.y as f32;
            mesh.surface[base + 4] = tang.z as f32;
        }
    }
}

/// Updates the dynamic 3D surf-zone water mesh in place, reusing `positions`,
/// `mesh.vertices`, `mesh.surface`, and the fixed `mesh.indices` buffer without
/// allocating on warm frames.
pub(crate) fn update_water_mesh(
    sim: &SurfZone,
    beach_vis_y: &[f64],
    positions: &mut Vec<Vec3>,
    mesh: &mut Mesh,
) {
    compute_water_positions(sim, beach_vis_y, positions);
    ensure_water_topology(mesh);
    write_water_normals_and_tangents(positions, mesh);
}

/// Builds the dynamic 3D surf-zone water surface with asymmetric shoaling
/// crests and forward-pitched curling wave faces when plunging.
#[cfg(test)]
pub(crate) fn build_water_mesh(sim: &SurfZone) -> Mesh {
    let w = GRID_W;
    let h = GRID_H;
    let mut beach_vis_y = Vec::with_capacity(w * h);
    fill_beach_vis_y(sim, &mut beach_vis_y);
    let mut positions = Vec::with_capacity(w * h);
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(w * h * 6),
        surface: Vec::with_capacity(w * h * 6),
        indices: Vec::with_capacity((w - 1) * (h - 1) * 6),
    };
    update_water_mesh(sim, &beach_vis_y, &mut positions, &mut mesh);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_surf, PresetKind};
    use simbiguity_core::{Seconds, Simulation};

    /// Verifies `update_water_mesh` reuses existing vertex, surface, index, and
    /// position buffers across consecutive steps and matches a fresh
    /// `build_water_mesh` rebuild bit-for-bit.
    #[test]
    fn update_water_mesh_reuses_buffers_and_matches_full_rebuild() {
        let (mut sim, _) = build_preset_surf(PresetKind::Rip).expect("rip preset");
        let mut beach_vis_y = Vec::new();
        fill_beach_vis_y(&sim, &mut beach_vis_y);
        assert_eq!(beach_vis_y.len(), GRID_W * GRID_H);

        let mut positions = Vec::new();
        let mut mesh = Mesh {
            vertices: Vec::new(),
            surface: Vec::new(),
            indices: Vec::new(),
        };
        update_water_mesh(&sim, &beach_vis_y, &mut positions, &mut mesh);

        let v_ptr = mesh.vertices.as_ptr();
        let s_ptr = mesh.surface.as_ptr();
        let i_ptr = mesh.indices.as_ptr();
        let p_ptr = positions.as_ptr();

        sim.step(Seconds(0.2));
        update_water_mesh(&sim, &beach_vis_y, &mut positions, &mut mesh);

        assert_eq!(mesh.vertices.as_ptr(), v_ptr);
        assert_eq!(mesh.surface.as_ptr(), s_ptr);
        assert_eq!(mesh.indices.as_ptr(), i_ptr);
        assert_eq!(positions.as_ptr(), p_ptr);

        let fresh = build_water_mesh(&sim);
        assert_eq!(mesh.vertices, fresh.vertices);
        assert_eq!(mesh.surface, fresh.surface);
        assert_eq!(mesh.indices, fresh.indices);
    }
}
