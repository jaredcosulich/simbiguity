//! Day-clock outdoor surface moisture and nocturnal dawn dew history for
//! [`crate::weather_coupling`].

use std::string::String;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float::clamp_f64;
use simbiguity_math::Vec2;
use simbiguity_moisture::{evaporation_flux_m_per_s, Sheet};
use simbiguity_render::SurfaceWeather;
use simbiguity_weather::moist::{NightSurface, NightSurfaceConfig, NightSurfaceInput};
use simbiguity_weather::Weather;

use crate::weather_coupling::{
    outdoor_air, Stage, DEW_FULL_FILM_MM, SILL_CELL_M, SILL_COLS, SILL_ROWS, SILL_THICKNESS_M,
};

/// Surface water depth (metres) corresponding to `puddle_level = 1.0`.
const PUDDLE_FULL_DEPTH_M: f64 = 0.002;

/// Clear-sky nocturnal net outgoing longwave flux (W/m²) for `NightSurface`.
const CLEAR_NIGHT_LONGWAVE_W_M2: f64 = 72.0;

/// Logarithmic wind-profile shelter factor from 10 m mast height down to the
/// 0.2 m garden grass and window-sill boundary layer.
const NIGHT_WIND_SHELTER: f64 = 0.25;

/// Day-clock history of outdoor surface moisture: a porous sandstone sill
/// [`Sheet`] (`8 × 4` cells) and a nocturnal [`NightSurface`] for dawn dew.
#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceHistory {
    sheet: Sheet,
    night: NightSurface,
    dew_mm: f64,
}

impl SurfaceHistory {
    /// Starts a dry sandstone sill sheet and a midnight [`NightSurface`] seeded
    /// from `midnight`'s temperature, dew point, cloud cover and wind speed.
    #[inline(never)]
    pub fn new(midnight: &Weather, seed: u32) -> Result<Self, String> {
        let err = || String::from("cannot create sill surface history");
        let air = outdoor_air(midnight);
        let sheet = Sheet::from_catalog(
            SILL_COLS,
            SILL_ROWS,
            SILL_CELL_M,
            SILL_THICKNESS_M,
            "sandstone",
        )
        .and_then(|s| s.with_air(air))
        .map_err(|_| err())?;

        let air_t = clamp_f64(midnight.temperature_c, -40.0, 45.0);
        let td = clamp_f64(midnight.dew_point_c, -50.0, air_t);
        let start_t = air_t.min(td + 2.5);
        let cfg = NightSurfaceConfig {
            initial_surface_temp_c: start_t,
            initial_air_temp_c: start_t,
            initial_dew_point_c: td,
            net_longwave_w_per_m2: CLEAR_NIGHT_LONGWAVE_W_M2,
            cloud_cover: clamp_f64(midnight.cloud_cover, 0.0, 1.0),
            wind_speed_m_s: clamp_f64(midnight.wind_speed() * NIGHT_WIND_SHELTER, 0.0, 40.0),
            ..NightSurfaceConfig::CLEAR_CALM_NIGHT
        };
        let mut night = NightSurface::new(cfg, u64::from(seed) ^ 0xDE00_5EED).map_err(|_| err())?;
        // Pre-cool from sunset (20:00) to midnight (00:00) under midnight's
        // sky cover and sheltered ground wind so clear nights begin accumulating
        // dew before dawn while overcast nights stay above the dew point.
        night.step(Seconds(4.0 * 3600.0));
        let dew_mm = night.state().dew_mm.max(0.0);

        Ok(Self {
            sheet,
            night,
            dew_mm,
        })
    }

    /// Advances the sandstone sill sheet and nocturnal dew surface by `dt` (s)
    /// in the fixed order [`Stage::MoistureSillStep`] → [`Stage::NightSurfaceStep`].
    #[inline(never)]
    pub fn step_day(&mut self, dt: f64, weather: &Weather, sun_elevation_deg: f64) {
        self.step_day_dyn(dt, weather, sun_elevation_deg, &mut |_| {});
    }

    /// Like [`Self::step_day`], notifying `on_stage` as each stage executes.
    pub fn step_day_with_probe(
        &mut self,
        dt: f64,
        weather: &Weather,
        sun_elevation_deg: f64,
        mut on_stage: impl FnMut(Stage),
    ) {
        self.step_day_dyn(dt, weather, sun_elevation_deg, &mut on_stage);
    }

