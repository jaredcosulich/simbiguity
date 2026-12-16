//! Emanuel potential intensity, Atkinson–Holliday pressure–wind relation,
//! Kaplan–DeMaria landfall decay, and Saffir–Simpson scale classification.
//!
//! References:
//! - K. A. Emanuel (1986, 1988, 1995), *The Maximum Intensity of Hurricanes*,
//!   Journal of the Atmospheric Sciences.
//! - G. D. Atkinson & C. R. Holliday (1977), *Tropical Cyclone Minimum Sea
//!   Level Pressure / Maximum Sustained Wind Relationship for the Western North
//!   Pacific*, Monthly Weather Review 105, 421–427.
//! - J. Kaplan & M. DeMaria (1995), *A Simple Empirical Model for Predicting
//!   the Decay of Tropical Cyclone Winds after Landfall*, Journal of Applied
//!   Meteorology 34, 2499–2512.

use simbiguity_math::float;

use crate::error::HurricaneError;

/// Exact conversion factor from international knots (`kt`) to `m/s`.
pub const KNOTS_TO_M_S: f64 = 1852.0 / 3600.0;

/// Exact conversion factor from `m/s` to international knots (`kt`).
pub const M_S_TO_KNOTS: f64 = 3600.0 / 1852.0;

/// Kaplan & DeMaria (1995) background inland wind speed `V_b` (`kt`).
pub const KAPLAN_DEMARIA_VB_KT: f64 = 26.7;

/// Kaplan & DeMaria (1995) initial landfall reduction factor `R`.
pub const KAPLAN_DEMARIA_R: f64 = 0.9;

/// Kaplan & DeMaria (1995) exponential decay rate `α` (`h⁻¹`).
pub const KAPLAN_DEMARIA_ALPHA_PER_H: f64 = 0.095;

/// Default over-ocean intensification e-folding timescale `τ`, in hours.
pub const DEFAULT_INTENSIFICATION_TAU_H: f64 = 24.0;

/// Saffir–Simpson Hurricane Wind Scale category (plus tropical depression and
/// tropical storm bands below Category 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SaffirSimpson {
    /// `< 34 kt` (`< 17.5 m/s`).
    TropicalDepression,
    /// `34..64 kt` (`17.5..32.9 m/s`).
    TropicalStorm,
    /// `64..83 kt` (`32.9..42.7 m/s`).
    Category1,
    /// `83..96 kt` (`42.7..49.4 m/s`).
    Category2,
    /// `96..113 kt` (`49.4..58.1 m/s`).
    Category3,
    /// `113..137 kt` (`58.1..70.5 m/s`).
    Category4,
    /// `>= 137 kt` (`>= 70.5 m/s`).
    Category5,
}

impl SaffirSimpson {
    /// Classifies a 1-minute sustained wind speed in knots.
    pub fn from_wind_kt(wind_kt: f64) -> Self {
        if !wind_kt.is_finite() || wind_kt < 34.0 {
            Self::TropicalDepression
        } else if wind_kt < 64.0 {
            Self::TropicalStorm
        } else if wind_kt < 83.0 {
            Self::Category1
        } else if wind_kt < 96.0 {
            Self::Category2
        } else if wind_kt < 113.0 {
            Self::Category3
        } else if wind_kt < 137.0 {
            Self::Category4
        } else {
            Self::Category5
        }
    }

    /// Classifies a 1-minute sustained wind speed in `m/s`.
    pub fn from_wind_m_s(wind_m_s: f64) -> Self {
        Self::from_wind_kt(wind_m_s * M_S_TO_KNOTS)
    }

    /// Numeric hurricane category (`1..=5`), or `0` for a tropical depression
    /// or tropical storm.
    pub const fn number(self) -> u8 {
        match self {
            Self::TropicalDepression | Self::TropicalStorm => 0,
            Self::Category1 => 1,
            Self::Category2 => 2,
            Self::Category3 => 3,
            Self::Category4 => 4,
            Self::Category5 => 5,
        }
    }

    /// Human-readable scale label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::TropicalDepression => "Tropical Depression",
            Self::TropicalStorm => "Tropical Storm",
            Self::Category1 => "Category 1",
            Self::Category2 => "Category 2",
            Self::Category3 => "Category 3",
            Self::Category4 => "Category 4",
            Self::Category5 => "Category 5",
        }
    }
}

