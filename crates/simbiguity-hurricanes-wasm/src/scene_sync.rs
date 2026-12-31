//! Scene visual-parameter synchronization helpers translating live hurricane
//! intensity, SST, and coastal surge into ocean, surge-node, and cloud settings.

use simbiguity_hurricanes::Storm;
use simbiguity_math::float::clamp_f64;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_render::{NodeId, Scene};

use crate::coast_scene::phys_to_scene;
use crate::presets::TOWN_POS_PHYS_M;

/// Updates ocean wave height, displacement, choppiness, foam, and tropical water
/// tint on `scene.ocean` from `vmax_m_s` and `sst_c`.
#[inline]
pub(crate) fn sync_ocean_layer(scene: &mut Scene, vmax_m_s: f64, sst_c: f64) {
    let wind_norm = clamp_f64(vmax_m_s / 65.0, 0.15, 1.35);
    if let Some(ocean) = scene.ocean.as_mut() {
        ocean.max_height = (1.6 + 5.8 * wind_norm) as f32;
        ocean.max_disp_xz = (1.4 + 4.8 * wind_norm) as f32;
        ocean.choppiness = (0.65 + 0.85 * wind_norm) as f32;
        ocean.foam_strength = (0.35 + 1.55 * wind_norm) as f32;
        let warm_t = clamp_f64((sst_c - 24.0) / 8.0, 0.0, 1.0) as f32;
        ocean.water_color = [
            0.012 + 0.012 * warm_t,
            0.105 + 0.065 * warm_t,
            0.245 + 0.065 * warm_t,
        ];
    }
}

/// Positions the coastal storm-surge overlay node at the town based on live
/// `Storm::surge_at(TOWN_POS_PHYS_M)`.
#[inline]
pub(crate) fn sync_surge_node(scene: &mut Scene, storm: &Storm, surge_node: NodeId) {
    let surge = storm.surge_at(TOWN_POS_PHYS_M);
    let (town_x, town_z) = phys_to_scene(TOWN_POS_PHYS_M);
    let surge_y = if surge.total_m > 0.25 {
        -18.0 + (surge.total_m * 14.0).min(80.0)
    } else {
        -35.0
    };
    if let Some(node) = scene.nodes.get_mut(surge_node.0) {
        node.transform = Mat4::translation(Vec3::new(town_x - 100.0, surge_y, town_z));
    }
}

/// Scales volumetric cloud extinction and cloud-top altitude with storm wind speed.
#[inline]
pub(crate) fn sync_cloud_layer(scene: &mut Scene, vmax_m_s: f64) {
    if let Some(clouds) = scene.clouds.as_mut() {
        let strength = clamp_f64(vmax_m_s / 55.0, 0.25, 1.15);
        clouds.extinction = 0.0038 + 0.0032 * strength;
        clouds.top_m = 1600.0 + 680.0 * strength;
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_hurricanes::{Storm, StormConfig, StormEnvironment};
    use simbiguity_render::{NodeId, Scene};

    use crate::coast_scene::{attach_coast_and_town, attach_lighting_and_clouds};
    use crate::ocean_textures::attach_tropical_ocean;

    use super::*;

    /// Verifies `sync_ocean_layer` scales wave height/foam with wind speed, warms
    /// tropical water colour with SST, and safely ignores scenes without an ocean layer.
    #[test]
    fn sync_ocean_layer_scales_waves_and_color() {
        let mut empty = Scene::new();
        sync_ocean_layer(&mut empty, 50.0, 29.0);
        assert!(empty.ocean.is_none());

        let mut scene = Scene::new();
        let _ = attach_tropical_ocean(&mut scene);
        sync_ocean_layer(&mut scene, 10.0, 24.0);
        let calm_h = scene.ocean.as_ref().unwrap().max_height;
        let calm_b = scene.ocean.as_ref().unwrap().water_color[2];

        sync_ocean_layer(&mut scene, 70.0, 32.0);
        let storm_h = scene.ocean.as_ref().unwrap().max_height;
        let warm_b = scene.ocean.as_ref().unwrap().water_color[2];
        assert!(storm_h > calm_h);
        assert!(warm_b > calm_b);
    }

    /// Verifies `sync_surge_node` lowers the overlay below sea level when surge is
    /// negligible, raises it when the eyewall drives high coastal surge, and ignores
    /// out-of-bounds node IDs safely.
    #[test]
    fn sync_surge_node_tracks_coastal_surge_and_ignores_oob() {
        let mut scene = Scene::new();
        let surge_node = attach_coast_and_town(&mut scene);

        // Distant weak storm produces negligible surge (< 0.25 m) -> submerged at y = -35.
        let far_cfg = StormConfig {
            grid_width: 16,
            grid_height: 16,
            initial_vmax_m_s: 15.0,
            center_m: simbiguity_math::Vec2::new(-300_000.0, 0.0),
            ..StormConfig::default()
        };
        let far_storm = Storm::new(far_cfg, StormEnvironment::default(), 1).expect("far storm");
        sync_surge_node(&mut scene, &far_storm, surge_node);
        let y_low = scene.nodes[surge_node.0].transform.m[13];
        assert!((y_low - (-35.0)).abs() < 1e-6);

        // Strong Northern-Hemisphere storm just north of the town drives CCW
        // eastward (+x, onshore) eyewall winds and strong positive coastal surge.
        let near_cfg = StormConfig {
            grid_width: 16,
            grid_height: 16,
            initial_vmax_m_s: 65.0,
            center_m: simbiguity_math::Vec2::new(TOWN_POS_PHYS_M.x, TOWN_POS_PHYS_M.y + 40_000.0),
            ..StormConfig::default()
        };
        let near_storm = Storm::new(near_cfg, StormEnvironment::default(), 2).expect("near storm");
        sync_surge_node(&mut scene, &near_storm, surge_node);
        let y_high = scene.nodes[surge_node.0].transform.m[13];
        assert!(
            y_high > y_low,
            "expected elevated surge node, got {y_high} <= {y_low}"
        );

        // Out-of-bounds node ID is a safe no-op.
        sync_surge_node(&mut scene, &near_storm, NodeId(999));
    }

    /// Verifies `sync_cloud_layer` raises extinction and cloud-top altitude with wind
    /// speed and safely ignores scenes without a cloud layer.
    #[test]
    fn sync_cloud_layer_scales_extinction_and_top() {
        let mut empty = Scene::new();
        sync_cloud_layer(&mut empty, 55.0);
        assert!(empty.clouds.is_none());

        let mut scene = Scene::new();
        let _ = attach_lighting_and_clouds(&mut scene);
        sync_cloud_layer(&mut scene, 15.0);
        let low_ext = scene.clouds.as_ref().unwrap().extinction;
        let low_top = scene.clouds.as_ref().unwrap().top_m;

        sync_cloud_layer(&mut scene, 65.0);
        let high_ext = scene.clouds.as_ref().unwrap().extinction;
        let high_top = scene.clouds.as_ref().unwrap().top_m;
        assert!(high_ext > low_ext);
        assert!(high_top > low_top);
    }
}
