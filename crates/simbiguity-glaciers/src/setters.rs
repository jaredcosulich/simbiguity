//! Parameter and field setters on [`crate::Glacier`].

use simbiguity_core::Rng;

use crate::balance::MassBalanceParams;
use crate::error::GlacierError;
use crate::glacier::Glacier;
use crate::params::Boundary;
use crate::sliding::SlidingParams;

impl Glacier {
    /// Replaces the deterministic RNG seed used for stochastic perturbations.
    pub fn set_seed(&mut self, seed: u64) {
        self.rng = Rng::new(seed);
    }

    /// Sets the domain boundary condition.
    pub fn set_boundary(&mut self, boundary: Boundary) {
        self.boundary = boundary;
    }

    /// Returns the active domain boundary condition.
    #[inline]
    pub fn boundary(&self) -> Boundary {
        self.boundary
    }

    /// Sets the baseline equilibrium-line altitude (ELA) in metres.
    pub fn set_ela(&mut self, ela_m: f64) -> Result<(), GlacierError> {
        if !ela_m.is_finite() {
            return Err(GlacierError::InvalidParameter {
                name: "ela_m",
                value: ela_m,
            });
        }
        self.params.balance.ela_m = ela_m;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Sets the linear vertical mass-balance gradient `db/dz` in `yr⁻¹`.
    pub fn set_balance_gradient(&mut self, gradient_per_year: f64) -> Result<(), GlacierError> {
        if !(gradient_per_year.is_finite() && gradient_per_year >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "gradient_per_year",
                value: gradient_per_year,
            });
        }
        self.params.balance.gradient_per_year = gradient_per_year;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Sets climate temperature anomaly (`°C`) and precipitation scale (`>= 0`).
    pub fn set_climate(
        &mut self,
        temp_offset_c: f64,
        precip_scale: f64,
    ) -> Result<(), GlacierError> {
        if !temp_offset_c.is_finite() {
            return Err(GlacierError::InvalidParameter {
                name: "temp_offset_c",
                value: temp_offset_c,
            });
        }
        if !(precip_scale.is_finite() && precip_scale >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "precip_scale",
                value: precip_scale,
            });
        }
        self.params.balance.temp_offset_c = temp_offset_c;
        self.params.balance.precip_scale = precip_scale;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Sets or clears a spatially uniform mass-balance override (`m/yr`).
    pub fn set_uniform_balance(
        &mut self,
        balance_m_per_yr: Option<f64>,
    ) -> Result<(), GlacierError> {
        if let Some(u) = balance_m_per_yr {
            if !u.is_finite() {
                return Err(GlacierError::InvalidParameter {
                    name: "uniform_balance_m_per_yr",
                    value: u,
                });
            }
        }
        self.params.balance.uniform_balance_m_per_yr = balance_m_per_yr;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Sets the ice temperature (`K`) and clears any explicit rate-factor
    /// override so `A(T)` follows Cuffey & Paterson (2010).
    pub fn set_ice_temperature(&mut self, temp_k: f64) -> Result<(), GlacierError> {
        if !(temp_k.is_finite() && temp_k > 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "ice_temp_k",
                value: temp_k,
            });
        }
        self.params.ice_temp_k = temp_k;
        self.params.rate_factor_override = None;
        self.refresh_diagnostics();
        Ok(())
    }

    /// Overrides Glen's flow-law rate factor `A` directly (`Pa⁻³ s⁻¹`).
    pub fn set_rate_factor_a(&mut self, rate_factor_a: f64) -> Result<(), GlacierError> {
        if !(rate_factor_a.is_finite() && rate_factor_a > 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "rate_factor_override",
                value: rate_factor_a,
            });
        }
        self.params.rate_factor_override = Some(rate_factor_a);
        self.refresh_diagnostics();
        Ok(())
    }

    /// Updates Weertman sliding and glacial abrasion parameters.
    pub fn set_sliding(&mut self, sliding: SlidingParams) -> Result<(), GlacierError> {
        sliding.validate()?;
        self.params.sliding = sliding;
        self.refresh_diagnostics();
        Ok(())
    }

    /// Updates full [`MassBalanceParams`].
    pub fn set_mass_balance_params(
        &mut self,
        balance: MassBalanceParams,
    ) -> Result<(), GlacierError> {
        balance.validate()?;
        self.params.balance = balance;
        self.refresh_mass_balance_field();
        Ok(())
    }

    /// Replaces the bedrock elevation grid `bed` (row-major `width * height`,
    /// metres). Use this after carving bedrock externally (e.g. via
    /// `simbiguity-terrain` using [`Glacier::abrasion_rate`]).
    pub fn set_bed(&mut self, bed: &[f64]) -> Result<(), GlacierError> {
        let n = self.state.bed.len();
        if bed.len() != n {
            return Err(GlacierError::SliceLengthMismatch {
                expected: n,
                actual: bed.len(),
            });
        }
        for (index, &b) in bed.iter().enumerate() {
            if !b.is_finite() {
                return Err(GlacierError::InvalidCellValue { index, value: b });
            }
        }
        self.state.bed.copy_from_slice(bed);
        self.refresh_diagnostics();
        Ok(())
    }

    /// Sets the initial ice thickness field `thickness` (row-major
    /// `width * height`, metres, all `>= 0`) and resets cumulative volume
    /// accounting to match the new initial ice volume.
    pub fn set_thickness(&mut self, thickness: &[f64]) -> Result<(), GlacierError> {
        let n = self.state.thickness.len();
        if thickness.len() != n {
            return Err(GlacierError::SliceLengthMismatch {
                expected: n,
                actual: thickness.len(),
            });
        }
        for (index, &h) in thickness.iter().enumerate() {
            if !(h.is_finite() && h >= 0.0) {
                return Err(GlacierError::InvalidCellValue { index, value: h });
            }
        }
        self.state.thickness.copy_from_slice(thickness);
        let vol = self.total_volume();
        self.state.initial_volume_m3 = vol;
        self.state.cumulative_mass_balance_m3 = 0.0;
        self.state.calving_outflow_volume_m3 = 0.0;
        self.refresh_diagnostics();
        Ok(())
    }
}
