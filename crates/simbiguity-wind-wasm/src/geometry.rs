//! 3D geometry builders, terrain wind/gust texture baking, forest canopy
//! meshes, meadow grass blade tufts, and 3D wind streamline ribbons.

use std::vec;
use std::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::{Quat, Vec3};
use simbiguity_plants::GrassBlade;
use simbiguity_render::{InstanceTransform, Mesh, Scene, Texture, TextureId};
use simbiguity_wind::WindField;

use crate::presets::{
    world_to_render, PresetTerrain, CELL_SIZE_M, GRID_N, METRES_PER_UNIT, VERTICAL_EXAGGERATION,
    WORLD_SPAN_M,
};

/// Resolution of the dynamic terrain wind/gust overlay texture.
pub const WIND_TEX_SIZE: u32 = 48;

/// Builds a smooth terrain heightfield [`Mesh`] with per-vertex UVs `[0, 1]^2`
/// and outward-facing normals for the `GRID_N × GRID_N` landscape.
#[allow(dead_code)]
pub(crate) fn build_terrain_mesh(heights: &[f64]) -> Mesh {
    let n = GRID_N;
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let wy = heights[iz * n + ix];
        world_to_render(Vec3::new(wx, wy, wz))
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
            // Right-handed Y-up: tz × tx points upward (+Y).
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
            // Counter-clockwise viewed from +Y: (a, c, b) and (b, c, d).
            indices.extend_from_slice(&[a, c, b, b, c, d]);
        }
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Builds a multi-blade tapered grass tuft mesh spanning `y ∈ [0, 1]` for
/// `simbiguity_render::GrassLayer`.
pub(crate) fn build_grass_tuft_mesh() -> Mesh {
    let mut m = TriMesh::default();
    let blade_specs: [(f64, f64, f64, f64, f64); 3] = [
        (0.00, 0.00, 0.00, 0.14, 1.00),
        (-0.22, 0.14, 2.094, 0.18, 0.90),
        (0.22, 0.14, -2.094, 0.17, 0.94),
    ];

    for (ox, oz, yaw, lean, h_scale) in blade_specs {
        let (sy, cy) = sin_cos(yaw);
        let xform = |x: f64, y: f64, z: f64| -> Vec3 {
            Vec3::new(x * cy + z * sy + ox, y, -x * sy + z * cy + oz)
        };
        let xnorm = |nx: f64, ny: f64, nz: f64| -> Vec3 {
            Vec3::new(nx * cy + nz * sy, ny, -nx * sy + nz * cy)
                .normalize()
                .unwrap_or(Vec3::Y)
        };
        let mut push = |p: Vec3, n: Vec3, uv: [f64; 2]| -> u32 {
            let id = m.positions.len() as u32;
            m.positions.push(p);
            m.normals.push(n);
            m.uvs.push(uv);
            m.tangents.push([1.0, 0.0, 0.0, 1.0]);
            id
        };

        let w0 = 0.18;
        let w1 = 0.11;
        let y1 = 0.52 * h_scale;
        let y2 = 1.00 * h_scale;
        let b0l = push(xform(-w0, 0.0, 0.0), xnorm(0.0, 0.35, 0.94), [0.0, 0.0]);
        let b0r = push(xform(w0, 0.0, 0.0), xnorm(0.0, 0.35, 0.94), [1.0, 0.0]);
        let b1l = push(
            xform(-w1, y1, lean * 0.35),
            xnorm(0.0, 0.55, 0.84),
            [0.0, 0.52],
        );
        let b1r = push(
            xform(w1, y1, lean * 0.35),
            xnorm(0.0, 0.55, 0.84),
            [1.0, 0.52],
        );
        let tip = push(xform(0.0, y2, lean), xnorm(0.0, 0.72, 0.69), [0.5, 1.0]);

        for [a, b, c] in [[b0l, b0r, b1r], [b0l, b1r, b1l], [b1l, b1r, tip]] {
            m.indices.push(a);
            m.indices.push(b);
            m.indices.push(c);
        }
    }
    Mesh::from_trimesh(&m)
}

