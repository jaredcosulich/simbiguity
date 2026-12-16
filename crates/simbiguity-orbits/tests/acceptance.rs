//! Acceptance tests for `simbiguity-orbits` verifying all 16 physical,
//! numerical, and performance acceptance values from the feature plan.

use std::f64::consts::{PI, TAU};
use std::time::Instant;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::{
    float::{abs, atan2, cos, sin, sin_cos, sqrt},
    Vec3,
};
use simbiguity_orbits::{
    areal_velocity, circular_speed, classify_resonance, elements_to_state, hohmann,
    l1_distance_from_secondary, period, resonant_angle, routh_stable, solve_kepler, BodyId,
    Elements, Integrator, ResonanceBehaviour, System, AU, DAY, GM_EARTH_MOON, GM_JUPITER, GM_SUN,
    JPL_J2000_PLANETS,
};

/// Kepler's third law for `a = 1 AU` around `GM_SUN` equals `365.2569 d ± 1e-6`.
#[test]
fn kepler_third_law_earth_period() {
    let mut sys = System::new(Integrator::Yoshida4);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    let v_circ = circular_speed(AU, GM_SUN);
    sys.add_body(1e-6, Vec3::new(AU, 0.0, 0.0), Vec3::new(0.0, v_circ, 0.0))
        .expect("earth");
    let el = sys.osculating_elements(BodyId(1)).expect("elements");
    let t_days = period(el.a, GM_SUN).expect("period") / DAY;
    let expected = 365.2569;
    let rel = abs(t_days - expected) / expected;
    assert!(
        rel < 1e-6,
        "Earth Kepler period = {t_days:.8} d (expected {expected:.4} d, rel = {rel:.2e})"
    );
}

/// Mean sidereal period of Earth measured from a 100-yr Sun+8-planet Yoshida4
/// integration matches the published sidereal year `365.256 d ± 0.01 d`.
#[test]
fn nbody_earth_sidereal_period() {
    let mut sys = System::solar_system_j2000();
    let dt = DAY;
    let total_days = (100.0 * 365.256) as usize;

    let mut prev_theta = {
        let r = sys.bodies()[3].pos - sys.bodies()[0].pos;
        atan2(r.y, r.x)
    };
    let mut unwrapped = prev_theta;
    let start_theta = unwrapped;

    for _ in 0..total_days {
        sys.step(Seconds(dt));
        let r = sys.bodies()[3].pos - sys.bodies()[0].pos;
        let theta = atan2(r.y, r.x);
        let mut d = theta - prev_theta;
        if d < -PI {
            d += TAU;
        } else if d > PI {
            d -= TAU;
        }
        unwrapped += d;
        prev_theta = theta;
    }

    let orbits = (unwrapped - start_theta) / TAU;
    let mean_period_days = (total_days as f64) / orbits;
    assert!(
        abs(mean_period_days - 365.256) <= 0.01,
        "100-yr N-body Earth sidereal period = {mean_period_days:.5} d (expected 365.256 ± 0.01 d)"
    );
}

/// Danby-accelerated Kepler equation solver achieves `|E − e sin E − M| <= 1e-14 rad`
/// across `e ∈ [0, 0.99]` and `M ∈ [0, 2π)`.
#[test]
fn kepler_equation_solver_accuracy() {
    let eccentricities = [0.0, 0.0167, 0.2056, 0.5, 0.85, 0.95, 0.99];
    let mut max_res = 0.0_f64;
    for &e in &eccentricities {
        for k in 0..200 {
            let m = (k as f64 / 200.0) * TAU;
            let ea = solve_kepler(m, e).expect("solve_kepler converges");
            let res = abs(ea - e * sin(ea) - m);
            if res > max_res {
                max_res = res;
            }
        }
    }
    let solar = System::solar_system_j2000();
    let merc = solar.osculating_elements(BodyId(1)).expect("mercury");
    let merc_ea = solve_kepler(merc.mean_anomaly, merc.e).expect("mercury kepler");
    max_res = max_res.max(abs(merc_ea - merc.e * sin(merc_ea) - merc.mean_anomaly));
    assert!(
        max_res <= 1e-14,
        "Kepler solver max residual {max_res:.3e} > 1e-14 rad"
    );
}

