//! Two-body Keplerian mechanics: Kepler's equation, orbital elements ↔ state
//! vectors, universal-variable propagation, orbital period, vis-viva speed,
//! and areal velocity.
//!
//! Coordinates are right-handed ecliptic Cartesian `(x, y, z)` in metres:
//! `+x` points to the J2000 vernal equinox, `+y` is 90° prograde in the
//! ecliptic plane, and `+z` points to the North Ecliptic Pole.

use core::f64::consts::{PI, TAU};

use simbiguity_math::{
    float::{abs, acos, atan2, clamp_f64, floor, sin, sin_cos, sqrt},
    Vec3,
};

use crate::error::OrbitsError;
pub use crate::universal::{propagate_universal, stumpff_c, stumpff_s};

/// Wraps an angle in radians into `[0, 2π)`.
#[inline]
pub fn wrap_two_pi(angle: f64) -> f64 {
    let w = angle - TAU * floor(angle / TAU);
    if w >= TAU {
        w - TAU
    } else if w < 0.0 {
        w + TAU
    } else {
        w
    }
}

/// Classical elliptic Keplerian orbital elements in SI units (metres, radians).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Elements {
    /// Semi-major axis `a`, metres (`> 0`).
    pub a: f64,
    /// Orbital eccentricity `e` (`0 <= e < 1`).
    pub e: f64,
    /// Inclination `i`, radians (`0 <= i <= π`).
    pub i: f64,
    /// Longitude of the ascending node `Ω`, radians.
    pub omega_asc: f64,
    /// Argument of periapsis `ω`, radians.
    pub omega_peri: f64,
    /// Mean anomaly `M₀` at epoch, radians.
    pub mean_anomaly: f64,
}

impl Elements {
    /// Longitude of periapsis `ϖ = Ω + ω`, wrapped to `[0, 2π)`.
    pub fn longitude_of_periapsis(&self) -> f64 {
        wrap_two_pi(self.omega_asc + self.omega_peri)
    }

    /// Mean longitude `λ = Ω + ω + M`, wrapped to `[0, 2π)`.
    pub fn mean_longitude(&self) -> f64 {
        wrap_two_pi(self.omega_asc + self.omega_peri + self.mean_anomaly)
    }

    /// Periapsis distance `q = a (1 − e)`, metres.
    pub fn periapsis(&self) -> f64 {
        self.a * (1.0 - self.e)
    }

    /// Apoapsis distance `Q = a (1 + e)`, metres.
    pub fn apoapsis(&self) -> f64 {
        self.a * (1.0 + self.e)
    }
}

/// Solves Kepler's equation `E − e sin E = M` for the eccentric anomaly `E`
/// (radians) given mean anomaly `mean_anomaly` (radians) and eccentricity
/// `eccentricity` in `[0, 1)`.
///
/// Uses Danby's initial guess and cubic Halley/Newton iterations with a hard
/// iteration cap, returning [`OrbitsError::NoConvergence`] if the residual
/// cannot be driven below `1e-14` rad.
pub fn solve_kepler(mean_anomaly: f64, eccentricity: f64) -> Result<f64, OrbitsError> {
    if !mean_anomaly.is_finite() {
        return Err(OrbitsError::InvalidParameter {
            name: "mean_anomaly",
            value: mean_anomaly,
        });
    }
    if !eccentricity.is_finite() || !(0.0..1.0).contains(&eccentricity) {
        return Err(OrbitsError::InvalidEccentricity(eccentricity));
    }

    let m = wrap_two_pi(mean_anomaly);
    if eccentricity == 0.0 {
        return Ok(m);
    }

    // Reduce to [-π, π] so the initial guess is symmetric around periapsis.
    let (m_red, shift) = if m > PI { (m - TAU, TAU) } else { (m, 0.0) };
    let sign = if m_red >= 0.0 { 1.0 } else { -1.0 };
    // Danby (1988) starter: E0 = M + 0.85 * e * sign(sin M).
    let mut e_anom = if abs(m_red) < 1e-15 {
        0.0
    } else {
        m_red + sign * 0.85 * eccentricity
    };

    const MAX_ITERS: u32 = 64;
    let mut residual = f64::INFINITY;
    for _ in 0..MAX_ITERS {
        let (se, ce) = sin_cos(e_anom);
        let f = e_anom - eccentricity * se - m_red;
        residual = abs(f);
        if residual <= 1e-15 {
            return Ok(wrap_two_pi(e_anom + shift));
        }
        let fp = 1.0 - eccentricity * ce;
        let fpp = eccentricity * se;
        let fppp = eccentricity * ce;
        // Danby's quartic / Halley-refinement step.
        let d1 = -f / fp;
        let d2 = -f / (fp + 0.5 * d1 * fpp);
        let d3 = -f / (fp + 0.5 * d2 * fpp + (d2 * d2) * fppp / 6.0);
        e_anom += d3;
        if abs(d3) <= 1e-15 {
            let (se2, _) = sin_cos(e_anom);
            residual = abs(e_anom - eccentricity * se2 - m_red);
            if residual <= 1e-14 {
                return Ok(wrap_two_pi(e_anom + shift));
            }
        }
    }

    Err(OrbitsError::NoConvergence {
        solver: "solve_kepler",
        iterations: MAX_ITERS,
        residual,
    })
}

