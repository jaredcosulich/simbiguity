//! Acceptance tests for `simbiguity-aurora` pinning magnetospheric dipole
//! physics, symplectic Boris energy conservation, pitch-angle loss cone,
//! collisional quenching altitude separation, bit-exact curtain determinism,
//! and real-time stepping budget.

use std::f64::consts::PI;
use std::time::Instant;

use simbiguity_aurora::{
    AuroraConfig, AuroraInput, ChargedParticle, DipoleField, TrajectoryOutcome,
    DEFAULT_ATMOSPHERE_ALT_KM, ELECTRON_CHARGE_OVER_MASS, ELECTRON_MASS_KG,
};
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;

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

/// Builds an electron at the origin with initial velocity `vel_m_s` for
/// uniform-field Boris rotation and `E x B` drift tests.
fn uniform_field_electron(vel_m_s: Vec3) -> ChargedParticle {
    ChargedParticle {
        pos_m: Vec3::ZERO,
        vel_m_s,
        charge_over_mass: ELECTRON_CHARGE_OVER_MASS,
        mass_kg: ELECTRON_MASS_KG,
    }
}

/// In a uniform magnetic field (`B` along `+z`, `E = 0`) with `omega * dt = 0.3`,
/// the Boris Cayley rotation turns `v_perp` by exactly `2 * atan(omega * dt / 2)`
/// per step while leaving `v_z` invariant.
#[test]
fn boris_uniform_field_turns_by_two_atan_half_omega_dt() {
    let b = Vec3::new(0.0, 0.0, 1.0e-4);
    let omega = ELECTRON_CHARGE_OVER_MASS.abs() * b.z;
    let omega_dt = 0.3;
    let dt = omega_dt / omega;
    let expected_turn = 2.0 * (0.5 * omega_dt).atan();
    assert!(
        (expected_turn - 0.29777).abs() < 1e-5,
        "2*atan(0.15) should match the plan reference 0.29777 rad to 5 decimals (got {expected_turn:.8})"
    );

    let mut particle = uniform_field_electron(Vec3::new(1.0e6, 0.0, 5.0e5));

    for step in 0..100 {
        let prev = particle.vel_m_s;
        particle.step_boris_with_fields(Vec3::ZERO, b, dt);
        let next = particle.vel_m_s;
        let turn = (prev.x * next.y - prev.y * next.x).atan2(prev.x * next.x + prev.y * next.y);
        assert!(
            (turn - expected_turn).abs() <= 1e-12,
            "step {step}: Boris turn {turn:.15} rad differed from 2*atan(0.15) = {expected_turn:.15} rad by {:.3e}",
            (turn - expected_turn).abs()
        );
        assert!(
            (next.z - prev.z).abs() <= 1e-12,
            "step {step}: parallel velocity v_z drifted from {:.12} to {:.12}",
            prev.z,
            next.z
        );
    }
}

/// In crossed uniform electric (`E` along `+x`) and magnetic (`B` along `+z`)
/// fields, the guiding-centre displacement over 50 numerical gyroperiods
/// divided by elapsed time equals `E x B / B^2` to floating-point precision.
#[test]
fn boris_e_cross_b_drift_matches_e_over_b() {
    let b = Vec3::new(0.0, 0.0, 1.0e-4);
    let e = Vec3::new(10.0, 0.0, 0.0);
    let expected_drift = e.cross(b) * (1.0 / b.dot(b));
    let expected_speed = e.x / b.z;

    let omega = ELECTRON_CHARGE_OVER_MASS.abs() * b.z;
    let steps_per_gyroperiod = 32usize;
    let gyroperiods = 50usize;
    let total_steps = gyroperiods * steps_per_gyroperiod;
    // Choose dt so one Boris rotation is exactly 2*pi / steps_per_gyroperiod.
    let dt = 2.0 * (PI / steps_per_gyroperiod as f64).tan() / omega;

    let mut particle = uniform_field_electron(Vec3::new(2.0e5, 1.0e5, 0.0));

    for _ in 0..total_steps {
        particle.step_boris_with_fields(e, b, dt);
    }

    let elapsed_s = total_steps as f64 * dt;
    let measured_drift = particle.pos_m * (1.0 / elapsed_s);
    let ratio = measured_drift.dot(expected_drift) / expected_drift.dot(expected_drift);
    let rel_vec_err = (measured_drift - expected_drift).length() / expected_speed;

    assert!(
        (ratio - 1.0).abs() <= 1e-9,
        "E x B drift ratio {ratio:.12} differed from 1.0 by {:.3e} (measured {measured_drift:?}, expected {expected_drift:?})",
        (ratio - 1.0).abs()
    );
    assert!(
        rel_vec_err <= 1e-9,
        "E x B drift vector relative error {rel_vec_err:.3e} exceeded 1e-9 (measured {measured_drift:?}, expected {expected_drift:?})"
    );
}

/// Launches an equatorial electron on `l_shell` with kinetic energy `energy_kev`
/// and equatorial pitch angle `pitch_deg` degrees.
fn equatorial_electron_deg(
    dipole: &DipoleField,
    l_shell: f64,
    energy_kev: f64,
    pitch_deg: f64,
) -> ChargedParticle {
    ChargedParticle::electron_at_equator(dipole, l_shell, energy_kev, pitch_deg.to_radians())
        .expect("valid equatorial electron")
}

