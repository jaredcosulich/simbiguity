//! Lighting presets (Noon, Golden Hour, Evening Lamplight, Moonlight) for the
//! flagship period room using `simbiguity-sky`, area lights with IES drum-shade
//! photometry, and `Look::realistic()`.

use simbiguity_colour::Spectrum;
use simbiguity_math::Vec3;
use simbiguity_props::dimensions::{CHEST_HEIGHT, TABLE_HEIGHT};
use simbiguity_render::probes::{GiScene, Probes};
use simbiguity_render::{
    DensityVolume, LightSource, Look, LookFlags, Luminaire, Medium, ReflectionProbeSpec,
    ReflectionProbes, Scene, Shadow, SkyIbl,
};

use crate::sun_scene::{sun_sky_with_ibl, SunSettings, SunSky};

use super::fixtures::PresetFixtures;
use super::probes::bake_other_preset_probes;
use super::{FlagshipIes, FlagshipPreset};

/// Pre-computed sky colours, Golden Hour IBL, and per-preset irradiance +
/// reflection probes so switching presets in-place avoids rebuilding props,
/// BVHs, or probe grids.
#[derive(Debug, Clone, Default)]
pub(super) struct PresetLightingCache {
    pub(super) noon_colors: ([f32; 3], [f32; 3]),
    pub(super) golden_sky_ibl: Option<SkyIbl>,
    pub(super) probes: [Option<Probes>; 4],
    pub(super) refl_probes: [Option<ReflectionProbes>; 4],
    pub(super) refl_gi: Option<GiScene>,
}

impl PresetLightingCache {
    /// Parks `scene.probes` and `scene.reflection_probes` under `from` and moves
    /// the cached probes for `to` into `scene` in O(1).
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
            self.refl_probes[old_idx] = scene.reflection_probes.take();
            scene.reflection_probes = self.refl_probes[new_idx].take();
        }
    }

    /// Synchronizes the cached reflection-probe [`GiScene`] lights and sky
    /// radiance with `scene` and `preset` for ongoing time-sliced face refresh.
    pub(super) fn sync_refl_gi(&mut self, scene: &Scene, preset: FlagshipPreset) {
        if let Some(gi) = self.refl_gi.as_mut() {
            gi.lights.clone_from(&scene.lights);
            gi.ambient_lux = scene.ambient_lux;
            gi.sky = preset_window_sky_nits(preset, self.noon_colors.1);
        }
    }
}

/// Room-wide live reflection probe spec centred above the writing table so
/// box-parallax reflections align accurately with walls, window, floor, and furniture.
pub(super) fn flagship_refl_probe_spec(position: Vec3) -> ReflectionProbeSpec {
    ReflectionProbeSpec {
        position,
        box_min: Vec3::new(-2.4, 0.0, -2.2),
        box_max: Vec3::new(2.4, 3.0, 2.2),
        blend_distance: 0.6,
    }
}

/// Outdoor sky radiance (cd/m²) visible through the open east sash window for
/// each lighting preset when capturing live reflection probes.
pub(super) fn preset_window_sky_nits(
    preset: FlagshipPreset,
    noon_window_color: [f32; 3],
) -> [f64; 3] {
    match preset {
        FlagshipPreset::Noon => noon_window_color.map(|c| f64::from(c) * 280.0),
        FlagshipPreset::GoldenHour => [220.0, 130.0, 75.0],
        FlagshipPreset::Lamplight => [2.5, 4.0, 8.0],
        FlagshipPreset::Moonlight => [0.015, 0.025, 0.055],
    }
}

/// Computes sky lighting for Noon (`golden == false`, skipping `SkyIbl` bake)
/// or Golden Hour (`golden == true`, including `SkyIbl`).
pub(super) fn flagship_sky(golden: bool) -> Option<SunSky> {
    let (hour, turbidity, facing) = if golden { (19.35, 1, 3) } else { (10.6, 0, 1) };
    sun_sky_with_ibl(
        SunSettings {
            place: 0,
            date: 1,
            hour,
            turbidity,
            facing,
        },
        golden,
    )
    .ok()
}