/// Builds a stylized layered conifer tree mesh for the Forest Edge preset.
pub(crate) fn build_tree_canopy_mesh() -> Mesh {
    let mut out = Mesh::default();
    let tiers: [(f64, f64, f64); 3] = [(0.95, 1.25, 0.95), (0.75, 1.15, 1.65), (0.50, 0.95, 2.25)];
    for (radius, height, base_y) in tiers {
        let cone = TriMesh::lathe(
            &[[0.001, base_y], [radius, base_y], [0.001, base_y + height]],
            8,
        );
        out.append(&Mesh::from_trimesh(&cone));
    }
    out
}

/// Builds a simple tree trunk cylinder mesh.
pub(crate) fn build_tree_trunk_mesh() -> Mesh {
    let mut cyl = TriMesh::cylinder(0.18, 1.05, 6);
    for v in &mut cyl.positions {
        v.y += 0.52;
    }
    Mesh::from_trimesh(&cyl)
}

/// Computes deterministic forest stand instance transforms on forest cells.
pub(crate) fn collect_forest_instances(terrain: &PresetTerrain) -> Vec<InstanceTransform> {
    let n = GRID_N;
    let mut out = Vec::new();
    for iz in 1..(n - 1) {
        for ix in 1..(n - 1) {
            let idx = iz * n + ix;
            if !terrain.is_forest[idx] {
                continue;
            }
            // Place 2 jittered trees per forest cell for a crisp, readable canopy edge.
            for k in 0..2 {
                let hash = ((ix * 73856093) ^ (iz * 19349663) ^ (k * 83492791)) as u64;
                let jx = ((hash & 0xFF) as f64 / 255.0 - 0.5) * CELL_SIZE_M * 0.72;
                let jz = (((hash >> 8) & 0xFF) as f64 / 255.0 - 0.5) * CELL_SIZE_M * 0.72;
                let wx = (ix as f64 + 0.5) * CELL_SIZE_M + jx;
                let wz = (iz as f64 + 0.5) * CELL_SIZE_M + jz;
                let wy = terrain.heights[idx];
                let rpos = world_to_render(Vec3::new(wx, wy, wz));
                let scale = 0.85 + (((hash >> 16) & 0xFF) as f64 / 255.0) * 0.45;
                let yaw = (((hash >> 24) & 0xFF) as f64 / 255.0) * core::f64::consts::TAU;
                let shade = 0.82 + (((hash >> 32) & 0x3F) as f32 / 63.0) * 0.30;
                out.push(InstanceTransform {
                    translation: rpos,
                    rotation: Quat::from_axis_angle(Vec3::Y, yaw),
                    scale,
                    tint: [0.11 * shade, 0.29 * shade, 0.14 * shade, 1.0],
                });
            }
        }
    }
    out
}

/// Converts [`GrassBlade`] roots from flat `y = 0` onto the 3D terrain surface
/// (omitting blades inside forest canopies).
pub(crate) fn project_grass_instances(
    blades: &[GrassBlade],
    wf: &WindField,
    terrain: &PresetTerrain,
) -> Vec<InstanceTransform> {
    let mut out = Vec::with_capacity(blades.len());
    for b in blades {
        let (wx, wz) = crate::presets::render_xz_to_world(b.position.x, b.position.z);
        let ix = ((wx / CELL_SIZE_M) as usize).min(GRID_N - 1);
        let iz = ((wz / CELL_SIZE_M) as usize).min(GRID_N - 1);
        if terrain.is_forest[iz * GRID_N + ix] {
            continue;
        }
        let wy = wf.terrain_height_at(wx, wz);
        let ry = (wy * VERTICAL_EXAGGERATION) / METRES_PER_UNIT;
        out.push(InstanceTransform {
            translation: Vec3::new(b.position.x, ry, b.position.z),
            rotation: Quat::from_axis_angle(Vec3::Y, b.yaw),
            scale: b.height * 1.65,
            tint: [b.tint[0], b.tint[1], b.tint[2], 1.0],
        });
    }
    out
}

