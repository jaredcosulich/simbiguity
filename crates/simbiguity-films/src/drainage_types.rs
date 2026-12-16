//! Types, presets, validation, and analytic similarity helper for
//! [`crate::drainage::DrainingFilm`].

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float;

use crate::error::{check_non_negative, check_positive, FilmsError};
use crate::interference::{COMMON_BLACK_FILM_NM, SOAP_FILM_IOR};
use crate::laplace::SOAP_SURFACE_TENSION;

/// Geometry of a 1-D draining soap film.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FilmGeometry {
    /// Flat vertical soap film suspended from a top wire (`z = 0`) down to
    /// `z = height_m`, draining freely at the bottom border.
    Vertical {
        /// Film height in metres (`> 0`).
        height_m: f64,
    },
    /// Axisymmetric spherical soap bubble of radius `radius_m`, parameterised
    /// along its meridian from the north pole (`θ = 0`) to the south pole
    /// (`θ = π`).
    Bubble {
        /// Bubble radius in metres (`> 0`).
        radius_m: f64,
    },
}

/// Physical and numerical parameters for [`crate::drainage::DrainingFilm`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrainageParams {
    /// Dynamic viscosity `μ` in `Pa·s` (water ≈ `1.0e-3`).
    pub viscosity_pa_s: f64,
    /// Liquid density `ρ` in `kg/m³` (water ≈ `1000.0`).
    pub density_kg_m3: f64,
    /// Gravitational acceleration `g` in `m/s²` (`9.81`).
    pub gravity_m_s2: f64,
    /// Surface tension `γ` in `N/m` (`0.025` for soap solution).
    pub surface_tension_n_m: f64,
    /// Film geometry (vertical sheet or spherical bubble meridian).
    pub geometry: FilmGeometry,
    /// Number of finite-volume cells along the arclength (`>= 8`).
    pub cells: usize,
    /// Uniform starting film thickness in nanometres (`> 0`).
    pub initial_thickness_nm: f64,
    /// Disjoining-pressure equilibrium floor in nanometres (common black film
    /// ≈ `30 nm`, Newton black film ≈ `5 nm`).
    pub black_film_nm: f64,
    /// Constant evaporative thinning rate `E` in `nm/s` (`>= 0`).
    pub evaporation_nm_s: f64,
    /// Additional Plateau-border capillary-suction thinning rate (`s⁻¹`, `>= 0`).
    pub capillary_suction_s: f64,
    /// Documented empirical extra thinning rate for Mysels–Shinoda–Frankel
    /// marginal regeneration (`s⁻¹`, `>= 0`, off by default).
    pub marginal_regeneration: f64,
    /// Poisson rupture hazard rate (`s⁻¹`) once the thinnest cell reaches the
    /// black-film regime (`0.0` disables rupture).
    pub rupture_hazard_per_s: f64,
    /// Film refractive index used for interference colour queries (`1.33`).
    pub refractive_index: f64,
}

impl Default for DrainageParams {
    fn default() -> Self {
        Self {
            viscosity_pa_s: 1.0e-3,
            density_kg_m3: 1000.0,
            gravity_m_s2: 9.81,
            surface_tension_n_m: SOAP_SURFACE_TENSION,
            geometry: FilmGeometry::Bubble { radius_m: 0.03 },
            cells: 96,
            initial_thickness_nm: 1200.0,
            black_film_nm: COMMON_BLACK_FILM_NM,
            evaporation_nm_s: 0.0,
            capillary_suction_s: 0.0,
            marginal_regeneration: 0.0,
            rupture_hazard_per_s: 0.25,
            refractive_index: SOAP_FILM_IOR,
        }
    }
}

impl DrainageParams {
    /// Preset for pure-gravity vertical film drainage matching the analytic
    /// similarity law `h(z, t) = √(4 μ z / (ρ g t))`.
    pub fn vertical_gravity(height_m: f64, initial_thickness_nm: f64, cells: usize) -> Self {
        Self {
            geometry: FilmGeometry::Vertical { height_m },
            cells,
            initial_thickness_nm,
            evaporation_nm_s: 0.0,
            capillary_suction_s: 0.0,
            marginal_regeneration: 0.0,
            rupture_hazard_per_s: 0.0,
            ..Self::default()
        }
    }

