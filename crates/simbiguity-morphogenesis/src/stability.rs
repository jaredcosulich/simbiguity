//! Linear-stability analysis and Turing dispersion relation.
//!
//! For a two-species reaction–diffusion system linearised about its homogeneous
//! steady state `(u*, v*)`, spatial modes `exp(i k·x + λ t)` satisfy
//!
//! ```text
//! det(J − k² diag(D_u, D_v) − λ I) = 0
//! ```
//!
//! A **diffusion-driven (Turing) instability** occurs when the uniform state is
//! stable without diffusion (`tr(J) < 0` and `det(J) > 0`), yet there exists a
//! band of spatial wavenumbers `k ∈ (k_min, k_max)` with `Re(λ(k)) > 0`
//! (Turing 1952; Murray 2003, Ch. 2).

use alloc::vec::Vec;
use core::f64::consts::TAU;
use simbiguity_math::float;

use crate::models::Model;

/// One point on the dispersion relation `λ(k)` of a reaction–diffusion model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DispersionPoint {
    /// Spatial wavenumber `k >= 0` (radians per unit length).
    pub wavenumber: f64,
    /// Real part of the dominant eigenvalue `Re(λ(k))` (`> 0` grows).
    pub growth_rate: f64,
    /// Imaginary part `|Im(λ(k))|` (`> 0` indicates damped/growing oscillations).
    pub frequency: f64,
}

/// Evaluates the dominant eigenvalue `(Re(λ), |Im(λ)|)` at wavenumber `k >= 0`.
#[inline]
pub fn growth_rate_at(model: &Model, k: f64) -> DispersionPoint {
    let j = model.jacobian();
    let (d_u, d_v) = model.diffusions();
    let k2 = k * k;
    let a = j.f_u - k2 * d_u;
    let d = j.g_v - k2 * d_v;
    let tr = a + d;
    let det = a * d - j.f_v * j.g_u;
    let disc = tr * tr - 4.0 * det;
    if disc >= 0.0 {
        DispersionPoint {
            wavenumber: k,
            growth_rate: 0.5 * (tr + float::sqrt(disc)),
            frequency: 0.0,
        }
    } else {
        DispersionPoint {
            wavenumber: k,
            growth_rate: 0.5 * tr,
            frequency: 0.5 * float::sqrt(-disc),
        }
    }
}

/// Evaluates the dispersion relation [`DispersionPoint`] at every wavenumber in
/// `k_values`.
pub fn dispersion(model: &Model, k_values: &[f64]) -> Vec<DispersionPoint> {
    k_values.iter().map(|&k| growth_rate_at(model, k)).collect()
}

/// Returns `true` iff `model` satisfies all four Turing diffusion-driven
/// instability conditions (Murray 2003, eq. 2.27):
///
/// 1. `f_u + g_v < 0`
/// 2. `f_u g_v − f_v g_u > 0`
/// 3. `D_v f_u + D_u g_v > 0`
/// 4. `(D_v f_u + D_u g_v)² − 4 D_u D_v (f_u g_v − f_v g_u) > 0`
pub fn turing_unstable(model: &Model) -> bool {
    let j = model.jacobian();
    let (d_u, d_v) = model.diffusions();
    let tr = j.trace();
    let det = j.det();
    if !(tr < 0.0 && det > 0.0) {
        return false;
    }
    let cross = d_v * j.f_u + d_u * j.g_v;
    if cross <= 0.0 {
        return false;
    }
    cross * cross - 4.0 * d_u * d_v * det > 0.0
}

/// Returns the unstable wavenumber band `(k_min, k_max)` where `Re(λ(k)) > 0`,
/// or `None` if `model` is not Turing-unstable.
pub fn unstable_band(model: &Model) -> Option<(f64, f64)> {
    if !turing_unstable(model) {
        return None;
    }
    let j = model.jacobian();
    let (d_u, d_v) = model.diffusions();
    let det = j.det();
    let cross = d_v * j.f_u + d_u * j.g_v;
    let disc = cross * cross - 4.0 * d_u * d_v * det;
    if disc <= 0.0 {
        return None;
    }
    let root = float::sqrt(disc);
    let denom = 2.0 * d_u * d_v;
    let k2_min = (cross - root) / denom;
    let k2_max = (cross + root) / denom;
    if k2_max <= 0.0 {
        return None;
    }
    let k_min = float::sqrt(if k2_min > 0.0 { k2_min } else { 0.0 });
    let k_max = float::sqrt(k2_max);
    Some((k_min, k_max))
}

