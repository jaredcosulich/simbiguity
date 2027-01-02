//! Exact linear surface gravity-wave dispersion, shoaling, and Snell
//! refraction over finite water depth.
//!
//! Solves Airy's dispersion relation:
//!
//! ```text
//! ω² = g · k · tanh(k · h)
//! ```
//!
//! with Newton–Raphson iteration from an asymptotic initial guess, recovering
//! both the deep-water limit `k = ω² / g` and the shallow-water limit
//! `k = ω / √(g · h)` to near machine precision.

use core::f64::consts::PI;

use simbiguity_math::float::{asin, cos, exp, sin, sqrt};

/// Standard gravitational acceleration `g` (`m/s²`).
pub const GRAVITY: f64 = 9.806_65;

/// Seawater density `ρ` (`kg/m³`).
pub const SEAWATER_DENSITY: f64 = 1025.0;

/// Evaluates `tanh(x)` stably in `#![no_std]` without overflow for large `|x|`.
#[inline]
pub(crate) fn tanh_stable(x: f64) -> f64 {
    if x >= 20.0 {
        1.0
    } else if x <= -20.0 {
        -1.0
    } else {
        let e = exp(-2.0 * x.abs());
        let t = (1.0 - e) / (1.0 + e);
        if x >= 0.0 {
            t
        } else {
            -t
        }
    }
}

/// Evaluates `sinh(x)` for moderate positive `x` (`0 <= x <= 40`).
#[inline]
pub(crate) fn sinh_pos(x: f64) -> f64 {
    0.5 * (exp(x) - exp(-x))
}

/// Deep-water angular frequency `ω = 2π / T` (`rad/s`) from wave period `T` (`s`).
#[inline]
pub fn angular_frequency_from_period(period_s: f64) -> f64 {
    if !period_s.is_finite() || period_s <= 0.0 {
        return 0.0;
    }
    2.0 * PI / period_s
}

/// Deep-water wavelength `L₀ = g · T² / (2π)` (`m`).
#[inline]
pub fn deep_wavelength(period_s: f64) -> f64 {
    if !period_s.is_finite() || period_s <= 0.0 {
        return 0.0;
    }
    GRAVITY * period_s * period_s / (2.0 * PI)
}

/// Deep-water wavenumber `k₀ = ω² / g` (`rad/m`).
#[inline]
pub fn deep_wavenumber(omega: f64) -> f64 {
    if !omega.is_finite() || omega <= 0.0 {
        return 0.0;
    }
    omega * omega / GRAVITY
}

/// Evaluates `ω = √(g · k · tanh(k · h))` (`rad/s`) for wavenumber `k`
/// (`rad/m`) and still-water depth `h` (`m`).
#[inline]
pub fn angular_frequency(k: f64, depth_m: f64) -> f64 {
    if !k.is_finite() || !depth_m.is_finite() || k <= 0.0 || depth_m <= 0.0 {
        return 0.0;
    }
    sqrt((GRAVITY * k * tanh_stable(k * depth_m)).max(0.0))
}

/// Solves the exact linear dispersion relation `ω² = g · k · tanh(k · h)` for
/// wavenumber `k` (`rad/m`) given angular frequency `omega` (`rad/s`) and
/// still-water depth `depth_m` (`m`).
///
/// Uses a smooth shallow-to-deep initial guess followed by Newton–Raphson
/// refinement (converges to `< 1e-13` relative error in 4–6 iterations).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn wavenumber(omega: f64, depth_m: f64) -> f64 {
    if !omega.is_finite() || !depth_m.is_finite() || omega <= 0.0 || depth_m <= 0.0 {
        return 0.0;
    }
    let y = omega * omega * depth_m / GRAVITY;
    if y >= 25.0 {
        // Deep-water limit: tanh(kh) == 1 to machine precision.
        return omega * omega / GRAVITY;
    }
    if y <= 1e-10 {
        // Shallow-water limit: kh * tanh(kh) ≈ (kh)² (1 - (kh)²/3).
        let kh = sqrt(y) * (1.0 + y / 6.0);
        return kh / depth_m;
    }

    // Fenton & McKee (1990) / Eckart-style positive initial guess for x = k * h.
    let mut x = if y < 1.0 {
        sqrt(y) * (1.0 + y / 6.0 + y * y / 36.0)
    } else {
        y / sqrt(tanh_stable(y))
    };

    // Newton-Raphson on f(x) = x * tanh(x) - y = 0.
    for _ in 0..10 {
        let th = tanh_stable(x);
        let f = x * th - y;
        let sech2 = 1.0 - th * th;
        let df = th + x * sech2;
        if df <= 1e-15 {
            break;
        }
        let step = f / df;
        x = (x - step).max(1e-12);
        if step.abs() <= 1e-14 * x {
            break;
        }
    }
    x / depth_m
}

/// Local wavelength `L = 2π / k` (`m`) for wave period `period_s` (`s`) and
/// water depth `depth_m` (`m`).
#[inline]
pub fn wavelength(period_s: f64, depth_m: f64) -> f64 {
    let omega = angular_frequency_from_period(period_s);
    let k = wavenumber(omega, depth_m);
    if k <= 0.0 {
        0.0
    } else {
        2.0 * PI / k
    }
}