    /// Preset for a studio iridescent soap bubble draining from high-order
    /// pastel bands down through gold, magenta, blue, silver and black film
    /// before popping over roughly one minute.
    pub fn studio_bubble(radius_m: f64) -> Self {
        Self {
            geometry: FilmGeometry::Bubble { radius_m },
            cells: 96,
            initial_thickness_nm: 1350.0,
            black_film_nm: COMMON_BLACK_FILM_NM,
            evaporation_nm_s: 3.5,
            capillary_suction_s: 0.055,
            marginal_regeneration: 0.015,
            rupture_hazard_per_s: 0.18,
            ..Self::default()
        }
    }

    pub(crate) fn validate(&self) -> Result<(), FilmsError> {
        check_positive("viscosity_pa_s", self.viscosity_pa_s)?;
        check_positive("density_kg_m3", self.density_kg_m3)?;
        check_non_negative("gravity_m_s2", self.gravity_m_s2)?;
        check_non_negative("surface_tension_n_m", self.surface_tension_n_m)?;
        match self.geometry {
            FilmGeometry::Vertical { height_m } => {
                check_positive("height_m", height_m)?;
            }
            FilmGeometry::Bubble { radius_m } => {
                check_positive("radius_m", radius_m)?;
            }
        }
        if self.cells < 8 {
            return Err(FilmsError::InvalidGeometry {
                name: "cells",
                value: self.cells,
            });
        }
        check_positive("initial_thickness_nm", self.initial_thickness_nm)?;
        check_positive("black_film_nm", self.black_film_nm)?;
        check_non_negative("evaporation_nm_s", self.evaporation_nm_s)?;
        check_non_negative("capillary_suction_s", self.capillary_suction_s)?;
        check_non_negative("marginal_regeneration", self.marginal_regeneration)?;
        check_non_negative("rupture_hazard_per_s", self.rupture_hazard_per_s)?;
        check_positive("refractive_index", self.refractive_index)?;
        Ok(())
    }
}

/// Exact similarity thickness `h(z, t) = √(4 μ z / (ρ g t))` (metres) for pure
/// gravity drainage of a vertical soap film with immobile interfaces.
pub fn gravity_similarity_thickness(
    viscosity_pa_s: f64,
    density_kg_m3: f64,
    gravity_m_s2: f64,
    z_m: f64,
    time_s: f64,
) -> f64 {
    if !viscosity_pa_s.is_finite()
        || !density_kg_m3.is_finite()
        || !gravity_m_s2.is_finite()
        || !z_m.is_finite()
        || !time_s.is_finite()
        || viscosity_pa_s <= 0.0
        || density_kg_m3 <= 0.0
        || gravity_m_s2 <= 0.0
        || z_m <= 0.0
        || time_s <= 0.0
    {
        return 0.0;
    }
    float::sqrt((4.0 * viscosity_pa_s * z_m) / (density_kg_m3 * gravity_m_s2 * time_s))
}

/// Observable state of [`crate::drainage::DrainingFilm`].
#[derive(Debug, Clone, PartialEq)]
pub struct DrainingFilmState {
    /// Cell-centred film thicknesses in metres (`m`), ordered from top (`s = 0`)
    /// to bottom (`s = L`).
    pub thickness_m: Vec<f64>,
    /// Elapsed simulation time in seconds.
    pub time_s: f64,
    /// First simulation time at which any cell reached the black-film floor.
    pub time_to_black_s: Option<f64>,
    /// Whether the film has ruptured after reaching the black-film regime.
    pub ruptured: bool,
    /// Completed outer simulation steps.
    pub steps: u64,
}

/// External inputs accepted by [`crate::drainage::DrainingFilm`] via
/// [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrainageInput {
    /// Sets the evaporative thinning rate in `nm/s` (`>= 0`).
    SetEvaporationNmS(f64),
    /// Sets the capillary-suction thinning rate (`s⁻¹`, `>= 0`).
    SetCapillarySuction(f64),
    /// Sets the empirical marginal-regeneration rate (`s⁻¹`, `>= 0`).
    SetMarginalRegeneration(f64),
    /// Sets the black-film rupture hazard rate (`s⁻¹`, `>= 0`).
    SetRuptureHazard(f64),
    /// Manually triggers film rupture.
    Pop,
}

/// Complete serialisable snapshot of [`crate::drainage::DrainingFilm`],
/// including RNG state.
#[derive(Debug, Clone, PartialEq)]
pub struct DrainingFilmSnapshot {
    pub(crate) params: DrainageParams,
    pub(crate) state: DrainingFilmState,
    pub(crate) rng: Rng,
}
