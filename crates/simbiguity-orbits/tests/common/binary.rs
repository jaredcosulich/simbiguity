//! Shared equal-mass binary setup, radial sampling, streaming periapsis
//! tracking, and N-body integration harness for `simbiguity-orbits` tests.

#[allow(dead_code)]
#[path = "flyby.rs"]
mod flyby;

use std::f64::consts::{PI, TAU};

use flyby::parabolic_periapsis;
use simbiguity_core::Seconds;
use simbiguity_math::Vec3;
use simbiguity_orbits::{period, BodyId, Elements, Integrator, System, AU, GM_SUN};

/// Default relative semi-major axis (`1 AU`).
pub const RELATIVE_SEMI_MAJOR_AXIS_M: f64 = AU;
/// Default orbital eccentricity (`e = 0.6`).
pub const ECCENTRICITY: f64 = 0.6;
/// Default fixed-step resolution (`1000` steps per exact binary orbit).
pub const DEFAULT_STEPS_PER_ORBIT: usize = 1000;
/// Default number of complete orbits integrated for acceptance checks.
pub const DEFAULT_ORBITS: usize = 10;

/// Measurements captured from an integrated equal-mass binary trajectory.
pub struct BinaryTrace {
    pub initial_elements: Elements,
    pub final_elements: Elements,
    pub periapsis_times_s: Vec<f64>,
    pub periapsis_separations_m: Vec<f64>,
    pub star_min_distances_m: Vec<(f64, f64)>,
    pub final_barycentre_pos_m: Vec3,
}

/// Instantaneous relative separation and individual barycentric radii of a
/// two-body system.
#[derive(Clone, Copy, Debug)]
pub struct RadialSample {
    pub sep: f64,
    pub r0: f64,
    pub r1: f64,
}

