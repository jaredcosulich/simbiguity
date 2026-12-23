//! Five winter-garden showcase presets driven by `simbiguity-weather`,
//! `simbiguity-sky` and `simbiguity-snow`.

use std::vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{float, Vec3};
use simbiguity_render::OrbitCamera;
use simbiguity_sky::{solar_position, sunlight, Place, UtcDateTime};
use simbiguity_snow::{SnowCover, SnowElement, SnowError, WeatherInputs};
use simbiguity_weather::{cloud_transmission, Climate, Keyframe, WeatherInput, WeatherSim};

/// One of the five winter-garden demonstration scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Overnight snowfall: roofs and fence tops white, vertical walls bare.
    Overnight = 0,
    /// Sunny midday thaw: south-facing roof clears first, north stays white.
    Thaw = 1,
    /// Pond freezing over five cold nights via Stefan's law.
    Pond = 2,
    /// Steep 60° roof shedding its snow beside a 30° roof that holds it.
    Steep = 3,
    /// Warm rainy winter day (+5 °C): no snow, rain instead.
    Warm = 4,
}

impl SceneKind {
    /// Maps a numeric FFI code (`0..=4`) to its preset.
    pub fn from_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Overnight),
            1 => Some(Self::Thaw),
            2 => Some(Self::Pond),
            3 => Some(Self::Steep),
            4 => Some(Self::Warm),
            _ => None,
        }
    }

    /// Stable URL slug for this preset.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Overnight => "overnight",
            Self::Thaw => "thaw",
            Self::Pond => "pond",
            Self::Steep => "steep",
            Self::Warm => "warm",
        }
    }

    /// Default warm-up hours executed on creation so the initial capture shows
    /// the signature physical state immediately.
    pub fn default_warmup_hours(self) -> f64 {
        match self {
            Self::Overnight => 10.0,
            Self::Thaw => 7.5,
            Self::Pond => 120.0, // 5 cold nights
            Self::Steep => 10.0,
            Self::Warm => 8.0,
        }
    }
}

/// Element indices inside [`SnowCover`] for the winter garden structures.
pub(crate) const ELEM_GROUND: usize = 0;
pub(crate) const ELEM_ROOF_SOUTH: usize = 1;
pub(crate) const ELEM_ROOF_NORTH: usize = 2;
pub(crate) const ELEM_WALL_SOUTH: usize = 3;
pub(crate) const ELEM_FENCE_TOP: usize = 5;
pub(crate) const ELEM_STEEP_SOUTH: usize = 7;
pub(crate) const ELEM_STEEP_NORTH: usize = 8;
pub(crate) const ELEM_POND_TOP: usize = 9;
pub(crate) const ELEM_EAVE_DRIFT: usize = 10;

/// Roof pitch angle (degrees) for the main garden cottage (holds snow cleanly).
pub(crate) const GENTLE_ROOF_DEG: f64 = 28.0;
/// Roof pitch angle (degrees) for the steep Alpine shed (exceeds 50° critical angle).
pub(crate) const STEEP_ROOF_DEG: f64 = 60.0;

