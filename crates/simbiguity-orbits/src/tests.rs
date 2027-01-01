use alloc::vec::Vec;
use core::f64::consts::{PI, TAU};

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{
    float::{abs, cos, sin, sqrt},
    Vec3,
};

use crate::{
    areal_velocity, circular_speed, classify_resonance, elements_to_state, hohmann,
    jacobi_constant, kozai_constant, kozai_max_eccentricity, l1_distance_from_secondary,
    lagrange_points, period, period_ratio, propagate_universal, resonant_angle, routh_stable,
    solve_kepler, state_to_elements, stumpff_c, stumpff_s, synodic_period, vis_viva, wrap_two_pi,
    BodyId, Elements, Integrator, OrbitsError, Planet, ResonanceBehaviour, System, SystemInput,
    TestParticleId, AU, DAY, GM_EARTH, GM_JUPITER, GM_SUN, JPL_J2000_PLANETS,
    KOZAI_CRITICAL_INCLINATION_RAD, ROUTH_CRITICAL_MU,
};

/// `wrap_two_pi` maps positive, negative, and multi-turn angles into `[0, 2π)`.
#[test]
fn wrap_two_pi_normalises_angles() {
    assert_eq!(wrap_two_pi(0.0), 0.0);
    assert!(abs(wrap_two_pi(-0.25) - (TAU - 0.25)) < 1e-15);
    assert!(abs(wrap_two_pi(3.0 * TAU + 0.5) - 0.5) < 1e-14);
}

/// Elements ↔ Cartesian state conversion round-trips for inclined eccentric orbits.
#[test]
fn elements_state_round_trip() {
    let el = Elements {
        a: 2.3 * AU,
        e: 0.24,
        i: 0.31,
        omega_asc: 1.9,
        omega_peri: 2.7,
        mean_anomaly: 4.1,
    };
    let (r, v) = elements_to_state(&el, GM_SUN).expect("valid elements");
    let back = state_to_elements(r, v, GM_SUN).expect("valid state");
    assert!(abs(el.periapsis() - el.a * (1.0 - el.e)) < 1e-6);
    assert!(abs(el.apoapsis() - el.a * (1.0 + el.e)) < 1e-6);
    assert!(abs(back.a - el.a) / el.a < 1e-13);
    assert!(abs(back.e - el.e) < 1e-13);
    assert!(abs(back.i - el.i) < 1e-13);
    assert!(abs(back.omega_asc - el.omega_asc) < 1e-12);
    assert!(abs(back.omega_peri - el.omega_peri) < 1e-12);
    assert!(abs(back.mean_anomaly - el.mean_anomaly) < 1e-12);
}

/// Stumpff `C(z)` and `S(z)` are continuous across `z = 0` and match exact limits.
#[test]
fn stumpff_functions_continuous_near_zero() {
    assert!(abs(stumpff_c(0.0) - 0.5) < 1e-15);
    assert!(abs(stumpff_s(0.0) - 1.0 / 6.0) < 1e-15);
    assert!(abs(stumpff_c(1e-2 + 1e-7) - stumpff_c(1e-2 - 1e-7)) < 1e-7);
    assert!(abs(stumpff_s(-1e-2 + 1e-7) - stumpff_s(-1e-2 - 1e-7)) < 1e-7);
}

/// `propagate_universal` returns to the exact starting state after one full period
/// and handles hyperbolic escape trajectories without error.
#[test]
fn propagate_universal_elliptic_and_hyperbolic() {
    let el = Elements {
        a: 1.5 * AU,
        e: 0.45,
        i: 0.2,
        omega_asc: 0.5,
        omega_peri: 1.1,
        mean_anomaly: 0.7,
    };
    let (r0, v0) = elements_to_state(&el, GM_SUN).expect("elliptic");
    let t_orb = period(el.a, GM_SUN).expect("period");
    let (r1, v1) = propagate_universal(r0, v0, GM_SUN, t_orb).expect("one orbit");
    assert!((r1 - r0).length() / el.a < 1e-13);
    assert!((v1 - v0).length() / v0.length() < 1e-13);

    // Hyperbolic flyby: v > v_esc at 1 AU.
    let rh0 = Vec3::new(AU, 0.0, 0.0);
    let vh0 = Vec3::new(0.0, 55_000.0, 0.0);
    let (rh1, vh1) = propagate_universal(rh0, vh0, GM_SUN, 10.0 * DAY).expect("hyperbolic");
    assert!(rh1.length() > AU);
    let (rh_back, vh_back) = propagate_universal(rh1, vh1, GM_SUN, -10.0 * DAY).expect("reverse");
    assert!((rh_back - rh0).length() / AU < 1e-12);
    assert!((vh_back - vh0).length() / vh0.length() < 1e-12);
}

