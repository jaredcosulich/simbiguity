//! Shared terrain elevation, paddock daylight/IBL setup, terrain mesh builder,
//! fence & grass instancing, and breeze animation for the 3D paddock view.

use std::vec::Vec;

use simbiguity_math::float::{atan2, clamp_f64, floor, sin, sqrt};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{
    Daylight, InstanceSet, InstanceTransform, Maps, Material, Mesh, MeshId, NodeId, Scene, SkyIbl,
};

use crate::paddock_assets::{
    bake_paddock_terrain_texture, bake_wood_texture, build_fence_section_mesh, sky_radiance,
};

/// Terrain mesh grid along X (36 m strip at 0.138 m spacing for < 3.5 mm bump fidelity).
pub(crate) const TERRAIN_COLS: usize = 260;
/// Terrain mesh grid along Z (36 m width spanning `[-18, +18]`).
pub(crate) const TERRAIN_ROWS: usize = 36;
/// Terrain mesh X span behind the anchor, metres.
pub(crate) const TERRAIN_BACK_M: f64 = 16.0;
/// Terrain mesh X span ahead of the anchor, metres.
pub(crate) const TERRAIN_AHEAD_M: f64 = 20.0;
/// Terrain mesh half-width in Z, metres.
pub(crate) const TERRAIN_HALF_Z: f64 = 18.0;

/// Shared terrain elevation `y(x, z)` used by both `Animal::step` and the drawn
/// terrain mesh so planted feet never float above or sink into the ground.
///
/// Along the track centreline (`z = 0`), this matches `crate::ground_fn(terrain_kind, x)`
/// bit-for-bit. When `lateral_on` is `true`, a subtle lateral undulation
/// `0.02 * sin(0.9 * z)` is added (zero at `z = 0`, `< 0.4 cm` across a horse's hip width).
pub fn paddock_ground_at(terrain_kind: u32, lateral_on: bool, x: f64, z: f64) -> f64 {
    let base = crate::ground_fn(terrain_kind, x);
    if lateral_on {
        base + 0.02 * sin(0.9 * z)
    } else {
        base
    }
}

/// Configures golden-hour outdoor sunlight and procedural `SkyIbl` on `scene`.
pub(crate) fn setup_paddock_lighting(scene: &mut Scene) {
    scene.clear = [0.48, 0.67, 0.88, 1.0];
    let sun_toward = Vec3::new(-0.46, 0.42, 0.78).normalize().unwrap_or(Vec3::Y);
    scene.set_daylight(&Daylight {
        sun_toward,
        sun_lux: 62_000.0,
        sun_color: [1.0, 0.94, 0.83],
        ambient_lux: 14_500.0,
    });
    scene.ev100 = 13.7;
    let mut sky_ibl = SkyIbl::from_radiance(16, |d| sky_radiance(d, sun_toward), 1);
    sky_ibl.outdoor = true;
    scene.sky_ibl = Some(sky_ibl);
}

/// Evaluates `ground_fn(terrain_kind, x)` along the terrain X columns (`TERRAIN_COLS + 1` samples).
pub(crate) fn sample_ground_profile_x(center_x: f64, terrain_kind: u32) -> [f64; TERRAIN_COLS + 1] {
    let x0 = center_x - TERRAIN_BACK_M;
    let span_x = TERRAIN_BACK_M + TERRAIN_AHEAD_M;
    let mut profile = [0.0; TERRAIN_COLS + 1];
    if terrain_kind == 0 {
        return profile;
    }
    for (ix, slot) in profile.iter_mut().enumerate() {
        let x = x0 + (ix as f64) / (TERRAIN_COLS as f64) * span_x;
        *slot = crate::ground_fn(terrain_kind, x);
    }
    profile
}

