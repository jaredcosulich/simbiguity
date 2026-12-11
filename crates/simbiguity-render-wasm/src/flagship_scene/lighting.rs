//! Lighting presets (Noon, Golden Hour, Evening Lamplight, Moonlight) for the
//! flagship period room using `simbiguity-sky`, area lights with IES drum-shade
//! photometry, and `Look::realistic()`.

use simbiguity_math::Vec3;
use simbiguity_props::dimensions::{CHEST_HEIGHT, TABLE_HEIGHT};
use simbiguity_render::{IesId, LightSource, Look, Scene, Shadow};

use crate::sun_scene::{sun_sky, SunSettings, SunSky};

use super::FlagshipPreset;

/// Computes sky lighting settings for each flagship preset.
pub(super) fn preset_sky(preset: FlagshipPreset) -> Option<SunSky> {
    let settings = match preset {
        FlagshipPreset::Noon => SunSettings {
            place: 0,
            date: 1,
            hour: 10.6,
            turbidity: 0,
            facing: 1,
        },
        FlagshipPreset::GoldenHour => SunSettings {
            place: 0,
            date: 1,
            hour: 19.35,
            turbidity: 1,
            facing: 3,
        },
        FlagshipPreset::Lamplight => SunSettings {
            place: 0,
            date: 3,
            hour: 17.6,
            turbidity: 1,
            facing: 3,
        },
        FlagshipPreset::Moonlight => SunSettings {
            place: 0,
            date: 4,
            hour: 22.0,
            turbidity: 0,
            facing: 2,
        },
    };
    sun_sky(settings).ok()
}

/// Applies the selected lighting preset (sun/moon, window portal area light,
/// pendant & desk-lamp area lights, exposure, night vision, shadows and probes).
pub(super) fn configure_lighting(scene: &mut Scene, preset: FlagshipPreset, shade_ies: IesId) {
    scene.lights.clear();
    scene.shadows.clear();
    scene.probes = None;
    scene.post.vision = false;

    let sky = preset_sky(preset);
    match preset {
        FlagshipPreset::Noon => apply_noon(scene, sky.as_ref()),
        FlagshipPreset::GoldenHour => apply_golden_hour(scene, sky),
        FlagshipPreset::Lamplight => apply_lamplight(scene, shade_ies),
        FlagshipPreset::Moonlight => apply_moonlight(scene),
    }

    Look::realistic()
        .with_render_scale(0.85)
        .apply_to_scene(scene);
    for (idx, light) in scene.lights.iter().enumerate() {
        if !scene.shadows.iter().any(|sh| sh.light == idx) {
            scene.shadows.push(Shadow {
                light: idx,
                size: light.shadow_size(0.05),
            });
        }
    }
}

fn apply_noon(scene: &mut Scene, sky: Option<&SunSky>) {
    let sun_dir = Vec3::new(0.74, 0.56, -0.37).normalize().unwrap_or(Vec3::Y);
    let (sun_color, window_color) = match sky {
        Some(sk) => (sk.daylight.sun_color, sk.window_color),
        None => ([1.0, 0.96, 0.90], [0.74, 0.86, 1.0]),
    };
    scene.lights.push(LightSource::Sun {
        direction: sun_dir,
        lux: 1_900.0,
        color: sun_color,
    });
    scene.lights.push(LightSource::rect(
        Vec3::new(1.85, 1.65, -0.15),
        Vec3::Z,
        Vec3::Y,
        1.20,
        1.25,
        2_400.0,
        12.0,
        window_color,
    ));
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.0, 1.85, 0.25),
        lumens: 16_000.0,
        range: 14.0,
        color: [0.98, 0.94, 0.88],
    });
    scene.ambient_lux = 160.0;
    scene.ev100 = 8.0;
    scene.clear = [0.46, 0.68, 0.94, 1.0];
    scene.sky_ibl = None;
}

fn apply_golden_hour(scene: &mut Scene, sky: Option<SunSky>) {
    let sun_dir = Vec3::new(0.92, 0.28, -0.27).normalize().unwrap_or(Vec3::X);
    scene.lights.push(LightSource::Sun {
        direction: sun_dir,
        lux: 9_000.0,
        color: [1.0, 0.64, 0.30],
    });
    scene.lights.push(LightSource::rect(
        Vec3::new(2.26, 1.60, -0.15),
        Vec3::Z,
        Vec3::Y,
        1.38,
        1.48,
        1_600.0,
        9.0,
        [1.0, 0.74, 0.50],
    ));
    scene.ambient_lux = 120.0;
    scene.ev100 = 7.4;
    scene.clear = [0.58, 0.34, 0.22, 1.0];
    if let Some(sk) = sky {
        scene.sky_ibl = Some(sk.sky_ibl);
    }
}

fn apply_lamplight(scene: &mut Scene, shade_ies: IesId) {
    scene.lights.push(
        LightSource::sphere(
            Vec3::new(0.0, 2.52, -0.10),
            0.06,
            1_100.0,
            7.5,
            [1.0, 0.80, 0.54],
        )
        .with_ies(shade_ies, -Vec3::Y),
    );
    scene.lights.push(
        LightSource::sphere(
            Vec3::new(1.38, TABLE_HEIGHT + 0.34, -0.58),
            0.04,
            520.0,
            4.5,
            [1.0, 0.76, 0.46],
        )
        .with_ies(shade_ies, -Vec3::Y),
    );
    scene.lights.push(LightSource::sphere(
        Vec3::new(1.64, CHEST_HEIGHT + 0.20, -1.94),
        0.012,
        65.0,
        2.4,
        [1.0, 0.62, 0.24],
    ));
    scene.lights.push(LightSource::rect(
        Vec3::new(2.26, 1.60, -0.15),
        Vec3::Z,
        Vec3::Y,
        1.38,
        1.48,
        75.0,
        7.0,
        [0.22, 0.34, 0.62],
    ));
    scene.ambient_lux = 18.0;
    scene.ev100 = 3.8;
    scene.clear = [0.04, 0.07, 0.16, 1.0];
    scene.sky_ibl = None;
}

fn apply_moonlight(scene: &mut Scene) {
    let moon_dir = Vec3::new(0.74, 0.55, -0.38).normalize().unwrap_or(Vec3::Y);
    scene.lights.push(LightSource::Sun {
        direction: moon_dir,
        lux: 0.45,
        color: [0.68, 0.78, 0.96],
    });
    scene.lights.push(LightSource::rect(
        Vec3::new(2.26, 1.60, -0.15),
        Vec3::Z,
        Vec3::Y,
        1.38,
        1.48,
        0.35,
        8.0,
        [0.42, 0.56, 0.84],
    ));
    scene.ambient_lux = 0.04;
    scene.ev100 = -2.6;
    scene.post.vision = true;
    scene.clear = [0.012, 0.022, 0.050, 1.0];
    scene.sky_ibl = None;
}
