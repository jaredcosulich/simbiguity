//! Vertical atmospheric soundings with `O(log N)` point queries.

use alloc::vec::Vec;

use simbiguity_math::float::{exp, ln};
use simbiguity_math::Vec3;

use super::{
    clamp_range, saturation_mixing_ratio, virtual_temperature_k, GRAVITY, R_DRY,
    STANDARD_PRESSURE_HPA,
};
use crate::derived::clamp01;
use crate::error::{in_range, WeatherError};
use crate::Weather;

/// One altitude level in an environmental atmospheric [`Sounding`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundingLevel {
    /// Altitude above ground (or sea level), m.
    pub altitude_m: f64,
    /// Atmospheric pressure, hPa.
    pub pressure_hpa: f64,
    /// Environmental air temperature, °C.
    pub temperature_c: f64,
    /// Environmental dew point, °C (`<= temperature_c`).
    pub dew_point_c: f64,
}

/// Vertical temperature, humidity and pressure profile of the atmosphere.
///
/// Supports cheap `O(log N)` point queries at any altitude (or 3D world point
/// `Vec3`, reading `pos.y` as altitude) without allocating or copying grids.
#[derive(Debug, Clone, PartialEq)]
pub struct Sounding {
    levels: Vec<SoundingLevel>,
}

impl Sounding {
    /// Validates and builds a sounding from strictly ascending altitude levels.
    pub fn new(levels: Vec<SoundingLevel>) -> Result<Sounding, WeatherError> {
        if levels.len() < 2 {
            return Err(WeatherError::InvalidParameter("sounding levels"));
        }
        for (i, lvl) in levels.iter().enumerate() {
            in_range(
                lvl.altitude_m,
                -500.0,
                50_000.0,
                WeatherError::InvalidParameter("altitude_m"),
            )?;
            in_range(
                lvl.pressure_hpa,
                1.0,
                1200.0,
                WeatherError::InvalidParameter("pressure_hpa"),
            )?;
            in_range(
                lvl.temperature_c,
                -110.0,
                70.0,
                WeatherError::InvalidParameter("temperature_c"),
            )?;
            in_range(
                lvl.dew_point_c,
                -120.0,
                lvl.temperature_c + 1e-9,
                WeatherError::InvalidParameter("dew_point_c"),
            )?;
            if i > 0 && lvl.altitude_m <= levels[i - 1].altitude_m {
                return Err(WeatherError::InvalidParameter("altitude_m"));
            }
        }
        Ok(Sounding { levels })
    }

    /// Builds a hydrostatic sounding by sampling `sample(altitude_m) -> (T_c, Td_c)`
    /// across `steps` uniform intervals from `0` to `top_m`.
    ///
    /// Takes a plain closure so callers can couple terrain or weather models
    /// without a crate dependency.
    pub fn from_sampler(
        top_m: f64,
        steps: usize,
        surface_pressure_hpa: f64,
        mut sample: impl FnMut(f64) -> (f64, f64),
    ) -> Result<Sounding, WeatherError> {
        in_range(
            top_m,
            100.0,
            30_000.0,
            WeatherError::InvalidParameter("top_m"),
        )?;
        in_range(
            surface_pressure_hpa,
            200.0,
            1150.0,
            WeatherError::InvalidParameter("surface_pressure_hpa"),
        )?;
        let n = steps.max(2);
        let dz = top_m / n as f64;
        let mut levels: Vec<SoundingLevel> = Vec::with_capacity(n + 1);
        let mut p = surface_pressure_hpa;

        for i in 0..=n {
            let z = i as f64 * dz;
            let (t_raw, td_raw) = sample(z);
            in_range(
                t_raw,
                -110.0,
                70.0,
                WeatherError::InvalidParameter("temperature_c"),
            )?;
            in_range(
                td_raw,
                -120.0,
                70.0,
                WeatherError::InvalidParameter("dew_point_c"),
            )?;
            let td = td_raw.min(t_raw);
            if i > 0 {
                let prev = levels[i - 1];
                let r_prev = saturation_mixing_ratio(prev.dew_point_c, prev.pressure_hpa);
                let r_cur = saturation_mixing_ratio(td, p);
                let tv_mean = 0.5
                    * (virtual_temperature_k(prev.temperature_c, r_prev)
                        + virtual_temperature_k(t_raw, r_cur));
                p = prev.pressure_hpa * exp(-GRAVITY * dz / (R_DRY * tv_mean));
            }
            levels.push(SoundingLevel {
                altitude_m: z,
                pressure_hpa: p,
                temperature_c: t_raw,
                dew_point_c: td,
            });
        }
        Sounding::new(levels)
    }

    /// Builds a two-layer atmosphere: constant environmental lapse rate
    /// `env_lapse_k_per_m` (K/m) from ground to `tropopause_m`, and an
    /// isothermal stratosphere above up to `(tropopause_m + 3000.0).max(15000.0)`.
    pub fn from_lapse(
        surface_temp_c: f64,
        surface_dew_point_c: f64,
        surface_pressure_hpa: f64,
        env_lapse_k_per_m: f64,
        tropopause_m: f64,
    ) -> Result<Sounding, WeatherError> {
        Self::from_profile_with_cap(
            surface_temp_c,
            surface_dew_point_c,
            surface_pressure_hpa,
            env_lapse_k_per_m,
            None,
            0.0,
            tropopause_m,
        )
    }

