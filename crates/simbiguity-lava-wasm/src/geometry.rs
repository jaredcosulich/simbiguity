//! 3D volcanic terrain + lava heightfield mesh builder and glowing incandescent
//! overlay mesh for `simbiguity-lava-wasm`.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_lava::LavaFlow;
use simbiguity_math::Vec3;
use simbiguity_render::Mesh;

use crate::blackbody::{cell_incandescence, BlackbodyLut};
use crate::presets::{world_to_render, CELL_SIZE_M, GRID_N};

/// Combined cell state across primary flow and optional comparison flow.
#[inline]
fn combined_cell(
    idx: usize,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
) -> (f64, f64, f64, f64) {
    let ps = primary.state();
    let bed = ps.bed()[idx];
    let h1 = ps.thickness()[idx];
    if let Some(sec) = secondary {
        let ss = sec.state();
        let h2 = ss.thickness()[idx];
        if h2 > h1 {
            return (bed, h2, ss.temperature()[idx], ss.crust()[idx]);
        }
    }
    (bed, h1, ps.temperature()[idx], ps.crust()[idx])
}

/// Builds the PBR heightfield mesh (`bed + lava thickness`) with outward normals
/// and `[0, 1]^2` UVs.
#[allow(dead_code)]
pub(crate) fn build_terrain_mesh(primary: &LavaFlow, secondary: Option<&LavaFlow>) -> Mesh {
    let n = GRID_N;
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let (bed, h, _, _) = combined_cell(iz * n + ix, primary, secondary);
        // Slightly exaggerate lava thickness visually so 0.5–3 m levées read clearly at 256 m scale.
        world_to_render(Vec3::new(wx, bed + h * 1.65, wz))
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

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Cached per-cell glow-mesh visibility masks so a cooling stalled flow whose
/// active glow cells did not change skips rebuilding vertices and indices.
pub(crate) struct GlowMeshScratch {
    strength: Vec<f64>,
    lifted: Vec<bool>,
    quads: Vec<bool>,
    initialized: bool,
}

impl GlowMeshScratch {
    pub(crate) fn new() -> Self {
        let n = GRID_N;
        Self {
            strength: Vec::with_capacity(n * n),
            lifted: vec![false; n * n],
            quads: vec![false; (n - 1) * (n - 1)],
            initialized: false,
        }
    }
}

/// Emits the lifted glowing-core vertices and surface UVs into `mesh`'s
/// existing buffers.
fn fill_glow_vertices(
    mesh: &mut Mesh,
    glow_strength: &[f64],
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
) {
    let n = GRID_N;
    mesh.vertices.reserve(n * n * 6);
    mesh.surface.reserve(n * n * 6);

    for iz in 0..n {
        for ix in 0..n {
            let idx = iz * n + ix;
            let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
            let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
            let (bed, h, _, _) = combined_cell(idx, primary, secondary);
            let g = glow_strength[idx];
            // Lift glowing core slightly above the PBR terrain mesh; tuck dark edges underneath.
            let lift = if g > 0.035 { 0.045 } else { -0.06 };
            let p = world_to_render(Vec3::new(wx, bed + h * 1.65, wz)) + Vec3::new(0.0, lift, 0.0);

            mesh.vertices
                .extend_from_slice(&[p.x as f32, p.y as f32, p.z as f32, 0.0, 1.0, 0.0]);
            let u = ix as f32 / (n - 1) as f32;
            let v = iz as f32 / (n - 1) as f32;
            mesh.surface.extend_from_slice(&[u, v, 1.0, 0.0, 0.0, 1.0]);
        }
    }
}

/// Rebuilds the incandescent molten-lava overlay mesh in place when either
/// flow thickness or the glowing-cell mask changed, reusing `mesh`'s
/// vertex/surface/index `Vec`s and `scratch` buffers with zero heap
/// allocations on warm ticks. Returns `true` if `mesh` bytes changed.
pub(crate) fn build_glow_mesh_into(
    mesh: &mut Mesh,
    scratch: &mut GlowMeshScratch,
    thickness_changed: bool,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) -> bool {
    let n = GRID_N;
    scratch.strength.clear();
    scratch.strength.resize(n * n, 0.0_f64);
    let mut has_glow = false;
    let mut lift_changed = !scratch.initialized;

    for iz in 0..n {
        for ix in 0..n {
            let idx = iz * n + ix;
            let (_, h, temp, crust) = combined_cell(idx, primary, secondary);
            let (s, _) = cell_incandescence(h, temp, crust, ix, iz, lut);
            scratch.strength[idx] = s;
            let lifted = s > 0.035;
            if lifted {
                has_glow = true;
            }
            if scratch.lifted[idx] != lifted {
                scratch.lifted[idx] = lifted;
                lift_changed = true;
            }
        }
    }

    let mut quad_changed = !scratch.initialized;
    let mut any_quad = false;
    if has_glow {
        for iz in 0..(n - 1) {
            for ix in 0..(n - 1) {
                let qidx = iz * (n - 1) + ix;
                let a = iz * n + ix;
                let max_g = scratch.strength[a]
                    .max(scratch.strength[a + 1])
                    .max(scratch.strength[a + n])
                    .max(scratch.strength[a + n + 1]);
                let active = max_g > 0.045;
                if active {
                    any_quad = true;
                }
                if scratch.quads[qidx] != active {
                    scratch.quads[qidx] = active;
                    quad_changed = true;
                }
            }
        }
    } else if scratch.quads.iter().any(|&q| q) {
        scratch.quads.fill(false);
        quad_changed = true;
    }

    scratch.initialized = true;
    let was_empty = mesh.indices.is_empty();
    if !any_quad {
        if was_empty {
            return false;
        }
        mesh.vertices.clear();
        mesh.surface.clear();
        mesh.indices.clear();
        return true;
    }
    if !thickness_changed && !lift_changed && !quad_changed && !was_empty {
        return false;
    }

    mesh.vertices.clear();
    mesh.surface.clear();
    mesh.indices.clear();
    for iz in 0..(n - 1) {
        for ix in 0..(n - 1) {
            if scratch.quads[iz * (n - 1) + ix] {
                let a = (iz * n + ix) as u32;
                let b = a + 1;
                let c = a + n as u32;
                let d = c + 1;
                mesh.indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
    }
    fill_glow_vertices(mesh, &scratch.strength, primary, secondary);
    true
}

/// Builds the incandescent molten-lava overlay mesh (only emitting quads where
/// hot glowing magma is exposed, smoothly tucking below the dark crust at edges).
#[cfg(test)]
pub(crate) fn build_glow_mesh(
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    lut: &BlackbodyLut,
) -> Mesh {
    let mut mesh = Mesh::default();
    let mut scratch = GlowMeshScratch::new();
    build_glow_mesh_into(&mut mesh, &mut scratch, true, primary, secondary, lut);
    mesh
}

/// Computes a warm render-space position for the dynamic lava point light near
/// the hottest active cells.
pub(crate) fn hottest_glow_position(primary: &LavaFlow, secondary: Option<&LavaFlow>) -> Vec3 {
    let n = GRID_N;
    let mut sum_w = 0.0_f64;
    let mut sx = 0.0_f64;
    let mut sy = 0.0_f64;
    let mut sz = 0.0_f64;
    for iz in 0..n {
        for ix in 0..n {
            let (bed, h, temp, _) = combined_cell(iz * n + ix, primary, secondary);
            if h > 0.05 && temp > 900.0 {
                let w = (temp - 900.0) * h;
                let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
                let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
                sx += wx * w;
                sy += (bed + h + 10.0) * w;
                sz += wz * w;
                sum_w += w;
            }
        }
    }
    if sum_w > 0.0 {
        world_to_render(Vec3::new(sx / sum_w, sy / sum_w, sz / sum_w))
    } else {
        world_to_render(Vec3::new(60.0, 35.0, 128.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_flows, SceneKind};

    /// Verifies `build_terrain_mesh` emits a finite `GRID_N × GRID_N` heightfield
    /// combining primary and optional secondary lava flow thicknesses.
    #[test]
    fn build_terrain_mesh_produces_valid_volcanic_heightfield() {
        let (primary, secondary) =
            build_preset_flows(SceneKind::Compare).expect("compare lava preset");
        let mesh = build_terrain_mesh(&primary, secondary.as_ref());
        assert_eq!(mesh.vertices.len(), GRID_N * GRID_N * 6);
        assert_eq!(mesh.surface.len(), GRID_N * GRID_N * 6);
        assert_eq!(mesh.indices.len(), (GRID_N - 1) * (GRID_N - 1) * 6);
        assert!(mesh.vertices.iter().all(|v| v.is_finite()));
    }

    /// Verifies `build_glow_mesh_into` matches `build_glow_mesh` bit-for-bit
    /// and reuses existing mesh and scratch allocations on subsequent calls.
    #[test]
    fn build_glow_mesh_into_reuses_buffers_and_matches_fresh_build() {
        let (primary, secondary) =
            build_preset_flows(SceneKind::Channel).expect("channel lava preset");
        let lut = BlackbodyLut::new();
        let expected = build_glow_mesh(&primary, secondary.as_ref(), &lut);
        assert!(!expected.indices.is_empty());

        let mut reused = Mesh::default();
        let mut scratch = GlowMeshScratch::new();
        assert!(build_glow_mesh_into(
            &mut reused,
            &mut scratch,
            true,
            &primary,
            secondary.as_ref(),
            &lut
        ));
        assert_eq!(reused.vertices, expected.vertices);
        assert_eq!(reused.surface, expected.surface);
        assert_eq!(reused.indices, expected.indices);

        // Unchanged thickness and identical glow mask skips rebuilding entirely.
        assert!(!build_glow_mesh_into(
            &mut reused,
            &mut scratch,
            false,
            &primary,
            secondary.as_ref(),
            &lut
        ));

        let v_ptr = reused.vertices.as_ptr();
        let s_ptr = reused.surface.as_ptr();
        let i_ptr = reused.indices.as_ptr();
        assert!(build_glow_mesh_into(
            &mut reused,
            &mut scratch,
            true,
            &primary,
            secondary.as_ref(),
            &lut
        ));
        assert_eq!(reused.vertices.as_ptr(), v_ptr);
        assert_eq!(reused.surface.as_ptr(), s_ptr);
        assert_eq!(reused.indices.as_ptr(), i_ptr);
    }
}
