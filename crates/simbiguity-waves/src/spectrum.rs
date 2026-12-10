//! Ocean wave spectra and finite-depth linear dispersion.
//!
//! Wind blowing over open water builds a predictable distribution of wave
//! energy across frequencies:
//!
//! - **Dispersion**: gravity waves in water of depth `h` obey
//!   `ω² = g·k·tanh(k·h)`. In deep water (`k·h ≫ 1`) `ω = √(g·k)`, so long
//!   waves outrun short ones (`λ = g·T² / 2π`). In shallow water (`k·h ≪ 1`)
//!   `tanh(k·h) ≈ k·h`, so every long wave travels at the depth-limited speed
//!   `c = √(g·h)`.
//! - **Pierson–Moskowitz (1964)**: the fully developed sea spectrum for a
//!   steady wind speed `U`, giving significant wave height
//!   `H_s = 2√(α/β) · U²/g ≈ 0.21 · U²/g`.
//! - **JONSWAP (Hasselmann et al., 1973)**: adds a sharper spectral peak
//!   (`γ = 3.3`) controlled by the wind's **fetch** `F` (the open distance
//!   over which it has blown), smoothly saturating to Pierson–Moskowitz at
//!   very long fetch.
//! - **TMA finite-depth factor (Bouws et al., 1985)**: attenuates long-wave
//!   energy in shallow water so a 2 m lake grows short, slow ripples rather
//!   than deep-ocean swells.

use core::f64::consts::{PI, TAU};
use simbiguity_math::float;

/// Standard gravitational acceleration at sea level, `m/s²`.
pub const GRAVITY: f64 = 9.806_65;

/// Pierson–Moskowitz Phillips constant `α`.
pub const PM_ALPHA: f64 = 0.0081;

/// Pierson–Moskowitz spectral shape parameter `β`.
pub const PM_BETA: f64 = 0.74;

/// Ratio `ω_p / (g / U) = (4·β / 5)^{1/4}` for the Pierson–Moskowitz peak.
const PM_PEAK_COEFF: f64 = 0.877_163_247_330_195_6;

/// Which 1D frequency spectrum shapes the sea.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpectrumKind {
    /// Fetch-limited JONSWAP spectrum (Hasselmann et al., 1973), saturating
    /// smoothly to Pierson–Moskowitz at long fetch.
    #[default]
    Jonswap,
    /// Fully developed Pierson–Moskowitz (1964) sea spectrum.
    PiersonMoskowitz,
}

/// Angular frequency `ω(k, h) = √(g · k · tanh(k·h))` in rad/s for
/// wavenumber `k` (rad/m) and water depth `h` (m).
pub fn dispersion_omega(k: f64, depth: f64) -> f64 {
    if !(k.is_finite() && k > 0.0 && depth > 0.0) {
        return 0.0;
    }
    let t = if !depth.is_finite() {
        1.0
    } else {
        let kh = k * depth;
        if kh > 20.0 {
            1.0
        } else {
            float::tanh(kh)
        }
    };
    float::sqrt(GRAVITY * k * t)
}

/// Phase speed `c_p = ω / k` in m/s for wavenumber `k` (rad/m) and depth `h` (m).
///
/// In the shallow long-wave limit (`k·h → 0`), returns `√(g·h)`.
pub fn phase_speed(k: f64, depth: f64) -> f64 {
    if !(depth > 0.0 && k.is_finite() && k >= 0.0) {
        return 0.0;
    }
    if k <= 1e-12 {
        return if depth.is_finite() {
            float::sqrt(GRAVITY * depth)
        } else {
            f64::INFINITY
        };
    }
    dispersion_omega(k, depth) / k
}