/// Symplectic KDK leapfrog sweeps equal areas in 12 equal time intervals on an
/// `e = 0.5` orbit with relative spread `<= 1e-12` (exact central-force angular momentum).
#[test]
fn equal_areas_in_equal_times() {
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

    let mut sys = System::new(Integrator::Leapfrog);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    sys.add_body(1e-6, r0, v0).expect("planet");

    let n_wedges = 12usize;
    let substeps = 40usize;
    let dt = t_orb / ((n_wedges * substeps) as f64);

    let mut areas = Vec::with_capacity(n_wedges);
    for _ in 0..n_wedges {
        let mut area = 0.0;
        for _ in 0..substeps {
            let r = sys.bodies()[1].pos - sys.bodies()[0].pos;
            let v = sys.bodies()[1].vel - sys.bodies()[0].vel;
            area += areal_velocity(r, v) * dt;
            sys.step(Seconds(dt));
        }
        areas.push(area);
    }

    let min_a = areas.iter().copied().fold(f64::INFINITY, f64::min);
    let max_a = areas.iter().copied().fold(0.0_f64, f64::max);
    let spread = (max_a - min_a) / max_a;
    assert!(
        spread <= 1e-12,
        "12-wedge equal-area relative spread = {spread:.3e} (> 1e-12)"
    );
}

/// Sun + 8 planets integrated for 1,000 years at `dt = 1 d` with Yoshida4 keeps
/// `max |ΔE / E₀| <= 1e-6` with no secular trend (`last_tenth_max <= 2 * first_tenth_max`).
#[test]
fn yoshida_energy_drift_solar_system() {
    let mut sys = System::solar_system_j2000();
    let e0 = sys.energy();
    let n_days = 365_250usize; // ~1,000 yr
    let sample_every = 365usize;
    let tenth = n_days / 10;

    let mut overall_max = 0.0_f64;
    let mut first_tenth_max = 0.0_f64;
    let mut last_tenth_max = 0.0_f64;

    for day in 1..=n_days {
        sys.step(Seconds(DAY));
        if day % sample_every == 0 {
            let err = abs((sys.energy() - e0) / e0);
            if err > overall_max {
                overall_max = err;
            }
            if day <= tenth && err > first_tenth_max {
                first_tenth_max = err;
            }
            if day > n_days - tenth && err > last_tenth_max {
                last_tenth_max = err;
            }
        }
    }

    assert!(
        overall_max <= 1e-6,
        "Yoshida4 1000-yr max |ΔE/E0| = {overall_max:.3e} (> 1e-6)"
    );
    assert!(
        last_tenth_max <= 2.0 * first_tenth_max.max(1e-13),
        "Yoshida4 showed secular drift: first-tenth max {first_tenth_max:.3e}, last-tenth max {last_tenth_max:.3e}"
    );
}

/// Teaching contrast: non-symplectic RK4 leaks energy monotonically over the
/// same Solar System run at a visibly higher drift rate than Yoshida4.
#[test]
fn rk4_energy_drifts_secularly() {
    let mut sys = System::solar_system_j2000();
    sys.set_integrator(Integrator::Rk4);
    let e0 = sys.energy();

    let mut checkpoints = Vec::new();
    // 20 years at dt = 2 d gives clean monotonic secular climb in milliseconds.
    let steps_per_block = 365usize; // 2 years per block
    for _ in 0..10 {
        for _ in 0..steps_per_block {
            sys.step(Seconds(2.0 * DAY));
        }
        checkpoints.push(abs((sys.energy() - e0) / e0));
    }

    assert!(checkpoints[0] > 0.0);
    for w in checkpoints.windows(2) {
        assert!(
            w[1] > w[0],
            "RK4 |ΔE/E0| did not grow monotonically: {:?}",
            checkpoints
        );
    }
    assert!(
        checkpoints[9] > 5.0 * checkpoints[0],
        "RK4 secular drift too small: start {:.3e}, end {:.3e}",
        checkpoints[0],
        checkpoints[9]
    );
}

