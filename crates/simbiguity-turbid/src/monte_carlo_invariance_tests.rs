//! Mean-path-length invariance (Blanco & Fournier 2003, *Europhys. Lett.*
//! 61:168; Bénichou et al. 2005, *Europhys. Lett.* 70:42) and Lambertian
//! pure-absorber exponential-integral transmittance (`2·E3(τ)`, Chandrasekhar,
//! *Radiative Transfer*, §I.6) verification tests for
//! [`crate::monte_carlo::run_monte_carlo`].
//!
//! Under uniform, isotropic (Lambertian) illumination of a non-absorbing,
//! index-matched infinite slab of thickness `d`, Cauchy's mean-chord identity
//! `4V/S = 2d` survives arbitrary multiple scattering and phase anisotropy:
//!
//! - `μ_s·d = 2`, `g = 0`: `⟨L⟩ = 2d = 2.000 mm ± 2%`
//! - `μ_s·d = 10`, `g = 0`: `⟨L⟩ = 2d = 2.000 mm ± 2%`
//! - `μ_s·d = 10`, `g = 0.9`: `⟨L⟩ = 2d = 2.000 mm ± 2%`
//!
//! With `μ_s = 0` and optical depth `τ = μ_a·d`, each photon traverses a
//! straight chord `d / μ` with Lambertian density `2μ`, giving exact
//! transmittance `T = 2 ∫₀¹ μ exp(−τ/μ) dμ = 2·E3(τ)`:
//!
//! - `τ = 1.0`: `2·E3(1.0) = 0.219384 ± 0.005`
//! - `τ = 0.5`: `2·E3(0.5) = 0.443209 ± 0.005`

use alloc::vec;

use crate::medium::{Layer, LayeredSlab, OpticalMedium};
use crate::monte_carlo::{run_monte_carlo, MonteCarloConfig, MonteCarloResult, SourceMode};

/// Slab thickness `d = 1 mm` (`0.001 m`) used across the invariance suite.
const SLAB_THICKNESS_M: f64 = 0.001;

/// Matched refractive index (`n = 1.4`) inside the slab and in both ambient
/// half-spaces.
const MATCHED_N: f64 = 1.4;

/// Builds a single-layer, index-matched (`n = 1.4` top, interior, and bottom)
/// slab of thickness `d = 1 mm` with the given optical coefficients (`m⁻¹`) and
/// Henyey–Greenstein anisotropy `g`.
fn matched_slab(mu_a: f64, mu_s: f64, g: f64) -> LayeredSlab {
    let med = OpticalMedium::new(mu_a, mu_s, g, MATCHED_N).unwrap();
    let layer = Layer::new("invariance_slab", SLAB_THICKNESS_M, med).unwrap();
    LayeredSlab::new(MATCHED_N, MATCHED_N, vec![layer]).unwrap()
}

/// Runs `photons` packets under [`SourceMode::Lambertian`] with
/// `max_steps = 100_000` and no recorded trajectories so long random walks are
/// never truncated.
fn run_lambertian(slab: &LayeredSlab, photons: usize, seed: u64) -> MonteCarloResult {
    run_monte_carlo(
        slab,
        MonteCarloConfig::new(photons, seed)
            .with_lambertian_source()
            .with_max_steps(100_000)
            .with_record_paths(0),
    )
    .unwrap()
}

/// Asserts that a non-absorbing, index-matched slab under Lambertian
/// illumination achieves Blanco–Fournier mean path length `expected_mm` (mm)
/// within relative tolerance `rel_tol`, with zero specular reflection and zero
/// truncated packets.
fn assert_mean_path_mm(mu_s: f64, g: f64, seed: u64, expected_mm: f64, rel_tol: f64) {
    let slab = matched_slab(0.0, mu_s, g);
    let mc = run_lambertian(&slab, 200_000, seed);
    let got_mm = mc.mean_path_length_m * 1_000.0;

    assert_eq!(mc.truncated_photons, 0);
    assert_eq!(mc.specular_reflectance, 0.0);
    let rel_err = (got_mm - expected_mm).abs() / expected_mm;
    assert!(
        rel_err <= rel_tol,
        "Blanco–Fournier invariance (mu_s={mu_s}, g={g}): got <L>={got_mm:.6} mm, expected {expected_mm:.3} mm ± {:.1}% (rel_err={:.3}%)",
        rel_tol * 100.0,
        rel_err * 100.0
    );
}

/// Asserts that a pure-absorbing (`μ_s = 0`), index-matched slab of optical
/// depth `tau = μ_a·d` under Lambertian illumination transmits `expected`
/// (`2·E3(tau)`) within `±tolerance`, with zero diffuse reflectance and zero
/// truncated packets.
fn assert_pure_absorber_transmittance(tau: f64, expected: f64, tolerance: f64, seed: u64) {
    let mu_a = tau / SLAB_THICKNESS_M;
    let slab = matched_slab(mu_a, 0.0, 0.0);
    let mc = run_lambertian(&slab, 200_000, seed);

    assert_eq!(mc.truncated_photons, 0);
    assert_eq!(mc.specular_reflectance, 0.0);
    assert_eq!(mc.total_diffuse_reflectance, 0.0);
    let err = (mc.total_transmittance - expected).abs();
    assert!(
        err <= tolerance,
        "Lambertian 2*E3({tau}): got T={:.6}, expected {:.6} ± {tolerance} (err={:.6})",
        mc.total_transmittance,
        expected,
        err
    );
}

/// Verifies Blanco–Fournier mean-path-length invariance `⟨L⟩ = 2d = 2.000 mm ± 2%`
/// at `μ_s·d = 2` with isotropic scattering (`g = 0`) under Lambertian light.
#[test]
fn lambertian_mean_path_is_twice_the_thickness_at_mus_d_2() {
    assert_mean_path_mm(2_000.0, 0.0, 2003, 2.000, 0.02);
}