/// Applies the selected lighting preset (sun/moon, window portal area light,
/// pendant & desk-lamp area lights, exposure, night vision, shadows and probes)
/// using precomputed sky colours and Golden Hour IBL.
///
/// When `scene.probes` is already populated (for example swapped in from
/// [`PresetLightingCache`]), `Look::apply_to_scene` keeps it as-is in O(1).
#[inline(never)]
pub(super) fn apply_preset_lighting(
    scene: &mut Scene,
    preset: FlagshipPreset,
    ies: FlagshipIes,
    noon_colors: ([f32; 3], [f32; 3]),
    golden_sky_ibl: &mut Option<SkyIbl>,
    bake_probes: bool,
) {
    scene.lights.clear();
    scene.spectral.lights.clear();
    scene.shadows.clear();
    scene.post.vision = false;

    if preset == FlagshipPreset::GoldenHour && golden_sky_ibl.is_none() {
        *golden_sky_ibl = flagship_sky(true).map(|sk| sk.sky_ibl);
    }
    apply_preset_core(scene, preset, ies, noon_colors, golden_sky_ibl.as_ref());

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
    scene.update_caustic_frame(simbiguity_render::pipeline::CAUSTIC_MAP_SIZE);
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
    ies: FlagshipIes,
    fixtures: &PresetFixtures,
    prebake_probes: bool,
) -> PresetLightingCache {
    let noon_colors = match flagship_sky(false) {
        Some(sk) => (sk.daylight.sun_color, sk.window_color),
        None => ([1.0, 0.96, 0.90], [0.74, 0.86, 1.0]),
    };
    let mut golden_sky_ibl = if prebake_probes {
        flagship_sky(true).map(|sk| sk.sky_ibl)
    } else {
        None
    };

    scene.probes = None;
    scene.reflection_probes = None;
    apply_preset_lighting(
        scene,
        initial_preset,
        ies,
        noon_colors,
        &mut golden_sky_ibl,
        prebake_probes,
    );

    let (probes, refl_probes, refl_gi) = if prebake_probes {
        bake_other_preset_probes(scene, initial_preset, ies, noon_colors, fixtures)
    } else {
        ([None, None, None, None], [None, None, None, None], None)
    };

    PresetLightingCache {
        noon_colors,
        golden_sky_ibl,
        probes,
        refl_probes,
        refl_gi,
    }
}

#[inline(never)]
pub(super) fn apply_preset_core(
    scene: &mut Scene,
    preset: FlagshipPreset,
    ies: FlagshipIes,
    noon_colors: ([f32; 3], [f32; 3]),
    golden_sky_ibl: Option<&SkyIbl>,
) {
    match preset {
        FlagshipPreset::Noon => apply_noon(scene, noon_colors),
        FlagshipPreset::GoldenHour => apply_golden_hour(scene, golden_sky_ibl),
        FlagshipPreset::Lamplight => apply_lamplight(scene, ies),
        FlagshipPreset::Moonlight => apply_moonlight(scene),
    }
}

/// Room-interior dust medium bounded to the flagship period room so sunlight
/// through the east sash window forms crisp shadow-carved shafts without
/// tinting the sky outside or creating a point-singularity orb around the
/// invisible ceiling-fill bounce light at `(0.0, 1.85, 0.25)`.
#[inline(never)]
pub(crate) fn flagship_room_dust(scattering: f64) -> Medium {
    let mut medium = Medium::dust(scattering);
    medium.density = 0.0;
    medium.g = 0.76;
    medium.far = 16.0;
    // Lower room volume covering floor/furniture plus upper east window bay so
    // the sunbeam enters clearly without lighting the invisible ceiling-fill orb.
    for (min_x, min_y, max_y) in [(-2.4, 0.0, 1.50), (0.55, 1.50, 2.80)] {
        medium.volumes.push(DensityVolume {
            min: Vec3::new(min_x, min_y, -2.2),
            max: Vec3::new(2.4, max_y, 2.2),
            density: 1.0,
        });
    }
    medium
}

struct OutdoorSpec {
    dir: [f64; 3],
    fallback: [f64; 3],
    sun_lux: f64,
    sun_color: [f32; 3],
    portal_pos: [f64; 3],
    portal_size: [f64; 2],
    portal_lm: f64,
    portal_range: f64,
    portal_color: [f32; 3],
    ambient_lux: f64,
    ev100: f64,
    clear: [f32; 4],
    dust_scattering: f64,
}

