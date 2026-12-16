//! Universal-variable two-body Kepler propagator with Stumpff `C`/`S`
//! functions and Laguerre–Conway safeguarded iteration.

use core::f64::consts::TAU;

use simbiguity_math::{
    float::{abs, cos, cosh, floor, ln, sin, sinh, sqrt},
    Vec3,
};

use crate::error::OrbitsError;

/// Stumpff function `C(z)`: `(1 − cos √z) / z` for `z > 0`,
/// `(cosh √(−z) − 1) / (−z)` for `z < 0`, and its Maclaurin series near `0`.
pub fn stumpff_c(z: f64) -> f64 {
    if z > 1e-2 {
        let s = sqrt(z);
        (1.0 - cos(s)) / z
    } else if z < -1e-2 {
        let s = sqrt(-z);
        (cosh(s) - 1.0) / (-z)
    } else {
        // 1/2! - z/4! + z^2/6! - z^3/8! + z^4/10! - z^5/12!
        0.5 + z
            * (-1.0 / 24.0
                + z * (1.0 / 720.0
                    + z * (-1.0 / 40_320.0 + z * (1.0 / 3_628_800.0 - z / 479_001_600.0))))
    }
}

/// Stumpff function `S(z)`: `(√z − sin √z) / (√z)³` for `z > 0`,
/// `(sinh √(−z) − √(−z)) / (√(−z))³` for `z < 0`, and its Maclaurin series near `0`.
pub fn stumpff_s(z: f64) -> f64 {
    if z > 1e-2 {
        let s = sqrt(z);
        (s - sin(s)) / (s * z)
    } else if z < -1e-2 {
        let s = sqrt(-z);
        (sinh(s) - s) / (s * (-z))
    } else {
        // 1/3! - z/5! + z^2/7! - z^3/9! + z^4/11! - z^5/13!
        1.0 / 6.0
            + z * (-1.0 / 120.0
                + z * (1.0 / 5_040.0
                    + z * (-1.0 / 362_880.0 + z * (1.0 / 39_916_800.0 - z / 6_227_020_800.0))))
    }
}

fn initial_chi_guess(alpha: f64, gm: f64, r0: f64, rv0: f64, dt_eff: f64, sqrt_gm_dt: f64) -> f64 {
    if alpha > 1e-12 {
        sqrt_gm_dt * alpha
    } else if alpha < -1e-12 {
        let a = 1.0 / alpha;
        let sign = if dt_eff >= 0.0 { 1.0 } else { -1.0 };
        let arg = (-2.0 * gm * alpha * dt_eff) / (rv0 + sign * sqrt(-gm * a) * (1.0 - r0 * alpha));
        let log_term = if arg > 1.0 { ln(arg) } else { 1.0 };
        sign * sqrt(-a) * log_term
    } else {
        sqrt_gm_dt / r0
    }
}

fn laguerre_conway_step(f_val: f64, r_chi: f64, fpp: f64) -> f64 {
    let disc = abs(16.0 * r_chi * r_chi - 20.0 * f_val * fpp);
    let root = sqrt(disc);
    let denom_pos = r_chi + root;
    let denom_neg = r_chi - root;
    let denom = if abs(denom_pos) >= abs(denom_neg) {
        denom_pos
    } else {
        denom_neg
    };
    if abs(denom) > 1e-30 {
        -5.0 * f_val / denom
    } else {
        -f_val / r_chi
    }
}

