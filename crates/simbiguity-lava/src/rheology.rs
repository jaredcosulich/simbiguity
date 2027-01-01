//! Magma rheology: temperature-dependent melt viscosity, crystallinity, and yield stress.
//!
//! Melt viscosity follows the Vogel–Fulcher–Tammann (VFT) form calibrated for
//! natural silicate melts by Giordano, Russell & Dingwell (2008),
//! *Earth Planet. Sci. Lett.* 271, 123–134:
//!
//! $$\log_{10} \mu_{\text{melt}}(T) = A + \frac{B}{T - C}$$
//!
//! where $A = -4.55$ (log10 Pa·s) is the shared high-temperature asymptote and
//! $(B, C)$ depend on melt composition (basalt vs andesite).
//!
//! As the magma cools between liquidus $T_{\text{liq}}$ and solidus
//! $T_{\text{sol}}$, suspended crystals grow to volume fraction $\phi(T)$,
//! multiplying viscosity via the Einstein–Roscoe relation
//! $(1 - \phi / \phi_{\max})^{-2.5}$ and raising the Bingham yield stress
//! $\tau_y(\phi)$ (Dragoni 1989; Pinkerton & Stevenson 1992).

use simbiguity_math::float::{clamp_f64, exp, pow10, sqrt};

pub use crate::params::{LavaKind, LavaParams};

/// Maximum effective viscosity cap in Pa·s when lava is completely solidified.
pub const MAX_VISCOSITY_PA_S: f64 = 1.0e12;

/// Maximum yield stress cap in Pa when lava is completely solidified.
pub const MAX_YIELD_STRESS_PA: f64 = 1.0e7;

/// Equilibrium crystal volume fraction `φ(T)` in `[0, φ_max]`.
///
/// Uses a smooth S-curve (cubic Hermite step) between `liquidus_temp` (`φ = 0`)
/// and `solidus_temp` (`φ = φ_max`) so crystallinity and latent heat release
/// behave smoothly across the crystallisation interval.
#[inline]
pub fn crystal_fraction(temp_k: f64, params: &LavaParams) -> f64 {
    if !temp_k.is_finite() || temp_k >= params.liquidus_temp {
        return 0.0;
    }
    if temp_k <= params.solidus_temp {
        return params.max_crystal_fraction;
    }
    let span = params.liquidus_temp - params.solidus_temp;
    let u = clamp_f64((params.liquidus_temp - temp_k) / span, 0.0, 1.0);
    // Smooth cubic S-curve: 3u^2 - 2u^3
    params.max_crystal_fraction * (u * u * (3.0 - 2.0 * u))
}

/// Magnitude of the temperature derivative `|dφ/dT|` in `1/K`, used for
/// apparent heat capacity `c_p_eff = c_p + L * |dφ/dT|`.
#[inline]
pub fn crystal_fraction_slope(temp_k: f64, params: &LavaParams) -> f64 {
    if !temp_k.is_finite() || temp_k >= params.liquidus_temp || temp_k <= params.solidus_temp {
        return 0.0;
    }
    let span = params.liquidus_temp - params.solidus_temp;
    let u = clamp_f64((params.liquidus_temp - temp_k) / span, 0.0, 1.0);
    params.max_crystal_fraction * (6.0 * u * (1.0 - u)) / span
}

/// Pure silicate melt viscosity `μ_melt(T)` in Pa·s from the Giordano, Russell
/// & Dingwell (2008) Vogel–Fulcher–Tammann (VFT) fit:
/// `log10(μ_melt) = A + B / (T - C)`.
#[inline]
pub fn vft_melt_viscosity(temp_k: f64, params: &LavaParams) -> f64 {
    if !temp_k.is_finite() || temp_k <= params.vft_c + 1.0 {
        return MAX_VISCOSITY_PA_S;
    }
    let log10_mu = params.vft_a + params.vft_b / (temp_k - params.vft_c);
    if log10_mu >= 12.0 {
        return MAX_VISCOSITY_PA_S;
    }
    let mu = pow10(log10_mu);
    clamp_f64(mu, 1.0e-3, MAX_VISCOSITY_PA_S)
}

/// Effective bulk lava viscosity `μ(T)` in Pa·s, combining the Giordano et al.
/// (2008) VFT melt viscosity with the Einstein–Roscoe crystal-suspension factor
/// `(1 - φ / φ_max)^(-2.5)`.
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn effective_viscosity(temp_k: f64, params: &LavaParams) -> f64 {
    if let Some(mu) = params.fixed_viscosity {
        return mu;
    }
    let phi = crystal_fraction(temp_k, params);
    let rel = phi / params.max_crystal_fraction;
    if rel >= 0.995 {
        return MAX_VISCOSITY_PA_S;
    }
    let mu_melt = vft_melt_viscosity(temp_k, params);
    let one_minus = 1.0 - rel;
    let susp = 1.0 / (one_minus * one_minus * sqrt(one_minus));
    clamp_f64(mu_melt * susp, 1.0e-3, MAX_VISCOSITY_PA_S)
}

/// Bingham yield stress `τ_y(T)` in Pa growing with crystal fraction `φ(T)`
/// (Dragoni 1989 / Pinkerton & Stevenson 1992).
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn yield_stress(temp_k: f64, params: &LavaParams) -> f64 {
    if let Some(ty) = params.fixed_yield_stress {
        return ty;
    }
    let phi = crystal_fraction(temp_k, params);
    let rel = clamp_f64(phi / params.max_crystal_fraction, 0.0, 1.0);
    if rel == 0.0 {
        return clamp_f64(params.base_yield_stress, 0.0, MAX_YIELD_STRESS_PA);
    }
    let rel3 = rel * rel * rel;
    let ty = params.base_yield_stress
        + params.yield_stress_scale * rel3 * exp(params.yield_stress_exp * rel);
    clamp_f64(ty, 0.0, MAX_YIELD_STRESS_PA)
}