/// Sun–Earth collinear L1 distance from Earth matches `1.4976e6 km ± 0.1%`.
#[test]
fn sun_earth_l1_distance() {
    let mu = GM_EARTH_MOON / (GM_SUN + GM_EARTH_MOON);
    let dist_km = l1_distance_from_secondary(mu, AU).expect("L1") / 1000.0;
    let expected_km = 1.4976e6;
    let rel = abs(dist_km - expected_km) / expected_km;
    assert!(
        rel <= 0.001,
        "Sun–Earth L1 = {dist_km:.2} km (expected {expected_km:.2} km ± 0.1%, rel = {rel:.4})"
    );
}

/// A Trojan placed 0.01 AU off Jupiter's L4 stays within `<= 20°` of 60° ahead
/// of Jupiter over 1,000 Jupiter orbits (Routh stable: `μ_J = 9.537e-4 < 0.03852`).
#[test]
fn jupiter_l4_trojan_stays_bound() {
    let mu = GM_JUPITER / (GM_SUN + GM_JUPITER);
    assert!(routh_stable(mu).expect("routh"));

    let a_j = JPL_J2000_PLANETS[4].a_au * AU;
    let gm_tot = GM_SUN + GM_JUPITER;
    let omega = sqrt(gm_tot / (a_j * a_j * a_j));
    let t_jup = TAU / omega;

    let mut sys = System::new(Integrator::Yoshida4);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    sys.add_body(
        GM_JUPITER,
        Vec3::new(a_j, 0.0, 0.0),
        Vec3::new(0.0, omega * a_j, 0.0),
    )
    .expect("jupiter");
    sys.shift_to_barycentre();

    // Place Trojan 0.01 AU radially offset from exact L4 (60° ahead of Jupiter).
    let (s60, c60) = sin_cos(PI / 3.0);
    let r_l4 = a_j + 0.01 * AU;
    let p_pos = sys.bodies()[0].pos + Vec3::new(r_l4 * c60, r_l4 * s60, 0.0);
    let v_mag = omega * a_j * (1.0 - 0.5 * (0.01 * AU / a_j));
    let p_vel = sys.bodies()[0].vel + Vec3::new(-v_mag * s60, v_mag * c60, 0.0);
    sys.add_test_particle(p_pos, p_vel).expect("trojan");

    let steps_per_orbit = 48usize;
    let dt = t_jup / (steps_per_orbit as f64);
    let mut max_dev_deg = 0.0_f64;

    for _ in 0..(1_000 * steps_per_orbit) {
        sys.step(Seconds(dt));
        let sun = sys.bodies()[0].pos;
        let rj = sys.bodies()[1].pos - sun;
        let rp = sys.particles()[0].pos - sun;
        let mut diff = (atan2(rp.y, rp.x) - (atan2(rj.y, rj.x) + PI / 3.0)) % TAU;
        if diff > PI {
            diff -= TAU;
        }
        if diff < -PI {
            diff += TAU;
        }
        let dev_deg = abs(diff).to_degrees();
        if dev_deg > max_dev_deg {
            max_dev_deg = dev_deg;
        }
    }

    assert!(
        max_dev_deg <= 20.0,
        "L4 Trojan drifted {max_dev_deg:.2}° (> 20°) over 1,000 Jupiter orbits"
    );
}