#[inline(never)]
fn apply_outdoor_preset(
    scene: &mut Scene,
    spec: &OutdoorSpec,
    sun_color: [f32; 3],
    portal_color: [f32; 3],
    sky_ibl: Option<SkyIbl>,
) {
    let dir = Vec3::new(spec.dir[0], spec.dir[1], spec.dir[2]);
    let fb = Vec3::new(spec.fallback[0], spec.fallback[1], spec.fallback[2]);
    scene.lights.push(LightSource::Sun {
        direction: dir.normalize().unwrap_or(fb),
        lux: spec.sun_lux,
        color: sun_color,
    });
    scene.lights.push(LightSource::rect(
        Vec3::new(spec.portal_pos[0], spec.portal_pos[1], spec.portal_pos[2]),
        Vec3::Z,
        Vec3::Y,
        spec.portal_size[0],
        spec.portal_size[1],
        spec.portal_lm,
        spec.portal_range,
        portal_color,
    ));
    scene.ambient_lux = spec.ambient_lux;
    scene.ev100 = spec.ev100;
    scene.clear = spec.clear;
    scene.sky_ibl = sky_ibl;
    scene.medium = flagship_room_dust(spec.dust_scattering);
}

const NOON_SPEC: OutdoorSpec = OutdoorSpec {
    dir: [0.74, 0.56, -0.37],
    fallback: [0.0, 1.0, 0.0],
    sun_lux: 1_900.0,
    sun_color: [1.0, 1.0, 1.0],
    portal_pos: [1.85, 1.65, -0.15],
    portal_size: [1.20, 1.25],
    portal_lm: 2_400.0,
    portal_range: 12.0,
    portal_color: [1.0, 1.0, 1.0],
    ambient_lux: 160.0,
    ev100: 8.0,
    clear: [0.46, 0.68, 0.94, 1.0],
    dust_scattering: 0.032,
};

const GOLDEN_SPEC: OutdoorSpec = OutdoorSpec {
    dir: [0.92, 0.28, -0.27],
    fallback: [1.0, 0.0, 0.0],
    sun_lux: 9_000.0,
    sun_color: [1.0, 0.64, 0.30],
    portal_pos: [2.26, 1.60, -0.15],
    portal_size: [1.38, 1.48],
    portal_lm: 1_600.0,
    portal_range: 9.0,
    portal_color: [1.0, 0.74, 0.50],
    ambient_lux: 120.0,
    ev100: 7.4,
    clear: [0.58, 0.34, 0.22, 1.0],
    dust_scattering: 0.006,
};

const MOON_SPEC: OutdoorSpec = OutdoorSpec {
    dir: [0.74, 0.55, -0.38],
    fallback: [0.0, 1.0, 0.0],
    sun_lux: 0.45,
    sun_color: [0.68, 0.78, 0.96],
    portal_pos: [2.26, 1.60, -0.15],
    portal_size: [1.38, 1.48],
    portal_lm: 0.35,
    portal_range: 8.0,
    portal_color: [0.42, 0.56, 0.84],
    ambient_lux: 0.04,
    ev100: -2.6,
    clear: [0.012, 0.022, 0.050, 1.0],
    dust_scattering: 0.008,
};

fn apply_noon(scene: &mut Scene, (sun_color, window_color): ([f32; 3], [f32; 3])) {
    apply_outdoor_preset(scene, &NOON_SPEC, sun_color, window_color, None);
    scene.lights.push(LightSource::Point {
        position: Vec3::new(0.0, 1.85, 0.25),
        lumens: 16_000.0,
        range: 14.0,
        color: [0.98, 0.94, 0.88],
    });
}

fn apply_golden_hour(scene: &mut Scene, golden_sky_ibl: Option<&SkyIbl>) {
    apply_outdoor_preset(
        scene,
        &GOLDEN_SPEC,
        GOLDEN_SPEC.sun_color,
        GOLDEN_SPEC.portal_color,
        golden_sky_ibl.cloned(),
    );
}

#[inline(never)]
fn push_spectral_sphere(
    scene: &mut Scene,
    pos: Vec3,
    radius: f64,
    lumens: f64,
    range: f64,
    ies: Option<simbiguity_render::IesId>,
    spec: &Spectrum,
) {
    let idx = scene.lights.len();
    let mut light = LightSource::sphere(pos, radius, lumens, range, [1.0; 3]);
    if let Some(id) = ies {
        light = light.with_ies(id, -Vec3::Y);
    }
    scene.lights.push(light);
    scene.set_light_spectrum(idx, spec);
}

