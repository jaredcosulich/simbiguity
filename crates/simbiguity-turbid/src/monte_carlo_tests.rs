use super::*;
use crate::diffusion::diffuse_reflectance;
use crate::medium::OpticalMedium;

/// In a semi-infinite medium (μ_a = 0.01 mm⁻¹, μ_s′ = 1.0 mm⁻¹, g = 0.85,
/// n = 1.40), Farrell dipole diffusion reflectance agrees with seeded MCML
/// Monte Carlo ground truth within ≤ 10% across ρ = 10–30 mm.
#[test]
fn diffusion_matches_monte_carlo() {
    let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.85, 1.40).unwrap();
    let slab = LayeredSlab::semi_infinite(med);
    let mc = run_monte_carlo(
        &slab,
        MonteCarloConfig::new(120_000, 2026)
            .with_radial_grid(18, 0.036) // 2 mm wide rings for low variance at 10-30 mm
            .with_max_steps(4_000)
            .with_record_paths(0),
    )
    .unwrap();

    // Check three broad bands spanning 10–30 mm (10–14, 14–22, 22–30 mm).
    for (r_lo, r_hi) in [(0.010, 0.014), (0.014, 0.022), (0.022, 0.030)] {
        let mut mc_sum = 0.0;
        let mut diff_sum = 0.0;
        for b in 0..mc.reflectance_bins.len() {
            let r = mc.bin_centre_m(b);
            if r >= r_lo && r <= r_hi {
                let area_weight = r; // ring area proportional to r
                mc_sum += mc.reflectance_bins[b] * area_weight;
                diff_sum += diffuse_reflectance(&med, r, 1.0).unwrap() * area_weight;
            }
        }
        let rel_err = (mc_sum - diff_sum).abs() / diff_sum;
        assert!(
            rel_err <= 0.10,
            "band [{}, {}] mm: MC={mc_sum:.4e}, Diff={diff_sum:.4e}, rel_err={:.2}%",
            r_lo * 1000.0,
            r_hi * 1000.0,
            rel_err * 100.0
        );
    }
}

/// In the 4-layer adult head (scalp 5 mm, skull 7 mm, CSF 2 mm, brain), an
/// 8 mm short-separation channel spends at least 90% of its photon pathlength
/// inside the scalp and skull layers — explaining why fNIRS uses short
/// channels as superficial nuisance regressors.
#[test]
fn short_channel_sees_only_scalp() {
    let head = LayeredSlab::adult_head_fnirs(800.0, 0.0, 0.0, 0.0, 0.0).unwrap();
    let mc = run_monte_carlo(
        &head,
        MonteCarloConfig::new(25_000, 77)
            .with_radial_grid(40, 0.040)
            .with_max_steps(4_000)
            .with_record_paths(0),
    )
    .unwrap();

    let sens_8mm = mc.layer_sensitivity_near(0.008, 0.0015);
    assert_eq!(sens_8mm.len(), 4);
    let scalp_and_skull = sens_8mm[0] + sens_8mm[1];
    assert!(
        scalp_and_skull >= 0.90,
        "expected >= 0.90 scalp+skull sensitivity at 8 mm, got {scalp_and_skull:.4} ({sens_8mm:?})"
    );
}

/// Running Monte Carlo twice with the exact same seed produces bit-identical
/// reflectance, absorption, pathlength statistics and recorded photon paths.
#[test]
fn same_seed_same_photons() {
    let med = OpticalMedium::from_reduced_per_mm(0.02, 1.0, 0.80, 1.40).unwrap();
    let slab = LayeredSlab::semi_infinite(med);
    let cfg = MonteCarloConfig::new(1_500, 99_991)
        .with_radial_grid(20, 0.030)
        .with_record_paths(32)
        .with_detector_ring(0.015, 0.003);

    let run_a = run_monte_carlo(&slab, cfg).unwrap();
    let run_b = run_monte_carlo(&slab, cfg).unwrap();
    assert_eq!(run_a, run_b);
    assert!(!run_a.sample_paths.is_empty());

    let run_diff_seed = run_monte_carlo(&slab, MonteCarloConfig::new(1_500, 12_345)).unwrap();
    assert_ne!(
        run_a.total_diffuse_reflectance,
        run_diff_seed.total_diffuse_reflectance
    );
}