/// `vis_viva` and `areal_velocity` match circular-orbit identities and reject bad inputs.
#[test]
fn vis_viva_and_areal_velocity_identities() {
    let v_circ = circular_speed(AU, GM_SUN);
    let v_vv = vis_viva(AU, AU, GM_SUN).expect("circular vis_viva");
    assert!(abs(v_circ - v_vv) < 1e-12);

    let v_esc = vis_viva(AU, f64::INFINITY, GM_SUN).expect("parabolic escape");
    assert!(abs(v_esc - sqrt(2.0) * v_circ) < 1e-9);

    let h_half = areal_velocity(Vec3::new(AU, 0.0, 0.0), Vec3::new(0.0, v_circ, 0.0));
    assert!(abs(h_half - 0.5 * AU * v_circ) / (0.5 * AU * v_circ) < 1e-14);

    assert!(matches!(
        period(-1.0, GM_SUN),
        Err(OrbitsError::InvalidSemiMajorAxis(_))
    ));
    assert!(matches!(
        solve_kepler(1.0, 1.0),
        Err(OrbitsError::InvalidEccentricity(_))
    ));
}

/// JPL J2000 planetary table covers all 9 bodies with finite positive elements.
#[test]
fn jpl_j2000_table_valid_for_all_planets() {
    assert_eq!(JPL_J2000_PLANETS.len(), 9);
    let all = [
        Planet::Mercury,
        Planet::Venus,
        Planet::Earth,
        Planet::Mars,
        Planet::Jupiter,
        Planet::Saturn,
        Planet::Uranus,
        Planet::Neptune,
        Planet::Pluto,
    ];
    for p in all {
        let rec = &JPL_J2000_PLANETS[p as usize];
        let el0 = rec.elements_j2000();
        let el1 = rec.elements_at_centuries(0.25);
        assert!(el0.a > 0.0 && el0.e >= 0.0 && el0.e < 1.0);
        assert!(el1.a > 0.0 && el1.e >= 0.0 && el1.e < 1.0);
    }
}

/// Lagrange points L1–L5 satisfy collinear/equilateral geometry and Routh's threshold.
#[test]
fn lagrange_points_and_jacobi_integral() {
    let mu = GM_JUPITER / (GM_SUN + GM_JUPITER);
    assert!(routh_stable(mu).expect("valid mu"));
    assert!(!routh_stable(ROUTH_CRITICAL_MU + 0.001).expect("valid mu"));

    let lp = lagrange_points(mu).expect("lagrange points");
    assert!(lp.l3.x < -0.9 && lp.l1.x > 0.0 && lp.l1.x < 1.0 - mu && lp.l2.x > 1.0 - mu);
    let r_l4_p1 = (lp.l4 - Vec3::new(-mu, 0.0, 0.0)).length();
    let r_l4_p2 = (lp.l4 - Vec3::new(1.0 - mu, 0.0, 0.0)).length();
    assert!(abs(r_l4_p1 - 1.0) < 1e-14);
    assert!(abs(r_l4_p2 - 1.0) < 1e-14);

    let c_l4 = jacobi_constant(mu, lp.l4, Vec3::ZERO).expect("jacobi at L4");
    assert!(abs(c_l4 - (3.0 - mu + mu * mu)) < 1e-12);
    assert!(l1_distance_from_secondary(0.0, AU).is_err());
}

/// Hohmann transfer and synodic period handle outbound, inbound, and invalid radii.
#[test]
fn hohmann_and_synodic_period_cases() {
    let out = hohmann(AU, 1.523_710_34 * AU, GM_SUN).expect("Earth->Mars");
    let back = hohmann(1.523_710_34 * AU, AU, GM_SUN).expect("Mars->Earth");
    assert!(abs(out.total - back.total) < 1e-6);
    assert!(abs(out.transfer_time - back.transfer_time) < 1e-6);

    let t_e = period(AU, GM_SUN).expect("T_E");
    let t_m = period(1.523_710_34 * AU, GM_SUN).expect("T_M");
    let syn_d = synodic_period(t_e, t_m).expect("synodic") / DAY;
    assert!(abs(syn_d - 779.94) < 1.0);
    assert!(synodic_period(t_e, t_e).is_err());
    let zero = hohmann(AU, AU, GM_SUN).expect("same orbit");
    assert_eq!(zero.total, 0.0);
    assert!(hohmann(-AU, AU, GM_SUN).is_err());
}

