//! Acceptance tests for `simbiguity-aurora` pinning magnetospheric dipole
//! physics, symplectic Boris energy conservation, pitch-angle loss cone,
//! collisional quenching altitude separation, bit-exact curtain determinism,
//! and real-time stepping budget.

use std::time::Instant;

use simbiguity_aurora::{
    AuroraConfig, AuroraInput, ChargedParticle, DipoleField, TrajectoryOutcome,
    DEFAULT_ATMOSPHERE_ALT_KM,
};
use simbiguity_core::{Seconds, Simulation, Snapshot};

/// Symplectic Boris integrator in Earth's magnetic dipole field conserves
/// non-relativistic kinetic energy `K = 1/2 m |v|^2` to `<= 1e-10` relative
/// drift over 10,000 gyro-steps while preserving the magnetic moment `mu`.
#[test]
fn boris_integrator_conserves_kinetic_energy() {
    let dipole = DipoleField::earth();
    let mut particle =
        ChargedParticle::electron_at_equator(&dipole, 4.5, 5.0, 35.0_f64.to_radians())
            .expect("valid equatorial electron");
    let k0 = particle.kinetic_energy_j();
    let mu0 = particle.magnetic_moment(&dipole);
    assert!(k0 > 0.0 && mu0 > 0.0);

    let mut max_rel_k_drift = 0.0_f64;
    let mut max_rel_mu_drift = 0.0_f64;
    for _ in 0..10_000 {
        let omega = particle.gyrofrequency_rad_s(&dipole);
        let dt = 0.12 / omega;
        particle.step_boris(&dipole, dt);
        let rel_k = (particle.kinetic_energy_j() - k0).abs() / k0;
        let rel_mu = (particle.magnetic_moment(&dipole) - mu0).abs() / mu0;
        max_rel_k_drift = max_rel_k_drift.max(rel_k);
        max_rel_mu_drift = max_rel_mu_drift.max(rel_mu);
    }

    assert!(
        max_rel_k_drift <= 1e-10,
        "Boris kinetic energy relative drift {max_rel_k_drift:.3e} exceeded 1e-10 over 10,000 steps"
    );
    assert!(
        max_rel_mu_drift <= 1e-3,
        "first adiabatic invariant mu drifted by {max_rel_mu_drift:.3e} (> 1e-3)"
    );
}

