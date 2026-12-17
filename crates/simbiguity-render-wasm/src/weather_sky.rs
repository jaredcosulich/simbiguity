//! Weather-to-sky atmosphere mapping: cloud-type classification, [`CloudLayer`]
//! construction, Sunny-16 outdoor metering, and prefiltered spherical-harmonic
//! sky IBL generation for [`crate::weather::WeatherView`].

use simbiguity_math::float::{ln, sin_cos};
use simbiguity_math::Vec3;
use simbiguity_render::clouds::{lcl_height, CloudLayer, CloudType, CLOUD_VOLUME_ID};
use simbiguity_render::SkyIbl;
use simbiguity_weather::Weather;

use crate::sun_scene::{rgb_f32, room_toward, SunSky};

/// Cloud cover below this fraction (< 0.5 okta, "0/8 clear") is treated as clear sky
/// so the volumetric cloud passes are skipped completely.
pub const CLEAR_SKY_THRESHOLD: f64 = 0.06;

/// Picks the vertical cloud-type profile from the weather state (stability,
/// cover, wind gusts and rain), following Schneider & Vos (2015).
pub fn cloud_type_for_weather(weather: &Weather) -> CloudType {
    if weather.rain_mm_per_h > 0.5
        || (weather.cloud_cover >= 0.68
            && (weather.wind_speed() >= 6.5 || weather.gust_speed >= 8.0))
    {
        CloudType::Cumulonimbus
    } else if weather.cloud_cover >= 0.85 && (weather.temperature_c - weather.dew_point_c) < 7.0 {
        CloudType::Stratus
    } else if weather.cloud_cover >= 0.65 {
        CloudType::Stratocumulus
    } else {
        CloudType::Cumulus
    }
}

/// Maps `weather` and `sky` outputs into a renderer [`CloudLayer`].
///
/// Lives in the bridge so `simbiguity-render` stays completely independent of
/// `simbiguity-weather`. Cloud base altitude comes from Espy's lifting
/// condensation level (`125 m × (T − T_d)`). Clear skies (`cover < 0.06`,
/// `0/8 clear`) produce `cover = 0.0` so the renderer skips the cloud passes.
pub fn cloud_layer_from_weather(
    weather: &Weather,
    sky: &SunSky,
    facing_deg: f64,
    time_s: f64,
) -> CloudLayer {
    let cover = if weather.cloud_cover < CLEAR_SKY_THRESHOLD {
        0.0
    } else {
        weather.cloud_cover.clamp(0.0, 1.0)
    };
    let kind = cloud_type_for_weather(weather);
    let base_m = lcl_height(weather.temperature_c, weather.dew_point_c).max(150.0);
    let top_m = base_m + kind.thickness_m();

    // Rotate outdoor (east, north) wind into room/world (+x = facing, +z = right)
    // and scale gently for upper-air cloud-level drift.
    let (sf, cf) = sin_cos(facing_deg.to_radians());
    let wind_x = (weather.wind.x * sf + weather.wind.y * cf) * 1.8;
    let wind_z = (weather.wind.x * cf - weather.wind.y * sf) * 1.8;

    let sun_dir = room_toward(&sky.position, facing_deg);
    let sun_color = rgb_f32(sky.sunlight.color);
    let sun_lux = sky.sunlight.lux;
    let day_factor = ((sky.position.elevation + 6.0) / 24.0).clamp(0.0, 1.0) as f32;
    let zenith_blue = [0.14f32, 0.38, 0.94];
    let dusk_indigo = [0.10f32, 0.18, 0.42];
    let sky_color = [
        dusk_indigo[0] + (zenith_blue[0] - dusk_indigo[0]) * day_factor,
        dusk_indigo[1] + (zenith_blue[1] - dusk_indigo[1]) * day_factor,
        dusk_indigo[2] + (zenith_blue[2] - dusk_indigo[2]) * day_factor,
    ];
    let sky_nits = (sky.sky_lux / core::f64::consts::PI)
        .max(sky.window_nits * 0.85)
        .max(25.0);

    CloudLayer {
        base_m,
        top_m,
        cover,
        kind,
        wind: [wind_x, wind_z],
        time_s,
        extinction: kind.extinction(),
        sun_direction: sun_dir,
        sun_color,
        sun_lux,
        sky_color,
        sky_nits,
        volume_id: CLOUD_VOLUME_ID,
        shadow_extent_m: 3500.0,
        frame_index: 0,
        coverage_map: None,
    }
}