/// Total photon energy is conserved across specular reflection, diffuse
/// reflectance, transmittance, and absorption (`R_sp + R_d + T + A ≈ 1.0`)
/// in a finite turbid slab, and Henyey–Greenstein sampling stays in `[-1, 1]`.
#[test]
fn finite_slab_conserves_photon_energy_and_hg_stays_bounded() {
    let med = OpticalMedium::from_reduced_per_mm(0.03, 0.8, 0.75, 1.40).unwrap();
    let slab = LayeredSlab::finite_slab("wax", 0.008, med).unwrap();
    let mc = run_monte_carlo(
        &slab,
        MonteCarloConfig::new(3_000, 314)
            .with_radial_grid(20, 0.030)
            .with_record_paths(20),
    )
    .unwrap();

    let total_energy = mc.specular_reflectance
        + mc.total_diffuse_reflectance
        + mc.total_transmittance
        + mc.total_absorption;
    assert!(
        (total_energy - 1.0).abs() < 0.02,
        "energy conservation failed: {total_energy}"
    );
    assert!(mc.total_transmittance > 0.01);
    assert!(mc.reflectance_at(0.003) > 0.0);
    assert_eq!(mc.reflectance_at(-0.001), 0.0);
    assert_eq!(mc.reflectance_at(1.0), 0.0);

    // Isotropic (g = 0) and forward-peaked (g = 0.85) Henyey-Greenstein checks.
    assert!((sample_henyey_greenstein_cos(0.0, 0.5) - 0.0).abs() < 1e-12);
    assert!(sample_henyey_greenstein_cos(0.85, 0.99) > 0.9);
    assert!(sample_henyey_greenstein_cos(0.85, 0.01) < 0.0);
}

/// Invalid Monte Carlo configurations (zero photons, zero bins, non-positive
/// radius, zero max steps) return structured `TurbidError` variants.
#[test]
fn monte_carlo_rejects_invalid_config() {
    let med = OpticalMedium::from_reduced_per_mm(0.01, 1.0, 0.8, 1.4).unwrap();
    let slab = LayeredSlab::semi_infinite(med);
    assert!(matches!(
        run_monte_carlo(&slab, MonteCarloConfig::new(0, 1)),
        Err(TurbidError::InvalidSimulationConfig { .. })
    ));
    assert!(matches!(
        run_monte_carlo(
            &slab,
            MonteCarloConfig::new(100, 1).with_radial_grid(0, 0.03)
        ),
        Err(TurbidError::InvalidSimulationConfig { .. })
    ));
    assert!(matches!(
        run_monte_carlo(
            &slab,
            MonteCarloConfig::new(100, 1).with_radial_grid(10, 0.0)
        ),
        Err(TurbidError::InvalidDistance { .. })
    ));
    assert!(matches!(
        run_monte_carlo(&slab, MonteCarloConfig::new(100, 1).with_max_steps(0)),
        Err(TurbidError::InvalidSimulationConfig { .. })
    ));
}

/// Verifies `resolve_launch_specular` returns Fresnel normal-incidence `R_sp`
/// for `PencilBeam`, returns `0.0` for index-matched `Lambertian` slabs, and
/// rejects mismatched top boundaries under `SourceMode::Lambertian`.
#[test]
fn resolve_launch_specular_validates_lambertian_and_computes_pencil_beam() {
    let med_1_5 = OpticalMedium::new(1_000.0, 9_000.0, 0.0, 1.5).unwrap();
    let mismatched = LayeredSlab::semi_infinite(med_1_5);

    let r_sp_pencil = resolve_launch_specular(&mismatched, SourceMode::PencilBeam).unwrap();
    assert!((r_sp_pencil - 0.04).abs() < 1e-15);
    assert!(matches!(
        resolve_launch_specular(&mismatched, SourceMode::Lambertian),
        Err(TurbidError::InvalidSimulationConfig { .. })
    ));
    assert!(matches!(
        run_monte_carlo(
            &mismatched,
            MonteCarloConfig::new(100, 1).with_lambertian_source(),
        ),
        Err(TurbidError::InvalidSimulationConfig { .. })
    ));

    let med_1_4 = OpticalMedium::new(0.0, 2_000.0, 0.0, 1.4).unwrap();
    let matched = LayeredSlab::new(
        1.4,
        1.4,
        alloc::vec![crate::medium::Layer::new("slab", 0.001, med_1_4).unwrap()],
    )
    .unwrap();
    assert_eq!(
        resolve_launch_specular(&matched, SourceMode::PencilBeam).unwrap(),
        0.0
    );
    assert_eq!(
        resolve_launch_specular(&matched, SourceMode::Lambertian).unwrap(),
        0.0
    );
}