/// A test particle parked near collinear L1 escapes by `>= 0.1 AU` within 50 orbits.
#[test]
fn l1_parked_particle_escapes() {
    let a_j = JPL_J2000_PLANETS[4].a_au * AU;
    let mu = GM_JUPITER / (GM_SUN + GM_JUPITER);
    let gm_tot = GM_SUN + GM_JUPITER;
    let omega = sqrt(gm_tot / (a_j * a_j * a_j));
    let t_jup = TAU / omega;

    let mut sys = System::new(Integrator::Yoshida4);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    sys.add_body(
        GM_JUPITER,
        Vec3::new(a_j, 0.0, 0.0),
        Vec3::new(0.0, omega * a_j, 0.0),
    )
    .expect("jupiter");
    sys.shift_to_barycentre();

    let d_l1 = l1_distance_from_secondary(mu, a_j).expect("L1");
    let r_l1 = a_j - d_l1;
    let p_pos = sys.bodies()[0].pos + Vec3::new(r_l1 + 1e-4 * AU, 0.0, 0.0);
    let p_vel = sys.bodies()[0].vel + Vec3::new(0.0, omega * r_l1, 0.0);
    sys.add_test_particle(p_pos, p_vel).expect("l1 particle");

    let steps_per_orbit = 48usize;
    let dt = t_jup / (steps_per_orbit as f64);
    let mut max_disp_au = 0.0_f64;

    for _ in 0..(50 * steps_per_orbit) {
        sys.step(Seconds(dt));
        let sun = sys.bodies()[0].pos;
        let rj = sys.bodies()[1].pos - sun;
        let l1_now = sun + rj * ((rj.length() - d_l1) / rj.length());
        let disp_au = (sys.particles()[0].pos - l1_now).length() / AU;
        if disp_au > max_disp_au {
            max_disp_au = disp_au;
        }
    }

    assert!(
        max_disp_au >= 0.1,
        "L1 particle only displaced {max_disp_au:.4} AU (< 0.1 AU) in 50 orbits"
    );
}

/// Earth-to-Mars Hohmann transfer total `Δv = 5.594 ± 0.005 km/s`
/// (`Δv₁ ≈ 2.945 km/s`, `Δv₂ ≈ 2.649 km/s`).
#[test]
fn hohmann_earth_to_mars_dv() {
    let r1 = 1.000_002_61 * AU;
    let r2 = 1.523_710_34 * AU;
    let tr = hohmann(r1, r2, GM_SUN).expect("hohmann");
    let mut sys = System::new(Integrator::Yoshida4);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    sys.add_test_particle(
        Vec3::new(r1, 0.0, 0.0),
        Vec3::new(0.0, circular_speed(r1, GM_SUN) + tr.dv1, 0.0),
    )
    .expect("craft");
    let el = sys.particle_osculating_elements(0).expect("transfer el");
    assert!(abs(el.apoapsis() - r2) / r2 < 1e-12);
    let dv1 = tr.dv1 / 1000.0;
    let dv2 = tr.dv2 / 1000.0;
    let total = tr.total / 1000.0;
    assert!(abs(dv1 - 2.945) <= 0.005, "dv1 = {dv1:.4} km/s");
    assert!(abs(dv2 - 2.649) <= 0.005, "dv2 = {dv2:.4} km/s");
    assert!(abs(total - 5.594) <= 0.005, "total = {total:.4} km/s");
}

/// Earth-to-Mars Hohmann transfer half-ellipse time equals `258.87 ± 0.1 d`.
#[test]
fn hohmann_transfer_time() {
    let r1 = 1.000_002_61 * AU;
    let r2 = 1.523_710_34 * AU;
    let tr = hohmann(r1, r2, GM_SUN).expect("hohmann");
    let mut sys = System::new(Integrator::Yoshida4);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    sys.add_test_particle(
        Vec3::new(r1, 0.0, 0.0),
        Vec3::new(0.0, circular_speed(r1, GM_SUN) + tr.dv1, 0.0),
    )
    .expect("craft");
    let el = sys.particle_osculating_elements(0).expect("transfer el");
    let half_period_d = 0.5 * period(el.a, GM_SUN).expect("period") / DAY;
    let days = tr.transfer_time / DAY;
    assert!(abs(half_period_d - days) < 1e-9);
    assert!(
        abs(days - 258.87) <= 0.1,
        "Hohmann transfer time = {days:.3} d (expected 258.87 ± 0.1 d)"
    );
}