/// Emanuel's thermodynamic potential intensity (`m/s`):
///
/// ```text
/// V_PI = √((C_k / C_d) · ((T_s − T_o) / T_o) · Δk)
/// ```
///
/// Takes the surface exchange ratio `ck_over_cd`, sea-surface temperature
/// `sst_k` (`K`), tropopause outflow temperature `outflow_k` (`K`), and
/// air–sea enthalpy disequilibrium `enthalpy_disequilibrium_j_kg` (`J/kg`,
/// computed by the caller from `simbiguity-weather`).
///
/// Returns `Ok(0.0)` when `sst_k <= outflow_k` or `enthalpy_disequilibrium_j_kg <= 0.0`.
pub fn potential_intensity(
    ck_over_cd: f64,
    sst_k: f64,
    outflow_k: f64,
    enthalpy_disequilibrium_j_kg: f64,
) -> Result<f64, HurricaneError> {
    if !ck_over_cd.is_finite() || ck_over_cd < 0.0 {
        return Err(HurricaneError::InvalidParameter {
            name: "ck_over_cd",
            value: ck_over_cd,
        });
    }
    if !sst_k.is_finite() || sst_k <= 0.0 {
        return Err(HurricaneError::InvalidParameter {
            name: "sst_k",
            value: sst_k,
        });
    }
    if !outflow_k.is_finite() || outflow_k <= 0.0 {
        return Err(HurricaneError::InvalidParameter {
            name: "outflow_k",
            value: outflow_k,
        });
    }
    if !enthalpy_disequilibrium_j_kg.is_finite() {
        return Err(HurricaneError::InvalidParameter {
            name: "enthalpy_disequilibrium_j_kg",
            value: enthalpy_disequilibrium_j_kg,
        });
    }
    if sst_k <= outflow_k || enthalpy_disequilibrium_j_kg <= 0.0 || ck_over_cd == 0.0 {
        return Ok(0.0);
    }
    let carnot = (sst_k - outflow_k) / outflow_k;
    Ok(float::sqrt(
        ck_over_cd * carnot * enthalpy_disequilibrium_j_kg,
    ))
}

/// Atkinson & Holliday (1977) empirical pressure–wind relation:
///
/// ```text
/// V_max (kt) = 6.7 · (1010 − p_c)^0.644
/// ```
///
/// Returns `0.0` when `central_pressure_hpa >= 1010.0` or is non-finite.
pub fn atkinson_holliday_vmax_kt(central_pressure_hpa: f64) -> f64 {
    if !central_pressure_hpa.is_finite() || central_pressure_hpa >= 1010.0 {
        return 0.0;
    }
    6.7 * float::powf(1010.0 - central_pressure_hpa, 0.644)
}

/// Inverse Atkinson & Holliday (1977) relation returning central pressure `p_c`
/// (`hPa`) from maximum sustained wind `vmax_kt` (`kt`).
pub fn atkinson_holliday_central_pressure_hpa(vmax_kt: f64) -> f64 {
    if !vmax_kt.is_finite() || vmax_kt <= 0.0 {
        return 1010.0;
    }
    let dp = float::powf(vmax_kt / 6.7, 1.0 / 0.644);
    (1010.0 - dp).max(850.0)
}

/// Kaplan & DeMaria (1995) inland wind decay model:
///
/// ```text
/// V(t) = V_b + (R · V₀ − V_b) · exp(−α t)
/// ```
///
/// with `V_b = 26.7 kt`, `R = 0.9`, and `α = 0.095 h⁻¹`.
///
/// `v0_kt` is the landfall maximum wind in knots and `hours` is time inland in
/// hours. For weak storms already at or below `V_b / R`, decays monotonically
/// toward `0` rather than strengthening over land.
pub fn kaplan_demaria_decay(v0_kt: f64, hours: f64) -> f64 {
    if !v0_kt.is_finite() || v0_kt <= 0.0 {
        return 0.0;
    }
    if !hours.is_finite() || hours <= 0.0 {
        return v0_kt;
    }
    let decay = float::exp(-KAPLAN_DEMARIA_ALPHA_PER_H * hours);
    let r_v0 = KAPLAN_DEMARIA_R * v0_kt;
    if r_v0 <= KAPLAN_DEMARIA_VB_KT {
        return (r_v0 * decay).max(0.0);
    }
    (KAPLAN_DEMARIA_VB_KT + (r_v0 - KAPLAN_DEMARIA_VB_KT) * decay).max(0.0)
}
