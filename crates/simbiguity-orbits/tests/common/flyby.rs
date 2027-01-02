//! Shared hyperbolic flyby conic geometry, periapsis tracking, outbound
//! sphere crossing refinement, and N-body integration harness.

use simbiguity_core::Seconds;
use simbiguity_math::Vec3;
use simbiguity_orbits::{Integrator, System, TestParticleId, GM_JUPITER, RADIUS_JUPITER};

/// Asymptotic approach speed `v_inf = 10 km/s` (`m/s`).
pub const V_INF_M_S: f64 = 10_000.0;
/// Periapsis radius in Jupiter radii (`5 R_J`).
pub const PERIAPSIS_JUPITER_RADII: f64 = 5.0;
/// Finite launch / termination radius in multiples of periapsis (`100 r_p`).
pub const START_RADIUS_IN_PERIAPSES: f64 = 100.0;
/// Default Yoshida-4 integration step size (`20 s`).
pub const DEFAULT_DT_S: f64 = 20.0;

/// Exact two-body hyperbolic reference geometry for a point-mass flyby.
pub struct FlybyConic {
    pub mu: f64,
    pub r_p: f64,
    pub r_0: f64,
    pub v_p: f64,
    pub asymptotic_deflection_deg: f64,
    pub finite_radius_turn_deg: f64,
    pub launch_pos: Vec3,
    pub launch_vel: Vec3,
}

impl FlybyConic {
    /// Constructs exact hyperbolic conic parameters and perifocal inbound
    /// launch state at `r_0 = start_radius_in_periapses * r_p`.
    pub fn from_params(mu: f64, r_p: f64, v_inf: f64, start_radius_in_periapses: f64) -> Self {
        let r_0 = start_radius_in_periapses * r_p;
        let e = 1.0 + r_p * v_inf * v_inf / mu;
        let p = (mu / (v_inf * v_inf)) * (e * e - 1.0);
        let v_p = (v_inf * v_inf + 2.0 * mu / r_p).sqrt();
        let asymptotic_deflection_deg = (2.0 * (1.0 / e).asin()).to_degrees();

        // True anomaly nu_0 and flight-path angle gamma_0 at radius r_0.
        let nu_0 = ((p / r_0 - 1.0) / e).acos();
        let gamma_0 = (e * nu_0.sin()).atan2(1.0 + e * nu_0.cos());
        let finite_radius_turn_deg = (2.0 * (nu_0 - gamma_0)).to_degrees();

        // Perifocal launch state at true anomaly nu = -nu_0.
        let nu_launch = -nu_0;
        let launch_pos = Vec3::new(r_0 * nu_launch.cos(), r_0 * nu_launch.sin(), 0.0);
        let vel_scale = (mu / p).sqrt();
        let launch_vel = Vec3::new(-nu_launch.sin(), e + nu_launch.cos(), 0.0) * vel_scale;

        Self {
            mu,
            r_p,
            r_0,
            v_p,
            asymptotic_deflection_deg,
            finite_radius_turn_deg,
            launch_pos,
            launch_vel,
        }
    }

    /// Constructs the exact conic parameters for a `10 km/s` Jupiter flyby at
    /// `r_p = 5 R_J` launched at `r_0 = 100 r_p`.
    pub fn jupiter_5rj_10kms() -> Self {
        Self::from_params(
            GM_JUPITER,
            PERIAPSIS_JUPITER_RADII * RADIUS_JUPITER,
            V_INF_M_S,
            START_RADIUS_IN_PERIAPSES,
        )
    }
}

/// Measurements captured from one integrated flyby trajectory.
pub struct FlybyTrace {
    pub min_distance_m: f64,
    pub speed_at_min_m_s: f64,
    pub v_in: Vec3,
    pub v_out: Vec3,
}

impl FlybyTrace {
    /// Returns the turn angle (degrees) between inbound and outbound velocity.
    pub fn turn_angle_deg(&self) -> f64 {
        self.v_in
            .cross(self.v_out)
            .length()
            .atan2(self.v_in.dot(self.v_out))
            .to_degrees()
    }
}

/// Builds a single-body + massless-probe N-body system with central mass `mu`
/// at rest at the origin.
pub fn build_flyby_system(
    integrator: Integrator,
    mu: f64,
    pos: Vec3,
    vel: Vec3,
) -> (System, TestParticleId) {
    let mut sys = System::new(integrator);
    sys.add_body(mu, Vec3::ZERO, Vec3::ZERO)
        .expect("central body");
    let pid = sys.add_test_particle(pos, vel).expect("flyby probe");
    (sys, pid)
}

/// Fits a parabola through three equally spaced `(r, v)` samples surrounding
/// the discrete closest approach and evaluates `(r_min, v_at_min)` at its
/// vertex.
pub fn parabolic_periapsis(
    r_before: f64,
    r_mid: f64,
    r_after: f64,
    v_before: f64,
    v_mid: f64,
    v_after: f64,
) -> (f64, f64) {
    let denom = r_after - 2.0 * r_mid + r_before;
    if denom <= 0.0 {
        return (r_mid, v_mid);
    }
    let u = -0.5 * (r_after - r_before) / denom;
    let r_min = r_mid + 0.5 * (r_after - r_before) * u + 0.5 * denom * u * u;
    let v_at_min =
        v_mid + 0.5 * (v_after - v_before) * u + 0.5 * (v_after - 2.0 * v_mid + v_before) * u * u;
    (r_min, v_at_min)
}

