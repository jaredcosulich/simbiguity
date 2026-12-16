//! Rising air parcel ascent, cloud base (LCL), cloud top (EL), CAPE and CIN.

use alloc::vec::Vec;

use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;

use super::{
    dry_lapse_rate, espy_lcl, lifting_condensation_level, moist_lapse_rate,
    saturation_mixing_ratio, virtual_temperature_k, Sounding, GRAVITY, KELVIN_OFFSET,
    STANDARD_PRESSURE_HPA,
};
use crate::derived::clamp01;
use crate::error::{in_range, WeatherError};
use crate::Weather;

/// An air parcel at its starting height, pressure, temperature and dew point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parcel {
    /// Starting altitude above ground, m.
    pub altitude_m: f64,
    /// Starting pressure, hPa.
    pub pressure_hpa: f64,
    /// Starting temperature, °C.
    pub temperature_c: f64,
    /// Starting dew point, °C (`<= temperature_c`).
    pub dew_point_c: f64,
}

/// One sampled altitude along a lifted [`Parcel`]'s ascent path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParcelPoint {
    /// Altitude, m.
    pub altitude_m: f64,
    /// Atmospheric pressure, hPa.
    pub pressure_hpa: f64,
    /// Parcel temperature, °C.
    pub parcel_temp_c: f64,
    /// Environmental temperature, °C.
    pub env_temp_c: f64,
    /// Parcel virtual temperature, K.
    pub parcel_virtual_k: f64,
    /// Environmental virtual temperature, K.
    pub env_virtual_k: f64,
    /// Vertical buoyant acceleration `g · (T_v,p − T_v,e) / T_v,e`, m/s².
    pub buoyancy_m_s2: f64,
    /// `true` once the parcel is at or above its LCL (inside cloud).
    pub saturated: bool,
}

/// Thermodynamic outcome of lifting a [`Parcel`] through a [`Sounding`].
#[derive(Debug, Clone, PartialEq)]
pub struct ParcelResult {
    /// Exact lifting condensation level (cloud base altitude), m.
    pub lcl_m: f64,
    /// Espy approximation `z_0 + 125 · (T − T_d)`, m.
    pub espy_lcl_m: f64,
    /// Parcel temperature at the LCL, °C.
    pub lcl_temp_c: f64,
    /// Level of free convection (where the lifted parcel becomes positively
    /// buoyant above or at the LCL), m. `None` in a stable sounding.
    pub lfc_m: Option<f64>,
    /// Equilibrium level (cloud top, where buoyancy returns to zero), m.
    /// `None` when the parcel never achieves positive buoyancy.
    pub equilibrium_level_m: Option<f64>,
    /// Convective Available Potential Energy (positive buoyancy integral from
    /// LFC to equilibrium level), J/kg.
    pub cape_j_per_kg: f64,
    /// Convective Inhibition (magnitude of negative buoyancy barrier below
    /// the LFC), J/kg (`0.0` when there is no LFC).
    pub cin_j_per_kg: f64,
    /// Theoretical undiluted parcel updraft speed `√(2 · CAPE)`, m/s.
    pub max_updraft_m_s: f64,
    /// Sampled vertical profile along the ascent (for skew-T diagrams and
    /// point queries).
    pub profile: Vec<ParcelPoint>,
}

impl ParcelResult {
    /// Cloud vertical thickness `EL − LCL` in metres (`0.0` if no buoyant cloud
    /// forms above the LCL).
    pub fn cloud_depth_m(&self) -> f64 {
        match self.equilibrium_level_m {
            Some(el) if el > self.lcl_m => el - self.lcl_m,
            _ => 0.0,
        }
    }

    /// Cheap `O(log N)` query of buoyant acceleration (m/s²) at `altitude_m`.
    pub fn buoyancy_at(&self, altitude_m: f64) -> f64 {
        self.sample_profile(altitude_m).buoyancy_m_s2
    }

    /// Cheap `O(log N)` query of buoyant acceleration (m/s²) at a 3D world
    /// position (`pos.y` is altitude in metres).
    pub fn buoyancy_at_point(&self, pos: Vec3) -> f64 {
        self.buoyancy_at(pos.y)
    }

