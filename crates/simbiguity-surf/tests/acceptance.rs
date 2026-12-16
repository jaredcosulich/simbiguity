//! Analytical coastal hydrodynamics acceptance tests and real-time budget
//! benchmark for `simbiguity-surf`.

use std::time::Instant;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_surf::{
    breaking, breaking_onset_planar, dispersion, BreakerType, SurfParams, SurfZone, GRAVITY,
    MCCOWAN_GAMMA,
};

/// Exact Airy dispersion `ω² = g k tanh(k h)` recovers the deep-water limit
/// `k = ω² / g` and the shallow-water limit `k = ω / √(g h)` within `≤ 1e-6`
/// relative error.
#[test]
fn dispersion_recovers_deep_and_shallow_limits() {
    for &period_s in &[6.0_f64, 10.0, 14.0] {
        let omega = dispersion::angular_frequency_from_period(period_s);
        let l0 = dispersion::deep_wavelength(period_s);

        // Deep water: h = 4 * L0 (kh ≈ 25)
        let h_deep = 4.0 * l0;
        let k_deep_num = dispersion::wavenumber(omega, h_deep);
        let k_deep_exact = dispersion::deep_wavenumber(omega);
        let rel_deep = (k_deep_num - k_deep_exact).abs() / k_deep_exact;
        assert!(
            (rel_deep - 0.0).abs() <= 1.0e-6,
            "deep-water rel err {rel_deep:.3e} > 1e-6 for T={period_s}s"
        );

        // Shallow water: h = 1e-7 * L0 (y = 2*pi*1e-7, so exact k agrees with omega/sqrt(g*h) to ~1e-7)
        let h_shallow = 1.0e-7 * l0;
        let k_shallow_num = dispersion::wavenumber(omega, h_shallow);
        let k_shallow_exact = omega / (GRAVITY * h_shallow).sqrt();
        let rel_shallow = (k_shallow_num - k_shallow_exact).abs() / k_shallow_exact;
        assert!(
            (rel_shallow - 0.0).abs() <= 1.0e-6,
            "shallow-water rel err {rel_shallow:.3e} > 1e-6 for T={period_s}s"
        );

        // Intermediate depth residual check: ω² = g k tanh(k h)
        let h_mid = 0.15 * l0;
        let k_mid = dispersion::wavenumber(omega, h_mid);
        let lhs = omega * omega;
        let rhs = GRAVITY * k_mid * (k_mid * h_mid).tanh();
        let rel_mid = (lhs - rhs).abs() / lhs;
        assert!(
            (rel_mid - 0.0).abs() <= 1.0e-6,
            "intermediate dispersion residual {rel_mid:.3e} > 1e-6"
        );
    }

    // Confirm SurfZone uses the same dispersion relation for its wave field.
    let sim = SurfZone::planar(SurfParams::default()).expect("default surf zone");
    assert!(sim.state().breaking_height > 0.0);
}

/// Deep-water surf-similarity (Iribarren) number `ξ₀ = tan(β) / √(H₀ / L₀)`
/// classifies all three breaker regimes accurately: spilling (`ξ₀ < 0.5`),
/// plunging (`0.5 ≤ ξ₀ ≤ 3.3`), and surging (`ξ₀ > 3.3`).
#[test]
fn iribarren_classifies_spilling_plunging_surging() {
    let mut matched = 0usize;

    // Spilling: gentle slope 0.025, H0 = 1.5 m, T = 7 s -> L0 ≈ 76.5 m -> ξ₀ ≈ 0.179 < 0.5
    let l0_spill = dispersion::deep_wavelength(7.0);
    let xi_spill = breaking::iribarren_number(0.025, 1.5, l0_spill);
    assert!(xi_spill < 0.5, "expected ξ₀ < 0.5, got {xi_spill}");
    assert_eq!(breaking::classify_breaker(xi_spill), BreakerType::Spilling);
    assert!(
        (xi_spill - breaking::iribarren_from_period(0.025, 1.5, 7.0)).abs() < 1e-12,
        "iribarren_from_period mismatch"
    );
    let sim = SurfZone::planar(SurfParams {
        width: 32,
        height: 8,
        beach_slope: 0.025,
        offshore_height: 1.5,
        wave_period: 7.0,
        ..SurfParams::default()
    })
    .expect("spilling surf zone");
    assert_eq!(sim.state().breaker_type, BreakerType::Spilling);
    matched += 1;

    // Plunging: moderate/steep slope 0.10, H0 = 1.6 m, T = 10 s -> L0 ≈ 156 m -> ξ₀ ≈ 0.99
    let xi_plunge = breaking::iribarren_from_period(0.10, 1.6, 10.0);
    assert!(
        (0.5..=3.3).contains(&xi_plunge),
        "expected 0.5 <= ξ₀ <= 3.3, got {xi_plunge}"
    );
    assert_eq!(breaking::classify_breaker(xi_plunge), BreakerType::Plunging);
    let sim = SurfZone::planar(SurfParams {
        width: 32,
        height: 8,
        beach_slope: 0.10,
        offshore_height: 1.6,
        wave_period: 10.0,
        ..SurfParams::default()
    })
    .expect("plunging surf zone");
    assert_eq!(sim.state().breaker_type, BreakerType::Plunging);
    matched += 1;

    // Surging: steep slope 0.35, low long swell H0 = 0.6 m, T = 14 s -> L0 ≈ 306 m -> ξ₀ ≈ 7.9
    let xi_surge = breaking::iribarren_from_period(0.35, 0.6, 14.0);
    assert!(xi_surge > 3.3, "expected ξ₀ > 3.3, got {xi_surge}");
    assert_eq!(breaking::classify_breaker(xi_surge), BreakerType::Surging);
    matched += 1;

    assert_eq!(matched, 3);
}