/// Group velocity `c_g = dω/dk` in m/s for wavenumber `k` (rad/m) and depth `h` (m).
///
/// Equals `½ c_p` in deep water and `c_p = √(g·h)` in shallow water.
pub fn group_velocity(k: f64, depth: f64) -> f64 {
    if !(depth > 0.0 && k.is_finite() && k >= 0.0) {
        return 0.0;
    }
    if k <= 1e-12 {
        return if depth.is_finite() {
            float::sqrt(GRAVITY * depth)
        } else {
            f64::INFINITY
        };
    }
    if !depth.is_finite() {
        let omega = float::sqrt(GRAVITY * k);
        return GRAVITY / (2.0 * omega);
    }
    let kh = k * depth;
    if kh > 20.0 {
        let omega = float::sqrt(GRAVITY * k);
        return GRAVITY / (2.0 * omega);
    }
    let t = float::tanh(kh);
    let sech2 = 1.0 - t * t;
    let omega = float::sqrt(GRAVITY * k * t);
    if omega <= 0.0 {
        return 0.0;
    }
    GRAVITY * (t + kh * sech2) / (2.0 * omega)
}

/// Wavelength `λ` (m) of a linear gravity wave with period `period` (s) in
/// water of depth `depth` (m).
///
/// Solves `ω(2π/λ, h) = 2π/T` via deterministic Newton iteration. In deep
/// water this matches `λ = g·T² / (2π)`.
pub fn wavelength(period: f64, depth: f64) -> f64 {
    if !(period.is_finite() && period > 0.0 && depth > 0.0) {
        return 0.0;
    }
    let omega = TAU / period;
    let omega2 = omega * omega;
    let k_deep = omega2 / GRAVITY;
    if !depth.is_finite() || k_deep * depth > 20.0 {
        return TAU / k_deep;
    }
    let k_shallow = omega / float::sqrt(GRAVITY * depth);
    let mut k = if k_deep > k_shallow {
        k_deep
    } else {
        k_shallow
    };
    for _ in 0..12 {
        let kh = k * depth;
        let t = if kh > 20.0 { 1.0 } else { float::tanh(kh) };
        let sech2 = 1.0 - t * t;
        let f = GRAVITY * k * t - omega2;
        let df = GRAVITY * (t + kh * sech2);
        if df <= 1e-15 {
            break;
        }
        let next = k - f / df;
        k = if next > 1e-12 { next } else { 1e-12 };
    }
    TAU / k
}

/// Pierson–Moskowitz (1964) 1D angular frequency variance spectrum `S(ω)`
/// in `m²·s/rad` for a fully developed sea at `wind_speed` (m/s).
pub fn pierson_moskowitz(omega: f64, wind_speed: f64) -> f64 {
    if !(omega.is_finite() && omega > 0.0 && wind_speed.is_finite() && wind_speed > 0.0) {
        return 0.0;
    }
    let omega0 = GRAVITY / wind_speed;
    let r = omega0 / omega;
    let r2 = r * r;
    let r4 = r2 * r2;
    let exp_arg = -PM_BETA * r4;
    if exp_arg < -700.0 {
        return 0.0;
    }
    let o2 = omega * omega;
    let omega5 = o2 * o2 * omega;
    (PM_ALPHA * GRAVITY * GRAVITY / omega5) * float::exp(exp_arg)
}

/// Returns `(alpha, omega_p, gamma)` for the JONSWAP spectrum at `wind_speed`
/// (m/s) and `fetch` (m), smoothly saturating to the Pierson–Moskowitz limit
/// `(0.0081, 0.8772·g/U, 1.0)` at very long or infinite fetch.
pub fn jonswap_parameters(wind_speed: f64, fetch: f64) -> (f64, f64, f64) {
    let omega_p_pm = PM_PEAK_COEFF * GRAVITY / wind_speed;
    if !fetch.is_finite() {
        return (PM_ALPHA, omega_p_pm, 1.0);
    }
    let f_tilde = (GRAVITY * fetch / (wind_speed * wind_speed)).max(1.0);
    let alpha = (0.076 * float::powf(f_tilde, -0.22)).max(PM_ALPHA);
    let omega_p =
        (22.0 * (GRAVITY / wind_speed) * float::powf(f_tilde, -1.0 / 3.0)).max(omega_p_pm);
    // Smoothly relax peak enhancement γ from 3.3 down to 1.0 as dimensionless
    // fetch passes the fully-developed threshold (F̃ ≈ 20 000..35 000).
    let gamma = if f_tilde <= 20_000.0 {
        3.3
    } else if f_tilde >= 35_000.0 {
        1.0
    } else {
        let t = (f_tilde - 20_000.0) / 15_000.0;
        let s = t * t * (3.0 - 2.0 * t);
        3.3 + (1.0 - 3.3) * s
    };
    (alpha, omega_p, gamma)
}

