//! Published MCML benchmark verification tests (Wang & Jacques 1992,
//! Chapter 6, Tables 6.1 and 6.2; van de Hulst 1980; Giovanelli 1955).

use crate::medium::{LayeredSlab, OpticalMedium};
use crate::monte_carlo::{run_monte_carlo, MonteCarloConfig};

/// Builds the MCML Table 6.1 matched slab (van de Hulst 1980):
/// `n = 1.0`, `μ_a = 10 cm⁻¹` (`1000 m⁻¹`), `μ_s = 90 cm⁻¹` (`9000 m⁻¹`),
/// `g = 0.75`, thickness `d = 0.02 cm` (`0.0002 m`).
fn van_de_hulst_slab() -> LayeredSlab {
    let med = OpticalMedium::new(1_000.0, 9_000.0, 0.75, 1.0).unwrap();
    LayeredSlab::finite_slab("hulst", 0.0002, med).unwrap()
}

/// Builds the MCML Table 6.2 semi-infinite medium (Giovanelli 1955):
/// `n = 1.5` under air, `μ_a = 10 cm⁻¹` (`1000 m⁻¹`), `μ_s = 90 cm⁻¹`
/// (`9000 m⁻¹`), isotropic `g = 0.0`.
fn giovanelli_slab() -> LayeredSlab {
    let med = OpticalMedium::new(1_000.0, 9_000.0, 0.0, 1.5).unwrap();
    LayeredSlab::semi_infinite(med)
}

/// Reproduces MCML Table 6.1 (van de Hulst 1980) total diffuse reflectance
/// `Rd = 0.09739 ± 0.0010` for the matched slab (`n = 1`, `μa = 10 cm⁻¹`,
/// `μs = 90 cm⁻¹`, `g = 0.75`, `d = 0.02 cm`) with 10⁶ photon packets.
#[test]
fn matched_slab_diffuse_reflectance_matches_van_de_hulst() {
    let slab = van_de_hulst_slab();
    let mc = run_monte_carlo(
        &slab,
        MonteCarloConfig::new(1_000_000, 1995)
            .with_max_steps(20_000)
            .with_record_paths(0),
    )
    .unwrap();

    assert_eq!(mc.truncated_photons, 0);
    assert_eq!(mc.specular_reflectance, 0.0);
    let expected = 0.09739;
    let err = (mc.total_diffuse_reflectance - expected).abs();
    assert!(
        err <= 0.0010,
        "van de Hulst Table 6.1 Rd: got {:.6}, expected {:.5} ± 0.0010 (err={:.6})",
        mc.total_diffuse_reflectance,
        expected,
        err
    );
}

/// Reproduces MCML Table 6.1 (van de Hulst 1980) total transmittance
/// `Tt = 0.66096 ± 0.0010` (including the unscattered ballistic component
/// `exp(-2) = 0.13534`) for the matched slab with 10⁶ photon packets.
#[test]
fn matched_slab_total_transmittance_matches_van_de_hulst() {
    let slab = van_de_hulst_slab();
    let mc = run_monte_carlo(
        &slab,
        MonteCarloConfig::new(1_000_000, 1995)
            .with_max_steps(20_000)
            .with_record_paths(0),
    )
    .unwrap();

    assert_eq!(mc.truncated_photons, 0);
    let expected = 0.66096;
    let err = (mc.total_transmittance - expected).abs();
    assert!(
        err <= 0.0010,
        "van de Hulst Table 6.1 Tt: got {:.6}, expected {:.5} ± 0.0010 (err={:.6})",
        mc.total_transmittance,
        expected,
        err
    );
}

/// Verifies the ballistic unscattered transmittance `exp(-μ_t d) = exp(-2) =
/// 0.13534 ± 0.0015` on the 0.02 cm matched slab as a pure absorber
/// (`μa = 100 cm⁻¹`, `μs = 0`), pinning the unscattered part of Table 6.1 Tt.
#[test]
fn matched_slab_unscattered_transmittance_is_exp_minus_two() {
    let mut slab = van_de_hulst_slab();
    let base = &mut slab.layers[0].medium;
    base.mu_a = base.mu_t();
    base.mu_s = 0.0;
    base.g = 0.0;
    let mc = run_monte_carlo(
        &slab,
        MonteCarloConfig::new(1_000_000, 2002)
            .with_max_steps(2_000)
            .with_record_paths(0),
    )
    .unwrap();

    assert_eq!(mc.truncated_photons, 0);
    assert_eq!(mc.total_diffuse_reflectance, 0.0);
    let expected = 0.13534;
    let err = (mc.total_transmittance - expected).abs();
    assert!(
        err <= 0.0015,
        "ballistic exp(-2): got {:.6}, expected {:.5} ± 0.0015 (err={:.6})",
        mc.total_transmittance,
        expected,
        err
    );
    assert!(
        (mc.total_transmittance - (-2.0_f64).exp()).abs() <= 0.0015,
        "ballistic transmittance should match exact exp(-2)"
    );
}

