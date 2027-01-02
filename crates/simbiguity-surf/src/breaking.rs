//! Wave breaking criteria, surf-similarity (Iribarren) breaker classification,
//! McCowan depth-limited breaking, and Battjes–Janssen bore dissipation.

use simbiguity_math::float::{exp, ln, sqrt};

use crate::dispersion::{
    angular_frequency_from_period, deep_phase_speed, deep_wavelength, phase_speed, refract_angle,
    refraction_coefficient, shoaling_coefficient, GRAVITY, SEAWATER_DENSITY,
};

/// McCowan (1894) canonical depth-limited breaking ratio `γ_b = H_b / h_b`.
pub const MCCOWAN_GAMMA: f64 = 0.78;

/// Default Battjes & Janssen (1978) bore dissipation tuning factor `α`.
pub const DEFAULT_BJ_ALPHA: f64 = 1.0;

/// Surf-zone breaker morphology classified by the deep-water Iribarren number
/// `ξ₀ = tan(β) / √(H₀ / L₀)` (Battjes 1974).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakerType {
    /// `ξ₀ < 0.5`: gentle beach slope or steep waves; foam spills steadily
    /// down the wave face across a broad surf zone.
    Spilling,
    /// `0.5 ≤ ξ₀ ≤ 3.3`: moderate-to-steep beach slope; the crest steepens,
    /// pitches forward, and curls into a plunging barrel.
    Plunging,
    /// `ξ₀ > 3.3`: very steep beach or long low swell; waves surge rapidly up
    /// the beach face with minimal crest overturning.
    Surging,
}

impl BreakerType {
    /// Human-readable label for readouts and UI badges.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Spilling => "Spilling",
            Self::Plunging => "Plunging",
            Self::Surging => "Surging",
        }
    }

    /// Numeric code (`0 = spilling`, `1 = plunging`, `2 = surging`).
    pub const fn code(self) -> u32 {
        match self {
            Self::Spilling => 0,
            Self::Plunging => 1,
            Self::Surging => 2,
        }
    }
}

/// Deep-water surf-similarity (Iribarren) number:
///
/// ```text
/// ξ₀ = tan(β) / √(H₀ / L₀)
/// ```
///
/// where `beach_slope = tan(β)`, `h0` is offshore wave height (`m`), and
/// `l0 = g T² / (2π)` is deep-water wavelength (`m`).
#[inline]
pub fn iribarren_number(beach_slope: f64, h0: f64, l0: f64) -> f64 {
    if !beach_slope.is_finite()
        || !h0.is_finite()
        || !l0.is_finite()
        || beach_slope <= 0.0
        || h0 <= 0.0
        || l0 <= 0.0
    {
        return 0.0;
    }
    beach_slope / sqrt(h0 / l0)
}

/// Classifies breaker regime from the deep-water Iribarren number `ξ₀`
/// following Battjes (1974):
///
/// - `ξ₀ < 0.5` → [`BreakerType::Spilling`]
/// - `0.5 ≤ ξ₀ ≤ 3.3` → [`BreakerType::Plunging`]
/// - `ξ₀ > 3.3` → [`BreakerType::Surging`]
#[inline]
pub fn classify_breaker(xi0: f64) -> BreakerType {
    if xi0 < 0.5 {
        BreakerType::Spilling
    } else if xi0 <= 3.3 {
        BreakerType::Plunging
    } else {
        BreakerType::Surging
    }
}

/// Depth-limited maximum wave height `H_b = γ_b · h` (`m`) from McCowan (1894).
#[inline]
pub fn mccowan_max_height(depth_m: f64, gamma_b: f64) -> f64 {
    if !depth_m.is_finite() || !gamma_b.is_finite() || depth_m <= 0.0 || gamma_b <= 0.0 {
        return 0.0;
    }
    gamma_b * depth_m
}

/// Analytical breaking onset `(h_b, H_b)` on a planar beach with straight
/// contours: finds the depth `h_b` where linear shoaling and Snell refraction
/// `H(h) = H₀ · K_s(h) · K_r(h)` first reach the McCowan limit `γ_b · h`.
pub fn breaking_onset_planar(h0: f64, period_s: f64, theta0_rad: f64, gamma_b: f64) -> (f64, f64) {
    if !(h0.is_finite() && period_s.is_finite() && gamma_b.is_finite())
        || h0 <= 0.0
        || period_s <= 0.0
        || gamma_b <= 0.0
    {
        return (0.0, 0.0);
    }
    let omega = angular_frequency_from_period(period_s);
    let c0 = deep_phase_speed(omega);
    let eval_diff = |h: f64| -> f64 {
        let ks = shoaling_coefficient(omega, h);
        let c = phase_speed(omega, h);
        let theta = refract_angle(theta0_rad, c0, c);
        let kr = refraction_coefficient(theta0_rad, theta);
        let h_shoaled = h0 * ks * kr;
        h_shoaled - gamma_b * h
    };

    let mut lo = 0.02_f64;
    let mut hi = (h0 / gamma_b * 6.0).max(2.0);
    while eval_diff(hi) > 0.0 && hi < 500.0 {
        hi *= 2.0;
    }
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        if eval_diff(mid) > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let hb = 0.5 * (lo + hi);
    (hb, gamma_b * hb)
}

