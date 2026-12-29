//! Fixed-step coupling schedule for the weather room demo.
//!
//! Several independent engines meet here without knowing about one another:
//! `simbiguity-sky`, `simbiguity-weather` (`WeatherSim`, `NightSurface`,
//! `Gusts`), `simbiguity-moisture` (`Sheet`), `simbiguity-plants` (`WindField`,
//! `GrassField`), `simbiguity-physics` (`Cloth`), and `simbiguity-render`.
//! Everything that crosses between them is a plain number in SI units, passed
//! in the fixed order documented in [`DAY_SCHEDULE`] and [`TICK_SCHEDULE`].

use simbiguity_math::float::{clamp_f64, sin_cos};
use simbiguity_math::{Vec2, Vec3};
use simbiguity_moisture::AmbientAir;
use simbiguity_weather::Weather;

pub use crate::weather_garden::GardenWind;
pub use crate::weather_surface::SurfaceHistory;

/// Reference horizontal distance (metres) from the upwind garden sample
/// (`x = 9.2 m`) to the window (`x = 2.0 m`). At `U = 6 m/s`, Taylor's
/// frozen-turbulence delay is `Δt = 7.2 / 6.0 = 1.2 s`.
pub const GARDEN_TO_WINDOW_M: f64 = 7.2;

/// Minimum `(x, z)` corner (metres) of the garden grass strip beyond the
/// retaining wall (`x ∈ [3.4, 11.4] m`, `z ∈ [−4.0, 4.0] m`).
pub const GARDEN_ORIGIN_XZ: [f64; 2] = [3.4, -4.0];

/// Horizontal `(span_x, span_z)` extent (metres) of the garden grass strip.
pub const GARDEN_SPAN_XZ: [f64; 2] = [8.0, 8.0];

/// Number of `GrassField` tile columns along `x`.
pub const GARDEN_GRID_COLS: usize = 24;

/// Number of `GrassField` tile rows along `z`.
pub const GARDEN_GRID_ROWS: usize = 16;

/// Ground elevation (metres) of the raised garden bed outside the wall.
pub const GARDEN_GROUND_Y: f64 = 0.62;

/// Window sample point (metres, room coordinates) where the travelling
/// [`simbiguity_plants::WindField`] is read to drive the curtain.
pub const WINDOW_SAMPLE_POS: Vec3 = Vec3::new(2.0, 1.2, 0.0);

/// Upwind garden sample point (metres), [`GARDEN_TO_WINDOW_M`] (`7.2 m`)
/// outside the window along `+x`.
pub const GARDEN_SAMPLE_POS: Vec3 = Vec3::new(2.0 + GARDEN_TO_WINDOW_M, 0.25, 0.0);

/// Columns in the sandstone window-sill [`simbiguity_moisture::Sheet`].
pub const SILL_COLS: usize = 8;

/// Rows in the sandstone window-sill [`simbiguity_moisture::Sheet`].
pub const SILL_ROWS: usize = 4;

/// Cell spacing `Δx` (metres) of the sandstone sill sheet (`0.60 m × 0.30 m`).
pub const SILL_CELL_M: f64 = 0.075;

/// Porous sandstone sill thickness (metres).
pub const SILL_THICKNESS_M: f64 = 0.03;

/// Outdoor breezy evaporation mass-transfer coefficient `k_m` in
/// `m / (s · kPa)` for exposed sunlit stonework (consistent with `street.rs`).
pub const OUTDOOR_MASS_TRANSFER_COEFF: f64 = 2.8e-7;

/// Dew depth (mm) corresponding to a full damp surface sheen on stone and grass.
pub const DEW_FULL_FILM_MM: f64 = 0.25;