/// Verifies Blanco–Fournier mean-path-length invariance `⟨L⟩ = 2d = 2.000 mm ± 2%`
/// at `μ_s·d = 10` (5× higher scattering) with isotropic scattering (`g = 0`).
#[test]
fn lambertian_mean_path_is_twice_the_thickness_at_mus_d_10() {
    assert_mean_path_mm(10_000.0, 0.0, 2004, 2.000, 0.02);
}

/// Verifies Blanco–Fournier mean-path-length invariance `⟨L⟩ = 2d = 2.000 mm ± 2%`
/// at `μ_s·d = 10` with strongly forward-peaked Henyey–Greenstein scattering
/// (`g = 0.9`), confirming invariance holds independently of phase anisotropy.
#[test]
fn lambertian_mean_path_is_twice_the_thickness_at_g_0_9() {
    assert_mean_path_mm(10_000.0, 0.9, 2005, 2.000, 0.02);
}

/// Verifies Lambertian pure-absorber transmittance `T = 2·E3(1) = 0.219384 ± 0.005`
/// at optical depth `τ = μ_a·d = 1`, `μ_s = 0`.
#[test]
fn lambertian_pure_absorber_transmittance_is_two_e3_of_one() {
    assert_pure_absorber_transmittance(1.0, 0.219_384, 0.005, 2006);
}

/// Verifies Lambertian pure-absorber transmittance `T = 2·E3(0.5) = 0.443209 ± 0.005`
/// at optical depth `τ = μ_a·d = 0.5`, `μ_s = 0`.
#[test]
fn lambertian_pure_absorber_transmittance_is_two_e3_of_half() {
    assert_pure_absorber_transmittance(0.5, 0.443_209, 0.005, 2007);
}

/// Verifies exact energy closure `|R_d + T_t - 1.0| <= 1e-9` with zero
/// absorption, zero specular reflection, and zero truncated packets for a
/// non-absorbing slab (`μ_s·d = 2`, `g = 0`) under Lambertian illumination.
#[test]
fn lambertian_non_absorbing_slab_closes_energy() {
    let slab = matched_slab(0.0, 2_000.0, 0.0);
    let mc = run_lambertian(&slab, 200_000, 2008);

    assert_eq!(mc.truncated_photons, 0);
    assert_eq!(mc.specular_reflectance, 0.0);
    assert_eq!(mc.total_absorption, 0.0);
    let sum = mc.total_diffuse_reflectance + mc.total_transmittance;
    assert!(
        (sum - 1.0).abs() <= 1.0e-9,
        "Lambertian non-absorbing slab energy drifted by {:.3e} (R_d={:.6}, T_t={:.6})",
        sum - 1.0,
        mc.total_diffuse_reflectance,
        mc.total_transmittance
    );
}

/// Exact pre-Lambertian IEEE-754 bit pattern of `total_diffuse_reflectance`
/// (`9.70897601575711061e-2`) recorded on `HEAD` (`cde16867a`) for the van de
/// Hulst matched slab (`1_000_000` photons, `seed = 1995`, `max_steps = 20_000`).
const PRE_LAMBERTIAN_VAN_DE_HULST_RD_BITS: u64 = 0x3fb8_dadf_e0a7_3b81;

/// Exact pre-Lambertian IEEE-754 bit pattern of `total_transmittance`
/// (`6.61368331214695626e-1`) recorded on `HEAD` (`cde16867a`) for the same
/// van de Hulst matched-slab run.
const PRE_LAMBERTIAN_VAN_DE_HULST_TT_BITS: u64 = 0x3fe5_29ed_eb25_abbc;

/// Verifies that the default pencil-beam launch mode is unchanged and produces
/// bit-identical `total_diffuse_reflectance` and `total_transmittance` (0
/// difference) against the pre-Lambertian reference bit patterns on the van de
/// Hulst matched slab (`1_000_000` photons, `seed = 1995`).
#[test]
fn pencil_beam_default_is_unchanged() {
    let med = OpticalMedium::new(1_000.0, 9_000.0, 0.75, 1.0).unwrap();
    let slab = LayeredSlab::finite_slab("hulst", 0.0002, med).unwrap();

    let default_cfg = MonteCarloConfig::new(1_000_000, 1995)
        .with_max_steps(20_000)
        .with_record_paths(0);
    assert_eq!(default_cfg.source_mode, SourceMode::PencilBeam);

    let default_mc = run_monte_carlo(&slab, default_cfg).unwrap();

    assert_eq!(
        default_mc.total_diffuse_reflectance.to_bits(),
        PRE_LAMBERTIAN_VAN_DE_HULST_RD_BITS,
        "default pencil-beam Rd drifted from pre-Lambertian bits: got 0x{:016x}, expected 0x{:016x}",
        default_mc.total_diffuse_reflectance.to_bits(),
        PRE_LAMBERTIAN_VAN_DE_HULST_RD_BITS
    );
    assert_eq!(
        default_mc.total_diffuse_reflectance - f64::from_bits(PRE_LAMBERTIAN_VAN_DE_HULST_RD_BITS),
        0.0
    );
    assert_eq!(
        default_mc.total_transmittance.to_bits(),
        PRE_LAMBERTIAN_VAN_DE_HULST_TT_BITS,
        "default pencil-beam Tt drifted from pre-Lambertian bits: got 0x{:016x}, expected 0x{:016x}",
        default_mc.total_transmittance.to_bits(),
        PRE_LAMBERTIAN_VAN_DE_HULST_TT_BITS
    );
}
