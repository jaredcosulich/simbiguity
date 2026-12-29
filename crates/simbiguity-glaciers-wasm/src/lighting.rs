//! Camera framing and physical alpine daylight lighting for
//! `simbiguity-glaciers-wasm`.

use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::Vec3;
use simbiguity_render::{apply_outdoor_atmosphere, LightSource, OrbitCamera, Scene};
use simbiguity_sky::atmosphere::{aerosol_depth, rayleigh_depth, sunlight, WAVELENGTHS};
use simbiguity_sky::sun::solar_position;
use simbiguity_sky::{Place, UtcDateTime};

use crate::presets::SceneKind;

/// Framing orbit camera for each scenario preset (pulls back cleanly so the
/// full 8 km alpine massif, cirque peaks, glacier tongue, and valley mouth fit
/// inside the 4:3 viewport with breathing room).
pub(crate) fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let (target, yaw, pitch, distance) = match kind {
        SceneKind::Grow => (Vec3::new(0.0, 2.5, 0.0), 0.72, 0.36, 22.0),
        SceneKind::Retreat => (Vec3::new(0.3, 2.4, 0.0), 0.66, 0.38, 22.4),
        SceneKind::Carve => (Vec3::new(-0.2, 2.4, 0.0), 0.14, 0.32, 21.2),
    };
    OrbitCamera {
        target,
        distance,
        yaw,
        pitch,
        ..OrbitCamera::default()
    }
}

/// Applies crisp `simbiguity-sky` alpine daylight, physical Rayleigh/aerosol
/// sky dome and mountain haze (`Atmosphere`), and outdoor `SkyIbl` to `scene`.
pub(crate) fn apply_alpine_lighting(scene: &mut Scene) {
    let turb = 1.85;
    let (elev, azim) = match (Place::new(46.5, 0.0), UtcDateTime::new(2025, 7, 15, 10.8)) {
        (Ok(place), Ok(dt)) => match solar_position(&dt, &place) {
            Ok(p) => (p.elevation.clamp(28.0, 58.0), p.azimuth),
            Err(_) => (42.0, 145.0),
        },
        _ => (42.0, 145.0),
    };
    let (se, ce) = sin_cos(elev.to_radians());
    let (sa, ca) = sin_cos((azim - 185.0).to_radians());
    let sun_dir = Vec3::new(ce * sa, se, ce * ca)
        .normalize()
        .unwrap_or(Vec3::Y);
    let sun = sunlight(elev, turb).ok();
    let sun_color = sun.map_or([1.0, 0.96, 0.89], |s| {
        [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
    });
    let sun_lux = sun.map_or(72_000.0, |s| s.lux.clamp(54_000.0, 92_000.0));
    let sky_lux = 8_600.0;
    let sky_color = [0.24f32, 0.52, 0.96];
    let tau_r = [
        rayleigh_depth(WAVELENGTHS[0]),
        rayleigh_depth(WAVELENGTHS[1]),
        rayleigh_depth(WAVELENGTHS[2]),
    ];
    let tau_a = [
        aerosol_depth(WAVELENGTHS[0], turb),
        aerosol_depth(WAVELENGTHS[1], turb),
        aerosol_depth(WAVELENGTHS[2], turb),
    ];

    apply_outdoor_atmosphere(
        scene, sun_dir, sun_lux, sun_color, sky_lux, sky_color, tau_r, tau_a, turb, 13.7, 1,
    );

    // Subtle cool sky bounce so shadowed glacier walls & granite faces stay legible.
    let dir2 = Vec3::new(0.55, 0.45, -0.70);
    let len2 = sqrt(dir2.x * dir2.x + dir2.y * dir2.y + dir2.z * dir2.z);
    scene.lights.push(LightSource::Sun {
        direction: Vec3::new(dir2.x / len2, dir2.y / len2, dir2.z / len2),
        color: [0.68, 0.82, 1.0],
        lux: 11_000.0,
    });
}
