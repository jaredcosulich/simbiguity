//! Watson & Lovelock's Daisyworld (1983): a deterministic zero-dimensional
//! planetary climate–ecology model where black and white daisies regulate their
//! planet's temperature through albedo feedback and Stefan–Boltzmann radiation
//! balance.
//!
//! ## Equations (Watson & Lovelock 1983, *Tellus B* 35(4): 284–289)
//!
//! For species `i` with fractional area coverage `α_i` and albedo `A_i` on a
//! planet with fertile fraction `p`, bare-ground albedo `A_g`, solar flux `S`
//! (`917 W/m²`), dimensionless luminosity `L`, and death rate `γ` (`0.3`):
//!
//! - Fertile bare ground: `x = p − Σ_i α_i`
//! - Planetary albedo: `A_p = (1 − Σ_i α_i)·A_g + Σ_i α_i·A_i`
//! - Planetary effective temperature (Stefan–Boltzmann):
//!   `T_e = (S·L·(1 − A_p) / σ)^(1/4)`
//! - Local surface temperature of species `i`:
//!   `T_i = (T_e⁴ + q'·(A_p − A_i))^(1/4)` with `q' = 2.06 × 10⁹ K⁴`
//! - Parabolic growth rate around `T_opt = 22.5 °C` (half-width `17.5 °C`):
//!   `β(T_i) = max(0, 1 − ((T_i − T_opt) / 17.5)²)`
//! - Area dynamics (with optional symmetric nearest-neighbour mutation `μ`):
//!   `dα_i/dt = α_i · (x·β(T_i) − γ) + mutation_i`

mod params;
mod solver;
mod sweep;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float::{clamp_f64, sqrt};

use crate::error::LifeError;

use params::{local_temp_k, planet_temp_fourth};
pub use params::{
    DaisySpecies, DaisyworldInput, DaisyworldParams, DaisyworldState, DaisyworldSweepPoint,
    CLASSIC_BLACK_ALBEDO, CLASSIC_DEATH_RATE, CLASSIC_GROUND_ALBEDO, CLASSIC_INSULATION,
    CLASSIC_OPTIMUM_TEMP_C, CLASSIC_SOLAR_FLUX, CLASSIC_TOLERANCE_HALF_WIDTH_C,
    CLASSIC_WHITE_ALBEDO, STEFAN_BOLTZMANN, ZERO_CELSIUS,
};
use solver::{clamp_species_simplex, integrate_rk4};

/// Radiative equilibrium temperature `(S·L·(1 − A) / σ)^(1/4)` in kelvin for a
/// bare planet of albedo `A`, solar flux `S` (`W/m²`), and relative luminosity `L`.
///
/// Returns `0.0` if `S·L·(1 − A) <= 0.0`.
pub fn bare_planet_temperature_k(solar_flux: f64, luminosity: f64, albedo: f64) -> f64 {
    let absorbed = solar_flux * luminosity * (1.0 - albedo);
    if !absorbed.is_finite() || absorbed <= 0.0 {
        return 0.0;
    }
    sqrt(sqrt(absorbed / STEFAN_BOLTZMANN))
}

/// Parabolic daisy growth rate `β(T_c) = max(0, 1 − ((T_c − T_opt) / w)²)`
/// peaking at `1.0` when `temp_c == optimum_c` and vanishing outside
/// `[optimum_c − half_width_c, optimum_c + half_width_c]`.
pub fn growth_rate(temp_c: f64, optimum_c: f64, half_width_c: f64) -> f64 {
    if !temp_c.is_finite()
        || !optimum_c.is_finite()
        || !half_width_c.is_finite()
        || half_width_c <= 0.0
    {
        return 0.0;
    }
    let delta = (temp_c - optimum_c) / half_width_c;
    let raw = 1.0 - delta * delta;
    if raw > 0.0 {
        raw
    } else {
        0.0
    }
}

/// Deterministic Watson & Lovelock (1983) Daisyworld simulation integrated with
/// classic fourth-order Runge–Kutta (RK4).
#[derive(Debug, Clone, PartialEq)]
pub struct Daisyworld {
    pub(crate) state: DaisyworldState,
}

