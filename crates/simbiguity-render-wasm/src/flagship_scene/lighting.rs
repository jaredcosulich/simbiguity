//! Lighting presets (Noon, Golden Hour, Evening Lamplight, Moonlight) for the
//! flagship period room using `simbiguity-sky`, area lights with IES drum-shade
//! photometry, and `Look::realistic()`.

use std::vec::Vec;

use simbiguity_math::Vec3;
use simbiguity_props::dimensions::{CHEST_HEIGHT, TABLE_HEIGHT};
use simbiguity_render::probes::{GiScene, ProbeGrid, ProbeSettings, Probes};
use simbiguity_render::{
    IesId, LightSource, Look, LookFlags, NodeId, Scene, Shading, Shadow, SkyIbl,
};

use crate::sun_scene::{sun_sky, SunSettings, SunSky};

use super::layout::PresetFixtures;
use super::FlagshipPreset;

/// Pre-computed sky colours, Golden Hour IBL, and per-preset irradiance probes
/// so switching presets in-place avoids rebuilding props, BVHs, or probe grids.
#[derive(Debug, Clone, Default)]
pub(super) struct PresetLightingCache {
    pub(super) noon_colors: ([f32; 3], [f32; 3]),
    pub(super) golden_sky_ibl: Option<SkyIbl>,
    pub(super) probes: [Option<Probes>; 4],
}

impl PresetLightingCache {
    /// Parks `scene.probes` under `from` and moves the cached probes for `to`
    /// into `scene.probes` in O(1).
    pub(super) fn swap_probes(
        &mut self,
        scene: &mut Scene,
        from: FlagshipPreset,
        to: FlagshipPreset,
    ) {
        let old_idx = from as usize;
        let new_idx = to as usize;
        if old_idx < self.probes.len() && new_idx < self.probes.len() {
            self.probes[old_idx] = scene.probes.take();
            scene.probes = self.probes[new_idx].take();
        }
    }
}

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
/// pendant & desk-lamp area lights, exposure, night vision, shadows and probes)
/// using precomputed sky colours and Golden Hour IBL.
///
/// When `scene.probes` is already populated (for example swapped in from
/// [`PresetLightingCache`]), `Look::apply_to_scene` keeps it as-is in O(1).
pub(super) fn apply_preset_lighting(
    scene: &mut Scene,
    preset: FlagshipPreset,
    shade_ies: IesId,
    noon_colors: ([f32; 3], [f32; 3]),
    golden_sky_ibl: Option<&SkyIbl>,
    bake_probes: bool,
) {
    scene.lights.clear();
    scene.shadows.clear();
    scene.post.vision = false;

    match preset {
        FlagshipPreset::Noon => apply_noon(scene, noon_colors),
        FlagshipPreset::GoldenHour => apply_golden_hour(scene, golden_sky_ibl),
        FlagshipPreset::Lamplight => apply_lamplight(scene, shade_ies),
        FlagshipPreset::Moonlight => apply_moonlight(scene),
    }

    let look = if bake_probes {
        Look::realistic()
    } else {
        Look::teaching(LookFlags {
            probes: false,
            ..LookFlags::ALL
        })
    };
    look.with_render_scale(0.85).apply_to_scene(scene);
    for (idx, light) in scene.lights.iter().enumerate() {
        if !scene.shadows.iter().any(|sh| sh.light == idx) {
            scene.shadows.push(Shadow {
                light: idx,
                size: light.shadow_size(0.05),
            });
        }
    }
}

/// Applies `initial_preset` to `scene` and, when `prebake_probes` is `true`,
/// pre-bakes irradiance probes for the remaining presets using a single shared
/// [`GiScene`] BVH so subsequent `set_preset` calls swap probes in-place
/// without a frame hitch. When `prebake_probes` is `false` (startup directly
/// into baked lightmaps), live probe baking is skipped until live probes are
/// requested.
pub(super) fn configure_lighting_and_cache(
    scene: &mut Scene,
    initial_preset: FlagshipPreset,
    shade_ies: IesId,
    fixtures: &PresetFixtures,
    prebake_probes: bool,
) -> PresetLightingCache {
    let noon_colors = match preset_sky(FlagshipPreset::Noon) {
        Some(sk) => (sk.daylight.sun_color, sk.window_color),
        None => ([1.0, 0.96, 0.90], [0.74, 0.86, 1.0]),
    };
    let golden_sky_ibl = preset_sky(FlagshipPreset::GoldenHour).map(|sk| sk.sky_ibl);

    scene.probes = None;
    apply_preset_lighting(
        scene,
        initial_preset,
        shade_ies,
        noon_colors,
        golden_sky_ibl.as_ref(),
        prebake_probes,
    );

    let probes = if prebake_probes {
        bake_other_preset_probes(scene, initial_preset, shade_ies, noon_colors, fixtures)
    } else {
        [None, None, None, None]
    };

    PresetLightingCache {
        noon_colors,
        golden_sky_ibl,
        probes,
    }
}

