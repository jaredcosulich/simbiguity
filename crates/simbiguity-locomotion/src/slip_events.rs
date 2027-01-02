//! Stance integration and event-location helpers for [`crate::slip::SlipModel`].
//!
//! Keeps RK4 stepping, exact ballistic touchdown timing, mid-stance turnaround
//! peak-compression sampling, and bracketed-Newton lift-off event location
//! isolated from the public [`crate::slip::SlipModel`] surface.

use simbiguity_math::float::{abs, clamp_f64, sqrt};

/// Kinematic state `(x, y, vx, vy)` of the SLIP point mass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SlipState {
    pub x: f64,
    pub y: f64,
    pub vx: f64,
    pub vy: f64,
}

/// Parameters governing stance-phase spring-mass acceleration.
#[derive(Debug, Clone, Copy)]
pub(crate) struct StanceParams {
    pub foot_x: f64,
    pub foot_y: f64,
    pub rest_length_m: f64,
    pub stiffness_n_per_m: f64,
    pub damping_n_s_per_m: f64,
    pub mass_kg: f64,
    pub gravity: f64,
}

/// Distance `r` from the planted foot and radial velocity `dr/dt`.
#[inline]
pub(crate) fn radial_state(state: SlipState, foot_x: f64, foot_y: f64) -> (f64, f64) {
    let dx = state.x - foot_x;
    let dy = state.y - foot_y;
    let r = sqrt(dx * dx + dy * dy);
    if r <= 1e-12 {
        return (r, 0.0);
    }
    let radial_vel = (state.vx * dx + state.vy * dy) / r;
    (r, radial_vel)
}

/// Acceleration `(ax, ay)` during stance at `state`.
pub(crate) fn stance_accel(params: &StanceParams, state: SlipState) -> (f64, f64) {
    let dx = state.x - params.foot_x;
    let dy = state.y - params.foot_y;
    let r = sqrt(dx * dx + dy * dy);
    if r <= 1e-12 || r >= params.rest_length_m {
        return (0.0, -params.gravity);
    }
    let inv_r = 1.0 / r;
    let rx = dx * inv_r;
    let ry = dy * inv_r;
    let comp = params.rest_length_m - r;
    let radial_vel = state.vx * rx + state.vy * ry;
    let f_mag = params.stiffness_n_per_m * comp - params.damping_n_s_per_m * radial_vel;
    let inv_m = 1.0 / params.mass_kg;
    (f_mag * rx * inv_m, f_mag * ry * inv_m - params.gravity)
}

/// Advances a stance state by `h` seconds with classical 4th-order Runge-Kutta.
pub(crate) fn rk4_stance_step(params: &StanceParams, s1: SlipState, h: f64) -> SlipState {
    let (ax1, ay1) = stance_accel(params, s1);

    let s2 = SlipState {
        x: s1.x + 0.5 * h * s1.vx,
        y: s1.y + 0.5 * h * s1.vy,
        vx: s1.vx + 0.5 * h * ax1,
        vy: s1.vy + 0.5 * h * ay1,
    };
    let (ax2, ay2) = stance_accel(params, s2);

    let s3 = SlipState {
        x: s1.x + 0.5 * h * s2.vx,
        y: s1.y + 0.5 * h * s2.vy,
        vx: s1.vx + 0.5 * h * ax2,
        vy: s1.vy + 0.5 * h * ay2,
    };
    let (ax3, ay3) = stance_accel(params, s3);

    let s4 = SlipState {
        x: s1.x + h * s3.vx,
        y: s1.y + h * s3.vy,
        vx: s1.vx + h * ax3,
        vy: s1.vy + h * ay3,
    };
    let (ax4, ay4) = stance_accel(params, s4);

    let sixth = h / 6.0;
    SlipState {
        x: s1.x + sixth * (s1.vx + 2.0 * s2.vx + 2.0 * s3.vx + s4.vx),
        y: s1.y + sixth * (s1.vy + 2.0 * s2.vy + 2.0 * s3.vy + s4.vy),
        vx: s1.vx + sixth * (ax1 + 2.0 * ax2 + 2.0 * ax3 + ax4),
        vy: s1.vy + sixth * (ay1 + 2.0 * ay2 + 2.0 * ay3 + ay4),
    }
}