impl Daisyworld {
    /// Creates a new Daisyworld simulation from `params`, relative solar
    /// `luminosity >= 0`, and initial daisy `species`.
    pub fn new(
        params: DaisyworldParams,
        luminosity: f64,
        species: Vec<DaisySpecies>,
    ) -> Result<Self, LifeError> {
        let params = params.validate()?;
        if !luminosity.is_finite() || luminosity < 0.0 {
            return Err(LifeError::InvalidParameter("luminosity"));
        }
        let mut total = 0.0;
        for s in &species {
            if !s.albedo.is_finite() || s.albedo < 0.0 || s.albedo > 1.0 {
                return Err(LifeError::InvalidParameter("albedo"));
            }
            if !s.coverage.is_finite() || s.coverage < 0.0 {
                return Err(LifeError::InvalidParameter("coverage"));
            }
            total += s.coverage;
        }
        if total > params.fertile_fraction + 1e-12 {
            return Err(LifeError::InvalidParameter("coverage"));
        }
        Ok(Self {
            state: DaisyworldState {
                params,
                luminosity,
                species,
                time: 0.0,
                steps: 0,
            },
        })
    }

    /// Creates a classic Watson & Lovelock (1983) two-species Daisyworld at
    /// solar luminosity `L = 1.0` with black (`A = 0.25`) and white (`A = 0.75`)
    /// daisies each seeded at `0.01` fractional coverage.
    pub fn classic() -> Self {
        Self {
            state: DaisyworldState {
                params: DaisyworldParams::classic(),
                luminosity: 1.0,
                species: vec![
                    DaisySpecies::new(CLASSIC_BLACK_ALBEDO, 0.01),
                    DaisySpecies::new(CLASSIC_WHITE_ALBEDO, 0.01),
                ],
                time: 0.0,
                steps: 0,
            },
        }
    }

    /// Creates a multi-colour Daisyworld using classic physical parameters and
    /// one daisy species per albedo in `albedos`, each seeded at `initial_coverage`.
    pub fn with_albedos(albedos: &[f64], initial_coverage: f64) -> Result<Self, LifeError> {
        let mut species = Vec::with_capacity(albedos.len());
        for &albedo in albedos {
            species.push(DaisySpecies::new(albedo, initial_coverage));
        }
        Self::new(DaisyworldParams::classic(), 1.0, species)
    }

    /// Sets the star's relative luminosity `L >= 0`.
    pub fn set_luminosity(&mut self, luminosity: f64) -> Result<(), LifeError> {
        if !luminosity.is_finite() || luminosity < 0.0 {
            return Err(LifeError::InvalidParameter("luminosity"));
        }
        self.state.luminosity = luminosity;
        Ok(())
    }

    /// Current relative solar luminosity `L`.
    pub fn luminosity(&self) -> f64 {
        self.state.luminosity
    }

    /// Elapsed simulated time.
    pub fn time(&self) -> f64 {
        self.state.time
    }

    /// Slice of all daisy species and their current fractional coverages.
    pub fn species(&self) -> &[DaisySpecies] {
        &self.state.species
    }

    /// Fractional coverages `(black, white)` of the first two daisy species
    /// (defaulting to `0.0` if fewer than two species are configured).
    pub fn coverage(&self) -> (f64, f64) {
        let black = self.state.species.first().map_or(0.0, |s| s.coverage);
        let white = self.state.species.get(1).map_or(0.0, |s| s.coverage);
        (black, white)
    }

    /// Sum of fractional coverages across all daisy species.
    pub fn total_coverage(&self) -> f64 {
        let mut total = 0.0;
        for s in &self.state.species {
            total += s.coverage;
        }
        total
    }

    /// Remaining bare fertile ground fraction `x = max(0, p − Σ α_i)`.
    pub fn bare_ground(&self) -> f64 {
        (self.state.params.fertile_fraction - self.total_coverage()).max(0.0)
    }

    /// Effective planetary albedo `A_p = (1 − Σ α_i)·A_g + Σ α_i·A_i`.
    pub fn planetary_albedo(&self) -> f64 {
        let total = self.total_coverage();
        let mut albedo = (1.0 - total).max(0.0) * self.state.params.ground_albedo;
        for s in &self.state.species {
            albedo += s.coverage * s.albedo;
        }
        clamp_f64(albedo, 0.0, 1.0)
    }

    /// Lifeless bare-planet equilibrium temperature in kelvin at the current
    /// luminosity (using `ground_albedo`).
    pub fn bare_temperature_k(&self) -> f64 {
        bare_planet_temperature_k(
            self.state.params.solar_flux,
            self.state.luminosity,
            self.state.params.ground_albedo,
        )
    }

    /// Lifeless bare-planet equilibrium temperature in `°C` at the current
    /// luminosity.
    pub fn bare_temperature_c(&self) -> f64 {
        self.bare_temperature_k() - ZERO_CELSIUS
    }