/// Re-runs MCML Table 6.1 across three independent seeds and asserts that every
/// seed reproduces van de Hulst's `Rd = 0.09739 ± 0.0010`, proving agreement
/// does not depend on one lucky seed.
#[test]
fn matched_slab_agrees_across_seeds() {
    let slab = van_de_hulst_slab();
    let expected = 0.09739;
    for seed in [42_u64, 314_159, 2_718_281] {
        let mc = run_monte_carlo(
            &slab,
            MonteCarloConfig::new(1_000_000, seed)
                .with_max_steps(20_000)
                .with_record_paths(0),
        )
        .unwrap();
        assert_eq!(mc.truncated_photons, 0);
        let err = (mc.total_diffuse_reflectance - expected).abs();
        assert!(
            err <= 0.0010,
            "seed {seed}: Rd={:.6}, expected {:.5} ± 0.0010 (err={:.6})",
            mc.total_diffuse_reflectance,
            expected,
            err
        );
    }
}

/// Reproduces MCML Table 6.2 (Giovanelli 1955; Wang, Jacques & Zheng 1995,
/// Table 2) total reflectance `R_t = R_sp + R_d = 0.2600 ± 0.0030` for a
/// semi-infinite medium (`n = 1.5` under air, `μa = 10 cm⁻¹`, `μs = 90 cm⁻¹`,
/// `g = 0`) with 2×10⁵ photon packets, where normal-incidence specular
/// reflectance is `R_sp = 0.04` and internal diffuse reflectance is `R_d ≈ 0.2200`.
#[test]
fn semi_infinite_index_matched_1_5_reflectance_matches_giovanelli() {
    let slab = giovanelli_slab();
    let mc = run_monte_carlo(
        &slab,
        MonteCarloConfig::new(200_000, 1955)
            .with_max_steps(20_000)
            .with_record_paths(0),
    )
    .unwrap();

    assert_eq!(mc.truncated_photons, 0);
    assert!((mc.specular_reflectance - 0.04).abs() < 1e-12);
    assert_eq!(mc.total_transmittance, 0.0);
    // Giovanelli (1955) / MCML Table 6.2 reports total reflectance R_sp + R_d.
    let total_reflectance = mc.specular_reflectance + mc.total_diffuse_reflectance;
    let expected = 0.2600;
    let err = (total_reflectance - expected).abs();
    assert!(
        err <= 0.0030,
        "Giovanelli Table 6.2 R_sp+Rd: got {:.6} (R_sp={:.4}, Rd={:.6}), expected {:.4} ± 0.0030 (err={:.6})",
        total_reflectance,
        mc.specular_reflectance,
        mc.total_diffuse_reflectance,
        expected,
        err
    );
}

/// Verifies exact energy-budget closure `|R_sp + Rd + Tt + A - 1.0| <= 1e-9`
/// with zero truncated photons on both MCML Table 6.1 and Table 6.2 benchmarks.
#[test]
fn benchmark_runs_close_their_energy_budget() {
    let hulst = run_monte_carlo(
        &van_de_hulst_slab(),
        MonteCarloConfig::new(100_000, 1995)
            .with_max_steps(20_000)
            .with_record_paths(0),
    )
    .unwrap();
    assert_eq!(hulst.truncated_photons, 0);
    let hulst_sum = hulst.specular_reflectance
        + hulst.total_diffuse_reflectance
        + hulst.total_transmittance
        + hulst.total_absorption;
    assert!(
        (hulst_sum - 1.0).abs() <= 1.0e-9,
        "Table 6.1 energy budget drifted by {:.3e} (sum={:.12})",
        hulst_sum - 1.0,
        hulst_sum
    );

    let giov = run_monte_carlo(
        &giovanelli_slab(),
        MonteCarloConfig::new(50_000, 1955)
            .with_max_steps(20_000)
            .with_record_paths(0),
    )
    .unwrap();
    assert_eq!(giov.truncated_photons, 0);
    let giov_sum = giov.specular_reflectance
        + giov.total_diffuse_reflectance
        + giov.total_transmittance
        + giov.total_absorption;
    assert!(
        (giov_sum - 1.0).abs() <= 1.0e-9,
        "Table 6.2 energy budget drifted by {:.3e} (sum={:.12})",
        giov_sum - 1.0,
        giov_sum
    );
}

/// Verifies that when `max_steps` cuts off photon packets early, the run reports
/// `truncated_photons > 0` and credits their remaining weight to `total_absorption`
/// so total energy `R_sp + Rd + Tt + A` remains conserved to machine precision.
#[test]
fn step_cap_truncation_counts_photons_and_conserves_energy() {
    let med = OpticalMedium::new(10.0, 9_990.0, 0.0, 1.5).unwrap();
    let slab = LayeredSlab::semi_infinite(med);
    let mc = run_monte_carlo(
        &slab,
        MonteCarloConfig::new(1_000, 777)
            .with_max_steps(5)
            .with_record_paths(0),
    )
    .unwrap();

    assert!(
        mc.truncated_photons > 0,
        "expected step cap of 5 to truncate packets in a high-albedo medium"
    );
    let energy = mc.specular_reflectance
        + mc.total_diffuse_reflectance
        + mc.total_transmittance
        + mc.total_absorption;
    assert!(
        (energy - 1.0).abs() <= 1.0e-12,
        "truncated photons must conserve energy: got sum={:.15}",
        energy
    );
}
