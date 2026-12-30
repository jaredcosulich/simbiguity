//! Shared setup and measurement helpers for `simbiguity-orbits` acceptance tests.

#![allow(dead_code)]

use std::f64::consts::{PI, TAU};

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{
    float::{abs, atan2, sin_cos, sqrt},
    Vec3,
};
use simbiguity_orbits::{
    circular_speed, elements_to_state, hohmann, l1_distance_from_secondary, period,
    propagate_universal, resonant_angle, BodyId, Elements, HohmannTransfer, Integrator, System, AU,
    DAY, GM_JUPITER, GM_SUN, JPL_J2000_PLANETS,
};

/// Wraps an angular step `d` into `[-π, π]`.
pub fn unwrap_angle_delta(mut d: f64) -> f64 {
    if d < -PI {
        d += TAU;
    } else if d > PI {
        d -= TAU;
    }
    d
}

/// Integrates a Sun+planets system for `total_days` at step `dt` and returns
/// the mean sidereal period (in days) of `body_idx` relative to body 0.
pub fn measure_mean_period_days(
    sys: &mut System,
    body_idx: usize,
    total_days: usize,
    dt: f64,
) -> f64 {
    let mut prev_theta = {
        let r = sys.bodies()[body_idx].pos - sys.bodies()[0].pos;
        atan2(r.y, r.x)
    };
    let mut unwrapped = prev_theta;
    let start_theta = unwrapped;

    for _ in 0..total_days {
        sys.step(Seconds(dt));
        let r = sys.bodies()[body_idx].pos - sys.bodies()[0].pos;
        let theta = atan2(r.y, r.x);
        unwrapped += unwrap_angle_delta(theta - prev_theta);
        prev_theta = theta;
    }

    let orbits = (unwrapped - start_theta) / TAU;
    (total_days as f64) / orbits
}

/// Samples relative energy drift `|ΔE / E₀|` over `n_days` (every `sample_every` days)
/// and returns `(overall_max, first_tenth_max, last_tenth_max)`.
pub fn sample_energy_bounds(
    sys: &mut System,
    n_days: usize,
    sample_every: usize,
) -> (f64, f64, f64) {
    let e0 = sys.energy();
    let tenth = n_days / 10;
    let mut overall_max = 0.0_f64;
    let mut first_tenth_max = 0.0_f64;
    let mut last_tenth_max = 0.0_f64;

    for day in 1..=n_days {
        sys.step(Seconds(DAY));
        if day % sample_every == 0 {
            let err = abs((sys.energy() - e0) / e0);
            overall_max = overall_max.max(err);
            if day <= tenth {
                first_tenth_max = first_tenth_max.max(err);
            }
            if day > n_days - tenth {
                last_tenth_max = last_tenth_max.max(err);
            }
        }
    }
    (overall_max, first_tenth_max, last_tenth_max)
}

/// Builds a barycentric circular Sun + Jupiter system and returns `(sys, a_j, omega, t_jup)`.
pub fn make_sun_jupiter_barycentric() -> (System, f64, f64, f64) {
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
    (sys, a_j, omega, t_jup)
}

/// Integrates a Trojan displaced 0.01 AU from Jupiter's L4 over `orbits` Jupiter orbits
/// and returns its maximum angular deviation from L4 in degrees.
pub fn measure_trojan_l4_max_dev_deg(orbits: usize, steps_per_orbit: usize) -> f64 {
    let (mut sys, a_j, omega, t_jup) = make_sun_jupiter_barycentric();
    let (s60, c60) = sin_cos(PI / 3.0);
    let r_l4 = a_j + 0.01 * AU;
    let p_pos = sys.bodies()[0].pos + Vec3::new(r_l4 * c60, r_l4 * s60, 0.0);
    let v_mag = omega * a_j * (1.0 - 0.5 * (0.01 * AU / a_j));
    let p_vel = sys.bodies()[0].vel + Vec3::new(-v_mag * s60, v_mag * c60, 0.0);
    sys.add_test_particle(p_pos, p_vel).expect("trojan");

    let dt = t_jup / (steps_per_orbit as f64);
    let mut max_dev_deg = 0.0_f64;
    for _ in 0..(orbits * steps_per_orbit) {
        sys.step(Seconds(dt));
        let sun = sys.bodies()[0].pos;
        let rj = sys.bodies()[1].pos - sun;
        let rp = sys.particles()[0].pos - sun;
        let mut diff = (atan2(rp.y, rp.x) - (atan2(rj.y, rj.x) + PI / 3.0)) % TAU;
        diff = unwrap_angle_delta(diff);
        max_dev_deg = max_dev_deg.max(abs(diff).to_degrees());
    }
    max_dev_deg
}