    /// Builds a layered troposphere + stratosphere sounding with an optional
    /// subsidence inversion (warm cap) starting at `cap_altitude_m` of strength
    /// `cap_strength_c` °C over 400 m.
    pub fn from_profile_with_cap(
        surface_temp_c: f64,
        surface_dew_point_c: f64,
        surface_pressure_hpa: f64,
        env_lapse_k_per_m: f64,
        cap_altitude_m: Option<f64>,
        cap_strength_c: f64,
        tropopause_m: f64,
    ) -> Result<Sounding, WeatherError> {
        in_range(
            surface_temp_c,
            -60.0,
            55.0,
            WeatherError::InvalidParameter("surface_temp_c"),
        )?;
        in_range(
            surface_dew_point_c,
            -70.0,
            surface_temp_c + 1e-9,
            WeatherError::InvalidParameter("surface_dew_point_c"),
        )?;
        in_range(
            env_lapse_k_per_m,
            -0.015,
            0.015,
            WeatherError::InvalidParameter("env_lapse_k_per_m"),
        )?;
        in_range(
            tropopause_m,
            2_000.0,
            20_000.0,
            WeatherError::InvalidParameter("tropopause_m"),
        )?;
        in_range(
            cap_strength_c,
            0.0,
            15.0,
            WeatherError::InvalidParameter("cap_strength_c"),
        )?;
        if let Some(cap_z) = cap_altitude_m {
            in_range(
                cap_z,
                500.0,
                tropopause_m,
                WeatherError::InvalidParameter("cap_altitude_m"),
            )?;
        }

        let top_m = (tropopause_m + 3_000.0).min(18_000.0);
        let spread0 = (surface_temp_c - surface_dew_point_c).max(0.0);
        let cap_depth = 400.0;
        let steps = (top_m / 250.0) as usize;

        Self::from_sampler(top_m, steps.max(24), surface_pressure_hpa, |z| {
            let z_trop = z.min(tropopause_m);
            let mut t = surface_temp_c - env_lapse_k_per_m * z_trop;
            if let Some(cap_z) = cap_altitude_m {
                if z > cap_z {
                    let frac = clamp01((z - cap_z) / cap_depth);
                    t += cap_strength_c * frac;
                }
            }
            let t = clamp_range(t, -95.0, 60.0);
            // Moisture thins gradually aloft (faster above any subsidence cap).
            let dry_boost = match cap_altitude_m {
                Some(cap_z) if z > cap_z => 4.0 * clamp01((z - cap_z) / 800.0),
                _ => 0.0,
            };
            let spread = spread0 + 0.0012 * z + dry_boost;
            let td = clamp_range(t - spread, -105.0, t);
            (t, td)
        })
    }

    /// An isothermal (strongly stable) profile at constant `temperature_c` and
    /// `dew_point_c` from ground to `top_m`.
    pub fn isothermal(
        temperature_c: f64,
        dew_point_c: f64,
        top_m: f64,
    ) -> Result<Sounding, WeatherError> {
        in_range(
            temperature_c,
            -80.0,
            60.0,
            WeatherError::InvalidParameter("temperature_c"),
        )?;
        in_range(
            dew_point_c,
            -90.0,
            temperature_c + 1e-9,
            WeatherError::InvalidParameter("dew_point_c"),
        )?;
        Self::from_sampler(top_m, 32, STANDARD_PRESSURE_HPA, |_| {
            (temperature_c, dew_point_c)
        })
    }

    /// Builds a sounding anchored at a [`Weather`] snapshot's surface
    /// temperature and dew point, cooling at `env_lapse_k_per_m` up to an
    /// 11 km tropopause.
    pub fn from_weather(
        weather: &Weather,
        env_lapse_k_per_m: f64,
    ) -> Result<Sounding, WeatherError> {
        Self::from_lapse(
            weather.temperature_c,
            weather.dew_point_c.min(weather.temperature_c),
            STANDARD_PRESSURE_HPA,
            env_lapse_k_per_m,
            11_000.0,
        )
    }

