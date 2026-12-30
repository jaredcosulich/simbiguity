//! Shallow-ice approximation (SIA) physics: Glen's flow law (`n = 3`),
//! Cuffey & Paterson (2010) Arrhenius rate factor `A(T)`, inclined-slab
//! analytical velocity, nonlinear ice diffusivity, the Vialov (1958)
//! steady-state ice-cap profile, and the Halfar (1983) time-dependent
//! axisymmetric ice-dome similarity solution.

use simbiguity_math::float::{abs, clamp_f64, exp, powf, sqrt};
use simbiguity_math::F64x2;

/// Standard density of glacial ice `ρ`, `kg/m³` (Cuffey & Paterson 2010).
pub const ICE_DENSITY: f64 = 917.0;

/// Standard gravitational acceleration `g`, `m/s²`.
pub const GRAVITY: f64 = 9.81;

/// Glen's flow law stress exponent `n` (Glen 1955; Cuffey & Paterson 2010).
pub const GLEN_N: f64 = 3.0;

/// Recommended Glen rate factor `A` for temperate ice at `0 °C` (`273.15 K`),
/// in `Pa⁻³ s⁻¹` (Cuffey & Paterson 2010, Table 3.4).
pub const TEMPERATE_A: f64 = 2.4e-24;

/// Seconds in one Julian year (`365.25 * 86400`), `s/yr`.
pub const SECONDS_PER_YEAR: f64 = 31_557_600.0;

/// Minimum thickness below which a cell is treated as ice-free, `m`.
pub const H_DRY: f64 = 1e-6;

/// Ice melting point at standard atmospheric pressure, `K`.
pub const MELTING_TEMP_K: f64 = 273.15;

/// Transition temperature `T*` (`-10 °C`) in the Cuffey & Paterson (2010)
/// piecewise Arrhenius relation, `K`.
const ARRHENIUS_T_STAR: f64 = 263.15;

/// Reference rate factor `A*` at `T* = 263.15 K`, `Pa⁻³ s⁻¹`
/// (Cuffey & Paterson 2010, Table 3.4 & eq. 3.35).
const ARRHENIUS_A_STAR: f64 = 3.5e-25;

/// Activation energy `Q_-` for `T <= -10 °C`, `J/mol` (Cuffey & Paterson 2010).
const Q_COLD: f64 = 6.0e4;

/// Activation energy `Q_+` for `T > -10 °C`, `J/mol` (Cuffey & Paterson 2010).
const Q_WARM: f64 = 1.15e5;

/// Ideal gas constant `R`, `J/(mol·K)`.
const GAS_CONSTANT: f64 = 8.314_462_618;

/// Computes the Glen flow-law rate factor `A(T)` in `Pa⁻³ s⁻¹` for ice at
/// temperature `temp_k` (Kelvin), following Cuffey & Paterson (2010, eq. 3.35
/// & Table 3.4).
///
/// Temperatures above `273.15 K` are clamped to `273.15 K` (`0 °C`), where
/// `A ≈ 2.4 × 10⁻²⁴ Pa⁻³ s⁻¹`; temperatures below `150 K` are clamped to
/// `150 K`.
#[inline]
pub fn rate_factor_a(temp_k: f64) -> f64 {
    let t = clamp_f64(temp_k, 150.0, MELTING_TEMP_K);
    if (t - MELTING_TEMP_K).abs() < 1e-12 {
        return TEMPERATE_A;
    }
    let q = if t > ARRHENIUS_T_STAR { Q_WARM } else { Q_COLD };
    let exponent = -(q / GAS_CONSTANT) * (1.0 / t - 1.0 / ARRHENIUS_T_STAR);
    ARRHENIUS_A_STAR * exp(exponent)
}

/// Converts a surface gradient magnitude `|∇s| = tan α` into `sin α` without
/// inverse trig: `sin α = |∇s| / √(1 + |∇s|²)`.
#[inline]
pub fn sin_slope(grad_mag: f64) -> f64 {
    if grad_mag <= 0.0 {
        return 0.0;
    }
    grad_mag / sqrt(1.0 + grad_mag * grad_mag)
}

/// Basal driving stress `τ_d = ρ g H sin α`, in Pascals (`Pa`).
#[inline]
pub fn driving_stress(thickness_m: f64, sin_alpha: f64) -> f64 {
    if thickness_m <= 0.0 || sin_alpha <= 0.0 {
        return 0.0;
    }
    ICE_DENSITY * GRAVITY * thickness_m * sin_alpha
}