/// Linearly interpolates a precomputed X ground profile at world coordinate `x`.
pub(crate) fn interp_ground_profile_x(
    profile: &[f64; TERRAIN_COLS + 1],
    center_x: f64,
    x: f64,
) -> f64 {
    let x0 = center_x - TERRAIN_BACK_M;
    let span_x = TERRAIN_BACK_M + TERRAIN_AHEAD_M;
    let fx = clamp_f64(
        (x - x0) / span_x * (TERRAIN_COLS as f64),
        0.0,
        (TERRAIN_COLS as f64) - 1e-6,
    );
    let ix = (floor(fx) as usize).min(TERRAIN_COLS - 1);
    let t = fx - (ix as f64);
    profile[ix] + t * (profile[ix + 1] - profile[ix])
}

/// Separable per-column terrain samples along X reused across every Z row.
struct TerrainXProfile {
    xs_f32: [f32; TERRAIN_COLS + 1],
    u_worlds: [f32; TERRAIN_COLS + 1],
    base_ys: [f64; TERRAIN_COLS + 1],
    neg_slope_xs: [f64; TERRAIN_COLS + 1],
    sx2_plus_1: [f64; TERRAIN_COLS + 1],
    tangents: [[f32; 3]; TERRAIN_COLS + 1],
}

/// Precomputes the separable X profile (world position, UV, height, slope, tangent)
/// once per terrain column around `center_x`.
fn compute_terrain_x_profile(center_x: f64, terrain_kind: u32, eps: f64) -> TerrainXProfile {
    let x0 = center_x - TERRAIN_BACK_M;
    let span_x = TERRAIN_BACK_M + TERRAIN_AHEAD_M;
    let inv_2eps = 1.0 / (2.0 * eps);
    let mut profile = TerrainXProfile {
        xs_f32: [0.0f32; TERRAIN_COLS + 1],
        u_worlds: [0.0f32; TERRAIN_COLS + 1],
        base_ys: [0.0f64; TERRAIN_COLS + 1],
        neg_slope_xs: [0.0f64; TERRAIN_COLS + 1],
        sx2_plus_1: [1.0f64; TERRAIN_COLS + 1],
        tangents: [[1.0f32, 0.0f32, 0.0f32]; TERRAIN_COLS + 1],
    };
    for ix in 0..=TERRAIN_COLS {
        let ux = (ix as f64) / (TERRAIN_COLS as f64);
        let x = x0 + ux * span_x;
        profile.xs_f32[ix] = x as f32;
        profile.u_worlds[ix] = (x * 0.25) as f32;
        if terrain_kind != 0 {
            let by = crate::ground_fn(terrain_kind, x);
            let sx = (crate::ground_fn(terrain_kind, x + eps)
                - crate::ground_fn(terrain_kind, x - eps))
                * inv_2eps;
            let t = Vec3::new(1.0, sx, 0.0).normalize().unwrap_or(Vec3::X);
            profile.base_ys[ix] = by;
            let nsx = -sx;
            profile.neg_slope_xs[ix] = nsx;
            profile.sx2_plus_1[ix] = nsx * nsx + 1.0;
            profile.tangents[ix] = [t.x as f32, t.y as f32, t.z as f32];
        }
    }
    profile
}