/// JONSWAP (Hasselmann et al., 1973) 1D angular frequency variance spectrum
/// `S(ω)` in `m²·s/rad` for `wind_speed` (m/s) and `fetch` (m).
pub fn jonswap(omega: f64, wind_speed: f64, fetch: f64) -> f64 {
    if !(omega.is_finite()
        && omega > 0.0
        && wind_speed.is_finite()
        && wind_speed > 0.0
        && fetch > 0.0)
    {
        return 0.0;
    }
    let (alpha, omega_p, gamma) = jonswap_parameters(wind_speed, fetch);
    let q = omega_p / omega;
    let q2 = q * q;
    let q4 = q2 * q2;
    let exp_arg = -1.25 * q4;
    if exp_arg < -700.0 {
        return 0.0;
    }
    let o2 = omega * omega;
    let omega5 = o2 * o2 * omega;
    let base = (alpha * GRAVITY * GRAVITY / omega5) * float::exp(exp_arg);
    let peak = if gamma > 1.0 {
        let sigma = if omega <= omega_p { 0.07 } else { 0.09 };
        let d = (omega - omega_p) / (sigma * omega_p);
        let r = float::exp(-0.5 * d * d);
        float::powf(gamma, r)
    } else {
        1.0
    };
    base * peak
}

/// TMA finite-depth spectral attenuation factor `Φ(ω, h) ∈ [0, 1]`
/// (Bouws et al., 1985), limiting long-wave energy in shallow water while
/// returning `1.0` in deep water (`ω·√(h/g) ≥ 2`).
pub fn tma_depth_factor(omega: f64, depth: f64) -> f64 {
    if !depth.is_finite() || depth <= 0.0 {
        return 1.0;
    }
    let wh = omega * float::sqrt(depth / GRAVITY);
    if wh <= 1.0 {
        0.5 * wh * wh
    } else if wh < 2.0 {
        let d = 2.0 - wh;
        1.0 - 0.5 * d * d
    } else {
        1.0
    }
}

/// Normalised directional spreading function `D(θ)` (`∫_{-π}^{π} D(θ) dθ = 1`).
///
/// Combines a wind-aligned `cos²` lobe `(2/π) cos²(θ − θ_w)` for waves
/// travelling with the wind and an isotropic swell floor `swell / (2π)`.
pub fn directional_spread(wave_angle: f64, wind_angle: f64, swell: f64) -> f64 {
    let s = swell.clamp(0.0, 1.0);
    let c = float::cos(wave_angle - wind_angle);
    let wind_lobe = if c > 0.0 { (2.0 / PI) * c * c } else { 0.0 };
    (1.0 - s) * wind_lobe + s / TAU
}