/// Converts classical Keplerian [`Elements`] around gravitational parameter
/// `gm` (`m³/s²`) into ecliptic Cartesian position (m) and velocity (m/s).
pub fn elements_to_state(el: &Elements, gm: f64) -> Result<(Vec3, Vec3), OrbitsError> {
    if !el.a.is_finite() || el.a <= 0.0 {
        return Err(OrbitsError::InvalidSemiMajorAxis(el.a));
    }
    if !el.e.is_finite() || !(0.0..1.0).contains(&el.e) {
        return Err(OrbitsError::InvalidEccentricity(el.e));
    }
    if !gm.is_finite() || gm <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "gm",
            value: gm,
        });
    }
    if !el.i.is_finite() || !el.omega_asc.is_finite() || !el.omega_peri.is_finite() {
        return Err(OrbitsError::InvalidParameter {
            name: "angle",
            value: el.i,
        });
    }

    let e_anom = solve_kepler(el.mean_anomaly, el.e)?;
    let (se, ce) = sin_cos(e_anom);
    let one_minus_e2_sqrt = sqrt(1.0 - el.e * el.e);

    let x_orb = el.a * (ce - el.e);
    let y_orb = el.a * one_minus_e2_sqrt * se;
    let r = el.a * (1.0 - el.e * ce);
    let v_scale = sqrt(gm * el.a) / r;
    let vx_orb = -v_scale * se;
    let vy_orb = v_scale * one_minus_e2_sqrt * ce;

    let (so, co) = sin_cos(el.omega_asc);
    let (sw, cw) = sin_cos(el.omega_peri);
    let (si, ci) = sin_cos(el.i);

    // Perifocal unit vectors P (toward periapsis) and Q (90° ahead in plane).
    let px = co * cw - so * sw * ci;
    let py = so * cw + co * sw * ci;
    let pz = sw * si;

    let qx = -co * sw - so * cw * ci;
    let qy = -so * sw + co * cw * ci;
    let qz = cw * si;

    let pos = Vec3::new(
        px * x_orb + qx * y_orb,
        py * x_orb + qy * y_orb,
        pz * x_orb + qz * y_orb,
    );
    let vel = Vec3::new(
        px * vx_orb + qx * vy_orb,
        py * vx_orb + qy * vy_orb,
        pz * vx_orb + qz * vy_orb,
    );
    Ok((pos, vel))
}