/// Analytical Glen-law (`n = 3`) surface deformational velocity of a parallel-sided
/// inclined ice slab of thickness `thickness_m` (m) on slope `sin_alpha`:
///
/// `u_s = [2 A / (n + 1)] · (ρ g sin α)^n · H^(n + 1)` (in `m/s`).
#[inline]
pub fn slab_surface_velocity(thickness_m: f64, sin_alpha: f64, rate_factor_a: f64) -> f64 {
    if thickness_m <= 0.0 || sin_alpha <= 0.0 || rate_factor_a <= 0.0 {
        return 0.0;
    }
    let rg_s = ICE_DENSITY * GRAVITY * sin_alpha;
    let h2 = thickness_m * thickness_m;
    let h4 = h2 * h2;
    (2.0 * rate_factor_a / (GLEN_N + 1.0)) * (rg_s * rg_s * rg_s) * h4
}

/// Depth-averaged deformational velocity of an inclined ice slab (`n = 3`):
///
/// `ū_d = [2 A / (n + 2)] · (ρ g sin α)^n · H^(n + 1)` (in `m/s`).
#[inline]
pub fn deformational_mean_velocity(thickness_m: f64, sin_alpha: f64, rate_factor_a: f64) -> f64 {
    if thickness_m <= 0.0 || sin_alpha <= 0.0 || rate_factor_a <= 0.0 {
        return 0.0;
    }
    let rg_s = ICE_DENSITY * GRAVITY * sin_alpha;
    let h2 = thickness_m * thickness_m;
    let h4 = h2 * h2;
    (2.0 * rate_factor_a / (GLEN_N + 2.0)) * (rg_s * rg_s * rg_s) * h4
}

/// Nonlinear SIA deformational diffusivity `D_d` (`m²/s`) such that the
/// depth-integrated deformational flux is `q_d = -D_d ∇s`:
///
/// `D_d = [2 A / (n + 2)] · (ρ g)^3 · H^5 · |∇s|² / (1 + |∇s|²)^(3/2)`.
///
/// Uses `grad_sq = |∇s|²` directly so there is no `0/0` singularity at a flat
/// ice divide (`|∇s| = 0`).
#[inline]
pub fn deformational_diffusivity(thickness_m: f64, grad_sq: f64, rate_factor_a: f64) -> f64 {
    if thickness_m <= H_DRY || grad_sq <= 0.0 || rate_factor_a <= 0.0 {
        return 0.0;
    }
    let rg = ICE_DENSITY * GRAVITY;
    let rg3 = rg * rg * rg;
    let h2 = thickness_m * thickness_m;
    let h5 = h2 * h2 * thickness_m;
    let one_plus_g2 = 1.0 + grad_sq;
    let denom = one_plus_g2 * sqrt(one_plus_g2);
    (2.0 * rate_factor_a / (GLEN_N + 2.0)) * rg3 * h5 * (grad_sq / denom)
}

/// Two-lane SIMD [`deformational_diffusivity`], bit-identical per lane.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn deformational_diffusivity_x2(
    thickness_m: F64x2,
    grad_sq: F64x2,
    rate_factor_a: f64,
) -> F64x2 {
    let zero = F64x2::splat(0.0);
    if rate_factor_a <= 0.0 {
        return zero;
    }
    let active = thickness_m.gt(F64x2::splat(H_DRY)) & grad_sq.gt(zero);
    let rg = ICE_DENSITY * GRAVITY;
    let rg3 = rg * rg * rg;
    let coeff = F64x2::splat((2.0 * rate_factor_a / (GLEN_N + 2.0)) * rg3);
    let h2 = thickness_m * thickness_m;
    let h5 = h2 * h2 * thickness_m;
    let one_plus_g2 = F64x2::splat(1.0) + grad_sq;
    let denom = one_plus_g2 * one_plus_g2.sqrt();
    let val = coeff * h5 * (grad_sq / denom);
    F64x2::select(active, val, zero)
}

/// Analytical Vialov (1958) divide thickness `H_0` (metres) for a steady-state
/// isothermal (`n = 3`) ice cap on a flat bed over `[-L, L]` with uniform
/// accumulation rate `accum_m_per_s` (`m/s`) and zero basal sliding:
///
/// `H_0 = 2^(3/8) · [5 a / (2 A (ρ g)^3)]^(1/8) · L^(1/2)`.
pub fn vialov_dome_height(half_span_m: f64, accum_m_per_s: f64, rate_factor_a: f64) -> f64 {
    if half_span_m <= 0.0 || accum_m_per_s <= 0.0 || rate_factor_a <= 0.0 {
        return 0.0;
    }
    let rg = ICE_DENSITY * GRAVITY;
    let rg3 = rg * rg * rg;
    let c = (GLEN_N + 2.0) * accum_m_per_s / (2.0 * rate_factor_a * rg3);
    let two_pow = powf(2.0, GLEN_N / (2.0 * GLEN_N + 2.0));
    let c_pow = powf(c, 1.0 / (2.0 * GLEN_N + 2.0));
    two_pow * c_pow * sqrt(half_span_m)
}