/// Allocates the dynamic terrain albedo texture carrying landscape cover,
/// ridge speed-up tinting, and drifting Kaimal gust patches.
pub(crate) fn create_terrain_texture(scene: &mut Scene) -> TextureId {
    let n = WIND_TEX_SIZE;
    scene.add_texture(Texture {
        width: n,
        height: n,
        pixels: vec![128u8; (n * n * 4) as usize],
        srgb: true,
    })
}

/// Packs a raw RGBA8 wind-field texture at `height_agl` (m) into `out`:
/// `R = u_x mapped [-25, +25] m/s`, `G = u_z mapped [-25, +25] m/s`,
/// `B = speed mapped [0, 30] m/s`, `A = gust envelope [0, 255]`.
pub(crate) fn pack_wind_field_rgba8(
    wf: &WindField,
    width: u32,
    height: u32,
    height_agl: f64,
    out: &mut Vec<u8>,
) {
    let w = width.max(2);
    let h = height.max(2);
    let expected = (w * h * 4) as usize;
    if out.len() != expected {
        out.resize(expected, 0);
    }
    for py in 0..h {
        let wz = ((py as f64 + 0.5) / f64::from(h)) * WORLD_SPAN_M;
        for px in 0..w {
            let wx = ((px as f64 + 0.5) / f64::from(w)) * WORLD_SPAN_M;
            let ground = wf.terrain_height_at(wx, wz);
            let v = wf.wind_at(Vec3::new(wx, ground + height_agl, wz));
            let speed = sqrt(v.x * v.x + v.z * v.z);
            let gust = wf.gust_envelope_at(Vec3::new(wx, ground + height_agl, wz));
            let idx = ((py * w + px) * 4) as usize;
            out[idx] = (((v.x / 25.0) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            out[idx + 1] = (((v.z / 25.0) * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
            out[idx + 2] = ((speed / 30.0).clamp(0.0, 1.0) * 255.0) as u8;
            out[idx + 3] = (gust.clamp(0.0, 1.0) * 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_terrain, build_wind_field, SceneKind};

    /// Verifies `build_terrain_mesh` emits a finite `GRID_N × GRID_N` mesh
    /// from preset elevation heights.
    #[test]
    fn build_terrain_mesh_produces_valid_wind_heightfield() {
        let terrain = build_preset_terrain(SceneKind::WindOverRidge, 0.05);
        let mesh = build_terrain_mesh(&terrain.heights);
        assert_eq!(mesh.vertices.len(), GRID_N * GRID_N * 6);
        assert_eq!(mesh.surface.len(), GRID_N * GRID_N * 6);
        assert_eq!(mesh.indices.len(), (GRID_N - 1) * (GRID_N - 1) * 6);
        assert!(mesh.vertices.iter().all(|v| v.is_finite()));
    }

    /// Verifies `pack_wind_field_rgba8` clamps minimum dimensions to 2×2 and
    /// reuses `out`'s existing heap buffer on subsequent calls.
    #[test]
    fn pack_wind_field_rgba8_clamps_dimensions_and_reuses_buffer() {
        let terrain = build_preset_terrain(SceneKind::GustyAfternoon, 0.03);
        let wf = build_wind_field(SceneKind::GustyAfternoon, &terrain, 10.5, 260.0)
            .expect("gusty field");
        let mut buf = Vec::new();
        pack_wind_field_rgba8(&wf, 1, 1, 10.0, &mut buf);
        assert_eq!(buf.len(), 2 * 2 * 4);

        pack_wind_field_rgba8(&wf, 8, 8, 10.0, &mut buf);
        assert_eq!(buf.len(), 8 * 8 * 4);
        let ptr_before = buf.as_ptr();
        let cap_before = buf.capacity();
        pack_wind_field_rgba8(&wf, 8, 8, 10.0, &mut buf);
        assert_eq!(buf.as_ptr(), ptr_before);
        assert_eq!(buf.capacity(), cap_before);
    }
}