fn apply_lamplight(scene: &mut Scene, ies: FlagshipIes) {
    let pendant = Luminaire::tapered_linen_pendant();
    let bankers = Luminaire::bankers_lamp();

    push_spectral_sphere(
        scene,
        Vec3::new(0.0, 2.52, -0.10),
        0.06,
        pendant.output_lumens(),
        7.5,
        Some(ies.pendant),
        &pendant.light_spectrum(),
    );
    push_spectral_sphere(
        scene,
        Vec3::new(1.38, TABLE_HEIGHT + 0.34, -0.58),
        0.04,
        bankers.output_lumens(),
        4.5,
        Some(ies.bankers),
        &bankers.light_spectrum(),
    );
    push_spectral_sphere(
        scene,
        Vec3::new(1.64, CHEST_HEIGHT + 0.20, -1.94),
        0.012,
        65.0,
        2.4,
        None,
        &Spectrum::candle(),
    );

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
    scene.medium = Medium::default();
}

fn apply_moonlight(scene: &mut Scene) {
    apply_outdoor_preset(
        scene,
        &MOON_SPEC,
        MOON_SPEC.sun_color,
        MOON_SPEC.portal_color,
        None,
    );
    scene.post.vision = true;
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_render::{froxel_inject_cell, froxel_integrate_column, Froxels};

    /// Plan acceptance value (`flagship_noon_window_shaft_contrast >= 4`):
    /// at the Noon preset, in-scatter inside the sunlit east window shaft is
    /// at least 4× brighter than in the shadowed air beside it, and the upper
    /// ceiling-fill point light at `(0.0, 1.85, 0.25)` lies outside the dust
    /// density volumes so it never produces a floating orb.
    #[test]
    fn flagship_noon_window_shaft_contrast() {
        let mut scene = Scene::new();
        let noon_colors = match flagship_sky(false) {
            Some(sk) => (sk.daylight.sun_color, sk.window_color),
            None => ([1.0, 0.96, 0.90], [0.74, 0.86, 1.0]),
        };
        apply_noon(&mut scene, noon_colors);
        assert!(scene.medium.is_active());
        assert_eq!(scene.medium.density_at(Vec3::new(0.0, 1.85, 0.25)), 0.0);
        assert!(scene.medium.density_at(Vec3::new(1.4, 2.1, -0.15)) > 0.0);
        assert!(scene.medium.density_at(Vec3::new(0.0, 0.9, 0.0)) > 0.0);

        let froxels = Froxels::volume(scene.medium.far);
        // Sightline across the east window bay looking up toward the sunlit sash
        // window (forward-scattering with the noon sun, clear of the room's
        // ceiling-fill bounce light).
        let eye = Vec3::new(0.85, 1.05, 0.65);
        let dir = (Vec3::new(2.25, 2.15, -0.35) - eye).normalize().unwrap();

        let eval_column = |sun_lit: f64| {
            let injected: std::vec::Vec<_> = (0..froxels.slices)
                .map(|s| {
                    let (z0, z1) = froxels.slice_bounds(s);
                    let x = eye + dir * (0.5 * (z0 + z1));
                    froxel_inject_cell(
                        &scene.medium,
                        None,
                        &scene.lights,
                        scene.ambient_lux,
                        0.0,
                        x,
                        dir,
                        &|idx, _| if idx == 0 { sun_lit } else { 1.0 },
                    )
                })
                .collect();
            froxel_integrate_column(&froxels, None, eye, dir, 0.0, &injected)
        };

        let lit_col = eval_column(1.0);
        let shadowed_col = eval_column(0.0);
        let lit = simbiguity_render::froxel_lookup_column(&froxels, &lit_col, 3.6);
        let shadowed = simbiguity_render::froxel_lookup_column(&froxels, &shadowed_col, 3.6);
        let lit_lum =
            0.2126 * lit.in_scatter[0] + 0.7152 * lit.in_scatter[1] + 0.0722 * lit.in_scatter[2];
        let shad_lum = 0.2126 * shadowed.in_scatter[0]
            + 0.7152 * shadowed.in_scatter[1]
            + 0.0722 * shadowed.in_scatter[2];
        let contrast = lit_lum / shad_lum.max(1e-12);
        assert!(
            contrast >= 4.0,
            "flagship_noon_window_shaft_contrast {contrast:.2} < 4.0 (lit={lit_lum:.4}, shadowed={shad_lum:.4})"
        );
    }
}