/// Fills `vertices` and `surface` buffers for the paddock terrain strip around `center_x`
/// without reallocating or touching the constant grid index buffer.
fn fill_terrain_vertex_buffers(
    vertices: &mut [f32],
    surface: &mut [f32],
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
) {
    let z0 = -TERRAIN_HALF_Z;
    let span_z = 2.0 * TERRAIN_HALF_Z;
    let eps = 0.05;
    let inv_2eps = 1.0 / (2.0 * eps);
    let cols_plus_1 = TERRAIN_COLS + 1;
    let col = compute_terrain_x_profile(center_x, terrain_kind, eps);

    for iz in 0..=TERRAIN_ROWS {
        let vz = (iz as f64) / (TERRAIN_ROWS as f64);
        let z = z0 + vz * span_z;
        let lat_y = if lateral_on { 0.02 * sin(0.9 * z) } else { 0.0 };
        let slope_z = if lateral_on {
            0.02 * (sin(0.9 * (z + eps)) - sin(0.9 * (z - eps))) * inv_2eps
        } else {
            0.0
        };
        let neg_sz = -slope_z;
        let sz2 = neg_sz * neg_sz;
        let flat_n = if terrain_kind == 0 {
            let n = Vec3::new(0.0, 1.0, neg_sz).normalize().unwrap_or(Vec3::Y);
            (n.x as f32, n.y as f32, n.z as f32)
        } else {
            (0.0f32, 1.0f32, 0.0f32)
        };
        let z_f32 = z as f32;
        let vz_f32 = vz as f32;
        let row_base = iz * cols_plus_1 * 6;
        let v_row = &mut vertices[row_base..row_base + cols_plus_1 * 6];
        let s_row = &mut surface[row_base..row_base + cols_plus_1 * 6];
        for (ix, (v, s)) in v_row
            .chunks_exact_mut(6)
            .zip(s_row.chunks_exact_mut(6))
            .enumerate()
        {
            let y = col.base_ys[ix] + lat_y;
            let (nx, ny, nz) = if terrain_kind == 0 {
                flat_n
            } else {
                let len = sqrt(col.sx2_plus_1[ix] + sz2);
                if len > 0.0 && len.is_finite() {
                    (
                        (col.neg_slope_xs[ix] / len) as f32,
                        (1.0 / len) as f32,
                        (neg_sz / len) as f32,
                    )
                } else {
                    (0.0f32, 1.0f32, 0.0f32)
                }
            };
            v.copy_from_slice(&[col.xs_f32[ix], y as f32, z_f32, nx, ny, nz]);
            let t = col.tangents[ix];
            s.copy_from_slice(&[col.u_worlds[ix], vz_f32, t[0], t[1], t[2], 1.0]);
        }
    }
}

/// Builds the sunlit paddock terrain strip mesh around `center_x`.
pub(crate) fn build_terrain_mesh(center_x: f64, terrain_kind: u32, lateral_on: bool) -> Mesh {
    let v_count = (TERRAIN_COLS + 1) * (TERRAIN_ROWS + 1);
    let mut vertices = std::vec![0.0f32; v_count * 6];
    let mut surface = std::vec![0.0f32; v_count * 6];
    fill_terrain_vertex_buffers(
        &mut vertices,
        &mut surface,
        center_x,
        terrain_kind,
        lateral_on,
    );

    let mut indices = Vec::with_capacity(TERRAIN_COLS * TERRAIN_ROWS * 6);
    let stride = (TERRAIN_COLS + 1) as u32;
    for iz in 0..(TERRAIN_ROWS as u32) {
        for ix in 0..(TERRAIN_COLS as u32) {
            let i00 = iz * stride + ix;
            let i10 = i00 + 1;
            let i01 = i00 + stride;
            let i11 = i01 + 1;
            indices.extend_from_slice(&[i00, i01, i10, i10, i01, i11]);
        }
    }

    Mesh {
        vertices,
        indices,
        surface,
    }
}

/// Updates an existing paddock terrain strip mesh in place around `center_x`,
/// reusing its vertex, surface, and constant grid index allocations.
pub(crate) fn update_terrain_mesh_in_place(
    mesh: &mut Mesh,
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
) {
    let need = (TERRAIN_COLS + 1) * (TERRAIN_ROWS + 1) * 6;
    if mesh.vertices.len() != need || mesh.surface.len() != need {
        *mesh = build_terrain_mesh(center_x, terrain_kind, lateral_on);
        return;
    }
    fill_terrain_vertex_buffers(
        &mut mesh.vertices,
        &mut mesh.surface,
        center_x,
        terrain_kind,
        lateral_on,
    );
}

