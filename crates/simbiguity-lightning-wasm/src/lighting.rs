//! Return-stroke flash envelope, plasma black-body tint, orbit camera presets, and storm lighting.

use simbiguity_colour::blackbody_rgb;
use simbiguity_math::float::exp;
use simbiguity_math::Vec3;
use simbiguity_render::clouds::{CloudLayer, CloudType, CLOUD_VOLUME_ID};
use simbiguity_render::media::{DensityVolume, Medium};
use simbiguity_render::{LightSource, OrbitCamera, Scene, Shadow, SkyIbl};

use crate::scenes::SceneKind;

/// Storm cloud base altitude in metres above the village square.
pub const STORM_CLOUD_BASE_M: f64 = 210.0;

/// Physical return-stroke plasma colour derived from a 20,000 K black-body
/// radiator blended with N₂/O₂ ionised air discharge tint.
pub fn plasma_core_color() -> [f32; 3] {
    let bb = blackbody_rgb(20_000.0);
    [
        (bb[0] * 0.85 + 0.15 * 0.78) as f32,
        (bb[1] * 0.85 + 0.15 * 0.88) as f32,
        (bb[2] * 0.85 + 0.15 * 1.00) as f32,
    ]
}

/// Evaluates the physically inspired lightning return-stroke flash envelope
/// (`0.0..=1.0`) at elapsed time `t_s` seconds after strike contact.
///
/// Models a fast microsecond-scale rise to peak brightness (`~1.0` around
/// `t = 0.015 s`), an exponential channel-cooling decay (`τ ≈ 115 ms`), and
/// two weaker dart-leader restrike flickers at `0.19 s` and `0.32 s`.
pub fn flash_envelope(t_s: f64) -> f64 {
    if !t_s.is_finite() || t_s < 0.0 {
        return 0.0;
    }
    let rise = 1.0 - exp(-t_s / 0.004);
    let primary = exp(-t_s / 0.115);
    let r1 = (t_s - 0.19) / 0.032;
    let restrike1 = 0.56 * exp(-r1 * r1);
    let r2 = (t_s - 0.32) / 0.026;
    let restrike2 = 0.28 * exp(-r2 * r2);
    (rise * (primary + restrike1 + restrike2)).clamp(0.0, 1.0)
}

/// Returns the default 3D `OrbitCamera` framing for each lightning preset.
pub(crate) fn default_camera(kind: SceneKind) -> OrbitCamera {
    match kind {
        SceneKind::Storm => OrbitCamera {
            target: Vec3::new(0.0, 38.0, 0.0),
            yaw: 0.28,
            pitch: 0.07,
            distance: 114.0,
            fov_y: 54f64.to_radians(),
            near: 0.5,
            far: 18_000.0,
            min_pitch: -0.25,
            max_pitch: 1.35,
            min_distance: 28.0,
            max_distance: 320.0,
        },
        SceneKind::Rod => OrbitCamera {
            target: Vec3::new(1.0, 26.0, 0.0),
            yaw: 0.36,
            pitch: 0.16,
            distance: 108.0,
            fov_y: 52f64.to_radians(),
            near: 0.5,
            far: 18_000.0,
            min_pitch: -0.20,
            max_pitch: 1.35,
            min_distance: 22.0,
            max_distance: 260.0,
        },
        SceneKind::Eta => OrbitCamera {
            target: Vec3::new(0.0, 44.0, 0.0),
            yaw: 0.45,
            pitch: 0.18,
            distance: 118.0,
            fov_y: 50f64.to_radians(),
            near: 0.5,
            far: 18_000.0,
            min_pitch: -0.25,
            max_pitch: 1.40,
            min_distance: 24.0,
            max_distance: 280.0,
        },
        SceneKind::Lichtenberg => OrbitCamera {
            target: Vec3::new(0.0, 0.02, 0.0),
            yaw: 0.42,
            pitch: 0.88,
            distance: 0.88,
            fov_y: 44f64.to_radians(),
            near: 0.02,
            far: 60.0,
            min_pitch: 0.18,
            max_pitch: 1.48,
            min_distance: 0.28,
            max_distance: 2.5,
        },
    }
}

/// Builds a spherical-harmonics `SkyIbl` matching either the nocturnal storm flash
/// or the warm Lichtenberg woodworking bench.
pub(crate) fn build_night_ibl(flash: f64, is_workshop: bool, version: u64) -> SkyIbl {
    let zenith = if is_workshop {
        [6.0, 4.5, 3.2]
    } else {
        let f = flash.clamp(0.0, 1.0);
        [0.18 + 3.2 * f, 0.28 + 4.8 * f, 0.65 + 8.5 * f]
    };
    let horizon = if is_workshop {
        [9.0, 6.5, 4.2]
    } else {
        let f = flash.clamp(0.0, 1.0);
        [0.24 + 4.0 * f, 0.36 + 5.8 * f, 0.78 + 10.0 * f]
    };
    let ground = [zenith[0] * 0.12, zenith[1] * 0.14, zenith[2] * 0.16];

    SkyIbl::from_radiance(
        16,
        |dir| {
            let y = dir.y;
            if y < 0.0 {
                let t = (-y).clamp(0.0, 1.0);
                [
                    horizon[0] * (1.0 - t) + ground[0] * t,
                    horizon[1] * (1.0 - t) + ground[1] * t,
                    horizon[2] * (1.0 - t) + ground[2] * t,
                ]
            } else {
                let t = y.powf(0.55);
                [
                    horizon[0] * (1.0 - t) + zenith[0] * t,
                    horizon[1] * (1.0 - t) + zenith[1] * t,
                    horizon[2] * (1.0 - t) + zenith[2] * t,
                ]
            }
        },
        version,
    )
}

