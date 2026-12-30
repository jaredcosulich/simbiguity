//! Pasture shoulder grass scattering, in-place terrain re-centre relocation,
//! animated breeze bend-map packing, and `GrassLayer` setup for the 3D paddock view.

use std::vec::Vec;

use simbiguity_math::float::{cos, sin};
use simbiguity_render::meadow::{
    build_blade_clump_mesh, scatter_meadow, MeadowSpec, DEFAULT_BLADE_WIDTH_RATIO,
};
use simbiguity_render::{GrassLayer, InstanceTransform, Maps, Material, Scene};

use crate::paddock_terrain::{
    interp_ground_profile_x, paddock_ground_at, sample_ground_profile_x, TERRAIN_AHEAD_M,
    TERRAIN_BACK_M, TERRAIN_HALF_Z,
};

/// Packed dirt track half-width where grass is cleared, metres.
pub(crate) const TRACK_HALF_WIDTH_M: f64 = 1.40;
/// Breeze bend texture resolution for `GrassLayer`.
pub(crate) const BREEZE_GRID: u32 = 16;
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
    if old_kind == 0 && new_kind == 0 {
        for tf in transforms.iter_mut() {
            tf.translation.x += dx;
        }
        return;
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies grass instance scattering returns empty for zero budget, keeps the
    /// packed dirt track clear, and is deterministic for a fixed seed.
    #[test]
    fn build_grass_instances_respects_budget_and_track_corridor() {
        assert!(build_grass_instances(0, 0.0, 0, true, 42).is_empty());
        let a = build_grass_instances(120, 4.0, 1, true, 42);
        let b = build_grass_instances(120, 4.0, 1, true, 42);
        assert!(!a.is_empty() && a.len() <= 120);
        assert_eq!(a.len(), b.len());
        for (ta, tb) in a.iter().zip(b.iter()) {
            assert_eq!(ta.translation, tb.translation);
            assert!(
                ta.translation.z.abs() >= TRACK_HALF_WIDTH_M - 1e-6,
                "grass tuft intruded into track corridor at z={}",
                ta.translation.z
            );
        }
    }

    /// Verifies in-place grass relocation handles flat fast-path, flat-to-bumpy switch,
    /// and bumpy-to-bumpy shifts while preserving rotation, scale, and tint.
    #[test]
    fn relocate_grass_instances_handles_flat_and_bumpy_transitions() {
        let mut flat = build_grass_instances(60, 0.0, 0, true, 7);
        let orig_x: Vec<f64> = flat.iter().map(|t| t.translation.x).collect();
        let orig_y: Vec<f64> = flat.iter().map(|t| t.translation.y).collect();
        relocate_grass_instances(&mut flat, 0.0, 0, 8.0, 0);
        for ((tf, &x0), &y0) in flat.iter().zip(orig_x.iter()).zip(orig_y.iter()) {
            assert!((tf.translation.x - (x0 + 8.0)).abs() < 1e-12);
            assert_eq!(tf.translation.y.to_bits(), y0.to_bits());
        }

        // Switch flat -> bumpy at same center and verify grounding within 5 mm.
        relocate_grass_instances(&mut flat, 8.0, 0, 8.0, 1);
        for tf in &flat {
            let expected = paddock_ground_at(1, true, tf.translation.x, tf.translation.z) - 0.015;
            assert!((tf.translation.y - expected).abs() <= 0.005);
        }

        // Shift bumpy -> bumpy across 9.0 m.
        relocate_grass_instances(&mut flat, 8.0, 1, 17.0, 1);
        for tf in &flat {
            let expected = paddock_ground_at(1, true, tf.translation.x, tf.translation.z) - 0.015;
            assert!((tf.translation.y - expected).abs() <= 0.005);
        }
    }

    /// Verifies breeze bend texel packing reuses buffer capacity, sets opaque alpha,
    /// and changes smoothly over time.
    #[test]
    fn pack_breeze_texels_reuses_buffer_and_animates_over_time() {
        let mut buf = Vec::with_capacity((BREEZE_GRID * BREEZE_GRID) as usize);
        let ptr_before = buf.as_ptr();
        pack_breeze_texels(0.0, BREEZE_GRID, BREEZE_GRID, &mut buf);
        assert_eq!(buf.len(), (BREEZE_GRID * BREEZE_GRID) as usize);
        assert!(buf.iter().all(|&px| (px >> 24) == 255));
        let snap_t0 = buf.clone();

        pack_breeze_texels(1.25, BREEZE_GRID, BREEZE_GRID, &mut buf);
        assert_eq!(buf.as_ptr(), ptr_before);
        assert_ne!(buf, snap_t0);

        let mut empty = Vec::new();
        pack_breeze_texels(0.0, 0, 0, &mut empty);
        assert!(empty.is_empty());
    }

    /// Verifies `init_grass_layer` leaves `scene.grass` unset when count is 0 and
    /// populates bounds, bend texels, and transforms when count > 0.
    #[test]
    fn init_grass_layer_skips_zero_and_populates_nonzero() {
        let mut s0 = Scene::new();
        init_grass_layer(&mut s0, 0, 0.0, 0, true, 42);
        assert!(s0.grass.is_none());

        let mut s1 = Scene::new();
        init_grass_layer(&mut s1, 40, 2.0, 1, true, 42);
        let grass = s1.grass.as_ref().expect("grass layer populated");
        assert_eq!(grass.origin_xz, [2.0 - TERRAIN_BACK_M, -TERRAIN_HALF_Z]);
        assert_eq!(
            grass.bend_texels.len(),
            (BREEZE_GRID * BREEZE_GRID) as usize
        );
        assert!(!grass.transforms.is_empty());
    }
}