/// Wave energy density `E = 1/8 · ρ · g · H²` (`J/m²`).
#[inline]
pub fn wave_energy_density(h_rms: f64) -> f64 {
    if !h_rms.is_finite() || h_rms <= 0.0 {
        return 0.0;
    }
    0.125 * SEAWATER_DENSITY * GRAVITY * h_rms * h_rms
}

/// Solves the Battjes & Janssen (1978) implicit relation for the fraction `Q_b ∈ [0, 1]`
/// of breaking waves in a Rayleigh-distributed sea state:
///
/// ```text
/// (1 - Q_b) / ln(Q_b) = -(H_rms / H_max)²
/// ```
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn battjes_janssen_fraction(h_rms: f64, h_max: f64) -> f64 {
    if !h_rms.is_finite() || !h_max.is_finite() || h_rms <= 0.0 || h_max <= 0.0 {
        return 0.0;
    }
    let b = h_rms / h_max;
    if b >= 1.0 {
        return 1.0;
    }
    if b <= 0.25 {
        // Negligible breaking tail when H_rms << H_max.
        return exp(-1.0 / (b * b));
    }
    let target = b * b; // want (1 - q) / (-ln q) = target, i.e., f(q) = 1 - q + target * ln(q) = 0
    let mut lo = 1e-12_f64;
    let mut hi = 1.0 - 1e-12_f64;
    for _ in 0..40 {
        let mid = 0.5 * (lo + hi);
        let f = 1.0 - mid + target * ln(mid);
        if f < 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Battjes & Janssen (1978) average rate of wave energy dissipation per unit
/// horizontal area (`W/m²`) by breaking bores:
///
/// ```text
/// D = ¼ · α · ρ · g · f · Q_b · H_max²
/// ```
#[cfg_attr(not(target_arch = "wasm32"), inline)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn battjes_janssen_dissipation(freq_hz: f64, h_rms: f64, h_max: f64, alpha: f64) -> f64 {
    if !freq_hz.is_finite()
        || !h_rms.is_finite()
        || !h_max.is_finite()
        || !alpha.is_finite()
        || freq_hz <= 0.0
        || h_rms <= 0.0
        || h_max <= 0.0
        || alpha <= 0.0
    {
        return 0.0;
    }
    let qb = battjes_janssen_fraction(h_rms, h_max);
    0.25 * alpha * SEAWATER_DENSITY * GRAVITY * freq_hz * qb * h_max * h_max
}

#[inline]
pub(crate) fn plunge_factor_for(xi0: f64) -> f64 {
    if xi0 <= 0.35 {
        0.05
    } else if xi0 < 0.55 {
        0.05 + 0.85 * ((xi0 - 0.35) / 0.20)
    } else if xi0 <= 2.6 {
        0.90 + 0.10 * (1.0 - ((xi0 - 1.35) / 1.25).abs()).max(0.0)
    } else if xi0 <= 3.6 {
        (1.0 - (xi0 - 2.6) / 1.0).max(0.0) * 0.90
    } else {
        0.0
    }
}

/// Geometric crest-asymmetry parameters `(skewness, plunge_curl)` derived from
/// the Iribarren number `ξ₀` and local breaking intensity (`0..=1`).
///
/// - `skewness` sharpens wave crests and flattens troughs in shallow water.
/// - `plunge_curl` peaks in the plunging regime (`0.5 ≤ ξ₀ ≤ 3.3`), driving
///   forward-pitched curling wave faces in 3D visualization.
pub fn curl_profile(xi0: f64, breaking_intensity: f64) -> (f64, f64) {
    let b = breaking_intensity.clamp(0.0, 1.0);
    let skewness = (0.25 + 0.55 * b).clamp(0.0, 0.9);
    let plunge_curl = b * plunge_factor_for(xi0);
    (skewness, plunge_curl)
}

/// Deep-water Iribarren number convenience helper taking `period_s` directly.
#[inline]
pub fn iribarren_from_period(beach_slope: f64, h0: f64, period_s: f64) -> f64 {
    let l0 = deep_wavelength(period_s);
    iribarren_number(beach_slope, h0, l0)
}