/// Streaming tracker that retains the three-sample `(r, v)` bracket around the
/// discrete minimum radius for parabolic periapsis interpolation.
pub struct PeriapsisTracker {
    prev_r: f64,
    prev_v: f64,
    r_min_sample: f64,
    r_before: f64,
    r_mid: f64,
    r_after: f64,
    v_before: f64,
    v_mid: f64,
    v_after: f64,
    capture_after_min: bool,
}

impl PeriapsisTracker {
    /// Initializes the tracker with the probe's launch radius and speed.
    pub fn new(initial_r: f64, initial_v: f64) -> Self {
        Self {
            prev_r: initial_r,
            prev_v: initial_v,
            r_min_sample: initial_r,
            r_before: initial_r,
            r_mid: initial_r,
            r_after: initial_r,
            v_before: initial_v,
            v_mid: initial_v,
            v_after: initial_v,
            capture_after_min: false,
        }
    }

    /// Records the next uniformly spaced `(r, v)` sample.
    pub fn record(&mut self, r: f64, v: f64) {
        if self.capture_after_min {
            self.r_after = r;
            self.v_after = v;
            self.capture_after_min = false;
        }
        if r < self.r_min_sample {
            self.r_before = self.prev_r;
            self.r_mid = r;
            self.v_before = self.prev_v;
            self.v_mid = v;
            self.r_min_sample = r;
            self.capture_after_min = true;
        }
        self.prev_r = r;
        self.prev_v = v;
    }

    /// Returns the parabolic-interpolated `(r_min, v_at_min)` at periapsis.
    pub fn fitted(&self) -> (f64, f64) {
        parabolic_periapsis(
            self.r_before,
            self.r_mid,
            self.r_after,
            self.v_before,
            self.v_mid,
            self.v_after,
        )
    }
}

/// Bracket spanning the single integration step that crosses `|r| = target_r`
/// outbound.
pub struct CrossingBracket {
    pub prev_pos: Vec3,
    pub prev_vel: Vec3,
    pub prev_r: f64,
    pub curr_r: f64,
    pub dt_s: f64,
}

/// Refines the exact fractional step `tau in [0, dt_s]` from `bracket.prev_pos`
/// at which the particle crosses `|r| = target_r` outbound, returning the
/// velocity vector on that sphere.
pub fn refine_outbound_crossing(
    integrator: Integrator,
    mu: f64,
    bracket: CrossingBracket,
    target_r: f64,
) -> Vec3 {
    let target_r2 = target_r * target_r;
    let mut tau = ((target_r - bracket.prev_r) / (bracket.curr_r - bracket.prev_r)).clamp(0.0, 1.0)
        * bracket.dt_s;

    let step_probe = |step_s: f64| -> (Vec3, Vec3) {
        let (mut probe, pid) =
            build_flyby_system(integrator, mu, bracket.prev_pos, bracket.prev_vel);
        if step_s > 0.0 {
            probe
                .try_step(Seconds(step_s))
                .expect("fractional outbound crossing step");
        }
        let st = probe.test_particle(pid).expect("probe");
        (st.pos, st.vel)
    };

    for _ in 0..8 {
        let (pos, vel) = step_probe(tau);
        let err = pos.length_squared() - target_r2;
        if err.abs() <= 1e-14 * target_r2 {
            return vel;
        }
        let deriv = 2.0 * pos.dot(vel);
        if deriv <= 0.0 {
            return vel;
        }
        tau = (tau - err / deriv).clamp(0.0, bracket.dt_s);
    }

    step_probe(tau).1
}

/// Integrates the `10 km/s`, `5 R_J` Jupiter flyby from `r_0 = 100 r_p`
/// inbound to `r_0` outbound with `integrator` at fixed step `dt_s`.
pub fn run_jupiter_flyby(integrator: Integrator, dt_s: f64) -> FlybyTrace {
    let conic = FlybyConic::jupiter_5rj_10kms();
    let (mut sys, pid) =
        build_flyby_system(integrator, conic.mu, conic.launch_pos, conic.launch_vel);

    let v_in = conic.launch_vel;
    let mut prev_pos = conic.launch_pos;
    let mut prev_vel = conic.launch_vel;
    let mut prev_r = prev_pos.length();
    let mut tracker = PeriapsisTracker::new(prev_r, prev_vel.length());

    let max_steps = ((4.0 * conic.r_0 / V_INF_M_S) / dt_s).ceil() as usize + 10;
    let mut v_out = None;

    for _ in 0..max_steps {
        sys.try_step(Seconds(dt_s)).expect("flyby integration step");
        let p = sys.test_particle(pid).expect("flyby probe");
        let r_curr = p.pos.length();
        tracker.record(r_curr, p.vel.length());

        if p.pos.dot(p.vel) > 0.0 && r_curr >= conic.r_0 {
            let bracket = CrossingBracket {
                prev_pos,
                prev_vel,
                prev_r,
                curr_r: r_curr,
                dt_s,
            };
            v_out = Some(refine_outbound_crossing(
                integrator, conic.mu, bracket, conic.r_0,
            ));
            break;
        }

        prev_pos = p.pos;
        prev_vel = p.vel;
        prev_r = r_curr;
    }

    let v_out = v_out.expect("probe must cross r_0 outbound before max_steps");
    let (min_distance_m, speed_at_min_m_s) = tracker.fitted();

    FlybyTrace {
        min_distance_m,
        speed_at_min_m_s,
        v_in,
        v_out,
    }
}
