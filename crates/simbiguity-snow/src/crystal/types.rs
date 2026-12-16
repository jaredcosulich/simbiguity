//! Core public types, constants, and parameter structs for hexagonal
//! snow-crystal growth.

use super::nakaya::nakaya_conditions;
use crate::error::{check_range, SnowError};

/// Default hexagonal grid radius (`1 + 3·R·(R+1) = 7,057` cells at `R = 48`).
pub const DEFAULT_CRYSTAL_RADIUS: i32 = 48;

/// Minimum supported hexagonal grid radius.
pub const MIN_CRYSTAL_RADIUS: i32 = 4;

/// Maximum supported hexagonal grid radius.
pub const MAX_CRYSTAL_RADIUS: i32 = 128;

/// Default simulation time per discrete crystal growth step, seconds.
pub const DEFAULT_STEP_DT_S: f64 = 1.0;

/// Primary morphological class of a snow crystal on the Nakaya–Libbrecht diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CrystalHabit {
    /// Flat hexagonal plate or sectored plate (typical near −2 °C, or in dry
    /// air near −15 °C).
    Plate,
    /// Solid or hollow hexagonal prism elongated along the c-axis (typical
    /// near −5 °C in dry air, or below −22 °C).
    Column,
    /// Slender hexagonal needle strongly elongated along the c-axis (typical
    /// near −5 °C in humid air).
    Needle,
    /// Six-armed branched stellar dendrite (typical near −15 °C in humid air,
    /// or low-`β` Reiter growth).
    Dendrite,
}

impl CrystalHabit {
    /// Lower-case identifier for UI readouts and serialization.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Plate => "plate",
            Self::Column => "column",
            Self::Needle => "needle",
            Self::Dendrite => "dendrite",
        }
    }
}

/// Cellular automaton physics driving hexagonal snow-crystal growth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CrystalModel {
    /// Reiter (2005) fast receptive/diffusive hexagonal cellular automaton.
    Reiter,
    /// Gravner–Griffeath (2009) diffusion-limited mesoscopic crystal model.
    GravnerGriffeath,
}

impl CrystalModel {
    /// Lower-case identifier for UI readouts.
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reiter => "reiter",
            Self::GravnerGriffeath => "gravner-griffeath",
        }
    }
}

/// Parameters for the Gravner–Griffeath (2009) diffusion-limited crystal model.
///
/// Each boundary site converts a fraction `kappa` of incoming vapor directly to
/// crystal mass and accumulates the remainder in a quasi-liquid boundary pool
/// `b`. Sites attach to the crystal once `b` reaches `beta` (1–2 crystal
/// neighbors), `alpha` with low local vapor `< theta` (3 neighbors), or
/// unconditionally at 4+ neighbors; fractions `mu` of boundary mass and `gamma`
/// of crystal mass melt back into diffusive vapor each step.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GravnerGriffeathParams {
    /// Ambient vapor density reservoir (`0.05..=1.2`).
    pub rho: f64,
    /// Attachment threshold for 1- or 2-neighbor boundary sites (`0.5..=4.0`).
    pub beta: f64,
    /// Attachment threshold for 3-neighbor sites when local vapor `< theta`.
    pub alpha: f64,
    /// Local vapor threshold assisting 3-neighbor concavity attachment.
    pub theta: f64,
    /// Fraction of boundary vapor freezing directly to crystal mass (`0..=0.5`).
    pub kappa: f64,
    /// Fraction of quasi-liquid boundary mass melting back to vapor (`0..=0.5`).
    pub mu: f64,
    /// Fraction of boundary crystal mass melting back to vapor (`0..=0.1`).
    pub gamma: f64,
    /// Optional vapor perturbation amplitude (`0.0` keeps exact 60° symmetry).
    pub sigma: f64,
}

