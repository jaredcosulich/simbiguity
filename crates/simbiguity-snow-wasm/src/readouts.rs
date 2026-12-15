//! JSON physical readout formatting and weather-phase classification for the
//! winter garden showcase.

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

pub(crate) fn push_u64(out: &mut String, mut n: u64) {
    if n == 0 {
        out.push('0');
        return;
    }
    let mut buf = [0u8; 20];
    let mut i = buf.len();
    while n > 0 {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
    }
    for &b in &buf[i..] {
        out.push(b as char);
    }
}

pub(crate) fn push_fixed(out: &mut String, value: f64, decimals: u32) {
    if !value.is_finite() {
        out.push('0');
        return;
    }
    let scale = 10_u64.pow(decimals);
    let abs = simbiguity_math::float::abs(value);
    let scaled = simbiguity_math::float::round(abs * (scale as f64)) as u64;
    if value < 0.0 && scaled != 0 {
        out.push('-');
    }
    push_u64(out, scaled / scale);
    if decimals > 0 {
        out.push('.');
        let mut frac = scaled % scale;
        let mut buf = [b'0'; 6];
        let mut i = decimals as usize;
        while i > 0 {
            i -= 1;
            buf[i] = b'0' + (frac % 10) as u8;
            frac /= 10;
        }
        for &b in &buf[..decimals as usize] {
            out.push(b as char);
        }
    }
}

pub(crate) fn push_kv_fixed(out: &mut String, key: &str, val: f64, dec: u32) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_fixed(out, val, dec);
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

    out.push_str("{\"scene\":\"");
    out.push_str(kind.slug());
    out.push('"');
    push_kv_fixed(out, "hours", hours, 2);
    out.push_str(",\"phase\":\"");
    out.push_str(phase);
    out.push('"');
    push_kv_fixed(out, "air_temp_c", w.air_temp_c, 2);
    push_kv_fixed(out, "precip_mm_h", w.precip_mm_per_h, 2);
    out.push_str(",\"is_snow\":");
    out.push_str(if is_snow_temperature(w.air_temp_c) {
        "true"
    } else {
        "false"
    });
    push_kv_fixed(
        out,
        "solar_w_m2",
        w.direct_solar_w_m2 + w.diffuse_solar_w_m2,
        1,
    );
    push_kv_fixed(out, "cloud_pct", w.cloud_cover * 100.0, 0);
    push_kv_fixed(out, "ground_depth_cm", ground.depth_m * 100.0, 2);
    push_kv_fixed(out, "ground_density", ground.density_kg_m3, 1);
    push_kv_fixed(out, "ground_swe_mm", ground.swe_kg_m2(), 2);
    push_kv_fixed(out, "ground_albedo", ground.albedo(), 3);
    push_kv_fixed(out, "south_roof_cm", south.depth_m * 100.0, 2);
    push_kv_fixed(out, "north_roof_cm", north.depth_m * 100.0, 2);
    push_kv_fixed(out, "steep_roof_cm", steep.depth_m * 100.0, 2);
    push_kv_fixed(out, "wall_cm", wall.depth_m * 100.0, 3);
    push_kv_fixed(out, "fence_top_cm", fence.depth_m * 100.0, 2);
    push_kv_fixed(out, "ice_cm", ice.thickness_cm(), 2);
    push_kv_fixed(out, "fdd", ice.freezing_degree_days, 2);
    push_kv_fixed(out, "runoff_mm", cover.state().cumulative_runoff_mm, 2);
    push_kv_fixed(out, "rain_mm", cover.state().cumulative_rain_mm, 2);
    out.push('}');
}
