//! 3D heightfield mesh builder, live sand/snow shadow-zone texture baking,
//! 3D saltation grain ribbons, and wooden snow-fence geometry.

use std::vec;
use std::vec::Vec;

use simbiguity_aeolian::{bagnold_flux, threshold_friction_velocity, DuneField};
use simbiguity_geometry::TriMesh;
use simbiguity_math::float::sin;
use simbiguity_math::Vec3;
use simbiguity_render::{Mesh, Scene, Texture, TextureId};

use crate::presets::{world_to_render, MaterialKind, CELL_SIZE_M, GRID_N};

/// Resolution of the dynamic dune surface albedo texture (`GRID_N × GRID_N`).
pub const DUNE_TEX_SIZE: u32 = GRID_N as u32;

/// Builds the `GRID_N × GRID_N` heightfield mesh from `field`'s surface heights
/// (`bedrock + sand`), with outward-facing Y-up normals and `[0, 1]^2` UVs.
#[allow(dead_code)]
pub(crate) fn build_dune_mesh(field: &DuneField) -> Mesh {
    let n = GRID_N;
    let sand = field.sand_depths();
    let bedrock = field.bedrock();
    let mut vertices = Vec::with_capacity(n * n * 6);
    let mut surface = Vec::with_capacity(n * n * 6);
    let mut indices = Vec::with_capacity((n - 1) * (n - 1) * 6);

    let sample_pos = |ix: usize, iz: usize| -> Vec3 {
        let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let idx = iz * n + ix;
        world_to_render(Vec3::new(wx, bedrock[idx] + sand[idx], wz))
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

/// Allocates the dynamic `GRID_N × GRID_N` sRGB surface texture in `scene`.
pub(crate) fn create_dune_texture(scene: &mut Scene) -> TextureId {
    let pixels = vec![200u8; (DUNE_TEX_SIZE * DUNE_TEX_SIZE * 4) as usize];
    scene.add_texture(Texture {
        width: DUNE_TEX_SIZE,
        height: DUNE_TEX_SIZE,
        pixels,
        srgb: true,
    })
}

/// Allocates a weathered timber sRGB texture for the slatted wooden snow fence.
pub(crate) fn create_fence_wood_texture(scene: &mut Scene) -> TextureId {
    let mut pixels = Vec::with_capacity(16 * 4);
    for y in 0..4usize {
        for x in 0..4usize {
            let grain = if (x + y * 2) % 3 == 0 { -8i16 } else { 6i16 };
            let r = (122 + grain).clamp(0, 255) as u8;
            let g = (84 + grain).clamp(0, 255) as u8;
            let b = (52 + grain / 2).clamp(0, 255) as u8;
            pixels.extend_from_slice(&[r, g, b, 255]);
        }
    }
    scene.add_texture(Texture {
        width: 4,
        height: 4,
        pixels,
        srgb: true,
    })
}

/// Bakes live surface colours onto the dune texture: sunlit golden sand (or
/// crisp alpine snow), subtle wind-aligned micro-ripples on active stoss faces,
/// darker 15° leeward shadow-zone slip faces, and exposed reg/tundra bedrock
/// where loose cover scours thin.
pub(crate) fn bake_dune_texture(
    scene: &mut Scene,
    tex_id: TextureId,
    field: &DuneField,
    mat_kind: MaterialKind,
) {
    let Some(tex) = scene.textures.get_mut(tex_id.0 as usize) else {
        return;
    };
    let n = GRID_N;
    let sand = field.sand_depths();
    let shadow = field.shadow_mask();
    let wdir = field.wind_direction();
    let is_snow = mat_kind.is_snow();

    // Scale height shading smoothly to the current max relief.
    let max_h = sand.iter().copied().fold(0.5_f64, f64::max);

    for iz in 0..n {
        let iz_f = iz as f64;
        let along_z = iz_f * wdir.y;
        let cross_z = iz_f * wdir.x;
        let row = iz * n;
        for ix in 0..n {
            let idx = row + ix;
            let h = sand[idx];
            let shadowed = shadow[idx] != 0;
            let h_norm = (h / max_h).clamp(0.0, 1.0);
            let bare_mix = (1.0 - (h / 0.14)).clamp(0.0, 1.0);

            // Subtle wind-normal micro-ripple pattern on exposed sand/snow.
            let along = ix as f64 * wdir.x + along_z;
            let cross = -(ix as f64) * wdir.y + cross_z;
            let ripple = if shadowed || bare_mix > 0.7 {
                0.0
            } else {
                0.035 * sin(along * 1.45 + 0.35 * sin(cross * 0.35))
            };

            let (mut r, mut g, mut b) = if is_snow {
                // Alpine snow palette: luminous snow crests, icy blue lee shadows,
                // cold dark-slate tundra where snow scours bare.
                let snow_r = 0.84 + 0.14 * h_norm + ripple;
                let snow_g = 0.89 + 0.10 * h_norm + ripple;
                let snow_b = 0.96 + 0.04 * h_norm;
                let bare_r = 0.34;
                let bare_g = 0.39;
                let bare_b = 0.46;
                let mut cr = snow_r * (1.0 - bare_mix) + bare_r * bare_mix;
                let mut cg = snow_g * (1.0 - bare_mix) + bare_g * bare_mix;
                let mut cb = snow_b * (1.0 - bare_mix) + bare_b * bare_mix;
                if shadowed {
                    cr *= 0.72;
                    cg *= 0.81;
                    cb *= 0.94;
                }
                (cr, cg, cb)
            } else {
                // Warm Sahara quartz sand palette: bright honey crests, terracotta
                // 15° lee slip-face shadows, warm-grey desert reg bedrock.
                let sand_r = 0.78 + 0.17 * h_norm + ripple;
                let sand_g = 0.62 + 0.17 * h_norm + ripple * 0.8;
                let sand_b = 0.38 + 0.13 * h_norm + ripple * 0.5;
                let reg_r = 0.44;
                let reg_g = 0.38;
                let reg_b = 0.32;
                let mut cr = sand_r * (1.0 - bare_mix) + reg_r * bare_mix;
                let mut cg = sand_g * (1.0 - bare_mix) + reg_g * bare_mix;
                let mut cb = sand_b * (1.0 - bare_mix) + reg_b * bare_mix;
                if shadowed {
                    cr *= 0.66;
                    cg *= 0.57;
                    cb *= 0.50;
                }
                (cr, cg, cb)
            };

            // Slight crest highlight where elevation is high and exposed.
            if !shadowed && h_norm > 0.72 {
                let lift = (h_norm - 0.72) * 0.25;
                r += lift;
                g += lift * 0.95;
                b += lift * 0.85;
            }

            let off = idx * 4;
            tex.pixels[off] = (r.clamp(0.0, 1.0) * 255.0) as u8;
            tex.pixels[off + 1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
            tex.pixels[off + 2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
            tex.pixels[off + 3] = 255;
        }
    }
}

/// Builds 3D saltation grain-streamer ribbons skimming just above active exposed
/// sand/snow crests in the downwind direction. Returns an empty mesh when wind
/// is below threshold (`u* < u*t`) so sub-threshold scenes look visibly still.
pub(crate) fn build_saltation_ribbons(field: &DuneField, phase: f64) -> Mesh {
    let mat = field.material();
    let u_t = threshold_friction_velocity(&mat);
    let u_vals = field.friction_velocities();
    let max_u = u_vals.iter().copied().fold(0.0_f64, f64::max);
    if max_u < u_t || u_t <= 0.0 {
        return Mesh::default();
    }

    let q_max = bagnold_flux(&mat, max_u);
    if q_max <= 0.0 {
        return Mesh::default();
    }

    let wdir = field.wind_direction();
    let perp = Vec3::new(-wdir.y, 0.0, wdir.x);
    let n = GRID_N;
    let sand = field.sand_depths();
    let shadow = field.shadow_mask();

    let ribbon_half_w = 0.13;
    let ribbon_len_m = (4.0 + 5.0 * ((max_u / u_t) - 1.0).clamp(0.0, 2.0)).min(9.5);
    let segments = 5usize;

    // Sample a staggered grid of exposed active cells for crisp, readable streamers.
    let stride = 7usize;
    let grid_samples = (n - 6).div_ceil(stride).max(1);
    let max_ribbons = grid_samples * grid_samples;
    let mut vertices = Vec::with_capacity(max_ribbons * (segments + 1) * 12);
    let mut indices = Vec::with_capacity(max_ribbons * segments * 6);
    for iz in (3..(n - 3)).step_by(stride) {
        for ix in (3..(n - 3)).step_by(stride) {
            let idx = iz * n + ix;
            if shadow[idx] != 0 || sand[idx] < 0.25 || u_vals[idx] < u_t {
                continue;
            }
            let drift = ((phase * 3.8 + (ix as f64) * 0.73 + (iz as f64) * 1.19) % 4.0) - 2.0;
            let start_x = ((ix as f64 + 0.5) + wdir.x * drift).clamp(2.0, (n - 3) as f64);
            let start_z = ((iz as f64 + 0.5) + wdir.y * drift).clamp(2.0, (n - 3) as f64);

            let base_v = (vertices.len() / 6) as u32;
            for s in 0..=segments {
                let t = s as f64 / segments as f64;
                let wx = (start_x + wdir.x * ribbon_len_m * t).clamp(1.0, (n - 2) as f64);
                let wz = (start_z + wdir.y * ribbon_len_m * t).clamp(1.0, (n - 2) as f64);
                let arch = 0.35 + 0.55 * sin(t * core::f64::consts::PI);
                let wy = field.height_at(wx, wz) + arch;
                let p = world_to_render(Vec3::new(wx, wy, wz));
                let half_w = ribbon_half_w * (0.4 + 0.6 * sin(t * core::f64::consts::PI));

                let pl = p - perp * half_w;
                let pr = p + perp * half_w;
                vertices.extend_from_slice(&[
                    pl.x as f32,
                    pl.y as f32,
                    pl.z as f32,
                    0.0,
                    1.0,
                    0.0,
                    pr.x as f32,
                    pr.y as f32,
                    pr.z as f32,
                    0.0,
                    1.0,
                    0.0,
                ]);
            }

            for s in 0..segments {
                let a = base_v + (s as u32) * 2;
                let b = a + 1;
                let c = a + 2;
                let d = a + 3;
                indices.extend_from_slice(&[a, c, b, b, c, d]);
            }
        }
    }

    Mesh {
        vertices,
        surface: Vec::new(),
        indices,
    }
}

/// Builds a wooden slatted 3D snow fence mesh along any cells with `obstacles[i] > 0`.
pub(crate) fn build_snow_fence_mesh(obstacles: &[f64]) -> Mesh {
    let mut out = Mesh::default();
    let n = GRID_N;

    // Collect fence span in Z for x = 22 (generalised over any obstacle column).
    let mut fence_cells: Vec<(usize, usize, f64)> = Vec::new();
    for iz in 0..n {
        for ix in 0..n {
            let h = obstacles[iz * n + ix];
            if h > 0.0 {
                fence_cells.push((ix, iz, h));
            }
        }
    }
    if fence_cells.is_empty() {
        return out;
    }

    // Place vertical fence posts every 4 cells along the barrier.
    for (k, &(ix, iz, oh)) in fence_cells.iter().enumerate() {
        if k % 4 != 0 && k + 1 != fence_cells.len() {
            continue;
        }
        let base = world_to_render(Vec3::new(
            (ix as f64 + 0.5) * CELL_SIZE_M,
            0.0,
            (iz as f64 + 0.5) * CELL_SIZE_M,
        ));
        let top = world_to_render(Vec3::new(
            (ix as f64 + 0.5) * CELL_SIZE_M,
            oh + 0.45,
            (iz as f64 + 0.5) * CELL_SIZE_M,
        ));
        let h_r = (top.y - base.y).max(0.2);
        let mut post = TriMesh::rounded_cuboid(Vec3::new(0.11, h_r, 0.11), 0.015, 1);
        for v in &mut post.positions {
            v.x += base.x;
            v.y += base.y + h_r * 0.5;
            v.z += base.z;
        }
        out.append(&Mesh::from_trimesh(&post));
    }

    // Four horizontal wooden rails spanning the fence length.
    let first = fence_cells[0];
    let last = fence_cells[fence_cells.len() - 1];
    let p0 = world_to_render(Vec3::new(
        (first.0 as f64 + 0.5) * CELL_SIZE_M,
        0.0,
        (first.1 as f64 + 0.5) * CELL_SIZE_M,
    ));
    let p1 = world_to_render(Vec3::new(
        (last.0 as f64 + 0.5) * CELL_SIZE_M,
        0.0,
        (last.1 as f64 + 0.5) * CELL_SIZE_M,
    ));
    let top_y = world_to_render(Vec3::new(0.0, first.2 + 0.35, 0.0)).y;
    let span_z = (p1.z - p0.z).abs().max(0.2);
    let mid_z = 0.5 * (p0.z + p1.z);
    let mid_x = 0.5 * (p0.x + p1.x);

    for rail in 0..4 {
        let frac = 0.24 + (rail as f64) * 0.22;
        let ry = top_y * frac;
        let mut slat = TriMesh::rounded_cuboid(Vec3::new(0.06, 0.11, span_z + 0.15), 0.01, 1);
        for v in &mut slat.positions {
            v.x += mid_x;
            v.y += ry;
            v.z += mid_z;
        }
        out.append(&Mesh::from_trimesh(&slat));
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_field, SceneKind};

    /// Verifies `build_dune_mesh` emits a valid GRID_N x GRID_N heightfield mesh
    /// with finite vertices, UVs, and triangle indices.
    #[test]
    fn build_dune_mesh_produces_valid_heightfield() {
        let (field, _) = build_preset_field(SceneKind::Barchans, MaterialKind::Sand, 0.48, 270.0)
            .expect("barchans preset");
        let mesh = build_dune_mesh(&field);
        assert_eq!(mesh.vertices.len(), GRID_N * GRID_N * 6);
        assert_eq!(mesh.surface.len(), GRID_N * GRID_N * 6);
        assert_eq!(mesh.indices.len(), (GRID_N - 1) * (GRID_N - 1) * 6);
        assert!(mesh.vertices.iter().all(|v| v.is_finite()));
    }
}
