//! Shared terrain elevation, paddock daylight/IBL setup, terrain mesh builder,
//! fence & grass instancing, and breeze animation for the 3D paddock view.

use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{atan2, clamp_f64, cos, floor, sin};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::{
    Daylight, GrassLayer, InstanceSet, InstanceTransform, Maps, Material, Mesh, MeshId, NodeId,
    Scene, SkyIbl,
};

use crate::paddock_assets::{
    bake_paddock_terrain_texture, bake_wood_texture, build_fence_section_mesh,
    build_grass_tuft_mesh, hash_noise, sky_radiance,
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
/// Packed dirt track half-width where grass is cleared, metres.
pub(crate) const TRACK_HALF_WIDTH_M: f64 = 1.40;
/// Breeze bend texture resolution for `GrassLayer`.
pub(crate) const BREEZE_GRID: u32 = 16;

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

/// Builds the sunlit paddock terrain strip mesh around `center_x`.
pub(crate) fn build_terrain_mesh(center_x: f64, terrain_kind: u32, lateral_on: bool) -> Mesh {
    let x0 = center_x - TERRAIN_BACK_M;
    let span_x = TERRAIN_BACK_M + TERRAIN_AHEAD_M;
    let z0 = -TERRAIN_HALF_Z;
    let span_z = 2.0 * TERRAIN_HALF_Z;

    let v_count = (TERRAIN_COLS + 1) * (TERRAIN_ROWS + 1);
    let mut vertices = Vec::with_capacity(v_count * 6);
    let mut surface = Vec::with_capacity(v_count * 6);
    let mut indices = Vec::with_capacity(TERRAIN_COLS * TERRAIN_ROWS * 6);

    let eps = 0.05;
    for iz in 0..=TERRAIN_ROWS {
        let vz = (iz as f64) / (TERRAIN_ROWS as f64);
        let z = z0 + vz * span_z;
        for ix in 0..=TERRAIN_COLS {
            let ux = (ix as f64) / (TERRAIN_COLS as f64);
            let x = x0 + ux * span_x;
            let y = paddock_ground_at(terrain_kind, lateral_on, x, z);
            let hx = paddock_ground_at(terrain_kind, lateral_on, x + eps, z)
                - paddock_ground_at(terrain_kind, lateral_on, x - eps, z);
            let hz = paddock_ground_at(terrain_kind, lateral_on, x, z + eps)
                - paddock_ground_at(terrain_kind, lateral_on, x, z - eps);
            let n = Vec3::new(-hx / (2.0 * eps), 1.0, -hz / (2.0 * eps))
                .normalize()
                .unwrap_or(Vec3::Y);
            vertices.extend_from_slice(&[
                x as f32, y as f32, z as f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
            // World-anchored U along X so dirt grain stays pinned to the ground as the strip shifts.
            let u_world = (x * 0.25) as f32;
            let t = Vec3::new(1.0, hx / (2.0 * eps), 0.0)
                .normalize()
                .unwrap_or(Vec3::X);
            surface
                .extend_from_slice(&[u_world, vz as f32, t.x as f32, t.y as f32, t.z as f32, 1.0]);
        }
    }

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

/// Builds slope-aligned wooden post-and-rail paddock fence instances along the far verge.
pub(crate) fn build_fence_instances(
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
) -> Vec<InstanceTransform> {
    let spacing = 3.0;
    let first_idx = floor((center_x - TERRAIN_BACK_M) / spacing) as i64;
    let last_idx = floor((center_x + TERRAIN_AHEAD_M - spacing) / spacing) as i64;
    let z = -3.4;
    let mut out = Vec::new();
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
    out
}

/// Places deterministic meadow grass tufts on both shoulders beyond the dirt track.
pub(crate) fn build_grass_instances(
    count: usize,
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
    seed: u64,
) -> Vec<InstanceTransform> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::with_capacity(count);
    let x_min = center_x - TERRAIN_BACK_M + 0.4;
    let span_x = TERRAIN_BACK_M + TERRAIN_AHEAD_M - 0.8;
    let shoulder_w = (TERRAIN_HALF_Z - TRACK_HALF_WIDTH_M - 1.5).min(11.0);

    for i in 0..count {
        let u = rng.next_f64();
        let v = rng.next_f64();
        let x = x_min + u * span_x;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let z = side * (TRACK_HALF_WIDTH_M + v * v * shoulder_w);
        let y = paddock_ground_at(terrain_kind, lateral_on, x, z) - 0.015;
        let yaw = rng.next_f64() * core::f64::consts::TAU;
        let scale = 0.16 + 0.18 * rng.next_f64();
        let tint_var = 0.06 * hash_noise(i, i / 7, seed);
        out.push(InstanceTransform {
            translation: Vec3::new(x, y, z),
            rotation: Quat::from_axis_angle(Vec3::Y, yaw),
            scale,
            tint: [
                clamp_f64(0.14 + tint_var, 0.08, 0.24) as f32,
                clamp_f64(0.30 + tint_var * 1.2, 0.18, 0.42) as f32,
                clamp_f64(0.065 + tint_var * 0.4, 0.03, 0.12) as f32,
                1.0,
            ],
        });
    }
    out
}

/// Packs animated breeze bend texels (`RGBA8` in `u32`) for `GrassLayer`.
pub(crate) fn pack_breeze_texels(time_s: f64, width: u32, height: u32, out: &mut Vec<u32>) {
    out.clear();
    out.reserve((width * height) as usize);
    for iy in 0..height {
        let fy = (iy as f64) / (height.max(1) as f64);
        for ix in 0..width {
            let fx = (ix as f64) / (width.max(1) as f64);
            let wave = sin(time_s * 1.8 + fx * core::f64::consts::TAU + fy * core::f64::consts::PI);
            let bx = ((0.5 + 0.22 * wave).clamp(0.0, 1.0) * 255.0) as u32;
            let bz = ((0.5 + 0.14 * cos(time_s * 1.3 + fy * 5.0)).clamp(0.0, 1.0) * 255.0) as u32;
            let gust = ((0.35 + 0.25 * wave).clamp(0.0, 1.0) * 255.0) as u32;
            out.push(bx | (bz << 8) | (gust << 16) | (255u32 << 24));
        }
    }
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

/// Initializes the shoulder meadow `GrassLayer` on `scene` when `grass_count > 0`.
pub(crate) fn init_grass_layer(
    scene: &mut Scene,
    grass_count: usize,
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
    seed: u64,
) {
    if grass_count == 0 {
        return;
    }
    let grass_mesh = scene.add_mesh(build_grass_tuft_mesh());
    let transforms = build_grass_instances(
        grass_count,
        center_x,
        terrain_kind,
        lateral_on,
        seed ^ 0x9988_7766,
    );
    let mut bend_texels = Vec::new();
    pack_breeze_texels(0.0, BREEZE_GRID, BREEZE_GRID, &mut bend_texels);
    scene.grass = Some(GrassLayer {
        mesh: grass_mesh,
        material: Material::textured(Maps::NONE, 0.64, 0.0).with_transmission_diffuse(0.28),
        origin_xz: [center_x - TERRAIN_BACK_M, -TERRAIN_HALF_Z],
        span_xz: [TERRAIN_BACK_M + TERRAIN_AHEAD_M, 2.0 * TERRAIN_HALF_Z],
        max_bend: 0.24,
        grid_width: BREEZE_GRID,
        grid_height: BREEZE_GRID,
        bend_texels,
        transforms,
    });
}
