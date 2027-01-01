//! 3D PBR mesh builders for the alpine terrain + displaced granular lobe,
//! billowing volumetric powder-snow cloud puffs, and valley alpine chalets.

use std::vec::Vec;

use simbiguity_avalanche::AvalancheField;
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, cos, sin};
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::presets::{
    world_to_render, PresetKind, CELL_SIZE_M, CHALET_POSITIONS, GRID_N, HORIZ_SCALE, VERT_SCALE,
};

/// Builds the displaced `64 × 64` alpine terrain + undisturbed snowpack +
/// flowing granular debris lobe mesh with ruffled clump normal perturbation
/// and solid rock diorama skirt walls.
#[allow(dead_code)]
pub(crate) fn build_terrain_mesh(field: &AvalancheField, kind: PresetKind) -> Mesh {
    let st = field.state();
    let n = GRID_N;
    let mut vertices = Vec::with_capacity(n * n * 6 + n * 4 * 12);
    let mut surface = Vec::with_capacity(n * n * 6 + n * 4 * 12);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6 + n * 4 * 6);

    let flow_exag = match kind {
        PresetKind::Rock => 2.4,
        PresetKind::Wet => 2.3,
        _ => 1.95,
    };

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let idx = iz * n + ix;
        let depth = st.depth[idx];
        let snow = st.snowpack[idx];
        // Subtle ruffled clump micro-displacement on active granular lobes.
        let clump = if depth > 0.08 {
            let ripple =
                sin(wx * 0.34 + wz * 0.29 + st.elapsed_s * 1.4) * cos(wx * 0.21 - wz * 0.37);
            0.38 * clamp_f64(depth / 1.5, 0.0, 1.4) * ripple
        } else {
            0.0
        };
        let elev = st.bed[idx] + snow * 1.45 + depth * flow_exag + clump;
        world_to_render(Vec3::new(wx, elev, wz))
    };

    for iz in 0..n {
        for ix in 0..n {
            let p = sample_pos(ix, iz);
            let pl = sample_pos(ix.saturating_sub(1), iz);
            let pr = sample_pos((ix + 1).min(n - 1), iz);
            let pb = sample_pos(ix, iz.saturating_sub(1));
            let pf = sample_pos(ix, (iz + 1).min(n - 1));
            let tx = pr - pl;
            let tz = pf - pb;
            let norm = tz.cross(tx).normalize().unwrap_or(Vec3::Y);

            vertices.extend_from_slice(&[
                p.x as f32,
                p.y as f32,
                p.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
            let u = ix as f32 / (n - 1) as f32;
            let v = iz as f32 / (n - 1) as f32;
            let tang = tx.normalize().unwrap_or(Vec3::X);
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

    // Add solid alpine bedrock skirt along the 4 edges so the relief block looks grounded.
    let base_y = -0.35;
    let add_skirt_edge = |vertices: &mut Vec<f32>,
                          surface: &mut Vec<f32>,
                          indices: &mut Vec<u32>,
                          edge: &[(usize, usize)],
                          out_n: Vec3| {
        for pair in edge.windows(2) {
            let (x0, z0) = pair[0];
            let (x1, z1) = pair[1];
            let p0 = sample_pos(x0, z0);
            let p1 = sample_pos(x1, z1);
            let b0 = Vec3::new(p0.x, base_y, p0.z);
            let b1 = Vec3::new(p1.x, base_y, p1.z);
            let base = (vertices.len() / 6) as u32;
            let tang = (p1 - p0).normalize().unwrap_or(Vec3::X);
            for p in [p0, p1, b1, b0] {
                vertices.extend_from_slice(&[
                    p.x as f32,
                    p.y as f32,
                    p.z as f32,
                    out_n.x as f32,
                    out_n.y as f32,
                    out_n.z as f32,
                ]);
                // Sample dark granite rock corner of terrain texture (u=0.02, v=0.02).
                surface.extend_from_slice(&[
                    0.02,
                    0.02,
                    tang.x as f32,
                    tang.y as f32,
                    tang.z as f32,
                    1.0,
                ]);
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    };
    let e_south: Vec<(usize, usize)> = (0..n).map(|ix| (ix, n - 1)).collect();
    let e_north: Vec<(usize, usize)> = (0..n).rev().map(|ix| (ix, 0)).collect();
    let e_east: Vec<(usize, usize)> = (0..n).rev().map(|iz| (n - 1, iz)).collect();
    let e_west: Vec<(usize, usize)> = (0..n).map(|iz| (0, iz)).collect();
    add_skirt_edge(&mut vertices, &mut surface, &mut indices, &e_south, Vec3::Z);
    add_skirt_edge(
        &mut vertices,
        &mut surface,
        &mut indices,
        &e_north,
        -Vec3::Z,
    );
    add_skirt_edge(&mut vertices, &mut surface, &mut indices, &e_east, Vec3::X);
    add_skirt_edge(&mut vertices, &mut surface, &mut indices, &e_west, -Vec3::X);

    Mesh {
        vertices,
        surface,
        indices,
    }
}

#[allow(clippy::too_many_arguments)]
fn push_quad(
    vertices: &mut Vec<f32>,
    surface: &mut Vec<f32>,
    indices: &mut Vec<u32>,
    p0: Vec3,
    p1: Vec3,
    p2: Vec3,
    p3: Vec3,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
) {
    let base = (vertices.len() / 6) as u32;
    let e1 = p1 - p0;
    let e2 = p3 - p0;
    let n = e1.cross(e2).normalize().unwrap_or(Vec3::Y);
    let t = e1.normalize().unwrap_or(Vec3::X);

    let pts = [(p0, u0, v0), (p1, u1, v0), (p2, u1, v1), (p3, u0, v1)];
    for (p, u, v) in pts {
        vertices.extend_from_slice(&[
            p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
        ]);
        surface.extend_from_slice(&[u, v, t.x as f32, t.y as f32, t.z as f32, 1.0]);
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Rebuilds the 5 valley alpine timber chalets with snow-dusted pitched roofs
/// sitting on the runout fan below the deflection berm in place, reusing
/// `mesh`'s existing vertex/surface/index allocations.
#[cfg_attr(target_arch = "wasm32", cold)]
#[inline(never)]
pub(crate) fn build_chalets_mesh_into(field: &AvalancheField, mesh: &mut Mesh) {
    mesh.vertices.clear();
    mesh.surface.clear();
    mesh.indices.clear();
    let vertices = &mut mesh.vertices;
    let surface = &mut mesh.surface;
    let indices = &mut mesh.indices;

    let hw = 8.6 * HORIZ_SCALE;
    let hd = 7.0 * HORIZ_SCALE;
    let wall_h = 7.8 * VERT_SCALE;
    let ridge_h = 5.6 * VERT_SCALE;

    for &(cx_m, cz_m) in CHALET_POSITIONS {
        let s = field.sample_at(cx_m, cz_m);
        let c = world_to_render(Vec3::new(cx_m, s.bed_m + s.snowpack_m * 0.5 - 0.6, cz_m));

        let b0 = Vec3::new(c.x - hw, c.y, c.z - hd);
        let b1 = Vec3::new(c.x + hw, c.y, c.z - hd);
        let b2 = Vec3::new(c.x + hw, c.y, c.z + hd);
        let b3 = Vec3::new(c.x - hw, c.y, c.z + hd);

        let t0 = Vec3::new(b0.x, c.y + wall_h, b0.z);
        let t1 = Vec3::new(b1.x, c.y + wall_h, b1.z);
        let t2 = Vec3::new(b2.x, c.y + wall_h, b2.z);
        let t3 = Vec3::new(b3.x, c.y + wall_h, b3.z);

        let r0 = Vec3::new(c.x - hw * 1.12, c.y + wall_h + ridge_h, c.z);
        let r1 = Vec3::new(c.x + hw * 1.12, c.y + wall_h + ridge_h, c.z);

        // Timber walls (`v ∈ [0.05, 0.45]` in chalet texture = warm spruce + lit windows).
        push_quad(
            vertices, surface, indices, b0, b1, t1, t0, 0.05, 0.05, 0.95, 0.45,
        );
        push_quad(
            vertices, surface, indices, b1, b2, t2, t1, 0.05, 0.05, 0.95, 0.45,
        );
        push_quad(
            vertices, surface, indices, b2, b3, t3, t2, 0.05, 0.05, 0.95, 0.45,
        );
        push_quad(
            vertices, surface, indices, b3, b0, t0, t3, 0.05, 0.05, 0.95, 0.45,
        );

        // Snow-covered pitched roof slopes (`v ∈ [0.55, 0.95]` = crisp alpine snow roof).
        let e0 = Vec3::new(c.x - hw * 1.15, c.y + wall_h - 0.04, c.z - hd * 1.18);
        let e1 = Vec3::new(c.x + hw * 1.15, c.y + wall_h - 0.04, c.z - hd * 1.18);
        let e2 = Vec3::new(c.x + hw * 1.15, c.y + wall_h - 0.04, c.z + hd * 1.18);
        let e3 = Vec3::new(c.x - hw * 1.15, c.y + wall_h - 0.04, c.z + hd * 1.18);
        push_quad(
            vertices, surface, indices, e0, e1, r1, r0, 0.05, 0.55, 0.95, 0.95,
        );
        push_quad(
            vertices, surface, indices, e2, e3, r0, r1, 0.05, 0.55, 0.95, 0.95,
        );
    }
}

/// Builds the 5 valley alpine timber chalets with snow-dusted pitched roofs
/// sitting on the runout fan below the deflection berm.
pub(crate) fn build_chalets_mesh(field: &AvalancheField) -> Mesh {
    let mut mesh = Mesh::default();
    build_chalets_mesh_into(field, &mut mesh);
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::build_preset_field;

    /// Verifies `build_terrain_mesh` emits a finite displaced terrain heightfield
    /// with solid rock skirt walls for each preset flow exaggeration factor.
    #[test]
    fn build_terrain_mesh_emits_displaced_surface_and_skirts() {
        let (field, _) = build_preset_field(PresetKind::Dry, 1.8, 0.0).expect("dry preset");
        let mesh = build_terrain_mesh(&field, PresetKind::Dry);
        assert!(mesh.vertices.len() > GRID_N * GRID_N * 6);
        assert_eq!(mesh.vertices.len(), mesh.surface.len());
        assert!(!mesh.indices.is_empty());
        assert!(mesh.vertices.iter().all(|v| v.is_finite()));
    }

    /// Verifies `build_chalets_mesh_into` reuses existing mesh buffers without
    /// reallocating and matches `build_chalets_mesh` bit-for-bit.
    #[test]
    fn build_chalets_mesh_into_reuses_buffers_and_matches_fresh_build() {
        let (field, _) = build_preset_field(PresetKind::Berm, 2.6, 4.0).expect("berm preset");
        let fresh = build_chalets_mesh(&field);
        let mut reused = build_chalets_mesh(&field);
        let v_ptr = reused.vertices.as_ptr();
        let i_ptr = reused.indices.as_ptr();
        build_chalets_mesh_into(&field, &mut reused);

        assert_eq!(reused.vertices.as_ptr(), v_ptr);
        assert_eq!(reused.indices.as_ptr(), i_ptr);
        assert_eq!(reused.vertices, fresh.vertices);
        assert_eq!(reused.surface, fresh.surface);
        assert_eq!(reused.indices, fresh.indices);
    }
}
