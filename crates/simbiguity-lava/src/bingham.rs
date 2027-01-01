//! Depth-averaged Bingham–Jeffreys gravity-current velocity and volumetric flux.
//!
//! For an inertia-free creeping Bingham sheet of thickness $h$, density $\rho$,
//! plastic viscosity $\mu$, and yield stress $\tau_y$ flowing down a slope of
//! inclination $\alpha$:
//!
//! - **Jeffreys (1925) Newtonian sheet velocity**:
//!   $$u_J = \frac{\rho g h^2 \sin\alpha}{3\mu}$$
//! - **Critical yield thickness** (Hulme 1974):
//!   $$h_c = \frac{\tau_y}{\rho g \sin\alpha}$$
//! - **Bingham depth-averaged velocity** (zero for $h \le h_c$):
//!   $$\bar{u} = u_J \left(1 - \frac{3}{2}\frac{h_c}{h} + \frac{1}{2}\left(\frac{h_c}{h}\right)^3\right)$$
//! - **Volumetric flux per unit width**: $q = h \bar{u}$.

use simbiguity_math::float::{abs, sqrt};
use simbiguity_math::F64x2;

/// Standard gravitational acceleration `g` in m/s² used across the lava solver.
pub const GRAVITY: f64 = 9.81;

/// Minimum wet thickness in metres below which a cell is treated as dry.
pub const H_DRY: f64 = 1.0e-7;

/// Computes `sin(α)` from a non-negative free-surface slope magnitude `|∇η| = tan(α)`:
/// `sin(α) = |∇η| / sqrt(1 + |∇η|²)`.
#[inline]
pub fn sin_slope(slope_mag: f64) -> f64 {
    if !slope_mag.is_finite() || slope_mag <= 0.0 {
        return 0.0;
    }
    slope_mag / sqrt(1.0 + slope_mag * slope_mag)
}

/// Depth-averaged Jeffreys (1925) sheet velocity in m/s for a Newtonian fluid
/// of thickness `thickness_m`, density `density`, plastic viscosity `viscosity`,
/// on a slope with sine `sin_alpha`:
///
/// `u_J = ρ g H² sin(α) / (3 μ)`.
#[inline]
pub fn jeffreys_velocity(density: f64, thickness_m: f64, viscosity: f64, sin_alpha: f64) -> f64 {
    if thickness_m <= 0.0 || viscosity <= 0.0 || sin_alpha <= 0.0 || density <= 0.0 {
        return 0.0;
    }
    (density * GRAVITY * thickness_m * thickness_m * sin_alpha) / (3.0 * viscosity)
}

/// Critical Bingham yield thickness `h_c = τ_y / (ρ g sin(α))` in metres.
///
/// A sheet thinner than `h_c` cannot overcome its basal yield stress and stops
/// moving completely. Returns `f64::INFINITY` when `sin_alpha <= 0` and
/// `yield_stress_pa > 0`, or `0.0` when `yield_stress_pa <= 0`.
#[inline]
pub fn yield_thickness(yield_stress_pa: f64, density: f64, sin_alpha: f64) -> f64 {
    if yield_stress_pa <= 0.0 {
        return 0.0;
    }
    let denom = density * GRAVITY * sin_alpha;
    if denom <= 0.0 {
        return f64::INFINITY;
    }
    yield_stress_pa / denom
}

/// Depth-averaged Bingham–Jeffreys velocity in m/s for thickness `thickness_m`,
/// density `density`, viscosity `viscosity`, yield stress `yield_stress_pa`,
/// and slope sine `sin_alpha`.
///
/// Returns exactly `0.0` whenever `thickness_m <= yield_thickness(...)`.
#[inline]
pub fn bingham_velocity(
    density: f64,
    thickness_m: f64,
    viscosity: f64,
    yield_stress_pa: f64,
    sin_alpha: f64,
) -> f64 {
    if thickness_m <= H_DRY || viscosity <= 0.0 || sin_alpha <= 0.0 || density <= 0.0 {
        return 0.0;
    }
    let tau_b = density * GRAVITY * thickness_m * sin_alpha;
    if yield_stress_pa >= tau_b {
        return 0.0;
    }
    let r = if yield_stress_pa <= 0.0 {
        0.0
    } else {
        yield_stress_pa / tau_b
    };
    let factor = 1.0 - 1.5 * r + 0.5 * r * r * r;
    if factor <= 0.0 {
        return 0.0;
    }
    jeffreys_velocity(density, thickness_m, viscosity, sin_alpha) * factor
}