/// Resonance classifier distinguishes libration about `π` from full circulation.
#[test]
fn resonance_classifier_librating_vs_circulating() {
    let r = period_ratio(39.48 * AU, 30.07 * AU).expect("period ratio");
    assert!(abs(r - 1.505) < 0.02);

    let lib: Vec<f64> = (0..100)
        .map(|k| wrap_two_pi(PI + 1.2 * sin(k as f64 * 0.2)))
        .collect();
    match classify_resonance(&lib).expect("librating") {
        ResonanceBehaviour::Librating {
            center_rad,
            half_amplitude_rad,
        } => {
            assert!(abs(center_rad - PI) < 0.1);
            assert!(abs(half_amplitude_rad - 1.2) < 0.05);
        }
        ResonanceBehaviour::Circulating => panic!("expected libration"),
    }

    let circ: Vec<f64> = (0..100).map(|k| wrap_two_pi(k as f64 * 0.25)).collect();
    assert_eq!(
        classify_resonance(&circ).expect("circulating"),
        ResonanceBehaviour::Circulating
    );
    assert!(abs(resonant_angle(2, 1, 0.0, PI / 3.0, 0.0) - PI) < 1e-14);
}

/// `System` supports `Simulation::apply`, `point` queries, asteroid seeding,
/// Wisdom–Holman stepping, and rejects invalid inputs cleanly.
#[test]
fn system_simulation_apply_queries_and_wisdom_holman() {
    let mut sys = System::solar_system_j2000();
    let (r_cm, v_cm) = sys.barycentre();
    assert!(r_cm.length() < 1e-2);
    assert!(v_cm.length() < 1e-9);

    sys.apply(SystemInput::SetIntegrator(Integrator::WisdomHolman));
    assert_eq!(sys.integrator(), Integrator::WisdomHolman);

    let added = sys
        .seed_asteroid_belt(BodyId(0), 16, 2.2 * AU, 3.2 * AU, 0.1)
        .expect("belt");
    assert_eq!(added, 16);
    assert_eq!(sys.particles().len(), 16);

    let p0 = sys
        .particle_osculating_elements(crate::TestParticleId(0))
        .expect("particle el");
    assert!(p0.a >= 2.1 * AU && p0.a <= 3.3 * AU);
    assert_eq!(BodyId(3).index(), 3);
    assert_eq!(crate::TestParticleId(0).index(), 0);
    assert!(sys.test_particle(crate::TestParticleId(0)).is_some());
    assert!(sys.test_particle(crate::TestParticleId(99)).is_none());
    assert!(sys
        .particle_osculating_elements(crate::TestParticleId(99))
        .is_err());

    let e0 = sys.energy();
    for _ in 0..30 {
        sys.try_step(Seconds(DAY)).expect("wh step");
    }
    assert!(abs((sys.energy() - e0) / e0) < 1e-6);

    let earth_now = sys.position_of(BodyId(3), sys.time_s()).expect("now");
    let earth_later = sys
        .position_of(BodyId(3), sys.time_s() + 10.0 * DAY)
        .expect("later");
    assert!((earth_later - earth_now).length() > 1e10);

    // Apply impulse to a body and particle, then verify Snapshot restore resets both.
    let snap = sys.snapshot();
    assert_eq!(
        snap.as_slice().len(),
        sys.bodies().len() * 7 + sys.particles().len() * 6
    );
    sys.apply(SystemInput::ApplyParticleImpulse {
        index: 0,
        dv: Vec3::new(100.0, 0.0, 0.0),
    });
    sys.apply(SystemInput::AddParticle {
        pos: Vec3::new(AU, 0.0, 0.0),
        vel: Vec3::new(0.0, circular_speed(AU, GM_SUN), 0.0),
    });
    assert_eq!(sys.particles().len(), 17);
    sys.restore(&snap);
    assert_eq!(sys.particles().len(), 16);

    assert!(sys.try_step(Seconds(0.0)).is_err());
    assert!(sys.try_step(Seconds(-DAY)).is_err());
    assert!(sys.add_body(-GM_EARTH, Vec3::ZERO, Vec3::ZERO).is_err());
    let _ = cos(0.0);
}

/// Covers `solar_system_with_pluto_j2000`, `angular_momentum`, `bodies_mut`,
/// and `clear_test_particles` directly.
#[test]
fn system_pluto_preset_angular_momentum_and_mutators() {
    let mut sys = System::solar_system_with_pluto_j2000();
    assert_eq!(sys.bodies().len(), 10);
    let l0 = sys.angular_momentum();
    assert!(l0.length() > 0.0);
    for _ in 0..10 {
        sys.step(Seconds(DAY));
    }
    let l1 = sys.angular_momentum();
    assert!((l1 - l0).length() / l0.length() < 1e-12);

    // Exercise bodies_mut and clear_test_particles directly.
    let before_gm = sys.bodies()[0].gm;
    sys.bodies_mut()[0].gm = before_gm;
    sys.add_test_particle(Vec3::new(AU, 0.0, 0.0), Vec3::new(0.0, 29_780.0, 0.0))
        .expect("particle");
    assert_eq!(sys.particles().len(), 1);
    sys.clear_test_particles();
    assert!(sys.particles().is_empty());
}