/// Boris-integrated mirror-vs-precipitate boundary along an Earth dipole shell
/// matches the exact analytical loss-cone formula `asin(sqrt(B_eq / B_atm))`
/// within `±1e-4` radians.
#[test]
fn loss_cone_angle_matches_dipole_formula() {
    let dipole = DipoleField::earth();
    let l_shell = 2.5;
    let alt_km = DEFAULT_ATMOSPHERE_ALT_KM;

    // 1. Verify analytical formula against direct dipole B(r) evaluation at equator & footprint.
    let alpha_lc = dipole
        .loss_cone_angle_rad(l_shell, alt_km)
        .expect("valid loss cone");
    let lat_foot = dipole
        .footprint_latitude_rad(l_shell, alt_km)
        .expect("valid footprint latitude");
    let b_eq = dipole
        .field_at_m(dipole.field_line_point_m(l_shell, 0.0, 0.0))
        .length();
    let b_atm = dipole
        .field_at_m(dipole.field_line_point_m(l_shell, 0.0, lat_foot))
        .length();
    let alpha_from_field = (b_eq / b_atm).sqrt().asin();
    assert!(
        (alpha_lc - alpha_from_field).abs() <= 1e-12,
        "analytical loss cone {alpha_lc:.12} disagreed with direct B_eq/B_atm {alpha_from_field:.12}"
    );

    // 2. Bisect the Boris-integrated mirror vs precipitate pitch-angle boundary.
    // Use an adiabatic guiding-center charge-to-mass ratio (r_L = 1e-3 R_E << L)
    // so mu is conserved to < 1e-5 while each equator-to-pole trace finishes quickly.
    let speed = 2.0e7;
    let target_rl = 1.0e-3 * dipole.radius_m;
    let q_over_m = -(speed / (b_eq * target_rl));

    let precipitates = |pitch_rad: f64| -> bool {
        let mut p = ChargedParticle::custom_at_equator(
            &dipole, l_shell, 0.0, speed, pitch_rad, q_over_m, 1.0,
        )
        .expect("valid custom particle");
        match p.trace_mirror_or_precipitate(&dipole, alt_km, 0.10, 800_000) {
            TrajectoryOutcome::Precipitated { .. } => true,
            TrajectoryOutcome::Mirrored { .. } => false,
            TrajectoryOutcome::TimedOut {
                max_lat_rad,
                min_alt_km,
            } => {
                panic!(
                    "trace timed out at pitch={pitch_rad:.6} (max_lat={max_lat_rad:.4}, min_alt={min_alt_km:.1} km)"
                );
            }
        }
    };

    let mut lo = alpha_lc - 0.02;
    let mut hi = alpha_lc + 0.02;
    assert!(
        precipitates(lo),
        "pitch below loss cone ({lo:.6} rad) should precipitate"
    );
    assert!(
        !precipitates(hi),
        "pitch above loss cone ({hi:.6} rad) should mirror"
    );

    for _ in 0..11 {
        let mid = 0.5 * (lo + hi);
        if precipitates(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let numerical_lc = 0.5 * (lo + hi);
    let err = (numerical_lc - alpha_lc).abs();
    assert!(
        err <= 1e-4,
        "numerical loss cone {numerical_lc:.6} rad differed from analytical {alpha_lc:.6} rad by {err:.3e} (> 1e-4)"
    );
}

/// Forbidden atomic oxygen `630.0 nm` crimson emission (`tau = 110 s`) is
/// collisionally quenched by `N2` below ~180 km so its peak altitude exceeds
/// the `557.7 nm` green peak (`tau = 0.74 s`) by `>= 80 km` across all regimes.
#[test]
fn oxygen_red_peaks_above_green_by_quenching() {
    let cases = [
        ("quiet", 2.0, 2.4),
        ("substorm", 7.0, 10.5),
        ("sar", 4.5, 0.45),
    ];
    for (label, kp, e0) in cases {
        let emission =
            simbiguity_aurora::emission::EmissionModel::new(kp, e0).expect("valid emission model");
        let (peak_green, peak_red, peak_violet) = emission.peak_altitudes_km();
        let separation = peak_red - peak_green;
        assert!(
            separation >= 80.0,
            "{label}: expected 630.0 nm peak ({peak_red} km) >= 80 km above 557.7 nm peak ({peak_green} km), got {separation:.1} km"
        );
        assert!(
            peak_violet <= peak_green,
            "{label}: expected 427.8 nm violet fringe ({peak_violet} km) at or below 557.7 nm green peak ({peak_green} km)"
        );

        let low = emission.sample(110.0, 1.0);
        let high = emission.sample(260.0, 1.0);
        assert!(
            low.red_survival < 0.05 && high.red_survival > 0.5,
            "{label}: expected strong O(1D) quenching at 110 km ({:.4}) and survival at 260 km ({:.4})",
            low.red_survival,
            high.red_survival
        );
    }
}

/// `AuroraCurtainSim` produces bit-exact identical state fingerprints across
/// independent runs and across `snapshot()` / `restore()` mid-run replays.
#[test]
fn aurora_curtain_deterministic() {
    let config = AuroraConfig {
        ray_count: 96,
        kp_index: 5.5,
        electron_energy_kev: 6.0,
        shear_rate: 0.85,
        span: 112.0,
        seed: 0x0A05_0AA1,
    };

    let mut curtain =
        simbiguity_aurora::curtain::AuroraCurtainSim::new(config).expect("curtain sim A");
    let mut curtain_b =
        simbiguity_aurora::curtain::AuroraCurtainSim::new(config).expect("curtain sim B");
    assert_eq!(curtain.fingerprint(), curtain_b.fingerprint());

    for _ in 0..40 {
        curtain.step(Seconds(0.05));
        curtain_b.step(Seconds(0.05));
    }
    assert_eq!(curtain.fingerprint(), curtain_b.fingerprint());

    let snap = curtain.snapshot();
    curtain.apply(AuroraInput::SetKp(7.5));
    curtain.apply(AuroraInput::TriggerSubstormPulse(1.5));
    for _ in 0..30 {
        curtain.step(Seconds(0.05));
    }
    let after_a = curtain.fingerprint();
    assert_ne!(after_a, curtain_b.fingerprint());

    // Restore and replay the exact same inputs and steps: fingerprint diff must be 0.
    curtain.restore(&snap);
    assert_eq!(curtain.fingerprint(), curtain_b.fingerprint());
    curtain.apply(AuroraInput::SetKp(7.5));
    curtain.apply(AuroraInput::TriggerSubstormPulse(1.5));
    for _ in 0..30 {
        curtain.step(Seconds(0.05));
    }
    assert_eq!(curtain.fingerprint(), after_a);
    assert_eq!(curtain.state().rays.len(), 96);
}

/// Advisory real-time budget: stepping a 256-ray Kelvin-Helmholtz aurora
/// curtain takes `<= 2.0 ms` per step when run serially.
#[test]
#[ignore = "realtime_budget"]
fn aurora_curtain_256_rays_step() {
    let config = AuroraConfig {
        ray_count: 256,
        kp_index: 7.0,
        electron_energy_kev: 10.5,
        shear_rate: 1.05,
        span: 120.0,
        seed: 0x2560_A050,
    };
    let mut curtain =
        simbiguity_aurora::curtain::AuroraCurtainSim::new(config).expect("256-ray aurora curtain");
    curtain.apply(AuroraInput::TriggerSubstormPulse(1.5));
    // Warm up caches and branch predictors.
    for _ in 0..10 {
        curtain.step(Seconds(1.0 / 60.0));
    }

    let mut samples_ms = Vec::with_capacity(60);
    for _ in 0..60 {
        let t0 = Instant::now();
        curtain.step(Seconds(1.0 / 60.0));
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 2.0,
        "256-ray aurora curtain step p99 took {p99_ms:.3} ms (budget <= 2.0 ms)"
    );
}