/// Volumetric discharge per unit width `q = h * u_bar` in m²/s.
#[inline]
pub fn bingham_flux(
    density: f64,
    thickness_m: f64,
    viscosity: f64,
    yield_stress_pa: f64,
    sin_alpha: f64,
) -> f64 {
    thickness_m * bingham_velocity(density, thickness_m, viscosity, yield_stress_pa, sin_alpha)
}

/// Evaluates the signed normal volumetric flux per unit width `q_n` (m²/s)
/// across a grid face driven by normal surface gradient `grad_n` and transverse
/// gradient `grad_t` (both positive in the +axis direction, so flow moves along
/// `-grad_n`).
///
/// Returns `(q_n, speed_mag)` where `q_n > 0` flows from left/back cell to
/// right/front cell.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn face_bingham_flux(
    grad_n: f64,
    grad_t: f64,
    donor_h: f64,
    density: f64,
    viscosity: f64,
    yield_stress_pa: f64,
) -> (f64, f64) {
    if donor_h <= H_DRY || abs(grad_n) <= 1.0e-15 {
        return (0.0, 0.0);
    }
    let slope_mag = sqrt(grad_n * grad_n + grad_t * grad_t);
    if slope_mag <= 1.0e-15 {
        return (0.0, 0.0);
    }
    let sin_a = sin_slope(slope_mag);
    let speed = bingham_velocity(density, donor_h, viscosity, yield_stress_pa, sin_a);
    if speed <= 0.0 {
        return (0.0, 0.0);
    }
    // Project downslope flux vector `q = h * speed * (-∇η / |∇η|)` onto face normal.
    let q_n = donor_h * speed * (-grad_n / slope_mag);
    (q_n, speed)
}

/// Two-lane SIMD [`face_bingham_flux`], bit-identical per lane.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn face_bingham_flux_x2(
    grad_n: F64x2,
    grad_t: F64x2,
    donor_h: F64x2,
    density: f64,
    viscosity: F64x2,
    yield_stress_pa: F64x2,
) -> (F64x2, F64x2) {
    let zero = F64x2::splat(0.0);
    let one = F64x2::splat(1.0);
    let h_dry = F64x2::splat(H_DRY);
    let eps = F64x2::splat(1.0e-15);

    let active_in = donor_h.gt(h_dry) & grad_n.abs().gt(eps);
    let slope_mag = (grad_n * grad_n + grad_t * grad_t).sqrt();
    let valid_slope = active_in & slope_mag.gt(eps);
    let safe_slope = F64x2::select(valid_slope, slope_mag, one);
    let sin_a = F64x2::select(
        valid_slope,
        slope_mag / (one + slope_mag * slope_mag).sqrt(),
        zero,
    );

    let rho_g = F64x2::splat(density * GRAVITY);
    let tau_b = rho_g * donor_h * sin_a;
    let valid_visc = valid_slope & viscosity.gt(zero) & sin_a.gt(zero) & yield_stress_pa.lt(tau_b);
    if !valid_visc.any() {
        return (zero, zero);
    }
    let safe_tau_b = F64x2::select(valid_visc, tau_b, one);
    let r = F64x2::select(yield_stress_pa.le(zero), zero, yield_stress_pa / safe_tau_b);
    let factor = one - F64x2::splat(1.5) * r + F64x2::splat(0.5) * r * r * r;
    let positive_factor = valid_visc & factor.gt(zero);
    let safe_visc = F64x2::select(positive_factor, viscosity, one);
    let u_j = (rho_g * donor_h * donor_h * sin_a) / (F64x2::splat(3.0) * safe_visc);
    let speed_raw = u_j * factor;
    let speed = F64x2::select(positive_factor & speed_raw.gt(zero), speed_raw, zero);
    let q_n = F64x2::select(
        speed.gt(zero),
        donor_h * speed * (-grad_n / safe_slope),
        zero,
    );
    (q_n, speed)
}