/// Traced mirror latitudes from `trace_mirror_or_precipitate` on `L = 4.5` at
/// equatorial pitch angles `30°`, `45°`, and `60°` match the analytical dipole
/// mirror latitude `DipoleField::mirror_latitude_rad` within `±0.2°`.
#[test]
fn traced_mirror_latitude_matches_dipole_formula() {
    let dipole = DipoleField::earth();
    let l_shell = 4.5;
    let energy_kev = 5.0;

    for pitch_deg in [30.0_f64, 45.0, 60.0] {
        let pitch_rad = pitch_deg.to_radians();
        let analytic_lat_rad = dipole
            .mirror_latitude_rad(pitch_rad)
            .expect("valid analytical mirror latitude");
        let mut particle = equatorial_electron_deg(&dipole, l_shell, energy_kev, pitch_deg);

        match particle.trace_mirror_or_precipitate(
            &dipole,
            DEFAULT_ATMOSPHERE_ALT_KM,
            0.12,
            2_000_000,
        ) {
            TrajectoryOutcome::Mirrored { max_lat_rad, .. } => {
                let diff_deg = (max_lat_rad - analytic_lat_rad).to_degrees();
                let expected_diff_deg = 0.0;
                assert!(
                    (diff_deg - expected_diff_deg).abs() <= 0.2,
                    "pitch {pitch_deg}°: traced mirror latitude {:.4}° differed from analytic {:.4}° by {diff_deg:+.4}° (> 0.2°)",
                    max_lat_rad.to_degrees(),
                    analytic_lat_rad.to_degrees()
                );
            }
            other => {
                panic!("pitch {pitch_deg}° on L = {l_shell}: expected Mirrored, got {other:?}");
            }
        }
    }
}

/// Hamlin (1961) / Schulz–Lanzerotti (1974) dipole bounce-period approximation
/// `T_b = (4 L R_E / v) * (1.3802 - 0.3198 * (y + sqrt(y)))`, `y = sin(alpha_eq)`.
fn dipole_bounce_period_s(l_shell: f64, radius_m: f64, speed_m_s: f64, pitch_eq_rad: f64) -> f64 {
    let y = pitch_eq_rad.sin();
    (4.0 * l_shell * radius_m / speed_m_s) * (1.3802 - 0.3198 * (y + y.sqrt()))
}

/// Steps a trapped equatorial electron with adaptive gyro-phase Boris steps and
/// returns the average time between `bounces` successive northward equatorial
/// crossings (linearly interpolated in `z`).
fn measure_northward_bounce_period_s(
    dipole: &DipoleField,
    particle: &mut ChargedParticle,
    bounces: usize,
    phase_per_step: f64,
    max_steps: usize,
) -> f64 {
    let target_crossings = bounces + 1;
    let mut t_s = 0.0_f64;
    // Particle launches on the equator (z = 0) moving northward (v_z > 0).
    let mut crossings_s = Vec::with_capacity(target_crossings);
    crossings_s.push(0.0);

    for _ in 0..max_steps {
        let prev_z = particle.pos_m.z;
        let prev_t = t_s;
        let omega = particle.gyrofrequency_rad_s(dipole);
        let dt = phase_per_step / omega;
        particle.step_boris(dipole, dt);
        t_s += dt;
        let curr_z = particle.pos_m.z;

        if prev_z < 0.0 && curr_z >= 0.0 && particle.vel_m_s.z > 0.0 {
            let frac = -prev_z / (curr_z - prev_z);
            crossings_s.push(prev_t + frac * dt);
            if crossings_s.len() == target_crossings {
                break;
            }
        }
    }

    assert_eq!(
        crossings_s.len(),
        target_crossings,
        "expected {bounces} completed bounces ({target_crossings} northward crossings), recorded {}",
        crossings_s.len()
    );

    crossings_s.windows(2).map(|w| w[1] - w[0]).sum::<f64>() / bounces as f64
}

/// A trapped 5 keV electron on `L = 4.5` bounces between northern and southern
/// mirror points with the dipole-theory period
/// `T_b = (4 L R_E / v) * (1.3802 - 0.3198 * (y + sqrt(y)))`, `y = sin(alpha_eq)`
/// (Hamlin et al. 1961; Schulz & Lanzerotti 1974), within `±1.5%` at both
/// `35°` and `60°` equatorial pitch angles.
#[test]
fn trapped_electron_bounce_period_matches_dipole_theory() {
    let dipole = DipoleField::earth();
    let l_shell = 4.5;
    let energy_kev = 5.0;

    for pitch_deg in [35.0_f64, 60.0] {
        let pitch_rad = pitch_deg.to_radians();
        let mut particle = equatorial_electron_deg(&dipole, l_shell, energy_kev, pitch_deg);
        let theory_period_s =
            dipole_bounce_period_s(l_shell, dipole.radius_m, particle.speed_m_s(), pitch_rad);
        let avg_period_s =
            measure_northward_bounce_period_s(&dipole, &mut particle, 3, 0.12, 15_000_000);
        let ratio = avg_period_s / theory_period_s;
        let rel_err = (ratio - 1.0).abs();

        assert!(
            rel_err <= 0.015,
            "pitch {pitch_deg}°: measured bounce period {avg_period_s:.4} s vs dipole theory {theory_period_s:.4} s (ratio {ratio:.5}, rel err {:.3}% > 1.5%)",
            rel_err * 100.0
        );
        if (pitch_deg - 35.0).abs() < 1e-9 {
            let expected_35_s = 2.61;
            let rel_35_err = (avg_period_s - expected_35_s).abs() / expected_35_s;
            assert!(
                rel_35_err <= 0.015,
                "pitch 35°: measured bounce period {avg_period_s:.4} s differed from {expected_35_s} s by {:.3}% (> 1.5%)",
                rel_35_err * 100.0
            );
        }
    }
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