/// Integrates a test particle parked `1e-4 AU` off Jupiter's L1 for `orbits` orbits
/// and returns its maximum displacement from L1 in AU.
pub fn measure_l1_max_disp_au(orbits: usize, steps_per_orbit: usize) -> f64 {
    let (mut sys, a_j, omega, t_jup) = make_sun_jupiter_barycentric();
    let mu = GM_JUPITER / (GM_SUN + GM_JUPITER);
    let d_l1 = l1_distance_from_secondary(mu, a_j).expect("L1");
    let r_l1 = a_j - d_l1;
    let p_pos = sys.bodies()[0].pos + Vec3::new(r_l1 + 1e-4 * AU, 0.0, 0.0);
    let p_vel = sys.bodies()[0].vel + Vec3::new(0.0, omega * r_l1, 0.0);
    sys.add_test_particle(p_pos, p_vel).expect("l1 particle");

    let dt = t_jup / (steps_per_orbit as f64);
    let mut max_disp_au = 0.0_f64;
    for _ in 0..(orbits * steps_per_orbit) {
        sys.step(Seconds(dt));
        let sun = sys.bodies()[0].pos;
        let rj = sys.bodies()[1].pos - sun;
        let l1_now = sun + rj * ((rj.length() - d_l1) / rj.length());
        let disp_au = (sys.particles()[0].pos - l1_now).length() / AU;
        max_disp_au = max_disp_au.max(disp_au);
    }
    max_disp_au
}

/// Builds a Sun + spacecraft system at Earth's radius with the Earth-to-Mars Hohmann burn.
pub fn make_earth_mars_hohmann_craft() -> (System, HohmannTransfer, f64) {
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
    (sys, tr, r2)
}

/// Measures Neptune/Pluto mean-motion ratio over `years` using Wisdom–Holman at `dt_days`.
pub fn measure_neptune_pluto_ratio(years: f64, dt_days: f64) -> f64 {
    let mut sys = System::outer_solar_system_with_pluto_j2000();
    sys.set_integrator(Integrator::WisdomHolman);
    let dt = dt_days * DAY;
    let total_steps = ((years * 365.25) / dt_days) as usize;
    let (nep_idx, plu_idx) = (4usize, 5usize);

    let mut prev_n = atan2(sys.bodies()[nep_idx].pos.y, sys.bodies()[nep_idx].pos.x);
    let mut prev_p = atan2(sys.bodies()[plu_idx].pos.y, sys.bodies()[plu_idx].pos.x);
    let (mut total_n, mut total_p) = (0.0_f64, 0.0_f64);

    for _ in 0..total_steps {
        sys.step(Seconds(dt));
        let sun = sys.bodies()[0].pos;
        let rn = sys.bodies()[nep_idx].pos - sun;
        let rp = sys.bodies()[plu_idx].pos - sun;
        let (tn, tp) = (atan2(rn.y, rn.x), atan2(rp.y, rp.x));
        total_n += unwrap_angle_delta(tn - prev_n);
        total_p += unwrap_angle_delta(tp - prev_p);
        prev_n = tn;
        prev_p = tp;
    }
    total_n / total_p
}