/// Integrating the `Δv₁` departure burn in a Sun-only gravitational field
/// carries the spacecraft to aphelion at `1.5237 ± 0.001 AU` at `t = 258.87 ± 0.5 d`.
#[test]
fn integrated_hohmann_arrives_at_mars_radius() {
    let r1 = 1.000_002_61 * AU;
    let r2 = 1.523_710_34 * AU;
    let tr = hohmann(r1, r2, GM_SUN).expect("hohmann");

    let mut sys = System::new(Integrator::Yoshida4);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    let v_launch = circular_speed(r1, GM_SUN) + tr.dv1;
    sys.add_test_particle(Vec3::new(r1, 0.0, 0.0), Vec3::new(0.0, v_launch, 0.0))
        .expect("craft");

    let dt = 0.25 * DAY;
    let mut max_r = 0.0_f64;
    let mut t_at_max_d = 0.0_f64;
    let n_steps = (270.0 / 0.25) as usize;

    for _ in 0..n_steps {
        sys.step(Seconds(dt));
        let r_au = sys.particles()[0].pos.length() / AU;
        if r_au > max_r {
            max_r = r_au;
            t_at_max_d = sys.time_s() / DAY;
        }
    }

    assert!(
        abs(max_r - 1.5237) <= 0.001,
        "Integrated aphelion = {max_r:.5} AU (expected 1.5237 ± 0.001 AU)"
    );
    assert!(
        abs(t_at_max_d - 258.87) <= 0.5,
        "Integrated aphelion time = {t_at_max_d:.2} d (expected 258.87 ± 0.5 d)"
    );
}

/// Mean Neptune–Pluto period ratio over 50,000 yr (outer planets + Pluto,
/// `dt = 30 d`) matches the 3:2 resonance (`1.500 ± 0.01`).
#[test]
fn neptune_pluto_period_ratio() {
    let mut sys = System::outer_solar_system_with_pluto_j2000();
    sys.set_integrator(Integrator::WisdomHolman);

    let dt = 30.0 * DAY;
    let total_steps = ((50_000.0 * 365.25) / 30.0) as usize;
    let nep_idx = 4usize;
    let plu_idx = 5usize;

    let mut prev_n = atan2(sys.bodies()[nep_idx].pos.y, sys.bodies()[nep_idx].pos.x);
    let mut prev_p = atan2(sys.bodies()[plu_idx].pos.y, sys.bodies()[plu_idx].pos.x);
    let mut total_n = 0.0_f64;
    let mut total_p = 0.0_f64;

    for _ in 0..total_steps {
        sys.step(Seconds(dt));
        let sun = sys.bodies()[0].pos;
        let rn = sys.bodies()[nep_idx].pos - sun;
        let rp = sys.bodies()[plu_idx].pos - sun;
        let tn = atan2(rn.y, rn.x);
        let tp = atan2(rp.y, rp.x);

        let mut dn = tn - prev_n;
        if dn < -PI {
            dn += TAU;
        } else if dn > PI {
            dn -= TAU;
        }
        let mut dp = tp - prev_p;
        if dp < -PI {
            dp += TAU;
        } else if dp > PI {
            dp -= TAU;
        }
        total_n += dn;
        total_p += dp;
        prev_n = tn;
        prev_p = tp;
    }

    let ratio = total_n / total_p;
    assert!(
        abs(ratio - 1.500) <= 0.01,
        "50,000-yr Neptune/Pluto mean-motion ratio = {ratio:.4} (expected 1.500 ± 0.01)"
    );
}

