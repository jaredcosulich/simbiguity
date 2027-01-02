//! Exact Chandrasekhar H-function plane-albedo verification tests for
//! [`crate::monte_carlo::run_monte_carlo`].
//!
//! For a collimated beam at normal incidence (`μ₀ = 1`) on an index-matched
//! (`n = 1.0`), semi-infinite medium with isotropic scattering (`g = 0.0`) and
//! single-scattering albedo `a = μ_s / (μ_a + μ_s)`, Chandrasekhar's exact
//! plane albedo (total diffuse reflectance) is:
//!
//! ```text
//! R(μ₀ = 1) = 1 − H(1; a) · √(1 − a)
//! ```
//!
//! where `H(μ)` satisfies the integral equation
//! `H(μ) = 1 / (1 − (a / 2) μ ∫₀¹ H(μ′) / (μ + μ′) dμ′)`
//! (Chandrasekhar, *Radiative Transfer*, 1950, §§ 29 and 69; van de Hulst,
//! *Multiple Light Scattering*, 1980, Vol. 1).
//!
//! Reference values from 400-point Gauss–Legendre fixed-point iteration
//! (verified against the exact zeroth-moment identity
//! `∫₀¹ H(μ) dμ = 2 (1 − √(1 − a)) / a` to `1e-15`):
//!
//! - `a = 0.50`: `H(1) = 1.25126`, `R = 0.11523`
//! - `a = 0.90`: `H(1) = 1.85010`, `R = 0.41495`
//! - `a = 0.99`: `H(1) = 2.47279`, `R = 0.75272`

use crate::medium::{LayeredSlab, OpticalMedium};
use crate::monte_carlo::{run_monte_carlo, MonteCarloConfig, MonteCarloResult};

/// Builds an index-matched (`n = 1.0`), isotropic (`g = 0.0`), semi-infinite
/// half-space with total extinction `μ_t = 10_000 m⁻¹` and single-scattering
/// albedo `albedo = μ_s / μ_t`.
fn matched_isotropic_half_space(albedo: f64) -> LayeredSlab {
    let mu_t = 10_000.0;
    let mu_s = albedo * mu_t;
    let mu_a = mu_t - mu_s;
    let med = OpticalMedium::new(mu_a, mu_s, 0.0, 1.0).unwrap();
    LayeredSlab::semi_infinite(med)
}

/// Runs a `10⁶`-packet Monte Carlo simulation on a matched isotropic half-space
/// at single-scattering `albedo` with `max_steps = 200_000` and no recorded paths.
fn run_half_space(albedo: f64, seed: u64) -> MonteCarloResult {
    let slab = matched_isotropic_half_space(albedo);
    run_monte_carlo(
        &slab,
        MonteCarloConfig::new(1_000_000, seed)
            .with_max_steps(200_000)
            .with_record_paths(0),
    )
    .unwrap()
}

/// Asserts that an index-matched, isotropic half-space at single-scattering
/// `albedo` reproduces Chandrasekhar's exact plane albedo `expected` within
/// `±tolerance`, with zero truncated packets, zero specular reflectance, and
/// zero transmittance.
fn assert_chandrasekhar_plane_albedo(albedo: f64, seed: u64, expected: f64, tolerance: f64) {
    let mc = run_half_space(albedo, seed);
    assert_eq!(mc.truncated_photons, 0);
    assert_eq!(mc.specular_reflectance, 0.0);
    assert_eq!(mc.total_transmittance, 0.0);
    let err = (mc.total_diffuse_reflectance - expected).abs();
    assert!(
        err <= tolerance,
        "Chandrasekhar a={albedo} plane albedo: got {:.6}, expected {:.5} ± {:.4} (err={:.6})",
        mc.total_diffuse_reflectance,
        expected,
        tolerance,
        err
    );
}

/// Verifies Chandrasekhar's exact normal-incidence plane albedo
/// `R = 1 − H(1; 0.5)√(0.5) = 0.11523 ± 0.0020` (`H(1; 0.5) = 1.25126`) for an
/// index-matched, isotropic half-space at albedo `a = 0.5` with `10⁶` packets
/// (single-scattering-dominated regime).
#[test]
fn isotropic_half_space_albedo_half_matches_chandrasekhar() {
    assert_chandrasekhar_plane_albedo(0.5, 1950, 0.11523, 0.0020);
}

/// Verifies Chandrasekhar's exact normal-incidence plane albedo
/// `R = 1 − H(1; 0.9)√(0.1) = 0.41495 ± 0.0020` (`H(1; 0.9) = 1.85010`) for an
/// index-matched, isotropic half-space at albedo `a = 0.9` with `10⁶` packets.
#[test]
fn isotropic_half_space_albedo_0_9_matches_chandrasekhar() {
    assert_chandrasekhar_plane_albedo(0.9, 1951, 0.41495, 0.0020);
}

/// Verifies Chandrasekhar's exact normal-incidence plane albedo
/// `R = 1 − H(1; 0.99)√(0.01) = 0.75272 ± 0.0020` (`H(1; 0.99) = 2.47279`) for
/// an index-matched, isotropic half-space at albedo `a = 0.99` with `10⁶`
/// packets and zero truncated trajectories (deep-diffusion regime).
#[test]
fn isotropic_half_space_albedo_0_99_matches_chandrasekhar() {
    assert_chandrasekhar_plane_albedo(0.99, 1952, 0.75272, 0.0020);
}

/// Verifies exact energy-budget closure `|R_d + A + T_t - 1.0| <= 1e-9` with
/// zero specular reflectance, zero transmittance, and zero truncated photons
/// for the index-matched, isotropic half-space at albedo `a = 0.9`.
#[test]
fn isotropic_half_space_closes_its_energy_budget() {
    let mc = run_half_space(0.9, 1953);

    assert_eq!(mc.truncated_photons, 0);
    assert_eq!(mc.specular_reflectance, 0.0);
    assert_eq!(mc.total_transmittance, 0.0);
    let sum = mc.total_diffuse_reflectance + mc.total_absorption + mc.total_transmittance;
    assert!(
        (sum - 1.0).abs() <= 1.0e-9,
        "isotropic half-space a=0.9 energy budget drifted by {:.3e} (sum={:.12})",
        sum - 1.0,
        sum
    );
}
