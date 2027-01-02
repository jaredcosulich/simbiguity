#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-turbid
//!
//! Light transport in scattering, absorbing (turbid) media — skin, blood,
//! milk, marble, candle wax and layered head tissue — for functional
//! near-infrared spectroscopy (**fNIRS**) and for checking subsurface
//! scattering parameters against physics.
//!
//! # Quickstart
//!
//! See `examples/turbid_quickstart.rs` for the full diffusion-theory and
//! Modified Beer–Lambert fNIRS example
//! (`cargo run -p simbiguity-turbid --example turbid_quickstart`).
//!
//! ```
//! use simbiguity_turbid::OpticalMedium;
//!
//! let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.85, 1.40).unwrap();
//! let mu_eff_per_mm = med.effective_attenuation() * 1.0e-3;
//! let depth_mm = med.penetration_depth() * 1.0e3;
//! assert!((mu_eff_per_mm - 0.17407).abs() / 0.17407 <= 0.001);
//! assert!((depth_mm - 5.745).abs() / 5.745 <= 0.001);
//! ```
//!
//! ## Two Models That Check Each Other
//!
//! - **[`diffusion`]**: effective attenuation `μ_eff = √(3 μ_a (μ_a + μ_s′))`,
//!   Farrell, Patterson & Wilson (1992) semi-infinite dipole reflectance
//!   `R(ρ)`, mean photon pathlength `⟨L⟩(ρ)` and differential pathlength
//!   factor `DPF(ρ)`, the source–detector sensitivity "banana" (PMDF), and
//!   finite-slab transmittance.
//! - **[`monte_carlo`]**: seeded, deterministic multi-layer photon packet
//!   tracing (Wang, Jacques & Zheng 1995, MCML) with Henyey–Greenstein
//!   scattering, exact Fresnel boundaries, Russian roulette, per-layer
//!   sensitivity tallies, and sample trajectories.
//!
//! ## Spectroscopy & Cited Chromophores
//!
//! - **[`chromophores`]**: cited optical absorption spectra for oxy- and
//!   deoxyhaemoglobin (Prahl's compilation, `omlc.org`), water, and melanin
//!   across 650–950 nm (with a visible 450–650 nm extension for finger
//!   transillumination and a 5 nm 650–780 nm overlap helper for skin colour).
//! - **[`spectroscopy`]**: the Modified Beer–Lambert law solved at two or more
//!   wavelengths with [`simbiguity_math::lu_solve`], plus short-separation
//!   channel regression to subtract superficial scalp signals.
//!
//! ## Assumptions
//!
//! Diffusion theory applies when `μ_s′ ≫ μ_a` and detectors sit more than a
//! few transport mean free paths from sources and boundaries; layered geometry
//! is planar; fluorescence and polarisation are omitted.
//!
//! This crate is a deterministic calculator engine (no time-stepped state),
//! `#![no_std]` with `alloc`, and carries zero external dependencies.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod chromophores;
pub mod diffusion;
pub mod error;
pub mod medium;
pub mod monte_carlo;
#[cfg(test)]
mod monte_carlo_benchmark_tests;
#[cfg(test)]
mod monte_carlo_chandrasekhar_tests;
#[cfg(test)]
mod monte_carlo_invariance_tests;
pub mod presets;
pub mod spectroscopy;
mod tally;
mod tracer;

pub use chromophores::{
    haemoglobin_isosbestic_nm, hbo2_extinction, hbr_extinction, melanin_absorption, molar_to_mu_a,
    skin_overlap_650_780_nm, tissue_absorption, water_absorption, LN_10, MAX_WAVELENGTH_NM,
    MIN_WAVELENGTH_NM, NIR_MIN_WAVELENGTH_NM, SKIN_OVERLAP_SAMPLES,
};
pub use diffusion::{
    banana_sensitivity, boundary_factor_a, differential_pathlength_factor, diffuse_reflectance,
    effective_internal_reflectance, fresnel_reflectance, mean_photon_pathlength,
    slab_transmittance, specular_reflectance,
};
pub use error::TurbidError;
pub use medium::{
    finger_tissue_at, marble_jensen, milk_jensen, skin_jensen, wax_candle, Layer, LayeredSlab,
    OpticalMedium, RgbMedium,
};
pub use monte_carlo::{
    run_monte_carlo, sample_henyey_greenstein_cos, MonteCarloConfig, MonteCarloResult,
    PhotonOutcome, PhotonPath, SourceMode,
};
pub use spectroscopy::{
    forward_optical_density, optical_density_change, solve_mbll, subtract_short_channel,
    subtract_superficial_od, HaemoglobinChange, ShortChannelResult,
};
