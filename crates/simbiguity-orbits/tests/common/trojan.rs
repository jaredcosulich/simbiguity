//! Shared Sun–Jupiter Trojan setup and time-series analysis helpers for
//! `simbiguity-orbits` integration tests.

#![allow(dead_code)]

use std::f64::consts::{PI, TAU};

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::{
    float::{abs, atan2, sin_cos, sqrt},
    Vec3,
};
use simbiguity_orbits::{Integrator, System, AU, GM_JUPITER, GM_SUN, JPL_J2000_PLANETS};

/// Wraps an angular step `d` into `[-π, π]`.
pub fn unwrap_angle_delta(mut d: f64) -> f64 {
    if d < -PI {
        d += TAU;
    } else if d > PI {
        d -= TAU;
    }
    d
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

/// Builds a barycentric circular Sun + Jupiter system with a test particle
/// displaced `offset_au` radially outside Jupiter's L4 (with first-order
/// Keplerian circular speed correction) and returns `(sys, a_j, omega, t_jup)`.
pub fn make_sun_jupiter_l4_trojan(offset_au: f64) -> (System, f64, f64, f64) {
    let (mut sys, a_j, omega, t_jup) = make_sun_jupiter_barycentric();
    let (s60, c60) = sin_cos(PI / 3.0);
    let offset_m = offset_au * AU;
    let r_l4 = a_j + offset_m;
    let p_pos = sys.bodies()[0].pos + Vec3::new(r_l4 * c60, r_l4 * s60, 0.0);
    let v_mag = omega * a_j * (1.0 - 0.5 * (offset_m / a_j));
    let p_vel = sys.bodies()[0].vel + Vec3::new(-v_mag * s60, v_mag * c60, 0.0);
    sys.add_test_particle(p_pos, p_vel).expect("trojan");
    (sys, a_j, omega, t_jup)
}

/// Builds a barycentric circular Sun + Jupiter system with a test particle
/// displaced `offset_au` radially outside Jupiter's L4 and released at rest in
/// the co-rotating frame (`v = ω × r`), exciting both the slow tadpole and fast
/// epicyclic modes. Returns `(sys, a_j, omega, t_jup)`.
pub fn make_sun_jupiter_l4_trojan_corotating(offset_au: f64) -> (System, f64, f64, f64) {
    let (mut sys, a_j, omega, t_jup) = make_sun_jupiter_barycentric();
    let (s60, c60) = sin_cos(PI / 3.0);
    let r_l4 = a_j + offset_au * AU;
    let p_pos = sys.bodies()[0].pos + Vec3::new(r_l4 * c60, r_l4 * s60, 0.0);
    let p_vel = Vec3::new(-omega * p_pos.y, omega * p_pos.x, 0.0);
    sys.add_test_particle(p_pos, p_vel).expect("trojan");
    (sys, a_j, omega, t_jup)
}

/// Computes the Trojan's libration angle `φ − (φ_J + 60°)` (wrapped into `[-π, π]`)
/// and heliocentric distance `r` in metres.
pub fn trojan_l4_angle_and_radius(sys: &System) -> (f64, f64) {
    let sun = sys.bodies()[0].pos;
    let rj = sys.bodies()[1].pos - sun;
    let rp = sys.particles()[0].pos - sun;
    let mut diff = (atan2(rp.y, rp.x) - (atan2(rj.y, rj.x) + PI / 3.0)) % TAU;
    diff = unwrap_angle_delta(diff);
    (diff, rp.length())
}

fn integrate_trojan_series(
    mut sys: System,
    t_jup: f64,
    orbits: usize,
    steps_per_orbit: usize,
) -> Vec<(f64, f64, f64)> {
    let dt = t_jup / (steps_per_orbit as f64);
    let total_steps = orbits * steps_per_orbit;
    let mut series = Vec::with_capacity(total_steps + 1);
    let (phi0, r0) = trojan_l4_angle_and_radius(&sys);
    series.push((sys.time_s(), phi0, r0));
    for _ in 0..total_steps {
        sys.step(Seconds(dt));
        let (phi, r) = trojan_l4_angle_and_radius(&sys);
        series.push((sys.time_s(), phi, r));
    }
    series
}

/// Integrates a Trojan displaced `offset_au` radially outside Jupiter's L4
/// (with circular-speed correction) over `orbits` Jupiter orbits at
/// `steps_per_orbit` steps per orbit and returns `(t_s, libration_angle_rad, r_m)`
/// at every step (including `t = 0`).
pub fn trojan_libration_series(
    offset_au: f64,
    orbits: usize,
    steps_per_orbit: usize,
) -> Vec<(f64, f64, f64)> {
    let (sys, _, _, t_jup) = make_sun_jupiter_l4_trojan(offset_au);
    integrate_trojan_series(sys, t_jup, orbits, steps_per_orbit)
}

/// Integrates a Trojan displaced `offset_au` radially outside Jupiter's L4 and
/// released at rest in the co-rotating frame over `orbits` Jupiter orbits at
/// `steps_per_orbit` steps per orbit, returning `(t_s, libration_angle_rad, r_m)`.
pub fn trojan_corotating_libration_series(
    offset_au: f64,
    orbits: usize,
    steps_per_orbit: usize,
) -> Vec<(f64, f64, f64)> {
    let (sys, _, _, t_jup) = make_sun_jupiter_l4_trojan_corotating(offset_au);
    integrate_trojan_series(sys, t_jup, orbits, steps_per_orbit)
}

/// Applies a centered boxcar moving average of length `window` to `(t, value)`
/// samples, returning `(t_mid, mean_value)` for each full window.
pub fn moving_average_series(samples: &[(f64, f64)], window: usize) -> Vec<(f64, f64)> {
    if window == 0 || samples.len() < window {
        return Vec::new();
    }
    let mut sum: f64 = samples[..window].iter().map(|&(_, y)| y).sum();
    let inv_w = 1.0 / (window as f64);
    let mut out = Vec::with_capacity(samples.len() - window + 1);
    for i in 0..=(samples.len() - window) {
        if i > 0 {
            sum += samples[i + window - 1].1 - samples[i - 1].1;
        }
        let t_mid = 0.5 * (samples[i].0 + samples[i + window - 1].0);
        out.push((t_mid, sum * inv_w));
    }
    out
}

/// Finds linearly interpolated upward zero crossings (`y <= 0 -> y > 0`) of a
/// `(t, y)` time series.
pub fn upward_zero_crossings(samples: &[(f64, f64)]) -> Vec<f64> {
    let mut crossings = Vec::new();
    for pair in samples.windows(2) {
        let (t0, y0) = pair[0];
        let (t1, y1) = pair[1];
        if y0 <= 0.0 && y1 > 0.0 {
            let frac = -y0 / (y1 - y0);
            crossings.push(t0 + frac * (t1 - t0));
        }
    }
    crossings
}

/// Estimates the period of a regularly repeating sequence of crossing times
/// via ordinary least-squares slope of `t_k` against cycle index `k`.
pub fn mean_period_from_crossings(crossings: &[f64]) -> f64 {
    let n = crossings.len();
    assert!(n >= 2, "need at least 2 crossings to estimate period");
    let nf = n as f64;
    let k_mean = 0.5 * (nf - 1.0);
    let t_mean = crossings.iter().sum::<f64>() / nf;
    let mut num = 0.0_f64;
    let mut den = 0.0_f64;
    for (k, &t) in crossings.iter().enumerate() {
        let dk = (k as f64) - k_mean;
        num += dk * (t - t_mean);
        den += dk * dk;
    }
    num / den
}

/// Integrates a Trojan displaced 0.01 AU from Jupiter's L4 over `orbits` Jupiter orbits
/// and returns its maximum angular deviation from L4 in degrees.
pub fn measure_trojan_l4_max_dev_deg(orbits: usize, steps_per_orbit: usize) -> f64 {
    let (mut sys, _, _, t_jup) = make_sun_jupiter_l4_trojan(0.01);
    let dt = t_jup / (steps_per_orbit as f64);
    let mut max_dev_deg = 0.0_f64;
    for _ in 0..(orbits * steps_per_orbit) {
        sys.step(Seconds(dt));
        let (diff, _) = trojan_l4_angle_and_radius(&sys);
        max_dev_deg = max_dev_deg.max(abs(diff).to_degrees());
    }
    max_dev_deg
}