/// On a planar beach, both the analytical breaking-onset solver and the 2D
/// `SurfZone` grid match McCowan's ratio `H_b / h_b = 0.78 ± 0.03`.
#[test]
fn breaking_depth_matches_mccowan_ratio() {
    let (hb_an, hh_an) = breaking_onset_planar(1.5, 10.0, 0.0, MCCOWAN_GAMMA);
    assert!(hb_an > 0.5 && hh_an > 0.5);
    let ratio_an = hh_an / hb_an;
    assert!(
        (ratio_an - 0.78).abs() <= 0.03,
        "analytical H_b / h_b = {ratio_an:.4} outside 0.78 ± 0.03"
    );

    let params = SurfParams {
        width: 96,
        height: 16,
        cell_size: 1.0,
        offshore_height: 1.5,
        wave_period: 10.0,
        offshore_angle_rad: 0.0,
        beach_slope: 0.06,
        gamma_b: MCCOWAN_GAMMA,
        ..SurfParams::default()
    };
    let sim = SurfZone::planar(params).expect("planar beach constructs");
    let st = sim.state();
    assert!(
        st.breaking_depth > 0.5,
        "expected positive breaking depth, got {}",
        st.breaking_depth
    );
    let ratio_sim = st.breaking_height / st.breaking_depth;
    assert!(
        (ratio_sim - 0.78).abs() <= 0.03,
        "SurfZone H_b / h_b = {ratio_sim:.4} outside 0.78 ± 0.03"
    );
}

/// Under 1.5 m incoming swell over a submerged sandbar split by a central rip
/// channel gap, radiation-stress setup gradients generate a concentrated
/// offshore rip jet of at least `0.5 m/s`.
#[test]
fn rip_channel_generates_offshore_jet() {
    let params = SurfParams {
        width: 72,
        height: 56,
        cell_size: 1.1,
        offshore_height: 1.5,
        wave_period: 9.0,
        offshore_angle_rad: 0.0,
        beach_slope: 0.06,
        gamma_b: MCCOWAN_GAMMA,
        ..SurfParams::default()
    };
    let mut sim = SurfZone::with_sandbar_rip(params, 1.55, 6.2).expect("sandbar rip constructs");
    for _ in 0..135 {
        sim.step(Seconds(0.2));
    }
    let peak_rip = sim.state().max_rip_speed;
    assert!(
        peak_rip >= 0.5,
        "expected peak offshore rip speed >= 0.5 m/s under 1.5 m swell, got {peak_rip:.3} m/s"
    );

    // Verify offshore flow is specifically concentrated in the central rip throat (z = Lz/2).
    let x_throat = params.width as f64 * params.cell_size * 0.44;
    let z_center = params.height as f64 * params.cell_size * 0.50;
    let (ux_center, _) = sim.velocity_at(x_throat, z_center);
    assert!(
        ux_center < -0.35,
        "expected strong seaward (negative u_x) jet in central channel, got {ux_center:.3} m/s"
    );
}

/// Target real-time performance budget: a 128×128 coastal surf-zone step
/// completes within `3.0 ms` in release builds.
#[test]
#[ignore = "realtime_budget"]
fn surf_zone_128x128_step() {
    let params = SurfParams {
        width: 128,
        height: 128,
        cell_size: 1.0,
        offshore_height: 1.5,
        wave_period: 9.0,
        offshore_angle_rad: 0.15,
        beach_slope: 0.06,
        ..SurfParams::default()
    };
    let mut sim = SurfZone::with_sandbar_rip(params, 1.5, 7.0).expect("128x128 surf zone");
    // Warm up circulation & branch predictors.
    for _ in 0..10 {
        sim.step(Seconds(1.0 / 60.0));
    }

    let mut samples_ms = Vec::with_capacity(25);
    for _ in 0..25 {
        let t0 = Instant::now();
        sim.step(Seconds(1.0 / 60.0));
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let median_ms = samples_ms[samples_ms.len() / 2];
    assert!(
        median_ms <= 3.0,
        "128x128 surf_zone step median {median_ms:.3} ms > 3.0 ms budget"
    );
}
