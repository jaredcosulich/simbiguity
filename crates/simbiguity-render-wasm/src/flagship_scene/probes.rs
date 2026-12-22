//! Live irradiance and reflection-probe baking helpers for [`super::FlagshipRoom`],
//! shared between eager startup and lazy on-demand baking when switching from
//! WebGPU ray-traced GI or baked lightmaps to CPU probes.

use simbiguity_math::Vec3;
use simbiguity_render::probes::{GiScene, ProbeGrid, ProbeSettings, Probes};
use simbiguity_render::{NodeId, ReflectionProbes, Scene, Shading};

use super::fixtures::PresetFixtures;
use super::lighting::{
    apply_preset_core, flagship_refl_probe_spec, preset_window_sky_nits, PresetLightingCache,
};
use super::{FlagshipIes, FlagshipPreset};

/// Lazily bakes live irradiance and reflection probes for `preset` and the
/// remaining room presets into `scene` and `cache`, matching an eager
/// [`super::lighting::configure_lighting_and_cache`] call bit-for-bit. No-op
/// if `scene.probes` is already populated.
pub(super) fn bake_room_probes_into_cache(
    scene: &mut Scene,
    preset: FlagshipPreset,
    ies: FlagshipIes,
    fixtures: &PresetFixtures,
    cache: &mut PresetLightingCache,
) -> bool {
    if scene.probes.is_some() {
        return false;
    }
    scene.probes = Probes::auto_for(scene);
    let (probes, refl_probes, refl_gi) =
        bake_other_preset_probes(scene, preset, ies, cache.noon_colors, fixtures);
    cache.probes = probes;
    cache.refl_probes = refl_probes;
    cache.refl_gi = refl_gi;
    scene.probes.is_some()
}

/// Pre-bakes irradiance and live reflection probes for every preset other than
/// `initial_preset`, sharing a single [`GiScene`] BVH built once from `scene`.
pub(super) fn bake_other_preset_probes(
    scene: &mut Scene,
    initial_preset: FlagshipPreset,
    ies: FlagshipIes,
    noon_colors: ([f32; 3], [f32; 3]),
    fixtures: &PresetFixtures,
) -> (
    [Option<Probes>; 4],
    [Option<ReflectionProbes>; 4],
    Option<GiScene>,
) {
    let mut cached: [Option<Probes>; 4] = [None, None, None, None];
    let mut cached_refl: [Option<ReflectionProbes>; 4] = [None, None, None, None];
    let Some(initial_probes) = scene.probes.as_ref() else {
        return (cached, cached_refl, None);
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
    // Capture initial preset's reflection probe with crisp window sky radiance.
    gi.sky = preset_window_sky_nits(initial_preset, noon_colors.1);
    let spec = flagship_refl_probe_spec(Vec3::new(0.45, 1.35, -0.10));
    let mut initial_refl = ReflectionProbes::from_specs(&[spec]);
    initial_refl.capture_all_gi(&gi, scene);
    scene.reflection_probes = Some(initial_refl);

    let shade_base_albedo = shade_box_idx
        .and_then(|idx| gi.boxes.get(idx))
        .map(|b| b.albedo);
    let shade_info = shade_box_idx.zip(shade_base_albedo);

    let saved_probes = scene.probes.take();
    let saved_ibl = scene.sky_ibl.take();
    let saved_lights = core::mem::take(&mut scene.lights);
    let saved_ambient = scene.ambient_lux;
    let saved_ev100 = scene.ev100;
    let saved_clear = scene.clear;
    let saved_vision = scene.post.vision;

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
        let p = bake_single_preset_probe(
            scene,
            &mut gi,
            grid,
            warmup_settings,
            preset,
            ies,
            noon_colors,
            shade_info,
            shade_emit,
        );
        gi.sky = preset_window_sky_nits(preset, noon_colors.1);
        let mut refl = ReflectionProbes::from_specs(&[spec]);
        scene.probes = Some(p);
        scene.sky_ibl = None;
        refl.capture_all_gi(&gi, scene);
        cached[preset as usize] = scene.probes.take();
        cached_refl[preset as usize] = Some(refl);
    }
    scene.probes = saved_probes;
    scene.sky_ibl = saved_ibl;
    scene.lights = saved_lights;
    scene.ambient_lux = saved_ambient;
    scene.ev100 = saved_ev100;
    scene.clear = saved_clear;
    scene.post.vision = saved_vision;
    gi.lights.clone_from(&scene.lights);
    gi.ambient_lux = scene.ambient_lux;
    gi.sky = preset_window_sky_nits(initial_preset, noon_colors.1);
    (cached, cached_refl, Some(gi))
}

/// Bakes one preset's warmed irradiance [`Probes`] against a reusable [`GiScene`].
#[allow(clippy::too_many_arguments)]
fn bake_single_preset_probe(
    scene: &mut Scene,
    gi: &mut GiScene,
    grid: ProbeGrid,
    warmup_settings: ProbeSettings,
    preset: FlagshipPreset,
    ies: FlagshipIes,
    noon_colors: ([f32; 3], [f32; 3]),
    shade_info: Option<(usize, [f64; 3])>,
    shade_emit: f64,
) -> Probes {
    scene.lights.clear();
    scene.spectral.lights.clear();
    apply_preset_core(scene, preset, ies, noon_colors, None);
    gi.lights.clone_from(&scene.lights);
    gi.ambient_lux = scene.ambient_lux;
    let ambient_lux = scene.ambient_lux;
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