    /// Cheap `O(log N)` query of parcel temperature (°C) at `altitude_m`.
    pub fn parcel_temperature_at(&self, altitude_m: f64) -> f64 {
        self.sample_profile(altitude_m).parcel_temp_c
    }

    /// Linearly interpolates the recorded [`ParcelPoint`] profile at `altitude_m`.
    pub fn sample_profile(&self, altitude_m: f64) -> ParcelPoint {
        let n = self.profile.len();
        if n == 0 {
            return ParcelPoint {
                altitude_m: 0.0,
                pressure_hpa: STANDARD_PRESSURE_HPA,
                parcel_temp_c: 15.0,
                env_temp_c: 15.0,
                parcel_virtual_k: 15.0 + KELVIN_OFFSET,
                env_virtual_k: 15.0 + KELVIN_OFFSET,
                buoyancy_m_s2: 0.0,
                saturated: false,
            };
        }
        let z = if altitude_m.is_finite() {
            altitude_m
        } else {
            self.profile[0].altitude_m
        };
        if z <= self.profile[0].altitude_m {
            return self.profile[0];
        }
        if z >= self.profile[n - 1].altitude_m {
            return self.profile[n - 1];
        }
        let mut lo = 0usize;
        let mut hi = n - 1;
        while hi - lo > 1 {
            let mid = lo + (hi - lo) / 2;
            if self.profile[mid].altitude_m <= z {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let a = self.profile[lo];
        let b = self.profile[hi];
        let frac = clamp01((z - a.altitude_m) / (b.altitude_m - a.altitude_m).max(1e-9));
        let lerp = |u: f64, v: f64| u + (v - u) * frac;
        ParcelPoint {
            altitude_m: z,
            pressure_hpa: lerp(a.pressure_hpa, b.pressure_hpa),
            parcel_temp_c: lerp(a.parcel_temp_c, b.parcel_temp_c),
            env_temp_c: lerp(a.env_temp_c, b.env_temp_c),
            parcel_virtual_k: lerp(a.parcel_virtual_k, b.parcel_virtual_k),
            env_virtual_k: lerp(a.env_virtual_k, b.env_virtual_k),
            buoyancy_m_s2: lerp(a.buoyancy_m_s2, b.buoyancy_m_s2),
            saturated: z >= self.lcl_m,
        }
    }
}

/// Evaluates virtual temperature and buoyancy of a lifted parcel at one altitude.
fn evaluate_parcel_point(
    sounding: &Sounding,
    z: f64,
    t_parcel: f64,
    r0: f64,
    saturated: bool,
) -> ParcelPoint {
    let env = sounding.sample(z);
    let r_p = if saturated {
        saturation_mixing_ratio(t_parcel, env.pressure_hpa)
    } else {
        r0
    };
    let r_e = saturation_mixing_ratio(env.dew_point_c, env.pressure_hpa);
    let tv_p = virtual_temperature_k(t_parcel, r_p);
    let tv_e = virtual_temperature_k(env.temperature_c, r_e);
    let b = GRAVITY * (tv_p - tv_e) / tv_e;
    ParcelPoint {
        altitude_m: z,
        pressure_hpa: env.pressure_hpa,
        parcel_temp_c: t_parcel,
        env_temp_c: env.temperature_c,
        parcel_virtual_k: tv_p,
        env_virtual_k: tv_e,
        buoyancy_m_s2: b,
        saturated,
    }
}

/// Tracks LFC, equilibrium level, CAPE and CIN across ascent steps, keeping the
/// deepest/strongest positively buoyant layer above the LCL.
struct BuoyancyTracker {
    lcl_m: f64,
    lfc_m: Option<f64>,
    el_m: Option<f64>,
    cape: f64,
    cin_accum: f64,
    cin_locked: f64,
    in_buoyant_layer: bool,
    best_lfc: Option<f64>,
    best_el: Option<f64>,
    best_cape: f64,
    best_cin: f64,
}

impl BuoyancyTracker {
    fn new(lcl_m: f64) -> Self {
        Self {
            lcl_m,
            lfc_m: None,
            el_m: None,
            cape: 0.0,
            cin_accum: 0.0,
            cin_locked: 0.0,
            in_buoyant_layer: false,
            best_lfc: None,
            best_el: None,
            best_cape: 0.0,
            best_cin: 0.0,
        }
    }

    fn advance_step(&mut self, prev: ParcelPoint, curr: ParcelPoint) {
        let dz = curr.altitude_m - prev.altitude_m;
        let b0 = prev.buoyancy_m_s2;
        let b1 = curr.buoyancy_m_s2;

        if !self.in_buoyant_layer {
            if curr.saturated && b1 > 1e-9 {
                let z_cross = if prev.saturated && b0 < 0.0 {
                    let frac = (-b0) / (b1 - b0);
                    prev.altitude_m + frac * dz
                } else if prev.saturated && b0 > 1e-9 {
                    prev.altitude_m
                } else {
                    curr.altitude_m.max(self.lcl_m)
                };
                if b0 < 0.0 {
                    self.cin_accum += 0.5 * (-b0) * (z_cross - prev.altitude_m).max(0.0);
                }
                self.in_buoyant_layer = true;
                self.lfc_m = Some(z_cross);
                self.cin_locked = self.cin_accum;
                let dz_pos = (curr.altitude_m - z_cross).max(0.0);
                let b_start = if z_cross <= prev.altitude_m + 1e-9 {
                    b0.max(0.0)
                } else {
                    0.0
                };
                self.cape = 0.5 * (b_start + b1) * dz_pos;
                self.el_m = Some(curr.altitude_m);
            } else {
                let neg0 = (-b0).max(0.0);
                let neg1 = (-b1).max(0.0);
                self.cin_accum += 0.5 * (neg0 + neg1) * dz;
            }
        } else if b1 > 0.0 {
            self.cape += 0.5 * (b0.max(0.0) + b1) * dz;
            self.el_m = Some(curr.altitude_m);
        } else {
            let frac = if b0 > 0.0 { b0 / (b0 - b1) } else { 0.0 };
            let z_el = prev.altitude_m + frac * dz;
            self.cape += 0.5 * b0.max(0.0) * (z_el - prev.altitude_m).max(0.0);
            self.el_m = Some(z_el);
            if self.cape > self.best_cape {
                self.best_cape = self.cape;
                self.best_lfc = self.lfc_m;
                self.best_el = self.el_m;
                self.best_cin = self.cin_locked;
            }
            self.in_buoyant_layer = false;
            self.cin_accum += 0.5 * (-b1) * (curr.altitude_m - z_el).max(0.0);
        }
    }

    fn finalize(mut self) -> (Option<f64>, Option<f64>, f64, f64) {
        if self.in_buoyant_layer && self.cape > self.best_cape {
            self.best_cape = self.cape;
            self.best_lfc = self.lfc_m;
            self.best_el = self.el_m;
            self.best_cin = self.cin_locked;
        }
        if self.best_cape <= 1e-9 {
            return (None, None, 0.0, 0.0);
        }
        (self.best_lfc, self.best_el, self.best_cape, self.best_cin)
    }
}

impl Parcel {
    /// Creates a validated parcel at `(altitude_m, pressure_hpa, temperature_c, dew_point_c)`.
    pub fn new(
        altitude_m: f64,
        pressure_hpa: f64,
        temperature_c: f64,
        dew_point_c: f64,
    ) -> Result<Parcel, WeatherError> {
        in_range(
            altitude_m,
            -500.0,
            25_000.0,
            WeatherError::InvalidParameter("altitude_m"),
        )?;
        in_range(
            pressure_hpa,
            50.0,
            1200.0,
            WeatherError::InvalidParameter("pressure_hpa"),
        )?;
        in_range(
            temperature_c,
            -90.0,
            65.0,
            WeatherError::InvalidParameter("temperature_c"),
        )?;
        in_range(
            dew_point_c,
            -100.0,
            temperature_c + 1e-9,
            WeatherError::InvalidParameter("dew_point_c"),
        )?;
        Ok(Parcel {
            altitude_m,
            pressure_hpa,
            temperature_c,
            dew_point_c: dew_point_c.min(temperature_c),
        })
    }

    /// Convenience surface parcel at 0 m and standard sea-level pressure (1013.25 hPa).
    pub fn surface(temperature_c: f64, dew_point_c: f64) -> Result<Parcel, WeatherError> {
        Self::new(0.0, STANDARD_PRESSURE_HPA, temperature_c, dew_point_c)
    }

    /// Surface parcel constructed directly from a [`Weather`] snapshot.
    pub fn from_weather(weather: &Weather) -> Result<Parcel, WeatherError> {
        Self::surface(
            weather.temperature_c,
            weather.dew_point_c.min(weather.temperature_c),
        )
    }

    /// Lifts this parcel adiabatically through `sounding` from its starting
    /// altitude to the top of the sounding, returning its LCL, LFC, equilibrium
    /// level (cloud top), CAPE, CIN and full vertical profile.
    pub fn lift(&self, sounding: &Sounding) -> ParcelResult {
        const STEP_M: f64 = 50.0;
        const SAMPLE_STRIDE_M: f64 = 200.0;

        let z0 = self.altitude_m;
        let top = sounding.top_altitude_m().max(z0);
        let lcl_dz = lifting_condensation_level(self.temperature_c, self.dew_point_c);
        let lcl_m = z0 + lcl_dz;
        let espy_lcl_m = z0 + espy_lcl(self.temperature_c, self.dew_point_c);
        let gamma_d = dry_lapse_rate();
        let lcl_temp_c = self.temperature_c - gamma_d * lcl_dz;
        let r0 = saturation_mixing_ratio(self.dew_point_c, self.pressure_hpa);

        let mut profile = Vec::with_capacity(((top - z0) / SAMPLE_STRIDE_M) as usize + 8);
        let mut z = z0;
        let mut t = self.temperature_c;
        let mut prev = evaluate_parcel_point(sounding, z, t, r0, z >= lcl_m);
        profile.push(prev);

        let mut next_sample_z = z0 + SAMPLE_STRIDE_M;
        let mut tracker = BuoyancyTracker::new(lcl_m);

        while z < top - 1e-6 {
            let mut next_z = (z + STEP_M).min(top);
            let crossing_lcl = z < lcl_m - 1e-6 && next_z > lcl_m;
            if crossing_lcl {
                next_z = lcl_m;
            }
            let dz = next_z - z;
            let saturated_step = z >= lcl_m - 1e-6;

            let next_t = if !saturated_step {
                t - gamma_d * dz
            } else {
                // RK2 midpoint integration along the saturated pseudo-adiabat.
                let p0 = sounding.pressure_at(z);
                let g1 = moist_lapse_rate(t, p0);
                let t_mid = t - 0.5 * g1 * dz;
                let p_mid = sounding.pressure_at(z + 0.5 * dz);
                let g_mid = moist_lapse_rate(t_mid, p_mid);
                t - g_mid * dz
            };

            let curr = evaluate_parcel_point(sounding, next_z, next_t, r0, next_z >= lcl_m - 1e-6);
            tracker.advance_step(prev, curr);

            let record = crossing_lcl || next_z >= next_sample_z - 1e-6 || next_z >= top - 1e-6;
            if record {
                profile.push(curr);
                while next_sample_z <= next_z + 1e-6 {
                    next_sample_z += SAMPLE_STRIDE_M;
                }
            }

            z = next_z;
            t = next_t;
            prev = curr;
        }

        let (lfc_m, equilibrium_level_m, cape_j_per_kg, cin_j_per_kg) = tracker.finalize();
        ParcelResult {
            lcl_m,
            espy_lcl_m,
            lcl_temp_c,
            lfc_m,
            equilibrium_level_m,
            cape_j_per_kg,
            cin_j_per_kg,
            max_updraft_m_s: sqrt(2.0 * cape_j_per_kg),
            profile,
        }
    }
}
