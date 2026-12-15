//! Meadow grass tuft geometry, instancing, night-breeze bend texels, and
//! perimeter Smoky Mountains conifer treeline generation.

use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{cos, sin, sin_cos};
use simbiguity_math::{Quat, Vec3};
use simbiguity_render::{InstanceTransform, Mesh};

use crate::geometry::{build_cone_mesh, build_cylinder_mesh, push_f32s, push_u32s};
use crate::terrain::{clamp_f64, is_on_mown_path, meadow_height};

/// Number of instanced grass tufts across the meadow (~40,000 blades total).
pub const MEADOW_GRASS_TUFTS: usize = 13_334; // × 3 blades/tuft = 40,002 blades

/// Grid resolution for the procedural night-breeze bend texture.
pub const BREEZE_GRID_W: u32 = 24;
/// Grid height for the procedural night-breeze bend texture.
pub const BREEZE_GRID_H: u32 = 24;

/// Builds a 3-blade tapered grass tuft mesh spanning `y ∈ [0, 1]` for [`simbiguity_render::GrassLayer`].
///
/// Each blade is a single tapered triangle (base-left, base-right, tip) so 13,334
/// tufts render 40,002 individual wind-bent blades cleanly at 60 fps.
pub fn build_grass_tuft_mesh() -> Mesh {
    let mut vertices = Vec::with_capacity(9 * 6);
    let mut surface = Vec::with_capacity(9 * 6);
    let mut indices = Vec::with_capacity(3 * 3);

    let blade_specs: [(f64, f64, f64, f64, f64); 3] = [
        (0.00, 0.00, 0.00, 0.14, 1.00),
        (-0.16, 0.11, 2.094, 0.18, 0.88),
        (0.16, 0.11, -2.094, 0.16, 0.93),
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
        let mut push = |p: Vec3, n: Vec3, uv: [f32; 2]| -> u32 {
            let id = (vertices.len() / 6) as u32;
            push_f32s(
                &mut vertices,
                &[
                    p.x as f32, p.y as f32, p.z as f32, n.x as f32, n.y as f32, n.z as f32,
                ],
            );
            push_f32s(
                &mut surface,
                &[uv[0], uv[1], cy as f32, 0.0, -sy as f32, 1.0],
            );
            id
        };

        let w0 = 0.052;
        let y2 = 1.00 * h_scale;

        let b0l = push(xform(-w0, 0.0, 0.0), xnorm(0.0, 0.35, 0.94), [0.0, 0.0]);
        let b0r = push(xform(w0, 0.0, 0.0), xnorm(0.0, 0.35, 0.94), [1.0, 0.0]);
        let tip = push(xform(0.0, y2, lean), xnorm(0.0, 0.72, 0.69), [0.5, 1.0]);

        push_u32s(&mut indices, &[b0l, b0r, tip]);
    }

    Mesh {
        vertices,
        surface,
        indices,
    }
}

/// Generates deterministic instanced grass tuft transforms (~40k blades total)
/// across the meadow with natural olive-green albedo (`~0.4` linear luminance).
pub fn build_grass_instances(
    tuft_count: usize,
    field_size: f64,
    seed: u64,
) -> Vec<InstanceTransform> {
    let mut rng = Rng::with_stream(seed, 0x6772_6173_735f_0001);
    let half = 0.5 * field_size;
    let mut transforms = Vec::with_capacity(tuft_count);

    for _ in 0..tuft_count {
        let x = rng.range(-half, half);
        let z = rng.range(-half, half);
        // Keep the narrow dry-stone wall centre corridor clear.
        if x.abs() < 0.48 {
            continue;
        }
        let on_path = is_on_mown_path(x, z);
        if on_path && rng.next_f64() < 0.75 {
            continue;
        }
        let y = meadow_height(x, z);
        let yaw = rng.range(0.0, core::f64::consts::TAU);
        let height_scale = if on_path {
            rng.range(0.14, 0.24)
        } else {
            rng.range(0.32, 0.68)
        };
        let shade = rng.range(0.84, 1.16) as f32;
        // Linear grass albedo ~0.40 green reflectance (realistic summer meadow).
        let tint = [
            (0.24 * shade).min(1.0),
            (0.46 * shade).min(1.0),
            (0.16 * shade).min(1.0),
            1.0,
        ];
        transforms.push(InstanceTransform {
            translation: Vec3::new(x, y, z),
            rotation: Quat::from_axis_angle(Vec3::Y, yaw),
            scale: height_scale,
            tint,
        });
    }
    transforms
}

