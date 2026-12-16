//! Nakaya (1954) / Libbrecht (2005) atmospheric morphology mapping from
//! `(temp_c, supersaturation)` to cellular automaton growth parameters.

use simbiguity_math::float;

use super::types::{CrystalHabit, GravnerGriffeathParams};

/// Growth parameters derived from temperature and supersaturation via the
/// Nakaya (1954) / Libbrecht (2005) snow-crystal morphology diagram.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NakayaConditions {
    /// Clamped cloud temperature, °C (`-60..=0`).
    pub temp_c: f64,
    /// Clamped fractional supersaturation over ice (`0.01..=1.0`).
    pub supersaturation: f64,
    /// Reiter diffusion coefficient `α`.
    pub reiter_alpha: f64,
    /// Reiter ambient vapor level `β`.
    pub reiter_beta: f64,
    /// Reiter constant background addition `γ`.
    pub reiter_gamma: f64,
    /// Corresponding Gravner–Griffeath parameters.
    pub gravner_griffeath: GravnerGriffeathParams,
    /// Ratio of prismatic c-axis growth velocity to basal a-axis velocity
    /// (`> 1` yields columns/needles; `< 1` yields plates/dendrites).
    pub c_to_a_rate: f64,
    /// Dominant crystal habit predicted by the Nakaya–Libbrecht diagram.
    pub expected_habit: CrystalHabit,
}

/// Maps atmospheric temperature (`temp_c`, °C) and fractional supersaturation
/// over ice (`supersaturation`, where water saturation at −15 °C is `≈ 0.16`,
/// dry air is `0.02..0.06`, and humid cloud air is `≥ 0.12`, accepted up to
/// `1.0`) to Reiter and Gravner–Griffeath growth parameters.
///
/// Follows the classic Nakaya (1954) / Libbrecht (2005) morphology bands:
/// - **0 °C to −4 °C** (peak near −2 °C): hexagonal plates.
/// - **−4 °C to −10 °C** (peak near −5 °C): columns (dry) and needles (humid).
/// - **−10 °C to −22 °C** (peak near −15 °C): plates (dry) transitioning to
///   branched stellar dendrites (humid).
/// - **Below −22 °C**: columns (low/moderate supersaturation) and thick plates
///   (high supersaturation).
pub fn nakaya_conditions(temp_c: f64, supersaturation: f64) -> NakayaConditions {
    let t = if temp_c.is_finite() {
        temp_c.clamp(-60.0, 0.0)
    } else {
        -15.0
    };
    let s = if supersaturation.is_finite() {
        supersaturation.clamp(0.01, 1.0)
    } else {
        0.18
    };
    // Normalized humidity factor h in [0, 1]: 0 at dry (0.02), 1 at humid (>= 0.22).
    let h = ((s - 0.02) / 0.20).clamp(0.0, 1.0);

    let (reiter_alpha, reiter_beta, reiter_gamma, gg, c_to_a_rate, expected_habit) = if t > -4.0 {
        warm_plate_band(h)
    } else if t > -10.0 {
        prismatic_band(t, s, h)
    } else if t > -22.0 {
        dendrite_band(t, s)
    } else {
        cold_band(s)
    };

    NakayaConditions {
        temp_c: t,
        supersaturation: s,
        reiter_alpha,
        reiter_beta,
        reiter_gamma,
        gravner_griffeath: gg,
        c_to_a_rate,
        expected_habit,
    }
}

fn warm_plate_band(h: f64) -> (f64, f64, f64, GravnerGriffeathParams, f64, CrystalHabit) {
    // −2 °C band: flat solid hexagonal plates (elevated γ fills faces cleanly per Reiter 2005).
    let beta = (0.92 - 0.04 * h).clamp(0.86, 0.93);
    let gamma = 0.045 - 0.015 * h;
    let gg = GravnerGriffeathParams {
        rho: 0.80 + 0.06 * (1.0 - h),
        beta: 1.04 + 0.04 * h,
        alpha: 0.14,
        theta: 0.08,
        kappa: 0.02,
        mu: 0.02,
        gamma: 0.0001,
        sigma: 0.0,
    };
    (1.0, beta, gamma, gg, 0.22, CrystalHabit::Plate)
}

