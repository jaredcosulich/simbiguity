//! Boundary conditions and physical configuration parameters for [`crate::Glacier`].

use crate::balance::MassBalanceParams;
use crate::error::GlacierError;
use crate::sia::{rate_factor_a, MELTING_TEMP_K, TEMPERATE_A};
use crate::sliding::SlidingParams;

/// Default deterministic RNG seed for [`crate::Glacier`].
pub const DEFAULT_SEED: u64 = 0x474C_4143_4945_5253;

/// Boundary condition applied along the edges of the glacier domain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Boundary {
    /// Zero ice flux across all four domain edges (strictly mass-conserving).
    Closed,
    /// Zero-thickness calving margin along all four outer domain edges; ice
    /// reaching the perimeter calves off and is tracked in
    /// [`crate::GlacierState::calving_outflow_volume_m3`].
    Open,
    /// Open calving margins on the `x = 0` and `x = width - 1` edges, and
    /// zero-flux symmetry along `z = 0` and `z = height - 1` (ideal for 1D
    /// channel, slab, and Vialov ice-cap tests).
    OpenEnds,
}

/// Complete physical parameters governing a [`crate::Glacier`] simulation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlacierParams {
    /// Ice temperature used to evaluate Glen's rate factor `A(T)`, Kelvin
    /// (default `273.15 K` temperate ice).
    pub ice_temp_k: f64,
    /// Optional explicit override for Glen's rate factor `A` (`Pa⁻³ s⁻¹`).
    /// When `None`, `A` is evaluated via [`rate_factor_a`]`(ice_temp_k)`.
    pub rate_factor_override: Option<f64>,
    /// Surface mass-balance and climate forcing parameters.
    pub balance: MassBalanceParams,
    /// Weertman basal sliding and glacial abrasion parameters.
    pub sliding: SlidingParams,
    /// Minimum ice thickness (`m`) required for a cell to count as part of the
    /// glacier when locating [`crate::Glacier::terminus`] (default `1.0 m`).
    pub terminus_min_thickness: f64,
}

impl Default for GlacierParams {
    fn default() -> Self {
        Self {
            ice_temp_k: MELTING_TEMP_K,
            rate_factor_override: None,
            balance: MassBalanceParams::default(),
            sliding: SlidingParams::default(),
            terminus_min_thickness: 1.0,
        }
    }
}

impl GlacierParams {
    /// Tempered isothermal pure-SIA configuration (Glen `n = 3`,
    /// `A = 2.4e-24 Pa⁻³ s⁻¹`, zero basal sliding) suited for analytical
    /// inclined-slab and Vialov ice-cap verification.
    pub fn pure_sia() -> Self {
        Self {
            ice_temp_k: MELTING_TEMP_K,
            rate_factor_override: Some(TEMPERATE_A),
            balance: MassBalanceParams::default(),
            sliding: SlidingParams::none(),
            terminus_min_thickness: 1.0,
        }
    }

    /// Effective Glen flow-law rate factor `A` in `Pa⁻³ s⁻¹`.
    #[inline]
    pub fn effective_rate_factor_a(&self) -> f64 {
        self.rate_factor_override
            .unwrap_or_else(|| rate_factor_a(self.ice_temp_k))
    }

    /// Validates all parameters and nested sub-parameter structs.
    pub fn validate(&self) -> Result<(), GlacierError> {
        if !(self.ice_temp_k.is_finite() && self.ice_temp_k > 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "ice_temp_k",
                value: self.ice_temp_k,
            });
        }
        if let Some(a) = self.rate_factor_override {
            if !(a.is_finite() && a > 0.0) {
                return Err(GlacierError::InvalidParameter {
                    name: "rate_factor_override",
                    value: a,
                });
            }
        }
        if !(self.terminus_min_thickness.is_finite() && self.terminus_min_thickness >= 0.0) {
            return Err(GlacierError::InvalidParameter {
                name: "terminus_min_thickness",
                value: self.terminus_min_thickness,
            });
        }
        self.balance.validate()?;
        self.sliding.validate()?;
        Ok(())
    }
}