/// Creates the 11 garden surface elements with realistic normals, sky
/// visibility and substrate albedos from `simbiguity-materials`.
pub(crate) fn build_garden_cover(kind: SceneKind) -> Result<SnowCover, SnowError> {
    let slate_alb = material_albedo_lum("slate", 0.11);
    let soil_alb = material_albedo_lum("soil", 0.10);
    let brick_alb = material_albedo_lum("brick", 0.18);
    let pine_alb = material_albedo_lum("pine", 0.44);

    let (sg, cg) = float::sin_cos(GENTLE_ROOF_DEG.to_radians());
    let (ss, cs) = float::sin_cos(STEEP_ROOF_DEG.to_radians());

    let mut elements = vec![
        // 0: Garden ground (flat, open sky)
        SnowElement::new(Vec3::new(0.0, 1.0, 0.0), 0.95)?
            .with_area(120.0)?
            .with_substrate_albedo(soil_alb)?,
        // 1: Cottage south-facing roof (+Z, 28°)
        SnowElement::new(Vec3::new(0.0, cg, sg), 1.0)?
            .with_area(16.0)?
            .with_substrate_albedo(slate_alb)?,
        // 2: Cottage north-facing roof (-Z, 28°)
        SnowElement::new(Vec3::new(0.0, cg, -sg), 1.0)?
            .with_area(16.0)?
            .with_substrate_albedo(slate_alb)?,
        // 3: Cottage south vertical wall (n.y = 0 -> strictly zero snow)
        SnowElement::new(Vec3::new(0.0, 0.0, 1.0), 0.6)?
            .with_area(14.0)?
            .with_substrate_albedo(brick_alb)?,
        // 4: Cottage east vertical wall (n.y = 0 -> strictly zero snow)
        SnowElement::new(Vec3::new(1.0, 0.0, 0.0), 0.6)?
            .with_area(11.0)?
            .with_substrate_albedo(brick_alb)?,
        // 5: Fence top rail (horizontal upward face)
        SnowElement::new(Vec3::new(0.0, 1.0, 0.0), 0.92)?
            .with_area(1.8)?
            .with_substrate_albedo(pine_alb)?,
        // 6: Fence vertical posts / side planks (n.y = 0 -> bare)
        SnowElement::new(Vec3::new(0.0, 0.0, 1.0), 0.7)?
            .with_area(4.5)?
            .with_substrate_albedo(pine_alb)?,
        // 7: Steep shed south roof (60° > 50° critical angle -> sheds snow!)
        SnowElement::new(Vec3::new(0.0, cs, ss), 1.0)?
            .with_area(9.0)?
            .with_substrate_albedo(slate_alb)?,
        // 8: Steep shed north roof (60° > 50° critical angle -> sheds snow!)
        SnowElement::new(Vec3::new(0.0, cs, -ss), 1.0)?
            .with_area(9.0)?
            .with_substrate_albedo(slate_alb)?,
        // 9: Snow dusting on frozen pond surface (kept bare in Pond preset so
        //    Stefan freezing matches clear cold nights, lightly dusted in snowfalls)
        SnowElement::new(Vec3::new(0.0, 1.0, 0.0), 0.95)?
            .with_area(18.0)?
            .with_substrate_albedo(0.08)?,
        // 10: Shed eave drift bank (catches snow shed off the steep roof)
        SnowElement::new(Vec3::new(0.0, 0.94, 0.34), 0.85)?
            .with_area(6.0)?
            .with_substrate_albedo(soil_alb)?,
    ];

    // For the Sunny Thaw scenario, start with an established overnight snowpack
    // (10 cm of fresh snow at 110 kg/m³) on upward surfaces so the bright winter
    // sun melts the south-facing roof clear while the north slope stays white.
    if kind == SceneKind::Thaw {
        for &idx in &[
            ELEM_GROUND,
            ELEM_ROOF_SOUTH,
            ELEM_ROOF_NORTH,
            ELEM_FENCE_TOP,
            ELEM_EAVE_DRIFT,
        ] {
            elements[idx] = elements[idx].with_snow(0.055, 115.0)?;
            // Slightly aged overnight snowpack (~14 h old, albedo ~0.77)
            elements[idx].age_s = 14.0 * 3600.0;
        }
    }

    SnowCover::new(elements)?.with_pond_element(ELEM_POND_TOP)
}