/// Packs a gentle deterministic procedural night breeze into RGBA8 bend texels
/// (`R = bend_x`, `G = bend_z`, `B = gust`, `A = 255`, with `128` = zero bend).
pub fn pack_breeze_texels(time_s: f64, width: u32, height: u32, out: &mut Vec<u32>) {
    let total = (width * height) as usize;
    out.clear();
    out.reserve(total);
    for iy in 0..height {
        let v = iy as f64 / (height.max(1) as f64);
        for ix in 0..width {
            let u = ix as f64 / (width.max(1) as f64);
            let wave1 = sin(u * core::f64::consts::TAU + time_s * 0.95 + v * 2.4);
            let wave2 = cos(v * 5.1 - time_s * 0.68 + u * 3.1);
            let bx = clamp_f64(0.18 + 0.22 * wave1 + 0.10 * wave2, -1.0, 1.0);
            let bz = clamp_f64(0.08 + 0.16 * wave2 - 0.08 * wave1, -1.0, 1.0);
            let gust = clamp_f64(0.25 + 0.25 * (wave1 * 0.6 + wave2 * 0.4), 0.0, 1.0);

            let r = clamp_f64(128.0 + bx * 127.0, 0.0, 255.0) as u32;
            let g = clamp_f64(128.0 + bz * 127.0, 0.0, 255.0) as u32;
            let b = clamp_f64(gust * 255.0, 0.0, 255.0) as u32;
            out.push(r | (g << 8) | (b << 16) | (255u32 << 24));
        }
    }
}

/// High-detail 3-tier Smoky Mountains conifer canopy mesh (LOD 0).
pub fn build_conifer_canopy_hi() -> Mesh {
    let mut out = Mesh::default();
    for (r, h, y) in [(1.55, 2.5, 1.4), (1.20, 2.3, 2.8), (0.80, 1.9, 4.1)] {
        out.append(&build_cone_mesh(r, h, y, 8));
    }
    out
}

/// Coarse 1-cone conifer canopy mesh (LOD 1) for distant treeline trees.
pub fn build_conifer_canopy_lo() -> Mesh {
    build_cone_mesh(1.50, 4.6, 1.4, 5)
}

/// Conifer trunk mesh resting on `y = 0`.
pub fn build_conifer_trunk() -> Mesh {
    build_cylinder_mesh(0.24, 1.8, 6)
}

/// Generates perimeter conifer treeline transforms ringing the meadow.
pub fn build_treeline_instances(
    field_size: f64,
    seed: u64,
) -> (Vec<InstanceTransform>, Vec<InstanceTransform>) {
    let mut rng = Rng::with_stream(seed, 0x7472_6565_6c69_6e65);
    let inner_r = 0.5 * field_size + 1.5;
    let count = 112usize;
    let mut canopies = Vec::with_capacity(count);
    let mut trunks = Vec::with_capacity(count);

    for i in 0..count {
        let base_angle = core::f64::consts::TAU * (i as f64) / (count as f64);
        let angle = base_angle + rng.range(-0.025, 0.025);
        let ring = if i % 2 == 0 {
            inner_r + rng.range(0.0, 3.2)
        } else {
            inner_r + rng.range(3.5, 8.0)
        };
        let (sa, ca) = sin_cos(angle);
        let x = ring * ca;
        let z = ring * sa;
        let y = meadow_height(x, z) - 0.15;
        let scale = rng.range(0.95, 1.75);
        let yaw = rng.range(0.0, core::f64::consts::TAU);
        let shade = rng.range(0.75, 1.15) as f32;

        canopies.push(InstanceTransform {
            translation: Vec3::new(x, y, z),
            rotation: Quat::from_axis_angle(Vec3::Y, yaw),
            scale,
            tint: [0.06 * shade, 0.14 * shade, 0.08 * shade, 1.0],
        });
        trunks.push(InstanceTransform {
            translation: Vec3::new(x, y, z),
            rotation: Quat::from_axis_angle(Vec3::Y, yaw),
            scale,
            tint: [0.14 * shade, 0.10 * shade, 0.07 * shade, 1.0],
        });
    }
    (trunks, canopies)
}
