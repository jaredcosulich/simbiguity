//! Surface mass balance as a function of ice-surface elevation and climate
//! forcing (equilibrium-line altitude, linear balance gradient, temperature
//! anomaly via atmospheric lapse rate, and precipitation scaling).

use simbiguity_math::float::clamp_f64;
use simbiguity_math::F64x2;

use crate::error::GlacierError;
use crate::sia::SECONDS_PER_YEAR;

/// Default equilibrium-line altitude (ELA) for an alpine valley glacier, `m`.
pub const DEFAULT_ELA_M: f64 = 2800.0;

/// Default linear mass-balance vertical gradient `db/dz`, `yr⁻¹`
/// (`0.006 yr⁻¹` = `0.6 m/yr` per `100 m` elevation; Cuffey & Paterson 2010).
pub const DEFAULT_BALANCE_GRADIENT_PER_YR: f64 = 0.006;

/// Default atmospheric temperature lapse rate `γ`, `°C/m` (`6.5 °C/km`).
pub const DEFAULT_LAPSE_RATE_C_PER_M: f64 = 0.0065;

/// Linear elevation mass-balance configuration around the equilibrium-line
/// altitude (ELA), with optional climate temperature and precipitation forcing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassBalanceParams {
    /// Baseline equilibrium-line altitude (ELA) at zero temperature anomaly, `m`.
    pub ela_m: f64,
    /// Linear vertical balance gradient `db/dz` in `yr⁻¹` (`m/yr` per `m`).
    pub gradient_per_year: f64,
    /// Upper cap on accumulation rate at high elevations, `m/yr`.
    pub max_accumulation_m_per_yr: f64,
    /// Lower cap on ablation rate at low elevations, `m/yr` (negative).
    pub min_ablation_m_per_yr: f64,
    /// Climate temperature anomaly `ΔT`, `°C` (positive warms and raises ELA).
    pub temp_offset_c: f64,
    /// Atmospheric lapse rate `γ`, `°C/m` (positive; default `0.0065`).
    pub lapse_rate_c_per_m: f64,
    /// Multiplicative precipitation factor applied to positive accumulation
    /// (`>= 0`, default `1.0`).
    pub precip_scale: f64,
    /// Optional spatially uniform mass-balance override (`m/yr`). When `Some`,
    /// replaces the linear ELA curve (useful for idealized Vialov ice caps).
    pub uniform_balance_m_per_yr: Option<f64>,
}

impl Default for MassBalanceParams {
    fn default() -> Self {
        Self {
            ela_m: DEFAULT_ELA_M,
            gradient_per_year: DEFAULT_BALANCE_GRADIENT_PER_YR,
            max_accumulation_m_per_yr: 3.5,
            min_ablation_m_per_yr: -15.0,
            temp_offset_c: 0.0,
            lapse_rate_c_per_m: DEFAULT_LAPSE_RATE_C_PER_M,
            precip_scale: 1.0,
            uniform_balance_m_per_yr: None,
        }
    }
}

impl MassBalanceParams {
    /// Validates all fields for finiteness and physical bounds.
    pub fn validate(&self) -> Result<(), GlacierError> {
        if !self.ela_m.is_finite() {
            return Err(GlacierError::InvalidParameter {
                name: "ela_m",
                value: self.ela_m,
            });
        }
        if !(self.gradient_per_year.is_finite() && self.gradient_per_year >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "gradient_per_year",
                value: self.gradient_per_year,
            });
        }
        if !(self.max_accumulation_m_per_yr.is_finite()
            || self.max_accumulation_m_per_yr == f64::INFINITY)
            || self.max_accumulation_m_per_yr < 0.0
        {
            return Err(GlacierError::InvalidParameter {
                name: "max_accumulation_m_per_yr",
                value: self.max_accumulation_m_per_yr,
            });
        }
        if !(self.min_ablation_m_per_yr.is_finite()
            || self.min_ablation_m_per_yr == f64::NEG_INFINITY)
            || self.min_ablation_m_per_yr > 0.0
        {
            return Err(GlacierError::InvalidParameter {
                name: "min_ablation_m_per_yr",
                value: self.min_ablation_m_per_yr,
            });
        }
        if !self.temp_offset_c.is_finite() {
            return Err(GlacierError::InvalidParameter {
                name: "temp_offset_c",
                value: self.temp_offset_c,
            });
        }
        if !(self.lapse_rate_c_per_m.is_finite() && self.lapse_rate_c_per_m > 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "lapse_rate_c_per_m",
                value: self.lapse_rate_c_per_m,
            });
        }
        if !(self.precip_scale.is_finite() && self.precip_scale >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "precip_scale",
                value: self.precip_scale,
            });
        }
        if let Some(u) = self.uniform_balance_m_per_yr {
            if !u.is_finite() {
                return Err(GlacierError::InvalidParameter {
                    name: "uniform_balance_m_per_yr",
                    value: u,
                });
            }
        }
        Ok(())
    }

    /// Effective equilibrium-line altitude after applying the climate
    /// temperature anomaly: `ELA_eff = ela_m + temp_offset_c / lapse_rate_c_per_m`.
    #[inline]
    pub fn effective_ela(&self) -> f64 {
        self.ela_m + self.temp_offset_c / self.lapse_rate_c_per_m
    }

    /// Climatic surface mass-balance rate `b(z)` in `m/yr` at ice surface
    /// elevation `surface_z` (metres).
    #[inline]
    pub fn balance_rate_m_per_yr(&self, surface_z: f64) -> f64 {
        if let Some(u) = self.uniform_balance_m_per_yr {
            return u;
        }
        let raw = self.gradient_per_year * (surface_z - self.effective_ela());
        let scaled = if raw > 0.0 {
            raw * self.precip_scale
        } else {
            raw
        };
        clamp_f64(
            scaled,
            self.min_ablation_m_per_yr,
            self.max_accumulation_m_per_yr,
        )
    }

    /// Climatic surface mass-balance rate `b(z)` in `m/s` at ice surface
    /// elevation `surface_z` (metres).
    #[inline]
    pub fn balance_rate_m_per_s(&self, surface_z: f64) -> f64 {
        self.balance_rate_m_per_yr(surface_z) / SECONDS_PER_YEAR
    }

    /// Two-lane SIMD [`Self::balance_rate_m_per_s`], bit-identical per lane.
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    pub(crate) fn balance_rate_m_per_s_x2(&self, surface_z: F64x2) -> F64x2 {
        let inv_yr = F64x2::splat(SECONDS_PER_YEAR);
        if let Some(u) = self.uniform_balance_m_per_yr {
            return F64x2::splat(u / SECONDS_PER_YEAR);
        }
        let raw =
            F64x2::splat(self.gradient_per_year) * (surface_z - F64x2::splat(self.effective_ela()));
        let zero = F64x2::splat(0.0);
        let scaled = F64x2::select(raw.gt(zero), raw * F64x2::splat(self.precip_scale), raw);
        let clamped = scaled.clamp(
            F64x2::splat(self.min_ablation_m_per_yr),
            F64x2::splat(self.max_accumulation_m_per_yr),
        );
        clamped / inv_yr
    }
}