/// Verifies `WisdomHolman` uses exact universal-variable Kepler propagation for
/// a single central body plus massless test particle (instead of falling back to
/// leapfrog), while still safely falling back on empty or particle-free 1-body systems.
#[test]
fn wisdom_holman_handles_single_central_body_and_fallbacks() {
    // 1 central body + 1 eccentric test particle -> exact Kepler drift.
    let el = Elements {
        a: AU,
        e: 0.5,
        i: 0.0,
        omega_asc: 0.0,
        omega_peri: 0.0,
        mean_anomaly: 0.0,
    };
    let t_orb = period(el.a, GM_SUN).expect("period");
    let (r0, v0) = elements_to_state(&el, GM_SUN).expect("state");
    let (r_exact, _) = propagate_universal(r0, v0, GM_SUN, t_orb).expect("exact");

    let mut sys = System::new(Integrator::WisdomHolman);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    sys.add_test_particle(r0, v0).expect("particle");
    let dt = t_orb / 32.0;
    for _ in 0..32 {
        sys.try_step(Seconds(dt)).expect("wh step");
    }
    let rel_err = (sys.particles()[0].pos - sys.bodies()[0].pos - r_exact).length() / el.a;
    assert!(
        rel_err <= 1e-12,
        "WisdomHolman single-body + particle drifted {rel_err:.3e} (> 1e-12)"
    );

    // 1 central body, 0 particles -> linear drift fallback without error.
    let mut solo = System::new(Integrator::WisdomHolman);
    solo.add_body(GM_SUN, Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0))
        .expect("solo sun");
    solo.try_step(Seconds(100.0)).expect("solo step");
    assert!(abs(solo.bodies()[0].pos.x - 1000.0) < 1e-12);

    // 0 bodies, 0 particles -> no-op fallback without panic.
    let mut empty = System::new(Integrator::WisdomHolman);
    empty.try_step(Seconds(100.0)).expect("empty step");
}

/// Verifies `kozai_max_eccentricity`, `kozai_constant`, and `planet_in_binary_kozai`
/// across sub-critical, critical, high-inclination, retrograde, and invalid inputs.
#[test]
fn kozai_formulas_and_binary_preset_validation() {
    assert_eq!(kozai_max_eccentricity(0.0), 0.0);
    assert_eq!(kozai_max_eccentricity(35.0_f64.to_radians()), 0.0);
    assert!(kozai_max_eccentricity(KOZAI_CRITICAL_INCLINATION_RAD) < 1e-7);
    assert!(abs(kozai_max_eccentricity(50.0_f64.to_radians()) - 0.558_01) < 1e-4);
    assert!(abs(kozai_max_eccentricity(65.0_f64.to_radians()) - 0.838_05) < 1e-4);
    assert!(abs(kozai_max_eccentricity(115.0_f64.to_radians()) - 0.838_05) < 1e-4);
    assert_eq!(kozai_max_eccentricity(f64::NAN), 0.0);

    let k65 = kozai_constant(0.0, 65.0_f64.to_radians());
    assert!(abs(k65 - cos(65.0_f64.to_radians())) < 1e-15);
    assert_eq!(kozai_constant(1.5, 0.5), 0.0);

    let sys = System::planet_in_binary_kozai(65.0_f64.to_radians(), Integrator::Yoshida4)
        .expect("valid Kozai binary");
    assert_eq!(sys.bodies().len(), 2);
    assert_eq!(sys.particles().len(), 1);
    let (r_cm, v_cm) = sys.barycentre();
    assert!(r_cm.length() < 1e-12 * AU);
    assert!(v_cm.length() < 1e-9);
    let el = sys
        .particle_osculating_elements(TestParticleId(0))
        .expect("particle elements");
    assert!(abs(el.a - AU) / AU < 1e-12);
    assert!(abs(el.e - 0.01) < 1e-12);
    assert!(abs(el.i.to_degrees() - 65.0) < 1e-10);

    assert!(System::planet_in_binary_kozai(-0.1, Integrator::Yoshida4).is_err());
    assert!(System::planet_in_binary_kozai(PI + 0.1, Integrator::Yoshida4).is_err());
    assert!(System::planet_in_binary_kozai(f64::NAN, Integrator::Yoshida4).is_err());
}
