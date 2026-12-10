//! JSON physical readout formatting and weather-phase classification for the
//! winter garden showcase.

use std::fmt::Write as _;
use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_snow::{is_snow_temperature, SnowCover, WeatherInputs};

use crate::presets::{
    SceneKind, ELEM_FENCE_TOP, ELEM_GROUND, ELEM_ROOF_NORTH, ELEM_ROOF_SOUTH, ELEM_STEEP_SOUTH,
    ELEM_WALL_SOUTH,
};

/// Human-readable physical phase label derived from live weather inputs.
pub(crate) fn classify_phase(w: &WeatherInputs) -> &'static str {
    if w.precip_mm_per_h > 0.1 {
        if is_snow_temperature(w.air_temp_c) {
            "Snowfall"
        } else {
            "Rain (above +1 °C)"
        }
    } else if w.air_temp_c > 0.5 && w.direct_solar_w_m2 > 80.0 {
        "Sunny thaw"
    } else if w.air_temp_c < -0.5 && w.cloud_cover < 0.35 {
        "Clear freeze / frost"
    } else {
        "Cold & settled"
    }
}

/// Serializes live winter-garden snowpack, roof, wall and pond-ice readouts as
/// JSON into `out`.
pub(crate) fn format_readouts(
    out: &mut String,
    kind: SceneKind,
    cover: &SnowCover,
    w: WeatherInputs,
) {
    out.clear();
    let els = cover.elements();
    let ground = els[ELEM_GROUND];
    let south = els[ELEM_ROOF_SOUTH];
    let north = els[ELEM_ROOF_NORTH];
    let wall = els[ELEM_WALL_SOUTH];
    let fence = els[ELEM_FENCE_TOP];
    let steep = els[ELEM_STEEP_SOUTH];
    let ice = cover.ice();
    let hours = cover.state().elapsed_s / 3600.0;
    let phase = classify_phase(&w);

    let _ = write!(
        out,
        "{{\"scene\":\"{}\",\"hours\":{:.2},\"phase\":\"{}\",\
         \"air_temp_c\":{:.2},\"precip_mm_h\":{:.2},\"is_snow\":{},\
         \"solar_w_m2\":{:.1},\"cloud_pct\":{:.0},\
         \"ground_depth_cm\":{:.2},\"ground_density\":{:.1},\"ground_swe_mm\":{:.2},\"ground_albedo\":{:.3},\
         \"south_roof_cm\":{:.2},\"north_roof_cm\":{:.2},\
         \"steep_roof_cm\":{:.2},\"wall_cm\":{:.3},\"fence_top_cm\":{:.2},\
         \"ice_cm\":{:.2},\"fdd\":{:.2},\"runoff_mm\":{:.2},\"rain_mm\":{:.2}}}",
        kind.slug(),
        hours,
        phase,
        w.air_temp_c,
        w.precip_mm_per_h,
        if is_snow_temperature(w.air_temp_c) {
            "true"
        } else {
            "false"
        },
        w.direct_solar_w_m2 + w.diffuse_solar_w_m2,
        w.cloud_cover * 100.0,
        ground.depth_m * 100.0,
        ground.density_kg_m3,
        ground.swe_kg_m2(),
        ground.albedo(),
        south.depth_m * 100.0,
        north.depth_m * 100.0,
        steep.depth_m * 100.0,
        wall.depth_m * 100.0,
        fence.depth_m * 100.0,
        ice.thickness_cm(),
        ice.freezing_degree_days,
        cover.state().cumulative_runoff_mm,
        cover.state().cumulative_rain_mm,
    );
}