/// Evaluates the exact drawn terrain triangle surface Y at `(x, z)` by
/// barycentrically interpolating the vertex heights of `mesh`.
pub(crate) fn sample_drawn_terrain_y(mesh: &Mesh, center_x: f64, x: f64, z: f64) -> f64 {
    let x0 = center_x - TERRAIN_BACK_M;
    let span_x = TERRAIN_BACK_M + TERRAIN_AHEAD_M;
    let z0 = -TERRAIN_HALF_Z;
    let span_z = 2.0 * TERRAIN_HALF_Z;
    let fx = clamp_f64(
        (x - x0) / span_x * (TERRAIN_COLS as f64),
        0.0,
        (TERRAIN_COLS as f64) - 1e-6,
    );
    let fz = clamp_f64(
        (z - z0) / span_z * (TERRAIN_ROWS as f64),
        0.0,
        (TERRAIN_ROWS as f64) - 1e-6,
    );
    let ix = (floor(fx) as usize).min(TERRAIN_COLS - 1);
    let iz = (floor(fz) as usize).min(TERRAIN_ROWS - 1);
    let tx = fx - (ix as f64);
    let tz = fz - (iz as f64);
    let stride = TERRAIN_COLS + 1;
    let y_at = |c: usize, r: usize| -> f64 { mesh.position(r * stride + c).y };
    let y00 = y_at(ix, iz);
    let y10 = y_at(ix + 1, iz);
    let y01 = y_at(ix, iz + 1);
    let y11 = y_at(ix + 1, iz + 1);
    if tx + tz <= 1.0 {
        y00 + tx * (y10 - y00) + tz * (y01 - y00)
    } else {
        y11 + (1.0 - tx) * (y01 - y11) + (1.0 - tz) * (y10 - y11)
    }
}

/// Refills `out` in place with slope-aligned wooden post-and-rail paddock fence
/// instances along the far verge, avoiding heap allocation on terrain re-centres.
pub(crate) fn rebuild_fence_instances(
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
    out: &mut Vec<InstanceTransform>,
) {
    let spacing = 3.0;
    let first_idx = floor((center_x - TERRAIN_BACK_M) / spacing) as i64;
    let last_idx = floor((center_x + TERRAIN_AHEAD_M - spacing) / spacing) as i64;
    let z = -3.4;
    out.clear();
    for idx in first_idx..=last_idx {
        let x = (idx as f64) * spacing;
        let y0 = paddock_ground_at(terrain_kind, lateral_on, x, z);
        let y1 = paddock_ground_at(terrain_kind, lateral_on, x + spacing, z);
        let slope = atan2(y1 - y0, spacing);
        out.push(InstanceTransform {
            translation: Vec3::new(x, y0 - 0.04, z),
            rotation: Quat::from_axis_angle(Vec3::Z, slope),
            scale: 1.0,
            tint: [1.0, 1.0, 1.0, 1.0],
        });
    }
}

/// Builds slope-aligned wooden post-and-rail paddock fence instances along the far verge.
pub(crate) fn build_fence_instances(
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
) -> Vec<InstanceTransform> {
    let mut out = Vec::new();
    rebuild_fence_instances(center_x, terrain_kind, lateral_on, &mut out);
    out
}