    #[inline(never)]
    pub(crate) fn step_day_dyn(
        &mut self,
        dt: f64,
        weather: &Weather,
        sun_elevation_deg: f64,
        on_stage: &mut dyn FnMut(Stage),
    ) {
        if !(dt.is_finite() && dt > 0.0) {
            return;
        }
        let air = outdoor_air(weather);

        // Stage 4: MoistureSillStep
        on_stage(Stage::MoistureSillStep);
        let _ = self.sheet.set_air(air);
        let rain_mm_h = if weather.rain_mm_per_h.is_finite() {
            weather.rain_mm_per_h.max(0.0)
        } else {
            0.0
        };
        if rain_mm_h > 0.0 {
            let rain_m_s = rain_mm_h / 3_600_000.0;
            let dx = self.sheet.cell_size();
            let vol = rain_m_s * dx * dx * dt;
            let (w, h) = self.sheet.dimensions();
            for cy in 0..h {
                let y = (cy as f64 + 0.5) * dx;
                for cx in 0..w {
                    let x = (cx as f64 + 0.5) * dx;
                    // Uniform rainfall deposition across every sill cell (r · dx² · dt).
                    let _ = self.sheet.drip_solute(Vec2::new(x, y), vol, 0.0, 0.0);
                }
            }
        }
        if rain_mm_h > 0.0 || self.sheet.total_water_volume() > 0.0 {
            self.sheet.step_seconds(dt);
        }

        // Stage 5: NightSurfaceStep
        on_stage(Stage::NightSurfaceStep);
        self.night
            .apply(NightSurfaceInput::SetCloudCover(weather.cloud_cover));
        self.night.apply(NightSurfaceInput::SetWindSpeed(
            weather.wind_speed() * NIGHT_WIND_SHELTER,
        ));
        if sun_elevation_deg <= 0.0 {
            let prev = self.night.state().dew_mm;
            self.night.step(Seconds(dt));
            let delta = (self.night.state().dew_mm - prev).max(0.0);
            self.dew_mm += delta;
        } else if self.dew_mm > 0.0 {
            let evap_mm = evaporation_flux_m_per_s(air) * 1000.0 * dt;
            self.dew_mm = (self.dew_mm - evap_mm).max(0.0);
        }
    }

    /// Current liquid dew on the grass and sill, millimetres (`kg/m²`).
    pub fn dew_mm(&self) -> f64 {
        self.dew_mm
    }

    /// Mean pore wetness `θ / θ_sat` (`0..=1`) of the sandstone sill sheet.
    pub fn sheet_wetness(&self) -> f64 {
        let sat = self.sheet.material().saturated_moisture;
        if sat <= 0.0 {
            return 0.0;
        }
        clamp_f64(self.sheet.mean_moisture() / sat, 0.0, 1.0)
    }

    /// Surface dampness fraction (`0..=0.55`) contributed by condensed dawn dew.
    pub fn dew_film_fraction(&self) -> f64 {
        if self.dew_mm <= 1e-6 {
            0.0
        } else {
            clamp_f64(self.dew_mm / DEW_FULL_FILM_MM, 0.0, 0.55)
        }
    }

    /// Combined sill surface wetness (`0..=1`): `max(sheet mean wetness, dew film fraction)`.
    pub fn sill_wetness(&self) -> f64 {
        self.sheet_wetness().max(self.dew_film_fraction())
    }

    /// Standing puddle level (`0..=1`) derived from mean surface water depth on the sill.
    pub fn puddle_level(&self) -> f64 {
        let sw = self.sheet.surface_water_grid();
        if sw.is_empty() {
            return 0.0;
        }
        let mean_m = sw.iter().sum::<f64>() / sw.len() as f64;
        if mean_m <= 1e-9 {
            0.0
        } else {
            clamp_f64(mean_m / PUDDLE_FULL_DEPTH_M, 0.0, 1.0)
        }
    }

    /// Builds a [`SurfaceWeather`] struct literal directly from the moisture
    /// sheet and dew state without double-drying via `PORE_DRY_TAU_S`.
    ///
    /// Returns [`SurfaceWeather::NONE`] when completely dry so a dry noon frame
    /// pays zero surface-weather cost and stays bit-identical.
    pub fn surface_weather(&self, time_s: f64, wind_xz: [f64; 2]) -> SurfaceWeather {
        let soak = self.sill_wetness();
        let puddle_level = self.puddle_level();
        if soak <= 0.0 && puddle_level <= 0.0 {
            return SurfaceWeather::NONE;
        }
        SurfaceWeather {
            rain_rate_mm_h: 0.0,
            time_since_rain_s: 0.0,
            soak,
            puddle_level,
            wind_xz,
            time_s: if time_s.is_finite() {
                time_s.max(0.0)
            } else {
                0.0
            },
            ..SurfaceWeather::NONE
        }
    }

    /// Underlying porous sandstone [`Sheet`].
    pub fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    /// Underlying [`NightSurface`] radiative cooling model.
    pub fn night(&self) -> &NightSurface {
        &self.night
    }
}