/// Pre-bakes irradiance probes for every preset other than `initial_preset`,
/// sharing a single [`GiScene`] BVH built once from `scene`.
fn bake_other_preset_probes(
    scene: &Scene,
    initial_preset: FlagshipPreset,
    shade_ies: IesId,
    noon_colors: ([f32; 3], [f32; 3]),
    fixtures: &PresetFixtures,
) -> [Option<Probes>; 4] {
    let mut cached: [Option<Probes>; 4] = [None, None, None, None];
    let Some(initial_probes) = scene.probes.as_ref() else {
        return cached;
    };
    let grid = initial_probes.grid;
    let warmup_settings = ProbeSettings {
        hysteresis: 0.25,
        ..initial_probes.settings
    };
    let shade_box_idx = fixtures
        .pendant_shade_node
        .and_then(|node_id| gi_box_index_for_node(scene, node_id));
    let mut gi = GiScene::from_scene(scene);
    let shade_base_albedo = shade_box_idx
        .and_then(|idx| gi.boxes.get(idx))
        .map(|b| b.albedo);
    let shade_info = shade_box_idx.zip(shade_base_albedo);

    let all_presets = [
        FlagshipPreset::Noon,
        FlagshipPreset::GoldenHour,
        FlagshipPreset::Lamplight,
        FlagshipPreset::Moonlight,
    ];
    for preset in all_presets {
        if preset == initial_preset {
            continue;
        }
        let shade_emit = if preset.lamps_on() {
            f64::from(fixtures.pendant_shade_emissive.1)
        } else {
            f64::from(fixtures.pendant_shade_emissive.0)
        };
        cached[preset as usize] = Some(bake_single_preset_probe(
            &mut gi,
            grid,
            warmup_settings,
            preset,
            shade_ies,
            noon_colors,
            shade_info,
            shade_emit,
        ));
    }
    cached
}

/// Bakes one preset's warmed irradiance [`Probes`] against a reusable [`GiScene`].
#[allow(clippy::too_many_arguments)]
fn bake_single_preset_probe(
    gi: &mut GiScene,
    grid: ProbeGrid,
    warmup_settings: ProbeSettings,
    preset: FlagshipPreset,
    shade_ies: IesId,
    noon_colors: ([f32; 3], [f32; 3]),
    shade_info: Option<(usize, [f64; 3])>,
    shade_emit: f64,
) -> Probes {
    let (lights, ambient_lux) = preset_lights_and_ambient(preset, shade_ies, noon_colors);
    gi.lights = lights;
    gi.ambient_lux = ambient_lux;
    let sky = if ambient_lux > 0.0 {
        ambient_lux * core::f64::consts::FRAC_1_PI
    } else {
        0.0
    };
    gi.sky = [sky, sky, sky];
    if let Some((idx, albedo)) = shade_info {
        if let Some(b) = gi.boxes.get_mut(idx) {
            b.emission = [
                albedo[0] * shade_emit,
                albedo[1] * shade_emit,
                albedo[2] * shade_emit,
            ];
        }
    }
    let mut probes = Probes::new(grid, warmup_settings);
    for _ in 0..12 {
        probes.update(gi);
    }
    probes.settings.hysteresis = 0.75;
    probes
}

fn gi_box_index_for_node(scene: &Scene, target: NodeId) -> Option<usize> {
    let mut box_idx = 0usize;
    for (i, n) in scene.nodes.iter().enumerate() {
        if !n.visible
            || n.material.shading != Shading::Pbr
            || n.material.is_blended()
            || n.material.is_transmissive()
        {
            continue;
        }
        if i == target.0 {
            return Some(box_idx);
        }
        box_idx += 1;
    }
    None
}

fn preset_lights_and_ambient(
    preset: FlagshipPreset,
    shade_ies: IesId,
    noon_colors: ([f32; 3], [f32; 3]),
) -> (Vec<LightSource>, f64) {
    let mut tmp = Scene::new();
    match preset {
        FlagshipPreset::Noon => apply_noon(&mut tmp, noon_colors),
        FlagshipPreset::GoldenHour => apply_golden_hour(&mut tmp, None),
        FlagshipPreset::Lamplight => apply_lamplight(&mut tmp, shade_ies),
        FlagshipPreset::Moonlight => apply_moonlight(&mut tmp),
    }
    (tmp.lights, tmp.ambient_lux)
}

fn apply_noon(scene: &mut Scene, (sun_color, window_color): ([f32; 3], [f32; 3])) {
    let sun_dir = Vec3::new(0.74, 0.56, -0.37).normalize().unwrap_or(Vec3::Y);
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

fn apply_golden_hour(scene: &mut Scene, golden_sky_ibl: Option<&SkyIbl>) {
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
    scene.sky_ibl = golden_sky_ibl.cloned();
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