/// Returns the wavenumber `k_peak` that maximizes `Re(λ(k))` across the
/// unstable band, or `None` if `model` is not Turing-unstable.
///
/// Uses 64 iterations of golden-section search on `q = k² ∈ [k_min², k_max²]`
/// where `λ(q)` is strictly concave, locating `k_peak` to machine precision.
pub fn fastest_wavenumber(model: &Model) -> Option<f64> {
    let (k_min, k_max) = unstable_band(model)?;
    let j = model.jacobian();
    let (d_u, d_v) = model.diffusions();
    let eval_q = |q: f64| -> f64 {
        let a = j.f_u - q * d_u;
        let d = j.g_v - q * d_v;
        let tr = a + d;
        let det = a * d - j.f_v * j.g_u;
        let disc = tr * tr - 4.0 * det;
        if disc >= 0.0 {
            0.5 * (tr + float::sqrt(disc))
        } else {
            0.5 * tr
        }
    };

    let inv_phi = 0.618_033_988_749_894_9_f64;
    let mut lo = k_min * k_min;
    let mut hi = k_max * k_max;
    let mut c = hi - inv_phi * (hi - lo);
    let mut d = lo + inv_phi * (hi - lo);
    let mut fc = eval_q(c);
    let mut fd = eval_q(d);

    for _ in 0..64 {
        if fc < fd {
            lo = c;
            c = d;
            fc = fd;
            d = lo + inv_phi * (hi - lo);
            fd = eval_q(d);
        } else {
            hi = d;
            d = c;
            fd = fc;
            c = hi - inv_phi * (hi - lo);
            fc = eval_q(c);
        }
    }
    let q_peak = 0.5 * (lo + hi);
    if q_peak <= 0.0 {
        return None;
    }
    Some(float::sqrt(q_peak))
}

/// Returns the predicted dominant pattern wavelength `λ* = 2π / k_peak` from
/// linear stability theory, or `None` if `model` is not Turing-unstable.
pub fn fastest_wavelength(model: &Model) -> Option<f64> {
    let k = fastest_wavenumber(model)?;
    if k <= 0.0 {
        return None;
    }
    Some(TAU / k)
}

/// Returns the minimum inhibitor-to-activator diffusion ratio `d_c` required
/// for Turing instability for the model's current reaction Jacobian, or `None`
/// if the homogeneous steady state cannot become Turing-unstable for any
/// diffusion ratio (e.g. neither species self-activates or the homogeneous
/// state is itself unstable).
pub fn critical_diffusion_ratio(model: &Model) -> Option<f64> {
    let j = model.jacobian();
    let tr = j.trace();
    let det = j.det();
    if !(tr < 0.0 && det > 0.0) {
        return None;
    }
    // Let p > 0 be the self-activating diagonal entry and q < 0 be the
    // self-inhibiting diagonal entry, with cross term r = -f_v g_u > 0.
    // The Turing threshold solves (d * p + q)^2 = 4 d det, where d = D_inh / D_act.
    let (p, q) = if j.f_u > 0.0 && j.g_v < 0.0 {
        (j.f_u, j.g_v)
    } else if j.g_v > 0.0 && j.f_u < 0.0 {
        (j.g_v, j.f_u)
    } else {
        return None;
    };
    let cross_neg = -j.f_v * j.g_u;
    if cross_neg <= 0.0 {
        return None;
    }
    // Solve p^2 d^2 + 2(p q - 2 det) d + q^2 = 0 for the root with d * p + q > 0.
    // Since det = p q + cross_neg, (2 det - p q) = p q + 2 cross_neg.
    // Discriminant / 4 = (p q - 2 det)^2 - p^2 q^2 = 4 det (det - p q) = 4 det * cross_neg.
    let half_b = 2.0 * det - p * q;
    let sqrt_disc = 2.0 * float::sqrt(det * cross_neg);
    let d_c = (half_b + sqrt_disc) / (p * p);
    if d_c.is_finite() && d_c > 0.0 {
        Some(d_c)
    } else {
        None
    }
}