    /// Effective planetary temperature `T_e` in kelvin including daisy albedo
    /// feedback.
    pub fn planet_temperature_k(&self) -> f64 {
        bare_planet_temperature_k(
            self.state.params.solar_flux,
            self.state.luminosity,
            self.planetary_albedo(),
        )
    }

    /// Effective planetary temperature `T_e` in `°C` including daisy albedo
    /// feedback.
    pub fn planet_temperature_c(&self) -> f64 {
        self.planet_temperature_k() - ZERO_CELSIUS
    }

    /// Local surface temperature `T_i` in kelvin for species `index`.
    pub fn local_temperature_k(&self, index: usize) -> Option<f64> {
        let species = self.state.species.get(index)?;
        let ap = self.planetary_albedo();
        let te4 = planet_temp_fourth(&self.state.params, self.state.luminosity, ap);
        Some(local_temp_k(
            te4,
            self.state.params.insulation,
            ap,
            species.albedo,
        ))
    }

    /// Local surface temperature `T_i` in `°C` for species `index`.
    pub fn local_temperature_c(&self, index: usize) -> Option<f64> {
        self.local_temperature_k(index).map(|k| k - ZERO_CELSIUS)
    }

    /// Advances the daisy coverages by `dt` using classic fourth-order
    /// Runge–Kutta (RK4), returning an error if `dt` is negative or non-finite.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), LifeError> {
        if !dt.0.is_finite() || dt.0 < 0.0 {
            return Err(LifeError::InvalidTimeStep);
        }
        if dt.0 == 0.0 || self.state.species.is_empty() {
            return Ok(());
        }
        let p = self.state.params;
        let lum = self.state.luminosity;
        integrate_rk4(&p, lum, dt.0, &mut self.state.species);
        self.state.time += dt.0;
        self.state.steps += 1;
        Ok(())
    }

    /// Seeds any species below `min_seed` up to `min_seed` (preserving the
    /// `fertile_fraction` ceiling) and integrates for `duration` time units to
    /// reach steady state at the current luminosity.
    pub fn relax_to_equilibrium(&mut self, min_seed: f64, duration: f64) -> Result<(), LifeError> {
        if !min_seed.is_finite() || min_seed < 0.0 {
            return Err(LifeError::InvalidParameter("min_seed"));
        }
        if !duration.is_finite() || duration < 0.0 {
            return Err(LifeError::InvalidTimeStep);
        }
        if min_seed > 0.0 && !self.state.species.is_empty() {
            for s in &mut self.state.species {
                if s.coverage < min_seed {
                    s.coverage = min_seed;
                }
            }
            clamp_species_simplex(&mut self.state.species, self.state.params.fertile_fraction);
        }
        self.try_step(Seconds(duration))
    }
}

impl Simulation for Daisyworld {
    type State = DaisyworldState;
    type Input = DaisyworldInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: DaisyworldInput) {
        match input {
            DaisyworldInput::SetLuminosity(luminosity) => {
                let _ = self.set_luminosity(luminosity);
            }
            DaisyworldInput::SetParams(params) => {
                if let Ok(valid) = params.validate() {
                    self.state.params = valid;
                    clamp_species_simplex(&mut self.state.species, valid.fertile_fraction);
                }
            }
            DaisyworldInput::SetCoverages(coverages) => {
                if coverages.len() == self.state.species.len()
                    && coverages.iter().all(|c| c.is_finite() && *c >= 0.0)
                {
                    for (s, c) in self.state.species.iter_mut().zip(coverages) {
                        s.coverage = c;
                    }
                    clamp_species_simplex(
                        &mut self.state.species,
                        self.state.params.fertile_fraction,
                    );
                }
            }
            DaisyworldInput::SeedSpecies { index, coverage } => {
                if coverage.is_finite() && coverage >= 0.0 {
                    if let Some(slot) = self.state.species.get_mut(index) {
                        if coverage > slot.coverage {
                            slot.coverage = coverage;
                            clamp_species_simplex(
                                &mut self.state.species,
                                self.state.params.fertile_fraction,
                            );
                        }
                    }
                }
            }
        }
    }

    fn state(&self) -> &DaisyworldState {
        &self.state
    }
}

impl Snapshot for Daisyworld {
    type Snapshot = Daisyworld;

    fn snapshot(&self) -> Daisyworld {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Daisyworld) {
        *self = snapshot.clone();
    }
}