/// Samples Pluto's 3:2 resonant angle `φ = 3λ_P − 2λ_N − ϖ_P` over `years`.
pub fn sample_pluto_resonant_angles(years: f64, dt_days: f64, sample_every: usize) -> Vec<f64> {
    let mut sys = System::outer_solar_system_with_pluto_j2000();
    sys.set_integrator(Integrator::WisdomHolman);
    let dt = dt_days * DAY;
    let total_steps = ((years * 365.25) / dt_days) as usize;
    let mut phi_samples = Vec::with_capacity(total_steps / sample_every + 2);

    for step in 0..total_steps {
        if step % sample_every == 0 {
            let el_n = sys.osculating_elements(BodyId(4)).expect("Neptune");
            let el_p = sys.osculating_elements(BodyId(5)).expect("Pluto");
            phi_samples.push(resonant_angle(
                2,
                1,
                el_n.mean_longitude(),
                el_p.mean_longitude(),
                el_p.longitude_of_periapsis(),
            ));
        }
        sys.step(Seconds(dt));
    }
    phi_samples
}

/// Specific orbital energy `v²/2 − GM/r` of a test particle around `gm`.
pub fn specific_orbital_energy(pos: Vec3, vel: Vec3, gm: f64) -> f64 {
    0.5 * vel.length_squared() - gm / pos.length()
}

/// Initial state, orbital period, and exact 1-orbit propagated position for an
/// `a = 1 AU`, `e = 0.5` two-body Kepler orbit around `GM_SUN`.
pub struct EccentricKeplerSetup {
    pub a: f64,
    pub t_orb: f64,
    pub r0: Vec3,
    pub v0: Vec3,
    pub r_exact: Vec3,
}

pub fn eccentric_kepler_setup() -> EccentricKeplerSetup {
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
    let (r_exact, _) = propagate_universal(r0, v0, GM_SUN, t_orb).expect("exact propagation");
    EccentricKeplerSetup {
        a: el.a,
        t_orb,
        r0,
        v0,
        r_exact,
    }
}

/// Creates a Sun + massless test particle [`System`] configured with `integrator`.
pub fn make_two_body_system(integrator: Integrator, r0: Vec3, v0: Vec3) -> System {
    let mut sys = System::new(Integrator::Yoshida4);
    sys.set_integrator(integrator);
    sys.add_body(GM_SUN, Vec3::ZERO, Vec3::ZERO).expect("sun");
    sys.add_test_particle(r0, v0).expect("particle");
    sys
}

/// Sweeps four halving step counts over one orbit and returns relative position errors.
pub fn measure_position_errors(
    integrator: Integrator,
    setup: &EccentricKeplerSetup,
    step_counts: &[usize; 4],
) -> [f64; 4] {
    let mut errors = [0.0_f64; 4];
    for (i, &n_steps) in step_counts.iter().enumerate() {
        let mut sys = make_two_body_system(integrator, setup.r0, setup.v0);
        let dt = setup.t_orb / (n_steps as f64);
        for _ in 0..n_steps {
            sys.step(Seconds(dt));
        }
        let r_num = sys.particles()[0].pos - sys.bodies()[0].pos;
        errors[i] = (r_num - setup.r_exact).length() / setup.a;
    }
    errors
}

/// Sweeps four halving step counts over `orbits` periods and returns max `|ΔE/E0|`.
pub fn measure_energy_error_amplitudes(
    integrator: Integrator,
    setup: &EccentricKeplerSetup,
    e0: f64,
    orbits: usize,
    step_counts: &[usize; 4],
) -> [f64; 4] {
    let mut max_errs = [0.0_f64; 4];
    for (i, &n_per_orbit) in step_counts.iter().enumerate() {
        let mut sys = make_two_body_system(integrator, setup.r0, setup.v0);
        let dt = setup.t_orb / (n_per_orbit as f64);
        let mut max_rel = 0.0_f64;
        for _ in 0..(orbits * n_per_orbit) {
            sys.step(Seconds(dt));
            let r = sys.particles()[0].pos - sys.bodies()[0].pos;
            let v = sys.particles()[0].vel - sys.bodies()[0].vel;
            let rel = abs((specific_orbital_energy(r, v, GM_SUN) - e0) / e0);
            max_rel = max_rel.max(rel);
        }
        max_errs[i] = max_rel;
    }
    max_errs
}