/// One stage in either the day-clock schedule ([`DAY_SCHEDULE`]) or the
/// real-time schedule ([`TICK_SCHEDULE`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// Day 1: `simbiguity-sky` computes solar elevation (°) and `sin(elevation)`.
    SkySunHeight,
    /// Day 2: `simbiguity-weather` receives `WeatherInput::SunHeight(Some(sin_el))`.
    WeatherApplySun,
    /// Day 3: read `Weather` state (T °C, Td °C, RH 0..1, cloud 0..1, rain mm/h, wind m/s).
    WeatherReadState,
    /// Day 4: `simbiguity-moisture::Sheet` takes rain volume `r · dx² · dt` (m³)
    /// and `AmbientAir(T °C, RH 0..1)`, then steps by `dt` (s).
    MoistureSillStep,
    /// Day 5: `simbiguity-weather::NightSurface` takes cloud (0..1) and wind (m/s),
    /// steps while sun elevation ≤ 0°, and dew (mm) evaporates in daylight at
    /// `evaporation_flux_m_per_s` (m/s).
    NightSurfaceStep,
    /// Day 6: `RoomModel` steps by `dt` (s) using outdoor temperature (°C) and
    /// solar irradiance on the window glass (lx).
    RoomHeatStep,
    /// Day 7: `WeatherSim` advances by `Seconds(dt)` (s).
    WeatherStep,
    /// Tick 1: `Gusts` advances by `dt` (s) to update the gust multiplier.
    GustsAdvance,
    /// Tick 2: `simbiguity-plants::WindField` takes `(mean_room_wind, gust_boost)`
    /// (m/s) via `set_wind`, then steps by `dt` (s).
    WindFieldStep,
    /// Tick 3: `simbiguity-plants::GrassField` steps by `dt` (s) sampling
    /// `wind_field.wind_at(pos)` (m/s → dimensionless bend).
    GrassFieldStep,
    /// Tick 4: `simbiguity-physics::Cloth` takes `curtain_wind_from_room_wind(wind_at_window)`
    /// (m/s) and steps by `dt` (s).
    CurtainClothStep,
    /// Tick 5: `RainOnGlass` updates drops on the window from `rain_mm_per_h`
    /// (mm/h), `time_s` (s), and lateral wind drift.
    RainDropsUpdate,
}

/// Fixed stage order executed on every `DAY_STEP_S` (300 s) step of the day clock:
///
/// 1. [`Stage::SkySunHeight`] — solar elevation (°) → `sin(el)`;
/// 2. [`Stage::WeatherApplySun`] — `WeatherSim::apply(SunHeight)`;
/// 3. [`Stage::WeatherReadState`] — snapshot `Weather` (T °C, Td °C, RH, cloud, rain mm/h, wind m/s);
/// 4. [`Stage::MoistureSillStep`] — sandstone `Sheet` receives rain volume `r·dx²·dt` (m³) & `AmbientAir(T, RH)` and steps;
/// 5. [`Stage::NightSurfaceStep`] — `NightSurface` receives cloud & wind, deposits dew (mm) at night and evaporates in daylight;
/// 6. [`Stage::RoomHeatStep`] — `RoomModel` steps with outdoor °C and solar gain;
/// 7. [`Stage::WeatherStep`] — `WeatherSim` steps by `dt` (s).
pub const DAY_SCHEDULE: [Stage; 7] = [
    Stage::SkySunHeight,
    Stage::WeatherApplySun,
    Stage::WeatherReadState,
    Stage::MoistureSillStep,
    Stage::NightSurfaceStep,
    Stage::RoomHeatStep,
    Stage::WeatherStep,
];

/// Fixed stage order executed on every `CLOTH_DT` (1/60 s) real-time lockstep tick:
///
/// 1. [`Stage::GustsAdvance`] — `Gusts::advance(dt)` updates the gust factor;
/// 2. [`Stage::WindFieldStep`] — `WindField::set_wind(mean, gust)` then `step(dt)` advects frozen turbulence (m/s);
/// 3. [`Stage::GrassFieldStep`] — `GrassField::step_with(dt, wind_at)` bends the 24×16 garden tiles;
/// 4. [`Stage::CurtainClothStep`] — `Cloth::wind = curtain_wind(wind_at_window)` then `Cloth::step(dt)`;
/// 5. [`Stage::RainDropsUpdate`] — `RainOnGlass::update` advances droplets on the pane.
pub const TICK_SCHEDULE: [Stage; 5] = [
    Stage::GustsAdvance,
    Stage::WindFieldStep,
    Stage::GrassFieldStep,
    Stage::CurtainClothStep,
    Stage::RainDropsUpdate,
];