/// Sunny-16 outdoor metering: bright sun sits near EV 14.0–14.4 so white
/// clouds, blue sky, and sunlit vs shaded meadow all sit inside the filmic
/// tone curve without washing out.
pub fn outdoor_ev100(outdoor_lux: f64) -> f64 {
    let metered = (outdoor_lux.max(0.0) * 0.55).max(1e-4);
    let ev_meter = ln((metered / 2.5).max(1e-6)) / core::f64::consts::LN_2;
    (0.72 * ev_meter + 0.28 * 14.2)
        .min(ev_meter + 1.5)
        .clamp(-2.0, 15.0)
}

/// Builds a prefiltered spherical-harmonic sky IBL matching the current outdoor
/// weather sun direction, twilight/day sky colour, and cloud overcast factor.
pub fn build_weather_sky_ibl(layer: &CloudLayer, version: u64) -> SkyIbl {
    let sun_dir = layer.sun_direction.normalize().unwrap_or(Vec3::Y);
    let sun_col = layer.sun_color;
    let sky_col = layer.sky_color;
    let sky_nits = layer.sky_nits.max(25.0);
    let cover = layer.cover.clamp(0.0, 1.0);
    let low_sun = ((0.28 - sun_dir.y) / 0.30).clamp(0.0, 1.0);

    let clear_horizon = [
        0.62 + (f64::from(sun_col[0]) * 1.25 - 0.62) * low_sun * 0.78,
        0.80 + (f64::from(sun_col[1]) * 0.80 - 0.80) * low_sun * 0.78,
        0.98 + (f64::from(sun_col[2]) * 0.55 - 0.98) * low_sun * 0.78,
    ];
    let zenith_clear = [
        f64::from(sky_col[0]) * 0.78,
        f64::from(sky_col[1]) * 0.78,
        f64::from(sky_col[2]) * 0.78,
    ];
    let overcast_zenith = [0.62, 0.66, 0.71];
    let overcast_horizon = [0.82, 0.85, 0.89];
    let ov_t = ((cover - 0.76) / 0.24).clamp(0.0, 1.0);
    let ov = ov_t * ov_t * (3.0 - 2.0 * ov_t) * 0.85;
    let zenith = [
        (zenith_clear[0] + (overcast_zenith[0] - zenith_clear[0]) * ov) * sky_nits,
        (zenith_clear[1] + (overcast_zenith[1] - zenith_clear[1]) * ov) * sky_nits,
        (zenith_clear[2] + (overcast_zenith[2] - zenith_clear[2]) * ov) * sky_nits,
    ];
    let horizon = [
        (clear_horizon[0] + (overcast_horizon[0] - clear_horizon[0]) * ov) * sky_nits,
        (clear_horizon[1] + (overcast_horizon[1] - clear_horizon[1]) * ov) * sky_nits,
        (clear_horizon[2] + (overcast_horizon[2] - clear_horizon[2]) * ov) * sky_nits,
    ];
    let low_damp = 1.0 - 0.55 * low_sun;
    let ground = [
        (horizon[0] * 0.16 + f64::from(sun_col[0]) * sky_nits * 0.04 * (1.0 - cover * 0.6))
            * low_damp,
        (horizon[1] * 0.18 + f64::from(sun_col[1]) * sky_nits * 0.04 * (1.0 - cover * 0.6))
            * low_damp,
        (horizon[2] * 0.16 + f64::from(sun_col[2]) * sky_nits * 0.03 * (1.0 - cover * 0.6))
            * low_damp,
    ];
    let sun_vis = ((sun_dir.y + 0.04) / 0.08).clamp(0.0, 1.0);
    SkyIbl::from_radiance(
        16,
        |dir| {
            if dir.y < 0.0 {
                let d = (-dir.y).clamp(0.0, 1.0);
                [
                    horizon[0] * 0.6 + (ground[0] - horizon[0] * 0.6) * d,
                    horizon[1] * 0.6 + (ground[1] - horizon[1] * 0.6) * d,
                    horizon[2] * 0.6 + (ground[2] - horizon[2] * 0.6) * d,
                ]
            } else {
                let t = dir.y.clamp(0.0, 1.0);
                let h_mix = (1.0 - t) * (1.0 - t) * (1.0 - t);
                let glow = dir.dot(sun_dir).max(0.0).powi(8) * sky_nits * 0.45 * sun_vis;
                [
                    zenith[0] + (horizon[0] - zenith[0]) * h_mix + f64::from(sun_col[0]) * glow,
                    zenith[1] + (horizon[1] - zenith[1]) * h_mix + f64::from(sun_col[1]) * glow,
                    zenith[2] + (horizon[2] - zenith[2]) * h_mix + f64::from(sun_col[2]) * glow,
                ]
            }
        },
        version,
    )
}
