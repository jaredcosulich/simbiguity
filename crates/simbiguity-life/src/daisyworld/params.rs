//! Physical constants, parameter types, state types, and pure radiative/growth
//! formulas for Watson & Lovelock's Daisyworld (1983).

use alloc::vec::Vec;

use simbiguity_math::float::sqrt;

use crate::error::LifeError;

/// Stefan–Boltzmann constant `σ` in `W/(m²·K⁴)` (CODATA 2018 exact value,
/// matching `simbiguity-thermal`).
pub const STEFAN_BOLTZMANN: f64 = 5.670_374_419e-8;

/// Zero degrees Celsius in kelvin (`273.15 K`, matching `simbiguity-thermal`).
pub const ZERO_CELSIUS: f64 = 273.15;

/// Classic Watson & Lovelock (1983) solar flux constant `S` (`W/m²`).
pub const CLASSIC_SOLAR_FLUX: f64 = 917.0;

/// Classic bare-ground albedo `A_g = 0.5`.
pub const CLASSIC_GROUND_ALBEDO: f64 = 0.5;

/// Classic black-daisy albedo `A_b = 0.25`.
pub const CLASSIC_BLACK_ALBEDO: f64 = 0.25;

/// Classic white-daisy albedo `A_w = 0.75`.
pub const CLASSIC_WHITE_ALBEDO: f64 = 0.75;

/// Classic optimum daisy growth temperature (`22.5 °C`).
pub const CLASSIC_OPTIMUM_TEMP_C: f64 = 22.5;

/// Classic growth-tolerance half-width (`17.5 °C`, so growth vanishes at
/// `5.0 °C` and `40.0 °C`, matching `1 / 17.5² ≈ 0.003265`).
pub const CLASSIC_TOLERANCE_HALF_WIDTH_C: f64 = 17.5;

/// Classic daisy per-capita death rate `γ = 0.3`.
pub const CLASSIC_DEATH_RATE: f64 = 0.3;

/// Classic Watson & Lovelock (1983) radiative heat-transfer constant
/// `q' = 2.06 × 10⁹ K⁴` (linearized slope `q ≈ 20 K` near `22.5 °C`).
pub const CLASSIC_INSULATION: f64 = 2.06e9;

pub(crate) fn planet_temp_fourth(
    p: &DaisyworldParams,
    luminosity: f64,
    planetary_albedo: f64,
) -> f64 {
    let absorbed = p.solar_flux * luminosity * (1.0 - planetary_albedo);
    if !absorbed.is_finite() || absorbed <= 0.0 {
        return 0.0;
    }
    absorbed / STEFAN_BOLTZMANN
}

pub(crate) fn local_temp_k(
    te4: f64,
    insulation: f64,
    planetary_albedo: f64,
    species_albedo: f64,
) -> f64 {
    let ti4 = te4 + insulation * (planetary_albedo - species_albedo);
    if !ti4.is_finite() || ti4 <= 0.0 {
        return 0.0;
    }
    sqrt(sqrt(ti4))
}

/// One daisy colour population on Daisyworld.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DaisySpecies {
    /// Surface reflectivity `A_i ∈ [0, 1]` (`0.25` for black, `0.75` for white).
    pub albedo: f64,
    /// Fractional planetary area covered `α_i ∈ [0, 1]`.
    pub coverage: f64,
}

impl DaisySpecies {
    /// Creates a new daisy species entry with the given `albedo` and initial
    /// fractional `coverage`.
    pub const fn new(albedo: f64, coverage: f64) -> Self {
        Self { albedo, coverage }
    }
}

/// Physical and biological parameters for a [`super::Daisyworld`] planet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DaisyworldParams {
    /// Baseline solar flux `S > 0` (`W/m²`, classic `917.0`).
    pub solar_flux: f64,
    /// Bare-ground albedo `A_g ∈ [0, 1]` (classic `0.5`).
    pub ground_albedo: f64,
    /// Optimum daisy growth temperature in `°C` (classic `22.5`).
    pub optimum_temp_c: f64,
    /// Half-width of the viable growth window in `°C` (classic `17.5`, giving
    /// `5.0 °C ..= 40.0 °C`).
    pub tolerance_half_width_c: f64,
    /// Per-capita daisy death rate `γ > 0` (classic `0.3`).
    pub death_rate: f64,
    /// Radiative heat-transfer / insulation parameter `q' >= 0` in `K⁴`
    /// (classic `2.06e9`).
    pub insulation: f64,
    /// Fraction of the planet's surface that is fertile `p ∈ (0, 1]` (classic `1.0`).
    pub fertile_fraction: f64,
    /// Optional symmetric mutation / diffusion rate `μ >= 0` between adjacent
    /// daisy species (classic `0.0`).
    pub mutation_rate: f64,
}