/// Exact ballistic flight advance for `dt` seconds under uniform gravity.
#[inline]
pub(crate) fn advance_ballistic(state: SlipState, gravity: f64, dt: f64) -> SlipState {
    SlipState {
        x: state.x + state.vx * dt,
        y: state.y + state.vy * dt - 0.5 * gravity * dt * dt,
        vx: state.vx,
        vy: state.vy - gravity * dt,
    }
}

/// Exact ballistic crossing time in `[0, h]` where `y(t) = td_y` on the way down.
pub(crate) fn touchdown_substep_time(y0: f64, vy0: f64, td_y: f64, gravity: f64, h: f64) -> f64 {
    if y0 <= td_y {
        return 0.0;
    }
    let dy = y0 - td_y;
    let disc = vy0 * vy0 + 2.0 * gravity * dy;
    let root = sqrt(disc.max(0.0));
    let t = if vy0 <= 0.0 {
        let denom = -vy0 + root;
        if denom > 1e-15 {
            2.0 * dy / denom
        } else {
            0.0
        }
    } else if gravity > 1e-15 {
        (vy0 + root) / gravity
    } else {
        0.0
    };
    clamp_f64(t, 0.0, h)
}

/// When radial velocity crosses from negative to non-negative within `[0, h]`,
/// evaluates the RK4 state at the interpolated turnaround instant and returns
/// `(tau_turn, compression_m)`.
pub(crate) fn turnaround_compression(
    params: &StanceParams,
    s0: SlipState,
    rdot0: f64,
    rdot1: f64,
    h: f64,
) -> Option<(f64, f64)> {
    if !(rdot0 < 0.0 && rdot1 >= 0.0) {
        return None;
    }
    let span = rdot1 - rdot0;
    let tau = if span > 1e-15 {
        clamp_f64(h * (-rdot0) / span, 0.0, h)
    } else {
        0.5 * h
    };
    let s_turn = rk4_stance_step(params, s0, tau);
    let (r_turn, _) = radial_state(s_turn, params.foot_x, params.foot_y);
    let comp = (params.rest_length_m - r_turn).max(0.0);
    Some((tau, comp))
}

