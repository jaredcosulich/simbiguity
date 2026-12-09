//! Default orbit cameras for each materials-demo scene preset.

use simbiguity_math::Vec3;
use simbiguity_render::OrbitCamera;

use crate::materials_scene::{
    PRESET_AREA_LIGHTS, PRESET_BACKLIT, PRESET_BOTTLE, PRESET_CANDLE, PRESET_FROSTED, PRESET_GLASS,
    PRESET_MARBLE, PRESET_METALS, PRESET_MILK, PRESET_PRISM, PRESET_SKY_BRASS, PRESET_TARNISH,
    PRESET_TEMPER, PRESET_THINFILM, PRESET_UNDERWATER,
};

/// Returns the initial orbit camera framing for `preset`.
pub(crate) fn camera_for_preset(preset: u32) -> OrbitCamera {
    match preset {
        PRESET_GLASS => OrbitCamera {
            target: Vec3::new(0.0, 0.24, 0.0),
            yaw: 8f64.to_radians(),
            pitch: 16f64.to_radians(),
            distance: 1.45,
            min_distance: 0.7,
            max_distance: 5.0,
            ..OrbitCamera::default()
        },
        PRESET_BOTTLE => OrbitCamera {
            target: Vec3::new(0.0, 0.30, 0.0),
            yaw: 6f64.to_radians(),
            pitch: 12f64.to_radians(),
            distance: 1.48,
            min_distance: 0.7,
            max_distance: 5.0,
            ..OrbitCamera::default()
        },
        PRESET_FROSTED => OrbitCamera {
            target: Vec3::new(0.0, 0.32, 0.0),
            yaw: 0.0,
            pitch: 8f64.to_radians(),
            distance: 1.55,
            min_distance: 0.8,
            max_distance: 5.0,
            ..OrbitCamera::default()
        },
        PRESET_PRISM => OrbitCamera {
            target: Vec3::new(0.14, 0.14, 0.0),
            yaw: 12f64.to_radians(),
            pitch: 28f64.to_radians(),
            distance: 1.55,
            min_distance: 0.7,
            max_distance: 5.0,
            ..OrbitCamera::default()
        },
        PRESET_UNDERWATER => OrbitCamera {
            target: Vec3::new(0.0, 0.22, -0.35),
            yaw: 0.0,
            pitch: -40f64.to_radians(),
            distance: 1.25,
            min_distance: 0.5,
            max_distance: 2.2,
            ..OrbitCamera::default()
        },
        PRESET_METALS => OrbitCamera {
            target: Vec3::new(0.0, 0.28, 0.0),
            yaw: 0.0,
            pitch: 14f64.to_radians(),
            distance: 2.55,
            min_distance: 1.2,
            max_distance: 6.0,
            ..OrbitCamera::default()
        },
        PRESET_TEMPER => OrbitCamera {
            target: Vec3::new(0.02, 0.34, 0.0),
            yaw: 10f64.to_radians(),
            pitch: 14f64.to_radians(),
            distance: 1.85,
            min_distance: 0.9,
            max_distance: 5.0,
            ..OrbitCamera::default()
        },
        PRESET_THINFILM => OrbitCamera {
            target: Vec3::new(0.0, 0.30, 0.05),
            yaw: 8f64.to_radians(),
            pitch: 22f64.to_radians(),
            distance: 1.75,
            min_distance: 0.8,
            max_distance: 5.0,
            ..OrbitCamera::default()
        },
        PRESET_TARNISH => OrbitCamera {
            target: Vec3::new(0.0, 0.34, 0.0),
            yaw: 0.0,
            pitch: 14f64.to_radians(),
            distance: 2.15,
            min_distance: 1.0,
            max_distance: 5.5,
            ..OrbitCamera::default()
        },
        PRESET_MARBLE => OrbitCamera {
            target: Vec3::new(0.0, 0.36, 0.0),
            yaw: -6f64.to_radians(),
            pitch: 10f64.to_radians(),
            distance: 1.85,
            min_distance: 0.8,
            max_distance: 5.0,
            ..OrbitCamera::default()
        },
        PRESET_CANDLE => OrbitCamera {
            target: Vec3::new(0.0, 0.24, 0.02),
            yaw: 12f64.to_radians(),
            pitch: 16f64.to_radians(),
            distance: 1.35,
            min_distance: 0.6,
            max_distance: 4.5,
            ..OrbitCamera::default()
        },
        PRESET_BACKLIT => OrbitCamera {
            target: Vec3::new(0.05, 0.30, 0.0),
            yaw: 4f64.to_radians(),
            pitch: 6f64.to_radians(),
            distance: 1.35,
            min_distance: 0.6,
            max_distance: 4.5,
            ..OrbitCamera::default()
        },
        PRESET_MILK => OrbitCamera {
            target: Vec3::new(0.0, 0.20, 0.0),
            yaw: 6f64.to_radians(),
            pitch: 15f64.to_radians(),
            distance: 1.38,
            min_distance: 0.6,
            max_distance: 4.5,
            ..OrbitCamera::default()
        },
        PRESET_SKY_BRASS => OrbitCamera {
            target: Vec3::new(0.0, 0.36, 0.0),
            yaw: -14f64.to_radians(),
            pitch: 10f64.to_radians(),
            distance: 1.95,
            min_distance: 0.9,
            max_distance: 6.0,
            ..OrbitCamera::default()
        },
        PRESET_AREA_LIGHTS => OrbitCamera {
            target: Vec3::new(0.0, 0.50, 0.0),
            yaw: 0.0,
            pitch: 14f64.to_radians(),
            distance: 2.75,
            min_distance: 1.2,
            max_distance: 6.5,
            ..OrbitCamera::default()
        },
        _ => OrbitCamera {
            target: Vec3::new(0.0, 0.35, 0.0),
            yaw: 0.0,
            pitch: 18f64.to_radians(),
            distance: 3.2,
            min_distance: 1.5,
            max_distance: 8.0,
            ..OrbitCamera::default()
        },
    }
}