/// Builds the scripted [`WeatherSim`] for `kind`.
pub(crate) fn build_weather_sim(kind: SceneKind) -> WeatherSim {
    let (climate, start_hour, keys) = match kind {
        SceneKind::Overnight => (
            Climate {
                base_temperature_c: -3.5,
                sun_warming_c: 2.0,
                clear_sky_cooling_c: 2.5,
                dew_point_c: -5.0,
                cloudiness: 0.92,
                rain_threshold: 0.5,
                max_rain_mm_per_h: 4.0,
                windiness: 3.0,
                prevailing_from_degrees: 315.0,
            },
            22.0,
            vec![
                Keyframe {
                    hour: 22.0,
                    cloud_cover: 0.95,
                    rain_mm_per_h: 2.6,
                    wind_speed: 3.5,
                    wind_from_degrees: 315.0,
                },
                Keyframe {
                    hour: 30.0,
                    cloud_cover: 0.85,
                    rain_mm_per_h: 2.2,
                    wind_speed: 3.0,
                    wind_from_degrees: 310.0,
                },
                Keyframe {
                    hour: 34.0,
                    cloud_cover: 0.35,
                    rain_mm_per_h: 0.0,
                    wind_speed: 2.0,
                    wind_from_degrees: 300.0,
                },
            ],
        ),
        SceneKind::Thaw => (
            Climate {
                base_temperature_c: 1.8,
                sun_warming_c: 5.5,
                clear_sky_cooling_c: 1.0,
                dew_point_c: -3.0,
                cloudiness: 0.08,
                rain_threshold: 0.8,
                max_rain_mm_per_h: 2.0,
                windiness: 2.5,
                prevailing_from_degrees: 200.0,
            },
            8.0,
            vec![
                Keyframe {
                    hour: 8.0,
                    cloud_cover: 0.05,
                    rain_mm_per_h: 0.0,
                    wind_speed: 2.0,
                    wind_from_degrees: 195.0,
                },
                Keyframe {
                    hour: 20.0,
                    cloud_cover: 0.08,
                    rain_mm_per_h: 0.0,
                    wind_speed: 2.5,
                    wind_from_degrees: 210.0,
                },
            ],
        ),
        SceneKind::Pond => (
            Climate {
                base_temperature_c: -8.5,
                sun_warming_c: 3.0,
                clear_sky_cooling_c: 3.0,
                dew_point_c: -11.0,
                cloudiness: 0.12,
                rain_threshold: 0.8,
                max_rain_mm_per_h: 2.0,
                windiness: 2.0,
                prevailing_from_degrees: 20.0,
            },
            18.0,
            vec![
                Keyframe {
                    hour: 18.0,
                    cloud_cover: 0.12,
                    rain_mm_per_h: 0.0,
                    wind_speed: 2.0,
                    wind_from_degrees: 20.0,
                },
                Keyframe {
                    hour: 180.0,
                    cloud_cover: 0.15,
                    rain_mm_per_h: 0.0,
                    wind_speed: 1.8,
                    wind_from_degrees: 25.0,
                },
            ],
        ),
        SceneKind::Steep => (
            Climate {
                base_temperature_c: -3.0,
                sun_warming_c: 1.5,
                clear_sky_cooling_c: 2.0,
                dew_point_c: -4.5,
                cloudiness: 0.95,
                rain_threshold: 0.5,
                max_rain_mm_per_h: 5.0,
                windiness: 4.5,
                prevailing_from_degrees: 290.0,
            },
            20.0,
            vec![
                Keyframe {
                    hour: 20.0,
                    cloud_cover: 0.95,
                    rain_mm_per_h: 3.0,
                    wind_speed: 4.5,
                    wind_from_degrees: 290.0,
                },
                Keyframe {
                    hour: 34.0,
                    cloud_cover: 0.55,
                    rain_mm_per_h: 0.5,
                    wind_speed: 2.5,
                    wind_from_degrees: 280.0,
                },
            ],
        ),
        SceneKind::Warm => (
            Climate {
                base_temperature_c: 6.5,
                sun_warming_c: 2.5,
                clear_sky_cooling_c: 1.0,
                dew_point_c: 4.0,
                cloudiness: 0.96,
                rain_threshold: 0.5,
                max_rain_mm_per_h: 6.0,
                windiness: 5.0,
                prevailing_from_degrees: 230.0,
            },
            9.0,
            vec![
                Keyframe {
                    hour: 9.0,
                    cloud_cover: 0.95,
                    rain_mm_per_h: 4.5,
                    wind_speed: 5.0,
                    wind_from_degrees: 230.0,
                },
                Keyframe {
                    hour: 24.0,
                    cloud_cover: 0.90,
                    rain_mm_per_h: 4.0,
                    wind_speed: 4.5,
                    wind_from_degrees: 240.0,
                },
            ],
        ),
    };

    WeatherSim::scripted(42, climate, start_hour, keys).unwrap_or_else(|_| {
        match WeatherSim::new(42, climate, start_hour) {
            Ok(w) => w,
            Err(_) => {
                // Fallback with guaranteed valid default climate.
                match WeatherSim::new(42, Climate::default(), 12.0) {
                    Ok(w) => w,
                    Err(_) => unreachable_fallback(),
                }
            }
        }
    })
}

fn unreachable_fallback() -> WeatherSim {
    // Climate::default() at hour 12.0 is always valid; loop never executes.
    loop {
        if let Ok(w) = WeatherSim::new(0, Climate::default(), 12.0) {
            return w;
        }
    }
}