/// Locates the lift-off instant `tau` in `[lo_hint, h]` where `r(tau) = L0`
/// using safeguarded Newton iteration on the RK4 stance substep.
///
/// Returns `(tau, state_at_liftoff)`.
pub(crate) fn locate_liftoff(
    params: &StanceParams,
    s0: SlipState,
    r0: f64,
    r1: f64,
    lo_hint: f64,
    h: f64,
) -> (f64, SlipState) {
    let l0 = params.rest_length_m;
    if r0 >= l0 && lo_hint <= 0.0 {
        return (0.0, s0);
    }

    let mut lo = clamp_f64(lo_hint, 0.0, h);
    let mut hi = h;

    let r_lo = if lo > 0.0 {
        radial_state(
            rk4_stance_step(params, s0, lo),
            params.foot_x,
            params.foot_y,
        )
        .0
    } else {
        r0
    };
    let dr = r1 - r_lo;
    let mut tau = if dr > 1e-15 {
        lo + (hi - lo) * clamp_f64((l0 - r_lo) / dr, 0.0, 1.0)
    } else {
        0.5 * (lo + hi)
    };

    let tol_r = 1e-13 * l0;
    let tol_t = 1e-13 * h;
    let mut state = rk4_stance_step(params, s0, tau);

    for _ in 0..8 {
        let (r, rdot) = radial_state(state, params.foot_x, params.foot_y);
        let err = r - l0;
        if err < 0.0 {
            lo = tau;
        } else {
            hi = tau;
        }
        if abs(err) <= tol_r || (hi - lo) <= tol_t {
            break;
        }
        let next_tau = if rdot > 1e-12 {
            let cand = tau - err / rdot;
            if cand > lo && cand < hi {
                cand
            } else {
                0.5 * (lo + hi)
            }
        } else {
            0.5 * (lo + hi)
        };
        tau = next_tau;
        state = rk4_stance_step(params, s0, tau);
    }

    (tau, state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertical_params() -> StanceParams {
        StanceParams {
            foot_x: 0.0,
            foot_y: 0.0,
            rest_length_m: 1.0,
            stiffness_n_per_m: 20_000.0,
            damping_n_s_per_m: 0.0,
            mass_kg: 70.0,
            gravity: 9.81,
        }
    }

    /// Verifies `radial_state` returns Euclidean leg length and signed radial velocity, including the zero-length guard.
    #[test]
    fn radial_state_handles_general_vertical_and_degenerate_geometry() {
        let s_vert = SlipState {
            x: 0.0,
            y: 0.9,
            vx: 0.0,
            vy: -1.5,
        };
        let (r, rdot) = radial_state(s_vert, 0.0, 0.0);
        assert!((r - 0.9).abs() <= 1e-12);
        assert!((rdot - (-1.5)).abs() <= 1e-12);

        // 3-4-5 triangle with outward velocity along the leg axis.
        let s_diag = SlipState {
            x: 0.6,
            y: 0.8,
            vx: 3.0,
            vy: 4.0,
        };
        let (r_diag, rdot_diag) = radial_state(s_diag, 0.0, 0.0);
        assert!((r_diag - 1.0).abs() <= 1e-12);
        assert!((rdot_diag - 5.0).abs() <= 1e-12);

        // Degenerate foot overlap must not divide by zero.
        let s_zero = SlipState {
            x: 1.0,
            y: 2.0,
            vx: 4.0,
            vy: -3.0,
        };
        let (r_zero, rdot_zero) = radial_state(s_zero, 1.0, 2.0);
        assert_eq!(r_zero, 0.0);
        assert_eq!(rdot_zero, 0.0);
    }

    /// Verifies `stance_accel` yields free fall at or above rest length and axial spring force plus gravity when compressed.
    #[test]
    fn stance_accel_matches_hookes_law_and_free_fall_boundary() {
        let params = vertical_params();
        let at_rest = SlipState {
            x: 0.0,
            y: 1.0,
            vx: 0.0,
            vy: -1.0,
        };
        let (ax_rest, ay_rest) = stance_accel(&params, at_rest);
        assert_eq!(ax_rest, 0.0);
        assert!((ay_rest - (-9.81)).abs() <= 1e-12);

        // Compressed by 0.1 m: upward spring accel k*0.1/m - g.
        let compressed = SlipState {
            x: 0.0,
            y: 0.9,
            vx: 0.0,
            vy: 0.0,
        };
        let (ax_c, ay_c) = stance_accel(&params, compressed);
        let expected_ay = (20_000.0 * 0.1) / 70.0 - 9.81;
        assert_eq!(ax_c, 0.0);
        assert!((ay_c - expected_ay).abs() <= 1e-12);

        // Damped compression adds positive upward damping resistance when moving downward (rdot < 0).
        let mut damped = params;
        damped.damping_n_s_per_m = 140.0;
        let moving_down = SlipState {
            x: 0.0,
            y: 0.9,
            vx: 0.0,
            vy: -2.0,
        };
        let (_, ay_d) = stance_accel(&damped, moving_down);
        let expected_damped = expected_ay + (140.0 * 2.0) / 70.0;
        assert!((ay_d - expected_damped).abs() <= 1e-12);
    }

    /// Verifies `advance_ballistic` integrates constant-gravity flight exactly for both positive and zero intervals.
    #[test]
    fn advance_ballistic_is_exact_for_constant_gravity() {
        let s0 = SlipState {
            x: 1.5,
            y: 2.0,
            vx: 3.0,
            vy: 1.2,
        };
        let dt = 0.25;
        let g = 9.81;
        let s1 = advance_ballistic(s0, g, dt);
        assert!((s1.x - (1.5 + 3.0 * dt)).abs() <= 1e-12);
        assert!((s1.y - (2.0 + 1.2 * dt - 0.5 * g * dt * dt)).abs() <= 1e-12);
        assert_eq!(s1.vx, 3.0);
        assert!((s1.vy - (1.2 - g * dt)).abs() <= 1e-12);

        assert_eq!(advance_ballistic(s0, g, 0.0), s0);
    }

    /// Verifies `touchdown_substep_time` solves the exact quadratic crossing time for downward, upward-then-downward, and already-crossed states.
    #[test]
    fn touchdown_substep_time_solves_exact_quadratic_crossing() {
        let g = 9.81;
        // Start above td_y moving down: y(t) = y0 + vy0*t - 0.5*g*t^2 = td_y.
        let y0 = 1.005;
        let vy0 = -2.0;
        let td_y = 1.0;
        let h = 0.01;
        let t = touchdown_substep_time(y0, vy0, td_y, g, h);
        let y_at_t = y0 + vy0 * t - 0.5 * g * t * t;
        assert!(t > 0.0 && t < h);
        assert!((y_at_t - td_y).abs() <= 1e-13);

        // Already at or below td_y returns 0.
        assert_eq!(touchdown_substep_time(0.99, -1.0, 1.0, g, h), 0.0);

        // Initial upward velocity that crests and crosses td_y within h.
        let t_up = touchdown_substep_time(1.0001, 0.02, 1.0, g, 0.05);
        let y_up = 1.0001 + 0.02 * t_up - 0.5 * g * t_up * t_up;
        assert!((y_up - 1.0).abs() <= 1e-13);

        // Crossing beyond h is clamped to h.
        assert_eq!(touchdown_substep_time(2.0, -1.0, 1.0, g, 0.001), 0.001);
    }

    /// Verifies `turnaround_compression` returns `None` outside a negative-to-non-negative radial velocity crossing and captures the exact nadir compression when crossing.
    #[test]
    fn turnaround_compression_detects_nadir_and_ignores_monotonic_steps() {
        let params = vertical_params();
        let h = 0.0005;
        let s_down = SlipState {
            x: 0.0,
            y: 0.95,
            vx: 0.0,
            vy: -1.0,
        };
        assert_eq!(turnaround_compression(&params, s_down, -1.0, -0.9, h), None);
        assert_eq!(turnaround_compression(&params, s_down, 0.2, 0.5, h), None);

        // Start just before the exact nadir (y_min = 1 - 0.102737..., vy = -0.004 m/s).
        let omega = (params.stiffness_n_per_m / params.mass_kg).sqrt();
        let g_over_w2 = params.gravity / (omega * omega);
        let delta_exact = g_over_w2 + (g_over_w2 * g_over_w2 + (1.0 / omega).powi(2)).sqrt();
        let s_near_nadir = SlipState {
            x: 0.0,
            y: 1.0 - delta_exact + 0.5 * 20.0 * (0.0002_f64).powi(2),
            vx: 0.0,
            vy: -0.004,
        };
        let s_after = rk4_stance_step(&params, s_near_nadir, h);
        let (_, rdot0) = radial_state(s_near_nadir, 0.0, 0.0);
        let (_, rdot1) = radial_state(s_after, 0.0, 0.0);
        let (tau, comp) = turnaround_compression(&params, s_near_nadir, rdot0, rdot1, h)
            .expect("must detect nadir turnaround");
        assert!(tau > 0.0 && tau < h);
        assert!(
            (comp - delta_exact).abs() <= 1e-5,
            "expected nadir compression ~{delta_exact}, got {comp}"
        );
    }

    /// Verifies `locate_liftoff` finds the exact sub-substep instant where `r(tau) == L0` and handles an already-extended starting state.
    #[test]
    fn locate_liftoff_solves_substep_crossing_to_tight_tolerance() {
        let params = vertical_params();
        let h = 0.0005;
        // Just below L0 moving upward at ~1 m/s so lift-off occurs roughly mid-substep.
        let s0 = SlipState {
            x: 0.0,
            y: 0.99975,
            vx: 0.0,
            vy: 1.002,
        };
        let (r0, _) = radial_state(s0, 0.0, 0.0);
        let s1 = rk4_stance_step(&params, s0, h);
        let (r1, rdot1) = radial_state(s1, 0.0, 0.0);
        assert!(r1 >= params.rest_length_m && rdot1 > 0.0);

        let (tau, s_lo) = locate_liftoff(&params, s0, r0, r1, 0.0, h);
        assert!(tau > 0.0 && tau < h);
        let (r_lo, _) = radial_state(s_lo, 0.0, 0.0);
        assert!(
            (r_lo - params.rest_length_m).abs() <= 1e-12,
            "lift-off leg length {r_lo} must equal L0"
        );

        // Already at L0 with no turnaround hint returns tau = 0.
        let s_at_l0 = SlipState {
            x: 0.0,
            y: 1.0,
            vx: 0.0,
            vy: 1.0,
        };
        let (tau0, state0) = locate_liftoff(&params, s_at_l0, 1.0, 1.0005, 0.0, h);
        assert_eq!(tau0, 0.0);
        assert_eq!(state0, s_at_l0);
    }
}
