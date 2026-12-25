//! Meadow grass tuft geometry, instancing, night-breeze bend texels, and
//! perimeter Smoky Mountains conifer treeline generation.

use std::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::{cos, sin, sin_cos};
use simbiguity_math::{Quat, Vec3};
use simbiguity_render::meadow::{scatter_meadow, MeadowSpec, DEFAULT_BLADE_WIDTH_RATIO};
use simbiguity_render::{InstanceTransform, Mesh};

use crate::geometry::{build_cone_mesh, build_cylinder_mesh};
use crate::terrain::{clamp_f64, is_on_mown_path, meadow_height};

/// Budget of instanced clumped grass clusters across the dusk meadow (cover-driven).
pub const MEADOW_GRASS_TUFTS: usize = 13_334;

/// Number of curved 3-segment blades baked into each firefly meadow clump mesh.
pub const FIREFLY_BLADES_PER_CLUMP: u32 = 9;

/// Grid resolution for the procedural night-breeze bend texture.
pub const BREEZE_GRID_W: u32 = 24;
/// Grid height for the procedural night-breeze bend texture.
pub const BREEZE_GRID_H: u32 = 24;

/// Generates deterministic cover-driven instanced grass clump transforms across
/// the dusk meadow using the shared Beer–Lambert meadow builder, keeping the
/// dry-stone wall corridor clear and trimming blades along the mown path.
pub fn build_grass_instances(
    tuft_count: usize,
    field_size: f64,
    seed: u64,
) -> Vec<InstanceTransform> {
    let half = 0.5 * field_size;
    let blade_height_m = [0.38, 0.68];
    let spec = MeadowSpec {
        origin_xz: [-half, -half],
        span_xz: [field_size, field_size],
        target_cover: 0.95,
        view_elevation_rad: 0.20,
        blade_width_m: [
            blade_height_m[0] * DEFAULT_BLADE_WIDTH_RATIO,
            blade_height_m[1] * DEFAULT_BLADE_WIDTH_RATIO,
        ],
        blade_height_m,
        blades_per_clump: FIREFLY_BLADES_PER_CLUMP,
        clump_radius_m: 0.85,
        children_per_parent: 2,
        max_instances: tuft_count,
        // Linear grass albedo ~0.40 green reflectance (realistic summer meadow).
        base_tint: [0.24, 0.46, 0.16],
        dry_tip_fraction: 0.10,
        seed: seed ^ 0x6772_6173_735f_0001,
    };

    let mut rng = Rng::with_stream(seed, 0x7061_7468_5f6d_6f77);
    let mut transforms = scatter_meadow(&spec, meadow_height, &[]);
    transforms.retain_mut(|tf| {
        let x = tf.translation.x;
        let z = tf.translation.z;
        // Keep the narrow dry-stone wall centre corridor clear.
        if x.abs() < 0.48 {
            return false;
        }
        if is_on_mown_path(x, z) {
            if rng.next_f64() < 0.72 {
                return false;
            }
            tf.scale = rng.range(0.14, 0.24);
        }
        true
    });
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