/// Computes sky solar position, direct/diffuse W/m², and builds [`WeatherInputs`]
/// from `weather_sim` + `simbiguity-sky` for a mid-January garden at 47° N.
pub(crate) fn sample_forcing(
    weather_sim: &mut WeatherSim,
    dt_s: f64,
    temp_override_c: Option<f64>,
    precip_override_mm_h: Option<f64>,
    kind: SceneKind,
) -> (WeatherInputs, [f32; 3], f64) {
    let place = Place::new(47.0, 0.0).ok();
    let total_h = weather_sim.hours_since_start_of_day_zero();
    let day_offset = float::floor(total_h / 24.0) as u32;
    let hour = total_h - f64::from(day_offset) * 24.0;
    let utc = UtcDateTime::new(2026, 1, 15 + (day_offset % 14), hour.clamp(0.0, 23.999)).ok();

    let (sun_dir, sun_lux, sun_color, sun_sin) = match (place, utc) {
        (Some(p), Some(t)) => match solar_position(&t, &p) {
            Ok(pos) => {
                let sl = sunlight(pos.elevation, 2.8).ok();
                let lux = sl.map_or(0.0, |s| s.lux);
                let col = sl.map_or([1.0, 0.95, 0.88], |s| {
                    [s.color[0] as f32, s.color[1] as f32, s.color[2] as f32]
                });
                let dir = pos.toward();
                (dir, lux, col, dir.y)
            }
            Err(_) => (Vec3::new(0.2, 0.35, 0.91), 35_000.0, [1.0, 0.96, 0.9], 0.35),
        },
        _ => (Vec3::new(0.2, 0.35, 0.91), 35_000.0, [1.0, 0.96, 0.9], 0.35),
    };

    weather_sim.apply(WeatherInput::SunHeight(Some(sun_sin)));
    if dt_s > 0.0 {
        weather_sim.step(Seconds(dt_s));
    }
    let w = *weather_sim.state();
    let air_temp_c = temp_override_c.unwrap_or(w.temperature_c);
    let precip_mm_per_h = precip_override_mm_h.unwrap_or(w.rain_mm_per_h);

    let trans = cloud_transmission(w.cloud_cover);
    // Luminous efficacy of sunlight ~105 lm/W; in the Thaw preset boost crisp
    // late-winter alpine sun angle slightly so roof melt contrast is vivid.
    let thaw_boost = if kind == SceneKind::Thaw { 1.55 } else { 1.0 };
    let direct_w_m2 = (sun_lux / 105.0) * trans * (1.0 - 0.75 * w.cloud_cover) * thaw_boost;
    let diffuse_w_m2 = (sun_lux / 105.0) * (0.14 + 0.28 * w.cloud_cover) * sun_sin.max(0.0);

    // Map WeatherSim 2D wind (x east, y north) to world 3D (+X east, -Z north).
    let wind = Vec3::new(w.wind.x, 0.0, -w.wind.y);
    let inputs = WeatherInputs {
        air_temp_c,
        precip_mm_per_h,
        wind,
        cloud_cover: w.cloud_cover,
        relative_humidity: w.relative_humidity,
        direct_solar_w_m2: direct_w_m2.max(0.0),
        diffuse_solar_w_m2: diffuse_w_m2.max(0.0),
        sun_direction: sun_dir,
    };

    (inputs, sun_color, sun_lux * trans)
}

/// Default camera framing for each preset so the key physics is front and centre.
pub(crate) fn preset_camera(kind: SceneKind) -> OrbitCamera {
    let mut cam = OrbitCamera {
        target: Vec3::new(0.0, 1.4, 0.2),
        distance: 14.5,
        yaw: 0.65,
        pitch: 0.34,
        ..OrbitCamera::default()
    };
    match kind {
        SceneKind::Overnight => {
            // 3/4 view framing cottage roof, bare brick walls, fence tops, and garden.
            cam.target = Vec3::new(-0.3, 1.3, 0.2);
            cam.distance = 13.8;
            cam.yaw = 0.72;
            cam.pitch = 0.34;
        }
        SceneKind::Thaw => {
            // Unobstructed west-side ridge view: clearly shows BOTH north-facing
            // snowy slope (−Z, left) AND south-facing cleared slate slope (+Z, right)!
            cam.target = Vec3::new(-2.1, 2.0, -1.2);
            cam.distance = 7.8;
            cam.yaw = -1.42;
            cam.pitch = 0.34;
        }
        SceneKind::Pond => {
            // Framing the frozen garden pond, ice depth gauge, and frosted banks.
            cam.target = Vec3::new(1.8, 0.3, 2.0);
            cam.distance = 8.4;
            cam.yaw = 0.58;
            cam.pitch = 0.44;
        }
        SceneKind::Steep => {
            // Side-by-side comparison of gentle 28° cottage roof and steep 60° shed roof.
            cam.target = Vec3::new(0.6, 1.9, -1.0);
            cam.distance = 12.2;
            cam.yaw = 0.32;
            cam.pitch = 0.26;
        }
        SceneKind::Warm => {
            // Full garden view in rain: wet dark roofs, bare fence, open unfrozen pond.
            cam.target = Vec3::new(0.0, 1.3, 0.4);
            cam.distance = 14.0;
            cam.yaw = 0.62;
            cam.pitch = 0.34;
        }
    }
    cam
}

fn material_albedo_lum(id: &str, fallback: f64) -> f64 {
    simbiguity_materials::find_optical(id)
        .ok()
        .filter(|m| m.has_look)
        .map_or(fallback, |m| {
            let [r, g, b] = m.albedo;
            (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.02, 0.95)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `unreachable_fallback` immediately yields a valid noon
    /// `WeatherSim` seeded with the default climate.
    #[test]
    fn unreachable_fallback_returns_default_noon_weather() {
        let sim = unreachable_fallback();
        assert!((sim.hours_since_start_of_day_zero() - 12.0).abs() < 1e-9);
        assert!(sim.state().temperature_c.is_finite());
    }
}