/// Configures warm overhead workshop lighting and incandescent arc lights for Lichtenberg.
pub(crate) fn apply_workshop_lighting(
    scene: &mut Scene,
    light_anchors: &[Vec3],
    flash: f64,
) -> usize {
    scene.ev100 = 6.1;
    scene.ambient_lux = 26.0;
    scene.clear = [0.015, 0.013, 0.015, 1.0];
    scene.clouds = None;
    scene.medium = Medium::default();

    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(0.45, 0.78, 0.42).normalize().unwrap_or(Vec3::Y),
        lux: 155.0,
        color: [1.0, 0.86, 0.70],
    });
    let mut flash_light_count = 0usize;
    for (i, &pos) in light_anchors.iter().take(3).enumerate() {
        let lumens = (if i == 0 { 110.0 } else { 58.0 }) * (0.25 + 0.75 * flash);
        scene.lights.push(LightSource::Point {
            position: pos,
            lumens,
            range: 1.3,
            color: [1.0, 0.52, 0.16],
        });
        flash_light_count += 1;
    }
    scene.shadows.push(Shadow {
        light: 0,
        size: 0.04,
    });
    flash_light_count
}

/// Configures nocturnal thunderstorm lights, volumetric cumulonimbus flash illumination,
/// and low-altitude valley rain mist.
pub(crate) fn apply_storm_lighting(
    scene: &mut Scene,
    kind: SceneKind,
    light_anchors: &[Vec3],
    flash: f64,
    time_s: f64,
    frame_index: u32,
) -> (CloudLayer, usize) {
    scene.ev100 = 5.6;
    scene.ambient_lux = 3.5 + 9.0 * flash;

    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(-0.32, 0.72, 0.61).normalize().unwrap_or(Vec3::Y),
        lux: 8.0 + 38.0 * flash,
        color: [0.54, 0.74, 1.0],
    });
    scene.shadows.push(Shadow {
        light: 0,
        size: 0.03,
    });

    let mut flash_light_count = 0usize;
    if flash > 0.01 {
        let scale = match kind {
            SceneKind::Storm => 1.0,
            SceneKind::Rod | SceneKind::Eta => 0.68,
            SceneKind::Lichtenberg => 0.01,
        };
        let flux_profile = [
            (5_200_000.0, 260.0, [0.52, 0.74, 1.0]),
            (3_400_000.0, 210.0, [0.64, 0.82, 1.0]),
            (2_400_000.0, 165.0, [0.76, 0.88, 1.0]),
            (1_800_000.0, 125.0, [0.88, 0.94, 1.0]),
        ];
        for (i, &anchor) in light_anchors.iter().take(4).enumerate() {
            let (base_lm, range, color) = flux_profile[i.min(3)];
            scene.lights.push(LightSource::Point {
                position: anchor,
                lumens: base_lm * scale * flash,
                range,
                color,
            });
            flash_light_count += 1;
        }
    }

    let cloud_flash_dir = Vec3::new(0.10, 0.09, -0.99).normalize().unwrap_or(Vec3::Y);
    let cloud_sun_color = [
        (0.24 + 0.36 * flash) as f32,
        (0.34 + 0.44 * flash) as f32,
        (0.62 + 0.38 * flash) as f32,
    ];
    let cloud_sky_color = [
        (0.03 + 0.10 * flash) as f32,
        (0.05 + 0.15 * flash) as f32,
        (0.14 + 0.30 * flash) as f32,
    ];
    let cloud_layer = CloudLayer {
        base_m: STORM_CLOUD_BASE_M,
        top_m: 1850.0,
        cover: 0.80,
        kind: CloudType::Cumulonimbus,
        wind: [22.0, -8.0],
        time_s,
        extinction: 0.018,
        sun_direction: cloud_flash_dir,
        sun_color: cloud_sun_color,
        sun_lux: 2.5 + 58.0 * flash,
        sky_color: cloud_sky_color,
        sky_nits: 0.7 + 7.2 * flash,
        volume_id: CLOUD_VOLUME_ID,
        shadow_extent_m: 500.0,
        frame_index,
        coverage_map: None,
    };
    scene.clouds = Some(cloud_layer);
    scene.atmosphere = None;
    scene.clear = [0.0, 0.0, 0.0, 0.0];

    let mut fog = Medium::fog(0.00018);
    fog.density = 0.006;
    fog.g = 0.18;
    fog.far = 340.0;
    fog.volumes.push(DensityVolume {
        min: Vec3::new(-220.0, -5.0, -220.0),
        max: Vec3::new(220.0, 32.0, 220.0),
        density: 0.42,
    });
    scene.medium = fog;

    (cloud_layer, flash_light_count)
}