/// Over 50,000 yr of outer-planet integration, Pluto's resonant angle
/// `φ = 3λ_P − 2λ_N − ϖ_P` never circulates and librates about `180°` with
/// half-amplitude `<= 120°` (published ≈ 80–90°).
#[test]
fn pluto_resonant_angle_librates() {
    let mut sys = System::outer_solar_system_with_pluto_j2000();
    sys.set_integrator(Integrator::WisdomHolman);

    let dt = 30.0 * DAY;
    let total_steps = ((50_000.0 * 365.25) / 30.0) as usize;
    let sample_every = 120usize; // ~10 yr
    let mut phi_samples = Vec::with_capacity(total_steps / sample_every + 2);

    for step in 0..total_steps {
        if step % sample_every == 0 {
            let el_n = sys.osculating_elements(BodyId(4)).expect("Neptune");
            let el_p = sys.osculating_elements(BodyId(5)).expect("Pluto");
            let phi = resonant_angle(
                2,
                1,
                el_n.mean_longitude(),
                el_p.mean_longitude(),
                el_p.longitude_of_periapsis(),
            );
            phi_samples.push(phi);
        }
        sys.step(Seconds(dt));
    }

    match classify_resonance(&phi_samples).expect("classify") {
        ResonanceBehaviour::Librating {
            center_rad,
            half_amplitude_rad,
        } => {
            let center_deg = center_rad.to_degrees();
            let half_amp_deg = half_amplitude_rad.to_degrees();
            assert!(
                abs(center_deg - 180.0) < 25.0,
                "Resonant angle center = {center_deg:.1}° (expected ~180°)"
            );
            assert!(
                half_amp_deg <= 120.0,
                "Resonant angle half-amplitude = {half_amp_deg:.1}° (> 120°)"
            );
        }
        ResonanceBehaviour::Circulating => {
            panic!("Pluto 3:2 resonant angle circulated instead of librating");
        }
    }
}

/// `Snapshot` capture, advance, restore, and replay yields a bit-exact
/// fingerprint difference of `0`.
#[test]
fn orbits_snapshot_bit_exact() {
    let mut sys = System::solar_system_j2000();
    sys.seed_trojan_swarm(BodyId(0), BodyId(5), 32, true, 0.05 * AU)
        .expect("trojans");
    for _ in 0..10 {
        sys.step(Seconds(DAY));
    }

    let snap = sys.snapshot();
    for _ in 0..100 {
        sys.step(Seconds(DAY));
    }
    let first = sys.fingerprint();

    sys.restore(&snap);
    for _ in 0..100 {
        sys.step(Seconds(DAY));
    }
    let second = sys.fingerprint();

    assert_ne!(first, 0);
    assert_eq!(
        first ^ second,
        0,
        "snapshot replay hash difference non-zero"
    );
    let _ = cos(0.0);
}

/// Real-time budget: 9 massive bodies (Sun + 8 planets) + 1,000 test
/// particles stepped once with Yoshida4 runs in `<= 2.0 ms`.
#[test]
#[ignore = "realtime_budget"]
fn orbits_1000_particles_step() {
    let mut sys = System::solar_system_j2000();
    sys.seed_asteroid_belt(BodyId(0), 1_000, 2.0 * AU, 3.5 * AU, 0.12)
        .expect("1000 particles");
    // Warm up caches.
    sys.step(Seconds(DAY));

    let mut samples_ms = Vec::with_capacity(25);
    for _ in 0..25 {
        let t0 = Instant::now();
        sys.step(Seconds(DAY));
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((samples_ms.len() * 99) / 100).min(samples_ms.len() - 1);
    let p99_ms = samples_ms[p99_idx];
    assert!(
        p99_ms <= 2.0,
        "9 bodies + 1000 particles Yoshida4 step p99 = {p99_ms:.3} ms (budget <= 2.0 ms)"
    );
}
