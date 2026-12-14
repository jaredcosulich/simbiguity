//! Species configurations, local ecological reaction laws, and Fisher–KPP wave speed.

use simbiguity_math::float::sqrt;

use crate::error::{check_all_pos, check_non_neg, LifeError};
use crate::garden::GardenParams;
use crate::populations::LotkaVolterraParams;

/// Trophic role of a species on the landscape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeciesRole {
    /// Primary prey species: can occupy and reproduce inside refuge cells.
    Prey,
    /// Predator species: excluded from refuge cells and cannot hunt inside them.
    Predator,
    /// Top predator (third trophic level in [`LocalDynamics::Garden`]).
    TopPredator,
}

/// Movement and initial-density configuration for one species.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeciesConfig {
    /// Trophic role (determines refuge access).
    pub role: SpeciesRole,
    /// Spatial diffusion coefficient `D >= 0` (`length² / time`).
    pub diffusion: f64,
    /// Migration (advection) sensitivity `>= 0` toward higher habitat quality.
    pub advection: f64,
    /// Starting density placed in every traversable cell (`>= 0`).
    pub initial_density: f64,
}

impl SpeciesConfig {
    /// Creates a validated species configuration.
    pub fn new(
        role: SpeciesRole,
        diffusion: f64,
        advection: f64,
        initial_density: f64,
    ) -> Result<Self, LifeError> {
        check_non_neg(diffusion, "diffusion")?;
        check_non_neg(advection, "advection")?;
        check_non_neg(initial_density, "initial_density")?;
        Ok(Self {
            role,
            diffusion,
            advection,
            initial_density,
        })
    }

    /// Convenience constructor for a prey species.
    pub const fn prey(diffusion: f64, advection: f64, initial_density: f64) -> Self {
        Self {
            role: SpeciesRole::Prey,
            diffusion,
            advection,
            initial_density,
        }
    }

    /// Convenience constructor for a predator species.
    pub const fn predator(diffusion: f64, advection: f64, initial_density: f64) -> Self {
        Self {
            role: SpeciesRole::Predator,
            diffusion,
            advection,
            initial_density,
        }
    }

    pub(crate) fn validate(self) -> Result<Self, LifeError> {
        Self::new(
            self.role,
            self.diffusion,
            self.advection,
            self.initial_density,
        )
    }
}

/// Parameters for the two-species Rosenzweig–MacArthur predator–prey model with
/// logistic prey growth (scaled by local cell carrying capacity `K_i`) and a
/// Holling Type II saturating functional response:
///
/// - `du/dt = r·u·(1 − u / K_i) − a·u·v / (b + u)`
/// - `dv/dt = e·a·u·v / (b + u) − m·v`
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RosenzweigMacArthurParams {
    /// Intrinsic prey growth rate `r > 0`.
    pub prey_growth: f64,
    /// Maximum per-predator attack rate `a > 0`.
    pub predation_rate: f64,
    /// Holling Type II half-saturation prey density `b > 0`.
    pub half_saturation: f64,
    /// Predator biomass conversion efficiency `e > 0`.
    pub conversion: f64,
    /// Predator per-capita mortality rate `m > 0`.
    pub predator_mortality: f64,
}

impl RosenzweigMacArthurParams {
    /// Oscillatory parameter set past the Hopf bifurcation (`u* < (K − b)/2`)
    /// that generates self-sustaining 2D spiral waves and spatial patches on
    /// `K = 1.0` habitat.
    pub const fn spirals() -> Self {
        Self {
            prey_growth: 1.0,
            predation_rate: 1.0,
            half_saturation: 0.28,
            conversion: 0.6,
            predator_mortality: 0.24,
        }
    }

    /// Validates that every parameter is finite and strictly positive.
    pub fn validate(self) -> Result<Self, LifeError> {
        check_all_pos(&[
            (self.prey_growth, "prey_growth"),
            (self.predation_rate, "predation_rate"),
            (self.half_saturation, "half_saturation"),
            (self.conversion, "conversion"),
            (self.predator_mortality, "predator_mortality"),
        ])?;
        Ok(self)
    }

    /// Interior coexistence equilibrium `(u*, v*)` for carrying capacity `k`.
    pub fn equilibrium(self, k: f64) -> Option<(f64, f64)> {
        let denom = self.conversion * self.predation_rate - self.predator_mortality;
        if denom <= 0.0 || k <= 0.0 {
            return None;
        }
        let u_star = (self.predator_mortality * self.half_saturation) / denom;
        if u_star >= k {
            return None;
        }
        let v_star = (self.prey_growth / self.predation_rate)
            * (1.0 - u_star / k)
            * (self.half_saturation + u_star);
        Some((u_star, v_star))
    }
}

/// Local per-cell ecological reaction law combined with spatial transport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LocalDynamics {
    /// Zero local reaction: pure diffusion and habitat-gradient advection.
    DiffusionOnly,
    /// Single-species Fisher–KPP logistic growth `du/dt = r·u·(1 − u / K_i)`.
    Logistic {
        /// Intrinsic per-capita growth rate `r > 0`.
        growth_rate: f64,
    },
    /// Classic two-species Lotka–Volterra dynamics (exact match to
    /// [`crate::LotkaVolterra`] when diffusion and advection are zero).
    LotkaVolterra(LotkaVolterraParams),
    /// Two-species Rosenzweig–MacArthur dynamics with local carrying capacity
    /// and Holling Type II predation (spiral waves, patches, and refuge rescue).
    RosenzweigMacArthur(RosenzweigMacArthurParams),
    /// Three-species Conservatory garden food chain reusing [`GardenParams`].
    Garden(GardenParams),
}

impl LocalDynamics {
    pub(crate) fn validate(self, species_count: usize) -> Result<Self, LifeError> {
        match self {
            LocalDynamics::DiffusionOnly => {
                if species_count == 0 {
                    return Err(LifeError::InvalidParameter("species"));
                }
                Ok(self)
            }
            LocalDynamics::Logistic { growth_rate } => {
                if species_count < 1 {
                    return Err(LifeError::InvalidParameter("species"));
                }
                if !growth_rate.is_finite() || growth_rate <= 0.0 {
                    return Err(LifeError::InvalidParameter("growth_rate"));
                }
                Ok(self)
            }
            LocalDynamics::LotkaVolterra(p) => {
                if species_count != 2 {
                    return Err(LifeError::InvalidParameter("species"));
                }
                Ok(LocalDynamics::LotkaVolterra(p.validate()?))
            }
            LocalDynamics::RosenzweigMacArthur(p) => {
                if species_count != 2 {
                    return Err(LifeError::InvalidParameter("species"));
                }
                Ok(LocalDynamics::RosenzweigMacArthur(p.validate()?))
            }
            LocalDynamics::Garden(p) => {
                if species_count != 3 {
                    return Err(LifeError::InvalidParameter("species"));
                }
                Ok(LocalDynamics::Garden(p.validate()?))
            }
        }
    }
}

/// Theoretical Fisher–KPP minimal travelling-wave speed `c = 2√(r·D)`.
pub fn fisher_wave_speed(growth_rate: f64, diffusion: f64) -> f64 {
    if !growth_rate.is_finite() || !diffusion.is_finite() || growth_rate <= 0.0 || diffusion <= 0.0
    {
        return 0.0;
    }
    2.0 * sqrt(growth_rate * diffusion)
}