/// Phase speed `c = ω / k` (`m/s`) at angular frequency `omega` and depth `depth_m`.
#[inline]
pub fn phase_speed(omega: f64, depth_m: f64) -> f64 {
    let k = wavenumber(omega, depth_m);
    if k <= 0.0 {
        0.0
    } else {
        omega / k
    }
}

/// Deep-water phase speed `c₀ = g / ω` (`m/s`).
#[inline]
pub fn deep_phase_speed(omega: f64) -> f64 {
    if !omega.is_finite() || omega <= 0.0 {
        return 0.0;
    }
    GRAVITY / omega
}

/// Ratio `n = c_g / c = ½ (1 + 2 k h / sinh(2 k h))` (`0.5` in deep water,
/// `1.0` in shallow water).
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn group_ratio_n(k: f64, depth_m: f64) -> f64 {
    let kh = (k * depth_m).max(0.0);
    if kh >= 20.0 {
        0.5
    } else if kh <= 1e-5 {
        1.0 - (kh * kh) / 3.0
    } else {
        let two_kh = 2.0 * kh;
        0.5 * (1.0 + two_kh / sinh_pos(two_kh))
    }
}

/// Group velocity `c_g = n · c` (`m/s`), the speed at which wave energy
/// propagates toward shore.
#[inline]
pub fn group_velocity(omega: f64, depth_m: f64) -> f64 {
    let k = wavenumber(omega, depth_m);
    if k <= 0.0 {
        return 0.0;
    }
    let c = omega / k;
    c * group_ratio_n(k, depth_m)
}

/// Linear shoaling coefficient `K_s = √(c_{g0} / c_g)` governing wave-height
/// amplification (`H / H₀ = K_s`) as waves enter shallow water prior to breaking.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn shoaling_coefficient(omega: f64, depth_m: f64) -> f64 {
    if !omega.is_finite() || !depth_m.is_finite() || omega <= 0.0 || depth_m <= 0.0 {
        return 1.0;
    }
    let cg0 = 0.5 * GRAVITY / omega;
    let cg = group_velocity(omega, depth_m);
    if cg <= 1e-12 {
        1.0
    } else {
        sqrt(cg0 / cg)
    }
}

/// Snell's law wave-ray refraction angle `θ` (`rad`) over parallel depth
/// contours: `sin(θ) / c = sin(θ₀) / c₀`.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn refract_angle(theta0_rad: f64, c0: f64, c_local: f64) -> f64 {
    if !theta0_rad.is_finite() || !c0.is_finite() || !c_local.is_finite() || c0 <= 0.0 {
        return 0.0;
    }
    let sin_theta = (sin(theta0_rad) * (c_local / c0)).clamp(-0.999_999, 0.999_999);
    asin(sin_theta)
}

/// Wave refraction coefficient `K_r = √(cos(θ₀) / cos(θ))` for straight parallel
/// contours.
#[inline]
pub fn refraction_coefficient(theta0_rad: f64, theta_rad: f64) -> f64 {
    let c0 = cos(theta0_rad).abs().max(1e-6);
    let c1 = cos(theta_rad).abs().max(1e-6);
    sqrt(c0 / c1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises `wavelength` directly so coverage tracks both valid and zero-period branches.
    #[test]
    fn wavelength_finite_depth_and_zero_period_guard() {
        let f: fn(f64, f64) -> f64 = wavelength;
        assert_eq!(core::hint::black_box(f)(0.0, 4.0), 0.0);
        let l_local = core::hint::black_box(f)(10.0, 4.0);
        let l_deep = deep_wavelength(10.0);
        assert!(l_local > 0.0 && l_local < l_deep);
    }

    /// Exercises `angular_frequency` and `deep_wavenumber` directly on valid
    /// and non-positive inputs and checks round-trip consistency with `wavenumber`.
    #[test]
    fn angular_frequency_round_trip_and_invalid_guards() {
        let f: fn(f64, f64) -> f64 = angular_frequency;
        assert_eq!(core::hint::black_box(f)(0.0, 5.0), 0.0);
        assert_eq!(core::hint::black_box(f)(0.2, -1.0), 0.0);
        assert_eq!(core::hint::black_box(f)(f64::NAN, 5.0), 0.0);
        let omega = core::hint::black_box(f)(0.25, 8.0);
        let k_back = wavenumber(omega, 8.0);
        assert!((k_back - 0.25).abs() < 1e-10, "k_back={k_back}");
        let dk: fn(f64) -> f64 = deep_wavenumber;
        assert_eq!(core::hint::black_box(dk)(0.0), 0.0);
        assert_eq!(core::hint::black_box(dk)(-1.0), 0.0);
        assert_eq!(core::hint::black_box(dk)(f64::NAN), 0.0);
        assert!((core::hint::black_box(dk)(omega) - omega * omega / GRAVITY).abs() < 1e-12);
    }
}