impl DaisyworldParams {
    /// Original Watson & Lovelock (1983) parameter set: `S = 917 W/m²`,
    /// `A_g = 0.5`, `T_opt = 22.5 °C`, half-width `17.5 °C`, `γ = 0.3`,
    /// `q' = 2.06 × 10⁹ K⁴`, `p = 1.0`, `μ = 0.0`.
    pub const fn classic() -> Self {
        Self {
            solar_flux: CLASSIC_SOLAR_FLUX,
            ground_albedo: CLASSIC_GROUND_ALBEDO,
            optimum_temp_c: CLASSIC_OPTIMUM_TEMP_C,
            tolerance_half_width_c: CLASSIC_TOLERANCE_HALF_WIDTH_C,
            death_rate: CLASSIC_DEATH_RATE,
            insulation: CLASSIC_INSULATION,
            fertile_fraction: 1.0,
            mutation_rate: 0.0,
        }
    }

    /// Validates that every parameter is finite and within its physical range.
    pub fn validate(self) -> Result<Self, LifeError> {
        if !self.solar_flux.is_finite() || self.solar_flux <= 0.0 {
            return Err(LifeError::InvalidParameter("solar_flux"));
        }
        if !self.ground_albedo.is_finite() || self.ground_albedo < 0.0 || self.ground_albedo > 1.0 {
            return Err(LifeError::InvalidParameter("ground_albedo"));
        }
        if !self.optimum_temp_c.is_finite() || self.optimum_temp_c <= -ZERO_CELSIUS {
            return Err(LifeError::InvalidParameter("optimum_temp_c"));
        }
        if !self.tolerance_half_width_c.is_finite() || self.tolerance_half_width_c <= 0.0 {
            return Err(LifeError::InvalidParameter("tolerance_half_width_c"));
        }
        if !self.death_rate.is_finite() || self.death_rate <= 0.0 {
            return Err(LifeError::InvalidParameter("death_rate"));
        }
        if !self.insulation.is_finite() || self.insulation < 0.0 {
            return Err(LifeError::InvalidParameter("insulation"));
        }
        if !self.fertile_fraction.is_finite()
            || self.fertile_fraction <= 0.0
            || self.fertile_fraction > 1.0
        {
            return Err(LifeError::InvalidParameter("fertile_fraction"));
        }
        if !self.mutation_rate.is_finite() || self.mutation_rate < 0.0 {
            return Err(LifeError::InvalidParameter("mutation_rate"));
        }
        Ok(self)
    }
}

/// Observable state of a [`super::Daisyworld`] simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct DaisyworldState {
    /// Physical and biological parameters.
    pub params: DaisyworldParams,
    /// Relative solar luminosity `L >= 0` (`1.0` = present sun).
    pub luminosity: f64,
    /// Daisy species coverages and albedos.
    pub species: Vec<DaisySpecies>,
    /// Elapsed simulated time.
    pub time: f64,
    /// Number of [`simbiguity_core::Simulation::step`] / [`super::Daisyworld::try_step`] calls taken.
    pub steps: u64,
}

/// Inputs accepted by [`super::Daisyworld`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum DaisyworldInput {
    /// Updates the star's relative luminosity `L >= 0`.
    SetLuminosity(f64),
    /// Replaces the physical/biological parameters if valid.
    SetParams(DaisyworldParams),
    /// Replaces the fractional coverage of every species (lengths must match
    /// and sum must not exceed `fertile_fraction`).
    SetCoverages(Vec<f64>),
    /// Ensures species `index` has at least `coverage` fractional area (for
    /// re-colonisation / seeding), clamped so total coverage stays within
    /// `fertile_fraction`.
    SeedSpecies {
        /// Species index (`0` = black, `1` = white in classic Daisyworld).
        index: usize,
        /// Minimum coverage to seed.
        coverage: f64,
    },
}

/// Detailed steady-state sample produced by [`super::Daisyworld::sweep_luminosity_detailed`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DaisyworldSweepPoint {
    /// Star relative luminosity `L`.
    pub luminosity: f64,
    /// Planet effective temperature with daisies (`°C`).
    pub planet_temp_c: f64,
    /// Lifeless bare-planet effective temperature (`°C`).
    pub bare_temp_c: f64,
    /// Black-daisy fractional coverage (species `0`, or `0.0` if absent).
    pub black_coverage: f64,
    /// White-daisy fractional coverage (species `1`, or `0.0` if absent).
    pub white_coverage: f64,
    /// Total daisy fractional coverage across all species.
    pub total_coverage: f64,
    /// Resulting planetary albedo `A_p`.
    pub planetary_albedo: f64,
}
