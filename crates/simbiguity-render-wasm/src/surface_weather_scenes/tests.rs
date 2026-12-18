//! Unit tests for the six simulation-driven surface weather presets.

use super::{
    first_snow_scene, night_puddle_scene, rain_window_scene, simulate_first_snow,
    simulate_street_weather, street_rain_scene, StreetRainPhase, PRESET_FIRST_SNOW,
    PRESET_NIGHT_PUDDLE, PRESET_RAIN_WINDOW, PRESET_STREET_AFTER, PRESET_STREET_BEFORE,
    PRESET_STREET_DURING,
};
use crate::materials_scene::photo_preset_scene_with_glass;

/// Verifies `simulate_street_weather` drives before, during, and 1-hour-after
/// rain phases directly from `simbiguity-weather` and `simbiguity-moisture`.
#[test]
fn simulate_street_weather_tracks_before_during_and_after_phases() {
    let before = simulate_street_weather(StreetRainPhase::Before);
    let during = simulate_street_weather(StreetRainPhase::During);
    let after = simulate_street_weather(StreetRainPhase::AfterOneHour);

    assert_eq!(before.rain_rate_mm_h, 0.0);
    assert_eq!(before.puddle_level, 0.0);
    assert!(before.dust > during.dust);

    assert!(during.rain_rate_mm_h >= 12.0);
    assert!(during.soak > 0.9);
    assert!(during.puddle_level > 0.5);
    assert!(during.lens_rain > 0.0);

    assert_eq!(after.rain_rate_mm_h, 0.0);
    assert_eq!(after.time_since_rain_s, 3_600.0);
    assert!(after.soak > 0.25 && after.soak < during.soak);
    assert!(after.puddle_level > 0.4);
    assert_eq!(after.lens_rain, 0.0);
}

/// Verifies `simulate_first_snow` accumulates fresh snow coverage and physical
/// albedo from `simbiguity-snow`.
#[test]
fn simulate_first_snow_produces_fresh_blanket_from_snow_engine() {
    let (coverage, albedo) = simulate_first_snow();
    assert!(
        coverage > 0.8,
        "expected >0.8 snow coverage, got {coverage}"
    );
    assert!(
        (0.55..=0.92).contains(&albedo),
        "expected physical fresh snow albedo, got {albedo}"
    );
}

/// Verifies all six simulation-driven surface weather presets build valid
/// scenes and dispatch cleanly through `photo_preset_scene_with_glass`.
#[test]
fn all_six_surface_weather_presets_construct_valid_scenes() {
    let before = street_rain_scene(StreetRainPhase::Before);
    let during = street_rain_scene(StreetRainPhase::During);
    let after = street_rain_scene(StreetRainPhase::AfterOneHour);
    assert!(before.reflection_probes.is_some());
    assert!(during.surface_weather.has_lens_rain());
    assert_eq!(after.surface_weather.active_rain_strength(), 0.0);

    let night = night_puddle_scene();
    assert!(night.reflection_probes.is_some());
    assert!(night
        .nodes
        .iter()
        .any(|n| n.material.weather.full_puddle_sheet));

    let snow = first_snow_scene();
    assert!(snow.surface_weather.snow_accumulation > 0.8);
    assert!(snow.nodes.iter().any(|n| n.material.has_weather()));

    let rain_win = rain_window_scene();
    assert!(rain_win.surface_weather.active_rain_strength() > 0.8);
    assert!(rain_win
        .nodes
        .iter()
        .any(|n| n.material.transmission > 0.9 && n.material.weather.glass_rain > 0.9));

    // Verify materials_scene dispatcher wires all six preset ids.
    for preset in [
        PRESET_STREET_BEFORE,
        PRESET_STREET_DURING,
        PRESET_STREET_AFTER,
        PRESET_NIGHT_PUDDLE,
        PRESET_FIRST_SNOW,
        PRESET_RAIN_WINDOW,
    ] {
        let dispatched = photo_preset_scene_with_glass(preset, 1.0, 1, 1.333, 0.02, 0.15);
        assert!(
            !dispatched.nodes.is_empty() && dispatched.surface_weather.is_active(),
            "preset {preset} must produce an active surface-weather scene"
        );
    }
}