fn prismatic_band(
    t: f64,
    s: f64,
    h: f64,
) -> (f64, f64, f64, GravnerGriffeathParams, f64, CrystalHabit) {
    // −5 °C band: prismatic c-axis dominance -> columns (dry) / needles (humid).
    let peak = float::exp(-((t + 5.5) * (t + 5.5)) / 8.0);
    if s >= 0.09 {
        let c_to_a = 3.4 + 2.4 * h * (0.6 + 0.4 * peak);
        let gg = GravnerGriffeathParams::plate();
        (1.0, 0.88, 0.035, gg, c_to_a, CrystalHabit::Needle)
    } else {
        let c_to_a = 1.6 + 0.8 * (s / 0.09) * (0.6 + 0.4 * peak);
        let gg = GravnerGriffeathParams::plate();
        (1.0, 0.90, 0.040, gg, c_to_a, CrystalHabit::Column)
    }
}

fn dendrite_band(t: f64, s: f64) -> (f64, f64, f64, GravnerGriffeathParams, f64, CrystalHabit) {
    // −15 °C band: basal a-axis dominance -> plates (dry) to stellar dendrites (humid).
    let dendrite_affinity = float::exp(-((t + 15.0) * (t + 15.0)) / 24.0);
    if s < 0.06 {
        let beta = 0.88 + 0.04 * (1.0 - s / 0.06);
        let gg = GravnerGriffeathParams::plate();
        (1.0, beta, 0.040, gg, 0.20, CrystalHabit::Plate)
    } else if s < 0.10 {
        let blend = (s - 0.06) / 0.04;
        let beta = 0.86 - 0.30 * blend * (0.7 + 0.3 * dendrite_affinity);
        let gamma = 0.035 * (1.0 - blend) + 0.001 * blend;
        let gg = GravnerGriffeathParams {
            rho: 0.78 - 0.34 * blend,
            beta: 1.05 + 0.10 * blend,
            alpha: 0.12 - 0.07 * blend,
            theta: 0.06 - 0.04 * blend,
            kappa: 0.015 - 0.010 * blend,
            mu: 0.02,
            gamma: 0.0001,
            sigma: 0.0,
        };
        let habit = if beta < 0.62 {
            CrystalHabit::Dendrite
        } else {
            CrystalHabit::Plate
        };
        (1.0, beta, gamma, gg, 0.16, habit)
    } else {
        // Humid −15 °C: classic six-armed stellar dendrite.
        let humid = ((s - 0.10) / 0.20).clamp(0.0, 1.0);
        let beta = (0.48 - 0.08 * humid * (0.65 + 0.35 * dendrite_affinity)).clamp(0.38, 0.50);
        let gg = GravnerGriffeathParams {
            rho: (0.44 - 0.05 * humid).clamp(0.37, 0.46),
            beta: 1.12 + 0.06 * humid,
            alpha: 0.05,
            theta: 0.02,
            kappa: 0.005,
            mu: 0.02,
            gamma: 0.0001,
            sigma: 0.0,
        };
        (1.0, beta, 0.001, gg, 0.12, CrystalHabit::Dendrite)
    }
}

fn cold_band(s: f64) -> (f64, f64, f64, GravnerGriffeathParams, f64, CrystalHabit) {
    // Below −22 °C: cold columns at low/moderate supersaturation, thick plates if humid.
    if s < 0.16 {
        let gg = GravnerGriffeathParams::plate();
        (1.0, 0.90, 0.040, gg, 1.85, CrystalHabit::Column)
    } else {
        let gg = GravnerGriffeathParams::plate();
        (1.0, 0.88, 0.038, gg, 0.45, CrystalHabit::Plate)
    }
}
