//! Default orbit cameras for each materials-demo scene preset.

use simbiguity_math::Vec3;
use simbiguity_render::OrbitCamera;

use crate::materials_scene::{
    PRESET_AREA_LIGHTS, PRESET_BACKLIT, PRESET_BOTTLE, PRESET_CANDLE, PRESET_FIRST_SNOW,
    PRESET_FROSTED, PRESET_GLASS, PRESET_MARBLE, PRESET_METALS, PRESET_MILK, PRESET_NIGHT_PUDDLE,
    PRESET_PRISM, PRESET_RAIN_WINDOW, PRESET_SKY_BRASS, PRESET_STREET_AFTER, PRESET_STREET_BEFORE,
    PRESET_STREET_DURING, PRESET_TARNISH, PRESET_TEMPER, PRESET_THINFILM, PRESET_UNDERWATER,
    PRESET_WET_STREET,
};

fn orbit_cam(
    target: [f64; 3],
    yaw_deg: f64,
    pitch_deg: f64,
    distance: f64,
    min_distance: f64,
    max_distance: f64,
) -> OrbitCamera {
    OrbitCamera {
        target: Vec3::new(target[0], target[1], target[2]),
        yaw: yaw_deg.to_radians(),
        pitch: pitch_deg.to_radians(),
        distance,
        min_distance,
        max_distance,
        ..OrbitCamera::default()
    }
}

/// Returns the initial orbit camera framing for `preset`.
pub(crate) fn camera_for_preset(preset: u32) -> OrbitCamera {
    match preset {
        PRESET_GLASS => orbit_cam([0.0, 0.24, 0.0], 8.0, 16.0, 1.45, 0.7, 5.0),
        PRESET_BOTTLE => orbit_cam([0.0, 0.30, 0.0], 6.0, 12.0, 1.48, 0.7, 5.0),
        PRESET_FROSTED => orbit_cam([0.0, 0.32, 0.0], 0.0, 8.0, 1.55, 0.8, 5.0),
        PRESET_PRISM => orbit_cam([0.14, 0.14, 0.0], 12.0, 28.0, 1.55, 0.7, 5.0),
        PRESET_UNDERWATER => orbit_cam([0.0, 0.22, -0.35], 0.0, -40.0, 1.25, 0.5, 2.2),
        PRESET_METALS => orbit_cam([0.0, 0.28, 0.0], 0.0, 14.0, 2.55, 1.2, 6.0),
        PRESET_TEMPER => orbit_cam([0.02, 0.34, 0.0], 10.0, 14.0, 1.85, 0.9, 5.0),
        PRESET_THINFILM => orbit_cam([0.0, 0.30, 0.05], 8.0, 22.0, 1.75, 0.8, 5.0),
        PRESET_TARNISH => orbit_cam([0.0, 0.34, 0.0], 0.0, 14.0, 2.15, 1.0, 5.5),
        PRESET_MARBLE => orbit_cam([0.0, 0.36, 0.0], -6.0, 10.0, 1.85, 0.8, 5.0),
        PRESET_CANDLE => orbit_cam([0.0, 0.24, 0.02], 12.0, 16.0, 1.35, 0.6, 4.5),
        PRESET_BACKLIT => orbit_cam([0.05, 0.30, 0.0], 4.0, 6.0, 1.35, 0.6, 4.5),
        PRESET_MILK => orbit_cam([0.0, 0.20, 0.0], 6.0, 15.0, 1.38, 0.6, 4.5),
        PRESET_SKY_BRASS => orbit_cam([0.0, 0.36, 0.0], -14.0, 10.0, 1.95, 0.9, 6.0),
        PRESET_AREA_LIGHTS => orbit_cam([0.0, 0.50, 0.0], 0.0, 14.0, 2.75, 1.2, 6.5),
        PRESET_WET_STREET => orbit_cam([0.0, 0.88, -2.0], 6.0, 5.0, 4.5, 1.4, 9.0),
        PRESET_STREET_BEFORE | PRESET_STREET_DURING | PRESET_STREET_AFTER => {
            orbit_cam([0.0, 0.85, -2.0], 5.0, 7.0, 4.6, 1.4, 9.0)
        }
        PRESET_NIGHT_PUDDLE => orbit_cam([0.0, 0.62, -2.5], -3.0, 5.2, 4.95, 1.4, 9.0),
        PRESET_FIRST_SNOW => orbit_cam([0.25, 1.50, -0.75], -16.0, 14.0, 7.0, 2.0, 14.0),
        PRESET_RAIN_WINDOW => orbit_cam([0.0, 1.25, 0.20], 4.0, 2.0, 1.78, 0.8, 4.5),
        _ => orbit_cam([0.0, 0.35, 0.0], 0.0, 18.0, 3.2, 1.5, 8.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `camera_for_preset` returns street-corridor framing for `PRESET_WET_STREET`
    /// and sensible default framing for unknown preset ids.
    #[test]
    fn camera_for_preset_frames_wet_street_and_default_cleanly() {
        let ws = camera_for_preset(PRESET_WET_STREET);
        assert!((ws.distance - 4.5).abs() < 1e-12);
        assert!((ws.target.z + 2.0).abs() < 1e-12);
        let def = camera_for_preset(999);
        assert!((def.distance - 3.2).abs() < 1e-12);
    }
}