/// Turns a compass outdoor wind velocity `(east, north)` (m/s) into the room's
/// horizontal frame `(out, right)` (m/s) for a window facing compass bearing
/// `facing_deg` (degrees clockwise from north: 0° N, 90° E, 180° S, 270° W).
///
/// `+x` (`out`) points straight out through the window into the garden; `+z`
/// (`right`) points to the right when looking out. A westerly `(east > 0, 0)`
/// blowing into a west-facing window (`facing_deg = 270°`) becomes pure `−x`
/// (into the room) with zero `z` component.
pub fn outdoor_wind_in_room_frame(wind_en: Vec2, facing_deg: f64) -> Vec2 {
    let (s, c) = sin_cos(facing_deg.to_radians());
    let out = wind_en.x * s + wind_en.y * c;
    let right = wind_en.x * c - wind_en.y * s;
    Vec2::new(out, right)
}

/// Converts an outdoor wind vector in room coordinates `(out, _, right)` (m/s)
/// into the attenuated air velocity inside the window opening for the curtain.
///
/// Wind blowing into the window (`x < 0`) enters at 35% speed; wind blowing
/// away from the facade (`x >= 0`) pulls at 10%; cross-window flow enters at 20%.
pub fn curtain_wind_from_room_wind(room_outdoor_wind: Vec3) -> Vec3 {
    let x = if room_outdoor_wind.x < 0.0 {
        0.35 * room_outdoor_wind.x
    } else {
        0.1 * room_outdoor_wind.x
    };
    Vec3::new(x, 0.0, 0.2 * room_outdoor_wind.z)
}

/// Taylor frozen-turbulence travel time `Δt = d / U` (seconds) for a gust to
/// cross [`GARDEN_TO_WINDOW_M`] (`7.2 m`) from the garden to the window.
///
/// Returns `0.0` when the wind is calm or blowing away from the window (the
/// sheltered lee side).
pub fn gust_travel_time_s(mean_room_wind: Vec2) -> f64 {
    let into_window = -mean_room_wind.x;
    if into_window.is_finite() && into_window > 0.1 {
        GARDEN_TO_WINDOW_M / into_window
    } else {
        0.0
    }
}

/// Builds the outdoor [`AmbientAir`] state (temperature °C, relative humidity
/// `0..=1`, outdoor mass-transfer coefficient `m / (s · kPa)`) from `weather`.
pub fn outdoor_air(weather: &Weather) -> AmbientAir {
    let t = if weather.temperature_c.is_finite() {
        clamp_f64(weather.temperature_c, -40.0, 60.0)
    } else {
        15.0
    };
    let rh = if weather.relative_humidity.is_finite() {
        clamp_f64(weather.relative_humidity, 0.0, 1.0)
    } else {
        0.5
    };
    AmbientAir::new(t, rh)
        .and_then(|a| a.with_mass_transfer_coeff(OUTDOOR_MASS_TRANSFER_COEFF))
        .unwrap_or(AmbientAir {
            temp_c: t,
            relative_humidity: rh,
            mass_transfer_coeff: OUTDOOR_MASS_TRANSFER_COEFF,
        })
}

#[cfg(test)]
mod tests {
    use std::vec::Vec;

    use simbiguity_core::timing::{check_ratio_budget, measure_interleaved_ratio};
    use simbiguity_core::{Seconds, Simulation};
    use simbiguity_math::float::sin_cos;
    use simbiguity_math::{Vec2, Vec3};
    use simbiguity_moisture::evaporation_flux_m_per_s;
    use simbiguity_render::{MaterialWeather, SurfaceWeather};
    use simbiguity_sky::sun::solar_position_jd;
    use simbiguity_sky::{sunlight, Place, UtcDateTime};
    use simbiguity_weather::{split_daylight, WeatherInput};