/// Converts an ecliptic Cartesian state `(pos, vel)` around `gm` (`m³/s²`)
/// into osculating elliptic Keplerian [`Elements`].
pub fn state_to_elements(pos: Vec3, vel: Vec3, gm: f64) -> Result<Elements, OrbitsError> {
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

    let r = pos.length();
    let v2 = vel.length_squared();
    if r <= 0.0 {
        return Err(OrbitsError::DegenerateOrbit);
    }

    let h = pos.cross(vel);
    let h_mag = h.length();
    if h_mag <= 0.0 {
        return Err(OrbitsError::DegenerateOrbit);
    }

    let energy = 0.5 * v2 - gm / r;
    if energy >= 0.0 {
        return Err(OrbitsError::InvalidSemiMajorAxis(-gm / (2.0 * energy)));
    }
    let a = -gm / (2.0 * energy);

    let e_vec = vel.cross(h) / gm - pos / r;
    let e = e_vec.length();
    if e >= 1.0 {
        return Err(OrbitsError::InvalidEccentricity(e));
    }

    let i = acos(clamp_f64(h.z / h_mag, -1.0, 1.0));
    let n_vec = Vec3::new(-h.y, h.x, 0.0);
    let n_mag = n_vec.length();

    let omega_asc = if n_mag > 1e-12 * h_mag {
        wrap_two_pi(atan2(n_vec.y, n_vec.x))
    } else {
        0.0
    };

    let omega_peri = if e > 1e-12 {
        if n_mag > 1e-12 * h_mag {
            let cos_w = clamp_f64(n_vec.dot(e_vec) / (n_mag * e), -1.0, 1.0);
            let mut w = acos(cos_w);
            if e_vec.z < 0.0 {
                w = TAU - w;
            }
            wrap_two_pi(w)
        } else {
            // Equatorial eccentric orbit: longitude of periapsis in xy plane.
            let mut varpi = atan2(e_vec.y, e_vec.x);
            if h.z < 0.0 {
                varpi = -varpi;
            }
            wrap_two_pi(varpi)
        }
    } else {
        0.0
    };

    // True anomaly (or argument of latitude / true longitude for near-circular orbits).
    let nu = if e > 1e-12 {
        let cos_nu = clamp_f64(e_vec.dot(pos) / (e * r), -1.0, 1.0);
        let mut angle = acos(cos_nu);
        if pos.dot(vel) < 0.0 {
            angle = TAU - angle;
        }
        angle
    } else if n_mag > 1e-12 * h_mag {
        let cos_u = clamp_f64(n_vec.dot(pos) / (n_mag * r), -1.0, 1.0);
        let mut u = acos(cos_u);
        if pos.z < 0.0 {
            u = TAU - u;
        }
        u
    } else {
        let mut lam = atan2(pos.y, pos.x);
        if h.z < 0.0 {
            lam = -lam;
        }
        wrap_two_pi(lam)
    };

    let (s_nu, c_nu) = sin_cos(nu);
    let e_anom = atan2(sqrt(1.0 - e * e) * s_nu, e + c_nu);
    let mean_anomaly = wrap_two_pi(e_anom - e * sin(e_anom));

    Ok(Elements {
        a,
        e,
        i,
        omega_asc,
        omega_peri,
        mean_anomaly,
    })
}

/// Kepler's third law: orbital period `T = 2π √(a³ / GM)` in seconds.
pub fn period(semi_major_axis: f64, gm: f64) -> Result<f64, OrbitsError> {
    if !semi_major_axis.is_finite() || semi_major_axis <= 0.0 {
        return Err(OrbitsError::InvalidSemiMajorAxis(semi_major_axis));
    }
    if !gm.is_finite() || gm <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "gm",
            value: gm,
        });
    }
    Ok(TAU * semi_major_axis * sqrt(semi_major_axis / gm))
}

/// Vis-viva orbital speed `v = √(GM (2/r − 1/a))` in `m/s`.
///
/// For parabolic trajectories pass `a = f64::INFINITY`; for hyperbolic
/// trajectories pass a negative `a`.
pub fn vis_viva(radius: f64, semi_major_axis: f64, gm: f64) -> Result<f64, OrbitsError> {
    if !radius.is_finite() || radius <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "radius",
            value: radius,
        });
    }
    if semi_major_axis.is_nan() || semi_major_axis == 0.0 {
        return Err(OrbitsError::InvalidSemiMajorAxis(semi_major_axis));
    }
    if !gm.is_finite() || gm <= 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "gm",
            value: gm,
        });
    }
    let inv_a = if semi_major_axis.is_infinite() {
        0.0
    } else {
        1.0 / semi_major_axis
    };
    let v2 = gm * (2.0 / radius - inv_a);
    if v2 < 0.0 {
        return Err(OrbitsError::InvalidParameter {
            name: "radius",
            value: radius,
        });
    }
    Ok(sqrt(v2))
}

/// Areal velocity `dA/dt = ½ |r × v|` in `m²/s` (Kepler's second law).
#[inline]
pub fn areal_velocity(pos: Vec3, vel: Vec3) -> f64 {
    0.5 * pos.cross(vel).length()
}