/// Analytical Vialov (1958) steady-state thickness `H(x)` (metres) at distance
/// `x_from_divide_m` from the centre of a flat-bed ice cap of half-span
/// `half_span_m` (`L`), uniform accumulation `accum_m_per_s` (`m/s`), and rate
/// factor `rate_factor_a` (`Pa⁻³ s⁻¹`):
///
/// `H(x) = H_0 · [1 - (|x| / L)^(4/3)]^(3/8)`.
pub fn vialov_thickness(
    x_from_divide_m: f64,
    half_span_m: f64,
    accum_m_per_s: f64,
    rate_factor_a: f64,
) -> f64 {
    if half_span_m <= 0.0 || accum_m_per_s <= 0.0 || rate_factor_a <= 0.0 {
        return 0.0;
    }
    let r = abs(x_from_divide_m) / half_span_m;
    if r >= 1.0 {
        return 0.0;
    }
    let h0 = vialov_dome_height(half_span_m, accum_m_per_s, rate_factor_a);
    let inner = 1.0 - powf(r, (GLEN_N + 1.0) / GLEN_N);
    if inner <= 0.0 {
        return 0.0;
    }
    h0 * powf(inner, GLEN_N / (2.0 * GLEN_N + 2.0))
}

/// Characteristic time scale `t_0` (seconds) of the Halfar (1983)
/// time-dependent axisymmetric isothermal (`n = 3`) ice-dome similarity
/// solution on a flat bed with zero mass balance and zero basal sliding:
///
/// `Γ = 2 A (ρ g)^3 / 5`, `t_0 = (1 / (18 Γ)) · (7 / 4)^3 · R_0^4 / H_0^7`,
///
/// where `r0_m` is the initial dome margin radius `R_0` (metres), `h0_m` is
/// the initial central thickness `H_0` (metres), and `rate_factor_a` is Glen's
/// flow-law rate factor `A` (`Pa⁻³ s⁻¹`). Returns `0.0` if any input is
/// non-positive or non-finite.
pub fn halfar_t0(r0_m: f64, h0_m: f64, rate_factor_a: f64) -> f64 {
    if !(r0_m.is_finite()
        && r0_m > 0.0
        && h0_m.is_finite()
        && h0_m > 0.0
        && rate_factor_a.is_finite()
        && rate_factor_a > 0.0)
    {
        return 0.0;
    }
    let rg = ICE_DENSITY * GRAVITY;
    let rg3 = rg * rg * rg;
    let gamma = (2.0 * rate_factor_a / (GLEN_N + 2.0)) * rg3;
    let seven_quarters = 7.0 / 4.0;
    let coeff = (seven_quarters * seven_quarters * seven_quarters) / (18.0 * gamma);
    let r2 = r0_m * r0_m;
    let r4 = r2 * r2;
    let h2 = h0_m * h0_m;
    let h4 = h2 * h2;
    let h7 = h4 * h2 * h0_m;
    coeff * (r4 / h7)
}

/// Analytical Halfar (1983) time-dependent thickness `H(r, t)` (metres) of an
/// axisymmetric isothermal (`n = 3`) ice dome spreading under its own weight on
/// a flat bed with zero surface mass balance and zero basal sliding (Bueler
/// et al. 2005, Test B):
///
/// `H(r, t) = H_0 · (t_0 / t)^(1/9) · [1 - ((t_0 / t)^(1/18) · |r| / R_0)^(4/3)]^(3/7)`,
///
/// with characteristic time `t_0 = halfar_t0(r0_m, h0_m, rate_factor_a)`. At
/// `t_s = t_0`, the dome has central thickness `h0_m` and margin radius `r0_m`;
/// for `t_s > t_0`, the centre thins as `(t_0 / t_s)^(1/9)` while the margin
/// spreads outward as `R(t_s) = R_0 · (t_s / t_0)^(1/18)` at constant total
/// ice volume. Returns `0.0` at or beyond the margin, or for non-positive /
/// non-finite inputs.
pub fn halfar_thickness(r_m: f64, t_s: f64, r0_m: f64, h0_m: f64, rate_factor_a: f64) -> f64 {
    if !(r_m.is_finite()
        && t_s.is_finite()
        && t_s > 0.0
        && r0_m.is_finite()
        && r0_m > 0.0
        && h0_m.is_finite()
        && h0_m > 0.0
        && rate_factor_a.is_finite()
        && rate_factor_a > 0.0)
    {
        return 0.0;
    }
    let t0 = halfar_t0(r0_m, h0_m, rate_factor_a);
    if !(t0.is_finite() && t0 > 0.0) {
        return 0.0;
    }
    let tau = t0 / t_s;
    let height_scale = powf(tau, 1.0 / 9.0);
    let radius_scale = powf(tau, 1.0 / 18.0);
    let eta = radius_scale * (abs(r_m) / r0_m);
    if eta >= 1.0 {
        return 0.0;
    }
    let inner = 1.0 - powf(eta, 4.0 / 3.0);
    if inner <= 0.0 {
        return 0.0;
    }
    h0_m * height_scale * powf(inner, 3.0 / 7.0)
}