/// 2D wavevector variance density `Ψ(kx, kz)` in `m⁴` such that
/// `∬ Ψ(k) dk_x dk_z = ∫ S(ω) dω = m_0`.
#[allow(clippy::too_many_arguments)]
pub fn wave_spectrum_2d(
    kx: f64,
    kz: f64,
    wind_speed: f64,
    wind_dir: f64,
    fetch: f64,
    depth: f64,
    kind: SpectrumKind,
    swell: f64,
) -> f64 {
    let k = float::sqrt(kx * kx + kz * kz);
    if k <= 1e-12 {
        return 0.0;
    }
    let omega = dispersion_omega(k, depth);
    if omega <= 0.0 {
        return 0.0;
    }
    let s_omega = match kind {
        SpectrumKind::Jonswap => jonswap(omega, wind_speed, fetch) * tma_depth_factor(omega, depth),
        SpectrumKind::PiersonMoskowitz => pierson_moskowitz(omega, wind_speed),
    };
    if s_omega <= 0.0 {
        return 0.0;
    }
    let cg = group_velocity(k, depth);
    let theta = float::atan2(kz, kx);
    let spread = directional_spread(theta, wind_dir, swell);
    s_omega * spread * (cg / k)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plan acceptance test: in deep water, an 8 s gravity wave has wavelength
    /// `λ = g T² / (2π) = 99.9 m ± 0.1%`.
    #[test]
    fn deep_water_wavelength_8s_period() {
        let lam = wavelength(8.0, 1000.0);
        let expected = 99.9;
        let rel_err = (lam - expected).abs() / expected;
        assert!(
            rel_err <= 0.001,
            "expected deep-water 8 s wavelength {expected} m ± 0.1%, got {lam:.4} m ({:.4}%)",
            rel_err * 100.0
        );
    }

    /// Plan acceptance test: in 2 m shallow water, a long wave travels at
    /// `c = √(g h) = 4.43 m/s ± 0.5%`.
    #[test]
    fn shallow_water_speed_2m_depth() {
        let long_k = TAU / 200.0; // kh ≈ 0.063 << 1
        let c = phase_speed(long_k, 2.0);
        let expected = 4.43;
        let rel_err = (c - expected).abs() / expected;
        assert!(
            rel_err <= 0.005,
            "expected shallow 2 m speed {expected} m/s ± 0.5%, got {c:.4} m/s ({:.4}%)",
            rel_err * 100.0
        );
        // Group velocity also converges to sqrt(g h) in the shallow limit.
        let cg = group_velocity(long_k, 2.0);
        assert!((cg - expected).abs() / expected <= 0.01);
    }

    /// Group velocity equals `c_p / 2` in deep water and `c_p` in shallow water.
    #[test]
    fn group_velocity_matches_deep_and_shallow_asymptotes() {
        let k = 0.25;
        let cp_deep = phase_speed(k, f64::INFINITY);
        let cg_deep = group_velocity(k, f64::INFINITY);
        assert!((cg_deep / cp_deep - 0.5).abs() < 1e-12);

        let cp_sh = phase_speed(1e-4, 2.0);
        let cg_sh = group_velocity(1e-4, 2.0);
        assert!((cg_sh / cp_sh - 1.0).abs() < 1e-4);
    }

    /// JONSWAP smoothly saturates to Pierson–Moskowitz at long fetch, TMA
    /// attenuates low-frequency energy in shallow water, and directional
    /// spreading integrates to 1 around the compass.
    #[test]
    fn jonswap_saturation_tma_and_directional_normalisation() {
        let u = 10.0;
        let omega = 0.9;
        let pm = pierson_moskowitz(omega, u);
        let j_inf = jonswap(omega, u, f64::INFINITY);
        assert!(
            (j_inf - pm).abs() / pm < 1e-6,
            "infinite-fetch JONSWAP {j_inf} should equal PM {pm}"
        );

        let (alpha_inf, omega_p_inf, gamma_inf) = jonswap_parameters(u, f64::INFINITY);
        assert!((alpha_inf - PM_ALPHA).abs() < 1e-12);
        assert!(omega_p_inf > 0.0);
        assert!((gamma_inf - 1.0).abs() < 1e-12);

        let j_short = jonswap(omega, u, 10_000.0);
        assert!(j_short > 0.0);
        assert!(tma_depth_factor(0.5, 2.0) < 0.2);
        assert_eq!(tma_depth_factor(5.0, 100.0), 1.0);

        let steps = 720usize;
        let dtheta = TAU / (steps as f64);
        let integral: f64 = (0..steps)
            .map(|i| directional_spread((i as f64) * dtheta, 0.4, 0.2) * dtheta)
            .sum();
        assert!((integral - 1.0).abs() < 1e-4, "spread integral {integral}");
        assert_eq!(dispersion_omega(-1.0, 10.0), 0.0);
        assert_eq!(pierson_moskowitz(0.0, 10.0), 0.0);
        assert_eq!(
            wave_spectrum_2d(0.0, 0.0, 10.0, 0.0, 1e5, 80.0, SpectrumKind::Jonswap, 0.1),
            0.0
        );
    }
}