    use super::*;
    use crate::room_heat::RoomModel;
    use crate::sun_scene::{sun_sky, SunSettings, DATES, FACINGS, PLACES, TURBIDITIES, YEAR};
    use crate::weather_scene::{
        cloud_over, outdoors, outdoors_with_probe, weather_sim, WeatherRoom, WeatherSettings,
        CLOTH_DT, DAY_STEP_S, DEFAULT_SEED,
    };
    use crate::weather_view::WeatherView;

    fn settings(sky: usize, hour: f64) -> WeatherSettings {
        WeatherSettings {
            place: 0,
            date: 1,
            hour,
            facing: 3,
            sky,
            seed: DEFAULT_SEED,
        }
    }

    fn fnv1a_words(words: &[u32]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &w in words {
            for b in w.to_le_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        h
    }

    /// Required acceptance test (`gust_reaches_curtain_after_crossing_the_garden`):
    /// cross-correlation peak lag between a garden tile 7.2 m upwind and the
    /// window at U = 6 m/s matches Taylor's frozen-turbulence delay Δt = d/U = 1.2 ± 0.0167 s.
    #[test]
    fn gust_reaches_curtain_after_crossing_the_garden() {
        let mut gw = GardenWind::new(DEFAULT_SEED).unwrap();
        let mean_room = Vec2::new(-6.0, 0.0);
        let n_steps = 600usize; // 10 seconds at 60 Hz
        let mut garden_series = Vec::with_capacity(n_steps);
        let mut window_series = Vec::with_capacity(n_steps);

        for _ in 0..n_steps {
            gw.tick(CLOTH_DT, mean_room, 0.0);
            garden_series.push(-gw.wind_at(GARDEN_SAMPLE_POS).x);
            window_series.push(-gw.wind_at_window().x);
        }

        let mean_g = garden_series.iter().sum::<f64>() / n_steps as f64;
        let mean_w = window_series.iter().sum::<f64>() / n_steps as f64;

        let mut best_lag = 0usize;
        let mut best_corr = f64::NEG_INFINITY;
        for lag in 1..180 {
            let count = n_steps - lag;
            let mut sum = 0.0;
            for i in 0..count {
                sum += (garden_series[i] - mean_g) * (window_series[i + lag] - mean_w);
            }
            let corr = sum / count as f64;
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        let lag_s = best_lag as f64 * CLOTH_DT;
        let expected_lag_s = 1.2;
        assert!(
            (lag_s - expected_lag_s).abs() <= 0.0167,
            "expected peak lag {expected_lag_s:.4} s ± 0.0167 s, got {lag_s:.4} s (best_lag={best_lag})"
        );
        assert!((gust_travel_time_s(mean_room) - 1.2).abs() < 1e-12);
        assert_eq!(gust_travel_time_s(Vec2::new(4.0, 0.0)), 0.0);
        assert_eq!(gust_travel_time_s(Vec2::new(f64::NAN, 0.0)), 0.0);
        let cfg = gw.grass_field().config();
        assert_eq!((cfg.cols, cfg.rows), (GARDEN_GRID_COLS, GARDEN_GRID_ROWS));
        assert!(gw.grass_field().mean_bend() > 0.0);
        assert!(gw.wind_field().wave_speed() > 5.0);
    }

    /// Required acceptance test (`wind_turns_from_compass_into_the_room_frame`):
    /// a west wind through a west-facing window is pure −x (into the room) with
    /// z component 0.0 ± 1e-12; also exercises all four cardinal facings,
    /// curtain attenuation, and outdoor air clamping.
    #[test]
    fn wind_turns_from_compass_into_the_room_frame() {
        let westerly = Vec2::new(6.0, 0.0);
        let west_window = outdoor_wind_in_room_frame(westerly, 270.0);
        assert!((west_window.x + 6.0).abs() < 1e-12, "got {west_window:?}");
        assert!(west_window.y.abs() <= 1e-12, "got {west_window:?}");

        let east_window = outdoor_wind_in_room_frame(westerly, 90.0);
        assert!((east_window.x - 6.0).abs() < 1e-12);
        assert!(east_window.y.abs() <= 1e-12);

        let north_window = outdoor_wind_in_room_frame(Vec2::new(0.0, -5.0), 0.0);
        assert!((north_window.x + 5.0).abs() < 1e-12);
        assert!(north_window.y.abs() <= 1e-12);

        let in_curtain = curtain_wind_from_room_wind(Vec3::new(-10.0, 0.0, 5.0));
        assert!((in_curtain.x + 3.5).abs() < 1e-12);
        assert!((in_curtain.z - 1.0).abs() < 1e-12);

        let out_curtain = curtain_wind_from_room_wind(Vec3::new(10.0, 0.0, -5.0));
        assert!((out_curtain.x - 1.0).abs() < 1e-12);
        assert!((out_curtain.z + 1.0).abs() < 1e-12);

        let mut bad = outdoors(settings(1, 12.0)).unwrap().weather;
        bad.temperature_c = f64::NAN;
        bad.relative_humidity = f64::INFINITY;
        let air = outdoor_air(&bad);
        assert_eq!(air.temp_c, 15.0);
        assert_eq!(air.relative_humidity, 0.5);
    }

    /// Required acceptance test (`schedule_runs_in_its_documented_order`):
    /// records zero out-of-order stages over 10 day steps (matching `DAY_SCHEDULE`)
    /// and 60 real-time ticks (matching `TICK_SCHEDULE`).
    #[test]
    fn schedule_runs_in_its_documented_order() {
        let mut day_stages = Vec::new();
        let ten_steps_hours = (10.0 * DAY_STEP_S) / 3600.0;
        let _ = outdoors_with_probe(settings(4, ten_steps_hours), |s| day_stages.push(s)).unwrap();
        assert_eq!(day_stages.len(), 10 * DAY_SCHEDULE.len());
        let mut out_of_order = 0usize;
        for chunk in day_stages.chunks_exact(DAY_SCHEDULE.len()) {
            for (got, &expected) in chunk.iter().zip(DAY_SCHEDULE.iter()) {
                if *got != expected {
                    out_of_order += 1;
                }
            }
        }

        let mut view = WeatherView::new(settings(3, 21.0)).unwrap();
        let mut tick_stages = Vec::new();
        for _ in 0..60 {
            view.tick_with_probe(CLOTH_DT, |s| tick_stages.push(s));
        }
        assert_eq!(tick_stages.len(), 60 * TICK_SCHEDULE.len());
        for chunk in tick_stages.chunks_exact(TICK_SCHEDULE.len()) {
            for (got, &expected) in chunk.iter().zip(TICK_SCHEDULE.iter()) {
                if *got != expected {
                    out_of_order += 1;
                }
            }
        }
        let mut stages = Vec::new();
        let midnight = *weather_sim(settings(1, 0.0)).unwrap().state();
        let mut hist = SurfaceHistory::new(&midnight, DEFAULT_SEED).unwrap();
        hist.step_day(DAY_STEP_S, &midnight, -10.0);
        hist.step_day_with_probe(DAY_STEP_S, &midnight, -10.0, |s| stages.push(s));
        assert_eq!(stages, [Stage::MoistureSillStep, Stage::NightSurfaceStep]);
        assert!(hist.dew_film_fraction() >= 0.0);
        assert_eq!(hist.sheet_wetness(), 0.0);
        assert_eq!(hist.puddle_level(), 0.0);
        assert!(hist.night().state().elapsed_s > 0.0);

        assert_eq!(out_of_order, 0, "schedule violated documented order");
    }

    /// Required acceptance test (`coupled_room_replays_bit_identically`):
    /// two independent runs of a full storm day plus 600 real-time ticks with
    /// the same seed produce 0 fingerprint difference and identical readouts.
    #[test]
    fn coupled_room_replays_bit_identically() {
        let run = || {
            let mut view = WeatherView::new(settings(3, 21.0)).unwrap();
            for _ in 0..600 {
                view.tick(CLOTH_DT);
            }
            let fp = fnv1a_words(view.encode(320, 200));
            let r = view.readouts();
            (fp, r)
        };
        let (fp_a, ra) = run();
        let (fp_b, rb) = run();
        assert_eq!(fp_a ^ fp_b, 0, "frame fingerprints differed");
        for i in 0..ra.len() {
            assert_eq!(ra[i].to_bits(), rb[i].to_bits(), "readout {i} differed");
        }
    }

    /// Required acceptance test (`dew_on_a_clear_night_stays_under_half_a_millimetre`):
    /// Monteith's physical limit on dew per night (`<= 0.5 mm`) for clear sky,
    /// London June at 04:30.
    #[test]
    fn dew_on_a_clear_night_stays_under_half_a_millimetre() {
        let dawn = outdoors(settings(1, 4.5)).unwrap();
        let dew = dawn.surface.dew_mm();
        assert!(
            dew <= 0.5,
            "clear-night dawn dew {dew:.4} mm exceeded Monteith's 0.5 mm limit"
        );
    }

    /// Target acceptance test (`clear_night_leaves_visible_dew_at_dawn`):
    /// clear calm night (2.5 m/s, 0.05 cloud) deposits `>= 0.02 mm` of visible
    /// dew at 04:30 and evaporates cleanly to 0.0 mm by noon.
    #[test]
    fn clear_night_leaves_visible_dew_at_dawn() {
        let dawn = outdoors(settings(1, 4.5)).unwrap();
        let dew = dawn.surface.dew_mm();
        assert!(
            dew >= 0.02,
            "expected visible dawn dew >= 0.02 mm, got {dew:.4} mm"
        );
        assert!(dawn.surface.sill_wetness() > 0.0);

        let noon = outdoors(settings(1, 12.0)).unwrap();
        assert_eq!(noon.surface.dew_mm(), 0.0);
        assert_eq!(noon.surface.sill_wetness(), 0.0);
    }

    /// Required acceptance test (`overcast_night_leaves_less_dew_than_a_clear_one`):
    /// cloud blanket cuts 04:30 dew so `dew(overcast) / dew(clear) <= 0.5`.
    #[test]
    fn overcast_night_leaves_less_dew_than_a_clear_one() {
        let clear = outdoors(settings(1, 4.5)).unwrap().surface.dew_mm();
        let overcast = outdoors(settings(2, 4.5)).unwrap().surface.dew_mm();
        assert!(clear > 0.0, "clear dawn must deposit dew, got {clear}");
        let ratio = overcast / clear;
        assert!(
            ratio <= 0.5,
            "expected dew(overcast)/dew(clear) <= 0.5, got {ratio:.4} ({overcast:.4} / {clear:.4})"
        );
    }

    /// Required acceptance test (`sill_soaks_in_the_shower_and_dries_after`):
    /// Shower sky reaches `>= 0.6` sill wetness at 14:00, and at 18:00 stays
    /// damp (`> 0`) yet clearly drier than 14:00.
    #[test]
    fn sill_soaks_in_the_shower_and_dries_after() {
        let soaked = outdoors(settings(4, 14.0)).unwrap();
        let w14 = soaked.surface.sill_wetness();
        assert!(
            w14 >= 0.6,
            "expected shower 14:00 sill wetness >= 0.6, got {w14:.4}"
        );
        assert!(soaked.surface.surface_weather(0.0, [0.0, 0.0]).is_active());

        let drying = outdoors(settings(4, 18.0)).unwrap();
        let w18 = drying.surface.sill_wetness();
        assert!(
            w18 > 0.0 && w18 < w14,
            "expected 0 < w18 < w14, got w18={w18:.4}, w14={w14:.4}"
        );
    }

    /// Target acceptance test (`sill_drying_follows_the_evaporation_flux`):
    /// water lost from the sill between 15:00 and 16:00 divided by
    /// `evaporation_flux_m_per_s(air) * area * 3600 s` lies within `1.0 ± 0.15`.
    #[test]
    fn sill_drying_follows_the_evaporation_flux() {
        let o15 = outdoors(settings(4, 15.0)).unwrap();
        let o16 = outdoors(settings(4, 16.0)).unwrap();
        let lost_m3 =
            o15.surface.sheet().total_water_volume() - o16.surface.sheet().total_water_volume();
        let area_m2 = (SILL_COLS as f64 * SILL_CELL_M) * (SILL_ROWS as f64 * SILL_CELL_M);
        let flux_15 = evaporation_flux_m_per_s(outdoor_air(&o15.weather));
        let flux_16 = evaporation_flux_m_per_s(outdoor_air(&o16.weather));
        let mean_flux = 0.5 * (flux_15 + flux_16);
        let predicted_m3 = mean_flux * area_m2 * 3600.0;
        let ratio = lost_m3 / predicted_m3;
        assert!(
            (ratio - 1.0).abs() <= 0.15,
            "expected drying ratio 1.0 ± 0.15, got {ratio:.4} (lost={lost_m3:.3e} m³, pred={predicted_m3:.3e} m³)"
        );
    }

    /// Required acceptance test (`dry_noon_frame_is_unchanged_by_coupling`):
    /// at clear sky 12:00 with grass hidden, encoded command words match a
    /// pre-change uncoupled room (`SurfaceWeather::NONE` and `MaterialWeather::NONE`)
    /// with 0 word differences.
    #[test]
    fn dry_noon_frame_is_unchanged_by_coupling() {
        let mut coupled = WeatherView::new(settings(1, 12.0)).unwrap();
        coupled.room.scene.grass = None;
        let coupled_words = coupled.encode(320, 200).to_vec();

        let mut baseline = WeatherView::new(settings(1, 12.0)).unwrap();
        baseline.room.scene.grass = None;
        baseline.room.scene.surface_weather = SurfaceWeather::NONE;
        for &id in &baseline.room.outdoor_nodes {
            baseline.room.scene.node_mut(id).material.weather = MaterialWeather::NONE;
        }
        let baseline_words = baseline.encode(320, 200).to_vec();

        assert_eq!(coupled_words.len(), baseline_words.len());
        let diffs = coupled_words
            .iter()
            .zip(baseline_words.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(diffs, 0, "dry noon frame differed by {diffs} words");
    }

    /// Runs the legacy weather-only day loop (without `SurfaceHistory`) as the
    /// same-run reference for [`coupled_day_cost_ratio`].
    fn weather_only_day_loop(s: WeatherSettings) -> f64 {
        let s = s.clamped();
        let (_, lat, lon) = PLACES[s.place];
        let (month, day) = DATES[s.date];
        let facing = FACINGS[s.facing];
        let place = Place::new(lat, lon).unwrap();
        let offset = place.mean_time_offset_hours();
        let midnight = UtcDateTime::new(YEAR, month, day, 0.0)
            .and_then(|d| d.julian_day())
            .unwrap();
        let mut sim = weather_sim(s).unwrap();
        let mut room = RoomModel::new();
        let mut t = 0.0;
        loop {
            let left = (s.hour - t) * 3600.0;
            let pos = solar_position_jd(midnight + (t - offset) / 24.0, &place);
            let (sin_el, _) = sin_cos(pos.elevation.to_radians());
            sim.apply(WeatherInput::SunHeight(Some(sin_el)));
            let w = *sim.state();
            if left <= 1e-9 {
                break;
            }
            let beam = sunlight(pos.elevation, TURBIDITIES[1]).unwrap();
            let toward = crate::sun_scene::room_toward(&pos, facing);
            let clear_h = beam.lux * sin_el.max(0.0);
            let (_, diffuse) = split_daylight(clear_h, 0.15 * clear_h, w.cloud_cover);
            let on_glass = beam.lux * (1.0 - w.cloud_cover) * toward.x.max(0.0) + 0.5 * diffuse;
            let dt = left.min(DAY_STEP_S);
            room.step(dt, w.temperature_c, on_glass);
            sim.step(Seconds(dt));
            t = sim.hours_since_start_of_day_zero();
        }
        let weather = *sim.state();
        let mut sky = sun_sky(SunSettings {
            place: s.place,
            date: s.date,
            hour: s.hour,
            turbidity: 1,
            facing: s.facing,
        })
        .unwrap();
        let (outdoor_lux, _) = cloud_over(&mut sky, weather.cloud_cover);
        room.temperature_c + weather.temperature_c + outdoor_lux
    }

    /// Target speed guard (`coupled_day_cost_ratio`): `outdoors()` with
    /// `SurfaceHistory` stays within `<= 3.0x` of the plain weather-only day
    /// loop in an interleaved same-run measurement.
    #[test]
    #[ignore = "same_run_ratio"]
    fn coupled_day_cost_ratio() {
        const MAX_RATIO: f64 = 3.0;
        let s = settings(4, 18.0);
        let measurement = measure_interleaved_ratio(
            5,
            || {
                let mut acc = 0.0;
                for _ in 0..2 {
                    let out = outdoors(s).unwrap();
                    acc += out.surface.sill_wetness() + out.room.temperature_c + out.outdoor_lux;
                }
                let _ = core::hint::black_box(acc);
            },
            || {
                let mut acc = 0.0;
                for _ in 0..2 {
                    acc += weather_only_day_loop(s);
                }
                let _ = core::hint::black_box(acc);
            },
        );
        if let Err(msg) = check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "coupled_day_cost_ratio",
        ) {
            panic!("{msg}");
        }
    }

    /// Target speed guard (`coupled_tick_cost_ratio`): one real-time tick with
    /// `GardenWind` + cloth + rain stays within `<= 1.5x` of a cloth-only tick
    /// in an interleaved same-run measurement.
    #[test]
    #[ignore = "same_run_ratio"]
    fn coupled_tick_cost_ratio() {
        const MAX_RATIO: f64 = 1.5;
        let mut coupled_room = WeatherRoom::new(DEFAULT_SEED).unwrap();
        let mut cloth_only_room = WeatherRoom::new(DEFAULT_SEED).unwrap();
        let mut gw = GardenWind::new(DEFAULT_SEED).unwrap();
        let mean_room = Vec2::new(-8.0, 0.0);
        let mut bend_buf = Vec::new();
        let mut t_a = 0.0;
        let mut t_b = 0.0;

        let measurement = measure_interleaved_ratio(
            7,
            || {
                for _ in 0..30 {
                    t_a += CLOTH_DT;
                    gw.tick(CLOTH_DT, mean_room, 0.45);
                    let cw = curtain_wind_from_room_wind(gw.wind_at_window());
                    coupled_room.tick(CLOTH_DT, cw, 6.0, t_a);
                    gw.pack_bend(&mut bend_buf);
                }
                let _ = core::hint::black_box(coupled_room.cloth.positions[0].x);
            },
            || {
                for _ in 0..30 {
                    t_b += CLOTH_DT;
                    cloth_only_room.tick(CLOTH_DT, Vec3::new(-2.8, 0.0, 0.0), 6.0, t_b);
                }
                let _ = core::hint::black_box(cloth_only_room.cloth.positions[0].x);
            },
        );
        if let Err(msg) = check_ratio_budget(
            &measurement,
            MAX_RATIO,
            cfg!(not(coverage)),
            "coupled_tick_cost_ratio",
        ) {
            panic!("{msg}");
        }
    }
}