/// Adds the textured paddock terrain strip and wooden post-and-rail fence instances to `scene`.
pub(crate) fn init_terrain_and_fence(
    scene: &mut Scene,
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
) -> (MeshId, NodeId, usize) {
    let terrain_tex = scene.add_texture(bake_paddock_terrain_texture());
    let wood_tex = scene.add_texture(bake_wood_texture());
    let terrain_mesh = scene.add_mesh(build_terrain_mesh(center_x, terrain_kind, lateral_on));
    scene.dynamic_meshes.push(terrain_mesh);
    let terrain_mat = Material::textured(
        Maps {
            albedo: Some(terrain_tex),
            ..Maps::NONE
        },
        0.90,
        0.0,
    );
    let terrain_node = scene.add_node(terrain_mesh, Mat4::IDENTITY, terrain_mat);

    let fence_mesh = scene.add_mesh(build_fence_section_mesh());
    let fence_mat = Material::textured(
        Maps {
            albedo: Some(wood_tex),
            ..Maps::NONE
        },
        0.86,
        0.0,
    );
    let fence_set_idx = scene.instance_sets.len();
    scene.add_instance_set(InstanceSet {
        mesh: fence_mesh,
        material: fence_mat,
        transforms: build_fence_instances(center_x, terrain_kind, lateral_on),
        lods: Vec::new(),
        impostor: None,
        casts_shadow: false,
    });
    (terrain_mesh, terrain_node, fence_set_idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `compute_terrain_x_profile` produces unit tangents and zero height/slope
    /// for flat terrain and non-zero elevation/slope for bumpy terrain.
    #[test]
    fn compute_terrain_x_profile_matches_flat_and_bumpy() {
        let flat = compute_terrain_x_profile(5.0, 0, 0.05);
        assert!(flat.base_ys.iter().all(|&y| y == 0.0));
        assert!(flat.neg_slope_xs.iter().all(|&s| s == 0.0));
        assert_eq!(flat.tangents[0], [1.0, 0.0, 0.0]);

        let bumpy = compute_terrain_x_profile(5.0, 1, 0.05);
        assert!(bumpy.base_ys.iter().any(|&y| y.abs() > 0.05));
        for t in &bumpy.tangents {
            let len = (t[0] * t[0] + t[1] * t[1] + t[2] * t[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-5);
        }
    }

    /// Verifies `update_terrain_mesh_in_place` matches a fresh `build_terrain_mesh`
    /// bit-for-bit across flat/bumpy modes, reuses allocations, and recovers on empty mesh.
    #[test]
    fn update_terrain_mesh_in_place_reuses_buffers_and_matches_fresh_build() {
        let mut mesh = build_terrain_mesh(0.0, 0, true);
        let v_ptr = mesh.vertices.as_ptr();
        let s_ptr = mesh.surface.as_ptr();
        let i_ptr = mesh.indices.as_ptr();

        for (center_x, kind, lat) in [(8.5, 1, true), (16.0, 1, false), (-3.0, 0, false)] {
            update_terrain_mesh_in_place(&mut mesh, center_x, kind, lat);
            assert_eq!(mesh.vertices.as_ptr(), v_ptr);
            assert_eq!(mesh.surface.as_ptr(), s_ptr);
            assert_eq!(mesh.indices.as_ptr(), i_ptr);
            let fresh = build_terrain_mesh(center_x, kind, lat);
            assert_eq!(mesh.vertices, fresh.vertices);
            assert_eq!(mesh.surface, fresh.surface);
            assert_eq!(mesh.indices, fresh.indices);
        }

        // Mismatched buffer size falls back to full rebuild cleanly.
        let mut empty = Mesh {
            vertices: Vec::new(),
            indices: Vec::new(),
            surface: Vec::new(),
        };
        update_terrain_mesh_in_place(&mut empty, 2.0, 1, true);
        assert_eq!(empty.vertices, build_terrain_mesh(2.0, 1, true).vertices);
    }

    /// Verifies `rebuild_fence_instances` matches `build_fence_instances` bit-for-bit
    /// and reuses vector capacity across terrain re-centres.
    #[test]
    fn rebuild_fence_instances_reuses_vec_and_matches_build() {
        let mut buf = Vec::with_capacity(32);
        let ptr = buf.as_ptr();
        for (center_x, kind, lat) in [(0.0, 0, true), (9.5, 1, true), (21.0, 1, false)] {
            rebuild_fence_instances(center_x, kind, lat, &mut buf);
            assert_eq!(buf.as_ptr(), ptr);
            let expected = build_fence_instances(center_x, kind, lat);
            assert_eq!(buf.len(), expected.len());
            for (a, b) in buf.iter().zip(expected.iter()) {
                assert_eq!(a.translation, b.translation);
                assert_eq!(a.rotation, b.rotation);
            }
        }
    }
}
