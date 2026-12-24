//! 3D geometry builders, terrain wind/gust texture baking, forest canopy
//! meshes, meadow grass blade tufts, and 3D wind streamline ribbons.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_geometry::TriMesh;
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::{Quat, Vec3};
use simbiguity_plants::GrassBlade;
use simbiguity_render::{InstanceTransform, Mesh, Scene, Texture, TextureId};
use simbiguity_wind::WindField;

use crate::presets::{
    world_to_render, PresetTerrain, SceneKind, CELL_SIZE_M, GRID_N, METRES_PER_UNIT,
    VERTICAL_EXAGGERATION, WORLD_SPAN_M,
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

/// Bakes the dynamic terrain albedo texture combining biome colour (meadow,
/// rocky crest, forest floor) with live drifting gust patches and crest
/// speed-up / lee shelter wind shading.
pub(crate) fn bake_terrain_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    wf: &WindField,
    terrain: &PresetTerrain,
    kind: SceneKind,
) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let n = WIND_TEX_SIZE;
    let mut px = vec![0u8; (n * n * 4) as usize];
    let mean_ref = wf.state().mean_speed_m_s.max(1.0);

    for py in 0..n {
        let v = (py as f64 + 0.5) / f64::from(n);
        let wz = v * WORLD_SPAN_M;
        let iz = ((wz / CELL_SIZE_M) as usize).min(GRID_N - 1);
        for px_i in 0..n {
            let u = (px_i as f64 + 0.5) / f64::from(n);
            let wx = u * WORLD_SPAN_M;
            let ix = ((wx / CELL_SIZE_M) as usize).min(GRID_N - 1);

            let h = wf.terrain_height_at(wx, wz);
            let forest = terrain.is_forest[iz * GRID_N + ix];
            let vel = wf.wind_at(Vec3::new(wx, h + 10.0, wz));
            let speed = sqrt(vel.x * vel.x + vel.z * vel.z);
            let gust = wf.gust_envelope_at(Vec3::new(wx, h + 10.0, wz));

            // Base biome sRGB colour.
            let (mut r, mut g, mut b) = if forest {
                (0.14, 0.26, 0.13)
            } else if h > 30.0 {
                let rock = ((h - 30.0) / 24.0).clamp(0.0, 1.0);
                (0.26 + 0.22 * rock, 0.41 + 0.06 * rock, 0.18 + 0.22 * rock)
            } else {
                let hill_tint = (h / 30.0).clamp(0.0, 1.0);
                (
                    0.22 + 0.06 * hill_tint,
                    0.46 - 0.05 * hill_tint,
                    0.16 + 0.04 * hill_tint,
                )
            };

            // Visualize drifting gust patches (bright sunlit shimmer on gusts,
            // deeper meadow tone in lulls) and speed-up/shelter contrast.
            let speed_ratio = (speed / mean_ref).clamp(0.0, 2.0);
            match kind {
                SceneKind::GustyAfternoon => {
                    let g_shift = (gust - 0.5) * 0.42;
                    r += g_shift * 0.65;
                    g += g_shift * 0.85;
                    b += g_shift * 0.35;
                }
                SceneKind::WindOverRidge => {
                    // Highlight crest speed-up warm gold and lee shelter cool slate-green.
                    let boost = ((speed_ratio - 1.0) * 0.55).clamp(-0.25, 0.35);
                    if boost > 0.0 {
                        r += boost * 0.70;
                        g += boost * 0.40;
                        b -= boost * 0.12;
                    } else {
                        r += boost * 0.35;
                        g += boost * 0.15;
                        b -= boost * 0.45;
                    }
                }
                SceneKind::ForestEdge => {
                    let g_shift = (gust - 0.5) * 0.22;
                    r += g_shift * 0.45;
                    g += g_shift * 0.55;
                    b += g_shift * 0.20;
                }
                SceneKind::CalmMorning => {
                    let g_shift = (gust - 0.5) * 0.14;
                    r += g_shift * 0.40;
                    g += g_shift * 0.50;
                    b += g_shift * 0.25;
                }
            }

            let idx = ((py * n + px_i) * 4) as usize;
            px[idx] = (r.clamp(0.0, 1.0) * 255.0) as u8;
            px[idx + 1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
            px[idx + 2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
            px[idx + 3] = 255;
        }
    }
    tex.pixels = px;
}

/// Packs a raw RGBA8 wind-field texture at `height_agl` (m):
/// `R = u_x mapped [-25, +25] m/s`, `G = u_z mapped [-25, +25] m/s`,
/// `B = speed mapped [0, 30] m/s`, `A = gust envelope [0, 255]`.
pub(crate) fn pack_wind_field_rgba8(
    wf: &WindField,
    width: u32,
    height: u32,
    height_agl: f64,
) -> Vec<u8> {
    let w = width.max(2);
    let h = height.max(2);
    let mut out = vec![0u8; (w * h * 4) as usize];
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
    out
}

/// Builds 3D tapered wind streamline ribbons integrated through [`WindField`]
/// across multiple heights above ground. Returns `(low_speed_ribbons,
/// fast_speed_ribbons)` so fast crest/gust streaks glow warm gold while smooth
/// ambient streamlines glow crisp sky-cyan.
pub(crate) fn build_streamline_meshes(wf: &WindField, phase_s: f64) -> (Mesh, Mesh) {
    let mut ambient = Mesh::default();
    let mut fast = Mesh::default();
    let mean_speed = wf.state().mean_speed_m_s;
    if mean_speed <= 0.15 {
        return (ambient, fast);
    }

    // Seed streamlines on a regular 5 × 2 grid in the upwind/central landscape.
    let z_fracs = [0.16, 0.33, 0.50, 0.67, 0.84];
    let agl_layers = [12.0, 32.0];
    let x_starts = [0.06, 0.42];
    let ds_m = 14.0;
    let steps = 20;
    // Animated pulse offset slides ribbon dash window gently downwind.
    let dash_shift = (phase_s * mean_speed * 0.45) % 80.0;

    for &agl in &agl_layers {
        for &zf in &z_fracs {
            for &xf in &x_starts {
                let mut p = Vec3::new(
                    xf * WORLD_SPAN_M + (dash_shift * 0.35),
                    0.0,
                    zf * WORLD_SPAN_M,
                );
                if p.x >= WORLD_SPAN_M - 10.0 {
                    p.x -= WORLD_SPAN_M * 0.75;
                }
                p.y = wf.terrain_height_at(p.x, p.z) + agl;

                let mut pts = Vec::with_capacity(steps + 1);
                let mut speeds = Vec::with_capacity(steps + 1);

                for _ in 0..=steps {
                    if p.x < 4.0
                        || p.x > WORLD_SPAN_M - 4.0
                        || p.z < 4.0
                        || p.z > WORLD_SPAN_M - 4.0
                    {
                        break;
                    }
                    let ground = wf.terrain_height_at(p.x, p.z);
                    if p.y < ground + 2.5 {
                        p.y = ground + 2.5;
                    }
                    let v = wf.wind_at(p);
                    let spd = v.length();
                    pts.push(world_to_render(p));
                    speeds.push(spd);
                    if spd < 0.25 {
                        break;
                    }
                    // Midpoint (RK2) step keeps streamlines smoothly hugging ridges.
                    let dir1 = v * (1.0 / spd);
                    let mid = p + dir1 * (ds_m * 0.5);
                    let v2 = wf.wind_at(mid);
                    let spd2 = v2.length();
                    let dir2 = if spd2 > 0.25 { v2 * (1.0 / spd2) } else { dir1 };
                    p += dir2 * ds_m;
                }

                if pts.len() < 3 {
                    continue;
                }
                let avg_speed = speeds.iter().sum::<f64>() / speeds.len() as f64;
                let target = if avg_speed > mean_speed * 1.18 {
                    &mut fast
                } else {
                    &mut ambient
                };
                append_ribbon(target, &pts, 0.18);
            }
        }
    }

    (ambient, fast)
}

/// Appends a double-sided tapered 3D ribbon along polyline `pts` into `out`.
fn append_ribbon(out: &mut Mesh, pts: &[Vec3], half_width: f64) {
    let count = pts.len();
    if count < 2 {
        return;
    }
    let base = (out.vertices.len() / 6) as u32;
    for (i, &p) in pts.iter().enumerate() {
        let tang = if i == 0 {
            pts[1] - pts[0]
        } else if i + 1 == count {
            pts[i] - pts[i - 1]
        } else {
            pts[i + 1] - pts[i - 1]
        };
        let t_dir = tang.normalize().unwrap_or(Vec3::X);
        let side = t_dir.cross(Vec3::Y).normalize().unwrap_or(Vec3::Z);
        let normal = side.cross(t_dir).normalize().unwrap_or(Vec3::Y);
        // Taper sharply at tail and form an arrowhead flare near the leading tip.
        let frac = i as f64 / (count - 1) as f64;
        let width_scale = if frac > 0.84 {
            (1.0 - frac) / 0.16 * 1.9
        } else {
            0.35 + 0.65 * frac
        };
        let hw = half_width * width_scale;
        let left = p - side * hw;
        let right = p + side * hw;
        out.vertices.extend_from_slice(&[
            left.x as f32,
            left.y as f32,
            left.z as f32,
            normal.x as f32,
            normal.y as f32,
            normal.z as f32,
        ]);
        out.vertices.extend_from_slice(&[
            right.x as f32,
            right.y as f32,
            right.z as f32,
            normal.x as f32,
            normal.y as f32,
            normal.z as f32,
        ]);
        out.surface.extend_from_slice(&[
            frac as f32,
            0.0,
            t_dir.x as f32,
            t_dir.y as f32,
            t_dir.z as f32,
            1.0,
        ]);
        out.surface.extend_from_slice(&[
            frac as f32,
            1.0,
            t_dir.x as f32,
            t_dir.y as f32,
            t_dir.z as f32,
            1.0,
        ]);
    }
    for i in 0..(count - 1) {
        let a = base + (i * 2) as u32;
        let b = a + 1;
        let c = a + 2;
        let d = a + 3;
        // Double-sided so ribbons stay visible from any orbit angle.
        out.indices
            .extend_from_slice(&[a, b, c, b, d, c, a, c, b, b, c, d]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::build_preset_terrain;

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
}