/// Wraps an angular difference `a - b` (radians) into `[-π, π]`.
pub fn signed_angle_diff(a: f64, b: f64) -> f64 {
    let mut d = (a - b) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

/// Fits the parabolic vertex radius through three uniformly spaced radius
/// samples, falling back to `mid` when curvature is non-positive.
pub fn fit_min_radius(before: f64, mid: f64, after: f64) -> f64 {
    parabolic_periapsis(before, mid, after, 0.0, 0.0, 0.0).0
}

/// Constructs an equal-mass binary of two bodies with gravitational parameter
/// `gm` on a relative orbit of semi-major axis `a_m` and eccentricity `e`,
/// starting at apoapsis in the barycentre rest frame. Returns `(system, period_s)`.
pub fn build_equal_mass_binary(gm: f64, a_m: f64, e: f64, integrator: Integrator) -> (System, f64) {
    let total_gm = 2.0 * gm;
    let t_exact_s = period(a_m, total_gm).expect("binary period");
    let r_apo = a_m * (1.0 + e);
    let v_apo = ((total_gm / a_m) * (1.0 - e) / (1.0 + e)).sqrt();

    let mut sys = System::new(integrator);
    sys.add_body(
        gm,
        Vec3::new(-0.5 * r_apo, 0.0, 0.0),
        Vec3::new(0.0, -0.5 * v_apo, 0.0),
    )
    .expect("primary star");
    sys.add_body(
        gm,
        Vec3::new(0.5 * r_apo, 0.0, 0.0),
        Vec3::new(0.0, 0.5 * v_apo, 0.0),
    )
    .expect("secondary star");

    (sys, t_exact_s)
}

/// Samples the instantaneous separation, individual barycentric distances, and
/// relative radial dot-product `rel_r · rel_v` for the first two bodies in `sys`.
pub fn sample_binary_radii(sys: &System) -> (RadialSample, f64) {
    let b = sys.bodies();
    let rel_r = b[1].pos - b[0].pos;
    let rel_v = b[1].vel - b[0].vel;
    (
        RadialSample {
            sep: rel_r.length(),
            r0: b[0].pos.length(),
            r1: b[1].pos.length(),
        },
        rel_r.dot(rel_v),
    )
}

/// Streaming multi-orbit periapsis detector that linearly interpolates `r · v`
/// sign-change crossing times and fits a three-point parabola around each
/// discrete minimum separation and individual star distance.
pub struct BinaryPeriapsisTracker {
    prev2_sample: RadialSample,
    prev_sample: RadialSample,
    prev_rv: f64,
    pending_bracket: Option<(RadialSample, RadialSample)>,
    periapsis_times_s: Vec<f64>,
    periapsis_separations_m: Vec<f64>,
    star_min_distances_m: Vec<(f64, f64)>,
}

impl BinaryPeriapsisTracker {
    /// Initializes the tracker from the `step = 0` sample and `rel_r · rel_v`.
    pub fn new(initial_sample: RadialSample, initial_rv: f64, expected_passages: usize) -> Self {
        Self {
            prev2_sample: initial_sample,
            prev_sample: initial_sample,
            prev_rv: initial_rv,
            pending_bracket: None,
            periapsis_times_s: Vec::with_capacity(expected_passages),
            periapsis_separations_m: Vec::with_capacity(expected_passages),
            star_min_distances_m: Vec::with_capacity(expected_passages),
        }
    }

    /// Records the radial sample and `rel_r · rel_v` at `step` (`>= 1`), after
    /// advancing from `t_prev` by `dt`.
    pub fn record(
        &mut self,
        step: usize,
        t_prev: f64,
        dt: f64,
        curr_sample: RadialSample,
        curr_rv: f64,
    ) {
        if let Some((before, mid)) = self.pending_bracket.take() {
            self.record_bracket(before, mid, curr_sample);
        }

        if self.prev_rv < 0.0 && curr_rv >= 0.0 {
            let frac = -self.prev_rv / (curr_rv - self.prev_rv);
            self.periapsis_times_s.push(t_prev + frac * dt);

            if self.prev_sample.sep <= curr_sample.sep && step >= 2 {
                self.record_bracket(self.prev2_sample, self.prev_sample, curr_sample);
            } else {
                self.pending_bracket = Some((self.prev_sample, curr_sample));
            }
        }

        self.prev2_sample = self.prev_sample;
        self.prev_sample = curr_sample;
        self.prev_rv = curr_rv;
    }

    /// Fits and stores a three-point parabolic periapsis bracket for the
    /// relative separation and both individual star distances.
    fn record_bracket(&mut self, before: RadialSample, mid: RadialSample, after: RadialSample) {
        self.periapsis_separations_m
            .push(fit_min_radius(before.sep, mid.sep, after.sep));
        self.star_min_distances_m.push((
            fit_min_radius(before.r0, mid.r0, after.r0),
            fit_min_radius(before.r1, mid.r1, after.r1),
        ));
    }

    /// Consumes the tracker and returns `(times_s, separations_m, star_min_distances_m)`.
    pub fn into_measurements(self) -> (Vec<f64>, Vec<f64>, Vec<(f64, f64)>) {
        (
            self.periapsis_times_s,
            self.periapsis_separations_m,
            self.star_min_distances_m,
        )
    }
}

/// Integrates two `GM_SUN` stars on a `1 AU`, `e = 0.6` relative orbit starting
/// at apoapsis in the barycentre rest frame for `orbits` periods at
/// `steps_per_orbit` steps per orbit.
pub fn run_twin_suns(steps_per_orbit: usize, orbits: usize) -> BinaryTrace {
    let (mut sys, t_exact_s) = build_equal_mass_binary(
        GM_SUN,
        RELATIVE_SEMI_MAJOR_AXIS_M,
        ECCENTRICITY,
        Integrator::Yoshida4,
    );
    let dt = t_exact_s / (steps_per_orbit as f64);

    let initial_elements = sys
        .osculating_elements(BodyId(1))
        .expect("initial osculating elements");
    let (init_sample, init_rv) = sample_binary_radii(&sys);
    let mut tracker = BinaryPeriapsisTracker::new(init_sample, init_rv, orbits);

    let total_steps = steps_per_orbit * orbits;
    for step in 1..=total_steps {
        let t_prev = (step - 1) as f64 * dt;
        sys.try_step(Seconds(dt)).expect("twin suns step");
        let (curr_sample, curr_rv) = sample_binary_radii(&sys);
        tracker.record(step, t_prev, dt, curr_sample, curr_rv);
    }

    let final_elements = sys
        .osculating_elements(BodyId(1))
        .expect("final osculating elements");
    let (final_barycentre_pos_m, _) = sys.barycentre();
    let (periapsis_times_s, periapsis_separations_m, star_min_distances_m) =
        tracker.into_measurements();

    BinaryTrace {
        initial_elements,
        final_elements,
        periapsis_times_s,
        periapsis_separations_m,
        star_min_distances_m,
        final_barycentre_pos_m,
    }
}