fn solve_universal_chi(
    alpha: f64,
    r0: f64,
    sigma0: f64,
    sqrt_gm_dt: f64,
    mut chi: f64,
) -> Result<(f64, f64, f64, f64), OrbitsError> {
    const MAX_ITERS: u32 = 64;
    let mut residual = f64::INFINITY;
    let mut c = 0.5;
    let mut s = 1.0 / 6.0;
    let mut z = 0.0;

    for _ in 0..MAX_ITERS {
        let chi2 = chi * chi;
        let chi3 = chi2 * chi;
        z = alpha * chi2;
        c = stumpff_c(z);
        s = stumpff_s(z);

        let f_val = sigma0 * chi2 * c + (1.0 - alpha * r0) * chi3 * s + r0 * chi - sqrt_gm_dt;
        let r_chi = sigma0 * chi * (1.0 - z * s) + (1.0 - alpha * r0) * chi2 * c + r0;
        residual = abs(f_val);

        if residual <= 1e-13 * (abs(sqrt_gm_dt) + r0) {
            break;
        }
        if abs(r_chi) < 1e-30 {
            return Err(OrbitsError::DegenerateOrbit);
        }

        let fpp = sigma0 * (1.0 - z * c) + (1.0 - alpha * r0) * chi * (1.0 - z * s);
        let d_chi = laguerre_conway_step(f_val, r_chi, fpp);
        chi += d_chi;
        if abs(d_chi) <= 1e-14 * (1.0 + abs(chi)) {
            let chi2_n = chi * chi;
            let chi3_n = chi2_n * chi;
            z = alpha * chi2_n;
            c = stumpff_c(z);
            s = stumpff_s(z);
            residual =
                abs(sigma0 * chi2_n * c + (1.0 - alpha * r0) * chi3_n * s + r0 * chi - sqrt_gm_dt);
            break;
        }
    }

    if residual > 1e-10 * (abs(sqrt_gm_dt) + r0) {
        return Err(OrbitsError::NoConvergence {
            solver: "propagate_universal",
            iterations: MAX_ITERS,
            residual,
        });
    }
    Ok((chi, z, c, s))
}

/// Propagates a two-body state `(pos, vel)` around `gm` (`m³/s²`) forward (or
/// backward) by `dt` seconds using universal variables and Lagrange `f`/`g`
/// functions with Stumpff `C`/`S`.
///
/// Works uniformly for elliptic, parabolic, and hyperbolic trajectories.
pub fn propagate_universal(
    pos: Vec3,
    vel: Vec3,
    gm: f64,
    dt: f64,
) -> Result<(Vec3, Vec3), OrbitsError> {
    if !pos.is_finite() || !vel.is_finite() {
        return Err(OrbitsError::InvalidParameter {
            name: "state",
            value: f64::NAN,
        });
    }
    if !gm.is_finite() || gm <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "gm",
            value: gm,
        });
    }
    if !dt.is_finite() {
        return Err(OrbitsError::InvalidParameter {
            name: "dt",
            value: dt,
        });
    }
    if dt == 0.0 {
        return Ok((pos, vel));
    }

    let r0 = pos.length();
    if r0 <= 0.0 {
        return Err(OrbitsError::DegenerateOrbit);
    }

    let sqrt_gm = sqrt(gm);
    let rv0 = pos.dot(vel);
    let alpha = 2.0 / r0 - vel.length_squared() / gm;

    let dt_eff = if alpha > 1e-18 {
        let a = 1.0 / alpha;
        let t_orb = TAU * a * sqrt(a) / sqrt_gm;
        if abs(dt) > 0.5 * t_orb {
            dt - floor(dt / t_orb + 0.5) * t_orb
        } else {
            dt
        }
    } else {
        dt
    };
    if abs(dt_eff) == 0.0 {
        return Ok((pos, vel));
    }

    let sigma0 = rv0 / sqrt_gm;
    let sqrt_gm_dt = sqrt_gm * dt_eff;
    let chi0 = initial_chi_guess(alpha, gm, r0, rv0, dt_eff, sqrt_gm_dt);
    let (chi, z, c, s) = solve_universal_chi(alpha, r0, sigma0, sqrt_gm_dt, chi0)?;

    let chi2 = chi * chi;
    let chi3 = chi2 * chi;
    let f = 1.0 - (chi2 / r0) * c;
    let g = dt_eff - (chi3 / sqrt_gm) * s;
    let r_vec = pos * f + vel * g;
    let r = r_vec.length();
    if r <= 0.0 {
        return Err(OrbitsError::DegenerateOrbit);
    }
    let f_dot = (sqrt_gm / (r * r0)) * chi * (z * s - 1.0);
    let g_dot = 1.0 - (chi2 / r) * c;
    Ok((r_vec, pos * f_dot + vel * g_dot))
}
