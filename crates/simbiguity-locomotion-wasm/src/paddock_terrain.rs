//! Shared terrain elevation, paddock daylight/IBL setup, terrain mesh builder,
//! fence & grass instancing, and breeze animation for the 3D paddock view.

use std::vec::Vec;

use simbiguity_math::float::{atan2, clamp_f64, cos, floor, sin};
use simbiguity_math::{Mat4, Quat, Vec3};
use simbiguity_render::meadow::{
    build_blade_clump_mesh, scatter_meadow, MeadowSpec, DEFAULT_BLADE_WIDTH_RATIO,
};
use simbiguity_render::{
    Daylight, GrassLayer, InstanceSet, InstanceTransform, Maps, Material, Mesh, MeshId, NodeId,
    Scene, SkyIbl,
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
fn interp_ground_profile_x(profile: &[f64; TERRAIN_COLS + 1], center_x: f64, x: f64) -> f64 {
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
    let inv_2eps = 1.0 / (2.0 * eps);

    // Precompute separable X profile (base height, slope, tangent) once per column.
    let mut xs = [0.0f64; TERRAIN_COLS + 1];
    let mut base_ys = [0.0f64; TERRAIN_COLS + 1];
    let mut slope_xs = [0.0f64; TERRAIN_COLS + 1];
    let mut tangents = [[1.0f32, 0.0f32, 0.0f32]; TERRAIN_COLS + 1];
    for ix in 0..=TERRAIN_COLS {
        let ux = (ix as f64) / (TERRAIN_COLS as f64);
        let x = x0 + ux * span_x;
        let by = crate::ground_fn(terrain_kind, x);
        let sx = (crate::ground_fn(terrain_kind, x + eps)
            - crate::ground_fn(terrain_kind, x - eps))
            * inv_2eps;
        let t = Vec3::new(1.0, sx, 0.0).normalize().unwrap_or(Vec3::X);
        xs[ix] = x;
        base_ys[ix] = by;
        slope_xs[ix] = sx;
        tangents[ix] = [t.x as f32, t.y as f32, t.z as f32];
    }

    for iz in 0..=TERRAIN_ROWS {
        let vz = (iz as f64) / (TERRAIN_ROWS as f64);
        let z = z0 + vz * span_z;
        let lat_y = if lateral_on { 0.02 * sin(0.9 * z) } else { 0.0 };
        let slope_z = if lateral_on {
            0.02 * (sin(0.9 * (z + eps)) - sin(0.9 * (z - eps))) * inv_2eps
        } else {
            0.0
        };
        let z_f32 = z as f32;
        let vz_f32 = vz as f32;
        for ix in 0..=TERRAIN_COLS {
            let x = xs[ix];
            let y = base_ys[ix] + lat_y;
            let n = Vec3::new(-slope_xs[ix], 1.0, -slope_z)
                .normalize()
                .unwrap_or(Vec3::Y);
            vertices.extend_from_slice(&[
                x as f32, y as f32, z_f32, n.x as f32, n.y as f32, n.z as f32,
            ]);
            // World-anchored U along X so dirt grain stays pinned to the ground as the strip shifts.
            let u_world = (x * 0.25) as f32;
            let t = tangents[ix];
            surface.extend_from_slice(&[u_world, vz_f32, t[0], t[1], t[2], 1.0]);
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

/// Number of curved blades baked into each paddock pasture clump mesh.
pub(crate) const PADDOCK_BLADES_PER_CLUMP: u32 = 9;

/// Places deterministic clumped pasture grass on both shoulders beyond the dirt track.
pub(crate) fn build_grass_instances(
    count: usize,
    center_x: f64,
    terrain_kind: u32,
    lateral_on: bool,
    seed: u64,
) -> Vec<InstanceTransform> {
    if count == 0 {
        return Vec::new();
    }
    let x_min = center_x - TERRAIN_BACK_M + 0.4;
    let span_x = TERRAIN_BACK_M + TERRAIN_AHEAD_M - 0.8;
    let shoulder_w = (TERRAIN_HALF_Z - TRACK_HALF_WIDTH_M - 1.5).min(11.0);
    let blade_height_m = [0.22, 0.38];
    let blade_width_m = [
        blade_height_m[0] * DEFAULT_BLADE_WIDTH_RATIO,
        blade_height_m[1] * DEFAULT_BLADE_WIDTH_RATIO,
    ];
    let near_budget = count / 2;
    let far_budget = count - near_budget;
    let height_at = |x: f64, z: f64| paddock_ground_at(terrain_kind, lateral_on, x, z) - 0.015;

    let near_spec = MeadowSpec {
        origin_xz: [x_min, TRACK_HALF_WIDTH_M],
        span_xz: [span_x, shoulder_w],
        target_cover: 0.85,
        view_elevation_rad: 0.16,
        blade_width_m,
        blade_height_m,
        blades_per_clump: PADDOCK_BLADES_PER_CLUMP,
        clump_radius_m: 0.65,
        children_per_parent: 2,
        max_instances: near_budget,
        base_tint: [0.16, 0.33, 0.08],
        dry_tip_fraction: 0.12,
        seed,
    };
    let far_spec = MeadowSpec {
        origin_xz: [x_min, -TRACK_HALF_WIDTH_M - shoulder_w],
        max_instances: far_budget,
        seed: seed ^ 0x51a7_9921,
        ..near_spec
    };

    let mut out = scatter_meadow(&near_spec, height_at, &[]);
    out.extend(scatter_meadow(&far_spec, height_at, &[]));
    out
}

/// Shifts existing grass tuft transforms in place when the terrain strip re-centres
/// or switches `terrain_kind`, reusing rotation, scale, tint, and lateral Z offset.
pub(crate) fn relocate_grass_instances(
    transforms: &mut [InstanceTransform],
    old_center_x: f64,
    old_kind: u32,
    new_center_x: f64,
    new_kind: u32,
) {
    let dx = new_center_x - old_center_x;
    let old_profile = sample_ground_profile_x(old_center_x, old_kind);
    let new_profile = sample_ground_profile_x(new_center_x, new_kind);
    for tf in transforms.iter_mut() {
        let old_x = tf.translation.x;
        let new_x = old_x + dx;
        let old_base = if old_kind == 0 {
            0.0
        } else {
            interp_ground_profile_x(&old_profile, old_center_x, old_x)
        };
        let new_base = if new_kind == 0 {
            0.0
        } else {
            interp_ground_profile_x(&new_profile, new_center_x, new_x)
        };
        tf.translation.x = new_x;
        tf.translation.y += new_base - old_base;
    }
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
    let grass_mesh = scene.add_mesh(build_blade_clump_mesh(PADDOCK_BLADES_PER_CLUMP, 3));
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
        thin_start: 32.0,
        grid_width: BREEZE_GRID,
        grid_height: BREEZE_GRID,
        bend_texels,
        transforms,
    });
}