    /// Classic fair-weather cumulus afternoon (`T = 25 °C`, `T_d = 15 °C`):
    /// well-mixed dry boundary layer to the LCL (~1250 m), shallow conditionally
    /// unstable cloud layer, and a subsidence inversion near 2.6 km that keeps
    /// cumulus tops low and flat-based.
    pub fn fair_weather_cumulus() -> Sounding {
        let levels_result = Self::from_sampler(14_000.0, 56, STANDARD_PRESSURE_HPA, |z| {
            let t = if z <= 1_250.0 {
                // Well-mixed convective boundary layer (~9.5 K/km).
                25.0 - 0.0095 * z
            } else if z <= 2_500.0 {
                // Shallow unstable cloud layer (6.8 K/km).
                13.125 - 0.0068 * (z - 1_250.0)
            } else if z <= 3_000.0 {
                // Subsidence inversion cap (+3.5 °C over 500 m).
                4.625 + 0.007 * (z - 2_500.0)
            } else if z <= 11_000.0 {
                // Stable free troposphere (5.8 K/km).
                8.125 - 0.0058 * (z - 3_000.0)
            } else {
                // Isothermal stratosphere.
                -38.275
            };
            let td = if z <= 1_250.0 {
                15.0 - 0.0018 * z
            } else if z <= 2_500.0 {
                12.75 - 0.0068 * (z - 1_250.0) - 1.5
            } else {
                (t - 12.0).max(-95.0)
            };
            (t, td.min(t))
        });
        // Parameters are finite, in-range constants; fallback cannot trigger.
        match levels_result {
            Ok(s) => s,
            Err(_) => Sounding { levels: Vec::new() },
        }
    }

    /// Hot humid summer afternoon (`T = 32 °C`, `T_d = 24 °C`): low cloud base
    /// (~1000 m), deep conditionally unstable troposphere (7.4 K/km to 11.5 km)
    /// giving large CAPE (~2500+ J/kg) and a towering cumulonimbus anvil.
    pub fn hot_humid_thunderhead() -> Sounding {
        let levels_result = Self::from_sampler(15_000.0, 60, STANDARD_PRESSURE_HPA, |z| {
            let t = if z <= 1_000.0 {
                // Well-mixed hot boundary layer (9.6 K/km).
                32.0 - 0.0096 * z
            } else if z <= 11_500.0 {
                // Deep unstable troposphere (7.4 K/km).
                22.4 - 0.0074 * (z - 1_000.0)
            } else {
                // Tropopause and isothermal stratosphere (-55.3 °C).
                -55.3
            };
            let td = if z <= 1_000.0 {
                24.0 - 0.0018 * z
            } else if z <= 11_500.0 {
                (22.2 - 0.0082 * (z - 1_000.0)).max(-95.0)
            } else {
                -70.0
            };
            (t, td.min(t))
        });
        match levels_result {
            Ok(s) => s,
            Err(_) => Sounding { levels: Vec::new() },
        }
    }

    /// All tabulated levels in ascending altitude order.
    pub fn levels(&self) -> &[SoundingLevel] {
        &self.levels
    }

    /// Lowest altitude in the profile, m.
    pub fn base_altitude_m(&self) -> f64 {
        self.levels.first().map_or(0.0, |l| l.altitude_m)
    }

    /// Highest altitude in the profile, m.
    pub fn top_altitude_m(&self) -> f64 {
        self.levels.last().map_or(0.0, |l| l.altitude_m)
    }

    /// Interpolates temperature, dew point (linear in altitude) and pressure
    /// (log-linear in altitude) at `altitude_m` in `O(log N)` time.
    pub fn sample(&self, altitude_m: f64) -> SoundingLevel {
        let n = self.levels.len();
        if n == 0 {
            return SoundingLevel {
                altitude_m: 0.0,
                pressure_hpa: STANDARD_PRESSURE_HPA,
                temperature_c: 15.0,
                dew_point_c: 5.0,
            };
        }
        let z = if altitude_m.is_finite() {
            altitude_m
        } else {
            self.levels[0].altitude_m
        };
        if z <= self.levels[0].altitude_m {
            return self.levels[0];
        }
        if z >= self.levels[n - 1].altitude_m {
            return self.levels[n - 1];
        }
        let mut lo = 0usize;
        let mut hi = n - 1;
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if self.levels[mid].altitude_m <= z {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let a = self.levels[lo];
        let b = self.levels[hi];
        let span = (b.altitude_m - a.altitude_m).max(1e-9);
        let frac = clamp01((z - a.altitude_m) / span);
        let t = a.temperature_c + (b.temperature_c - a.temperature_c) * frac;
        let td = (a.dew_point_c + (b.dew_point_c - a.dew_point_c) * frac).min(t);
        let p = exp(ln(a.pressure_hpa) + (ln(b.pressure_hpa) - ln(a.pressure_hpa)) * frac);
        SoundingLevel {
            altitude_m: z,
            pressure_hpa: p,
            temperature_c: t,
            dew_point_c: td,
        }
    }

    /// Point query at a 3D world position (`pos.y` is altitude in metres).
    pub fn sample_at(&self, pos: Vec3) -> SoundingLevel {
        self.sample(pos.y)
    }

    /// Environmental temperature (°C) at `altitude_m`.
    pub fn temperature_at(&self, altitude_m: f64) -> f64 {
        self.sample(altitude_m).temperature_c
    }

    /// Environmental dew point (°C) at `altitude_m`.
    pub fn dew_point_at(&self, altitude_m: f64) -> f64 {
        self.sample(altitude_m).dew_point_c
    }

    /// Environmental pressure (hPa) at `altitude_m`.
    pub fn pressure_at(&self, altitude_m: f64) -> f64 {
        self.sample(altitude_m).pressure_hpa
    }
}