impl GravnerGriffeathParams {
    /// Classic branched stellar dendrite preset (low vapor `ρ`, high facet
    /// attachment barrier `β`).
    pub const fn dendrite() -> Self {
        Self {
            rho: 0.40,
            beta: 1.15,
            alpha: 0.05,
            theta: 0.02,
            kappa: 0.005,
            mu: 0.02,
            gamma: 0.0001,
            sigma: 0.0,
        }
    }

    /// Compact hexagonal plate preset (high vapor `ρ`, low attachment barrier).
    pub const fn plate() -> Self {
        Self {
            rho: 0.80,
            beta: 1.05,
            alpha: 0.14,
            theta: 0.08,
            kappa: 0.02,
            mu: 0.02,
            gamma: 0.0001,
            sigma: 0.0,
        }
    }

    /// Maps atmospheric `(temp_c, supersaturation)` on the Nakaya–Libbrecht
    /// diagram to Gravner–Griffeath mesoscopic parameters.
    pub fn from_conditions(temp_c: f64, supersaturation: f64) -> Self {
        nakaya_conditions(temp_c, supersaturation).gravner_griffeath
    }

    /// Validates all parameter ranges, returning [`SnowError::InvalidParameter`]
    /// on any out-of-range or non-finite value.
    pub fn validate(&self) -> Result<(), SnowError> {
        check_range(self.rho, 0.05, 1.2, "rho")?;
        check_range(self.beta, 0.5, 4.0, "beta")?;
        check_range(self.alpha, 0.0, 2.0, "alpha")?;
        check_range(self.theta, 0.0, 2.0, "theta")?;
        check_range(self.kappa, 0.0, 0.5, "kappa")?;
        check_range(self.mu, 0.0, 0.5, "mu")?;
        check_range(self.gamma, 0.0, 0.1, "gamma")?;
        check_range(self.sigma, 0.0, 0.25, "sigma")?;
        Ok(())
    }
}

impl Default for GravnerGriffeathParams {
    fn default() -> Self {
        Self::dendrite()
    }
}

/// Inputs accepted by [`super::Crystal`] through the [`simbiguity_core::Simulation`] trait.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CrystalInput {
    /// Moves the falling crystal into a cloud layer with temperature `temp_c`
    /// (°C) and fractional supersaturation `supersaturation`.
    Conditions {
        /// Ambient cloud temperature, °C.
        temp_c: f64,
        /// Fractional supersaturation over ice (`0.01..=1.0`).
        supersaturation: f64,
    },
    /// Sets explicit Reiter (2005) parameters directly.
    ReiterParams {
        /// Diffusion coefficient `α`.
        alpha: f64,
        /// Ambient vapor level `β`.
        beta: f64,
        /// Constant background addition `γ`.
        gamma: f64,
    },
    /// Sets explicit Gravner–Griffeath (2009) parameters directly.
    GravnerGriffeathParams(GravnerGriffeathParams),
    /// Resets the crystal back to its single central seed cell.
    Reset,
}

/// Summary state exposed by [`simbiguity_core::Simulation::state`] for a growing [`super::Crystal`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrystalState {
    /// Active cellular automaton physics model.
    pub model: CrystalModel,
    /// Number of discrete growth steps executed.
    pub step_count: u64,
    /// Elapsed simulated time, seconds.
    pub elapsed_s: f64,
    /// Number of frozen hexagonal lattice cells.
    pub frozen_cells: usize,
    /// Maximum hex ring distance reached by the frozen crystal (`0..=radius`).
    pub max_radius: i32,
    /// Ratio of frozen cells to a solid hexagon of radius `max_radius` (`0..=1`).
    pub fill_ratio: f64,
    /// Ratio of prismatic c-axis height to basal a-axis radius.
    pub c_to_a_ratio: f64,
    /// Classified crystal morphology habit.
    pub habit: CrystalHabit,
    /// Current ambient temperature, °C.
    pub temp_c: f64,
    /// Current fractional supersaturation over ice.
    pub supersaturation: f64,
}
