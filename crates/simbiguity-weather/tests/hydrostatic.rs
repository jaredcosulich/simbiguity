//! Hydrostatic barometric-formula acceptance tests for
//! `simbiguity_weather::Sounding`.
//!
//! Pins the environmental pressure profile built by `Sounding::from_lapse`
//! and `Sounding::isothermal` against the exact analytical solutions of the
//! hydrostatic equation using the crate's own `GRAVITY` and `R_DRY`:
//!
//! - Constant lapse rate `Γ`: `p(z) = p₀ · (1 − Γ·z / T₀)^(g / (R·Γ))`
//! - Isothermal layer at `T`: `p(z) = p_b · exp(−g·(z − z_b) / (R·T))`

use simbiguity_weather::moist::{GRAVITY, R_DRY, STANDARD_PRESSURE_HPA};
use simbiguity_weather::Sounding;

const KELVIN_OFFSET: f64 = 273.15;
const ISA_SURFACE_TEMP_C: f64 = 15.0;
const ISA_SURFACE_DEW_POINT_C: f64 = -60.0;
const ISA_LAPSE_K_PER_M: f64 = 0.0065;
const ISA_TROPOPAUSE_M: f64 = 11_000.0;

/// Exact barometric pressure (hPa) at altitude `z` (m) in the International
/// Standard Atmosphere troposphere (`T₀ = 15 °C`, `Γ = 6.5 K/km`, `p₀ = 1013.25 hPa`).
fn barometric(z: f64) -> f64 {
    let t0_k = ISA_SURFACE_TEMP_C + KELVIN_OFFSET;
    let exponent = GRAVITY / (R_DRY * ISA_LAPSE_K_PER_M);
    STANDARD_PRESSURE_HPA * (1.0 - ISA_LAPSE_K_PER_M * z / t0_k).powf(exponent)
}

/// Exact hydrostatic pressure (hPa) at altitude `z` (m) in an isothermal layer
/// of temperature `t_k` (K) anchored at `(z_b, p_b)`.
fn isothermal(z: f64, p_b: f64, z_b: f64, t_k: f64) -> f64 {
    p_b * (-GRAVITY * (z - z_b) / (R_DRY * t_k)).exp()
}

fn isa_sounding() -> Sounding {
    Sounding::from_lapse(
        ISA_SURFACE_TEMP_C,
        ISA_SURFACE_DEW_POINT_C,
        STANDARD_PRESSURE_HPA,
        ISA_LAPSE_K_PER_M,
        ISA_TROPOPAUSE_M,
    )
    .expect("valid ISA sounding")
}

fn isothermal_20c_sounding() -> Sounding {
    Sounding::isothermal(20.0, -60.0, 10_000.0).expect("valid isothermal sounding")
}

fn has_level_at(sounding: &Sounding, altitude_m: f64) -> bool {
    sounding
        .levels()
        .iter()
        .any(|lvl| (lvl.altitude_m - altitude_m).abs() < 1e-9)
}

fn assert_pressure_near(
    sounding: &Sounding,
    altitude_m: f64,
    expected_hpa: f64,
    reference_hpa: f64,
    tolerance_hpa: f64,
    label: &str,
) {
    assert!(
        (expected_hpa - reference_hpa).abs() < 0.001,
        "{label} closed form {expected_hpa:.4} hPa diverged from reference {reference_hpa:.3} hPa"
    );
    let actual = sounding.pressure_at(altitude_m);
    assert!(
        (actual - expected_hpa).abs() <= tolerance_hpa,
        "expected {label} = {expected_hpa:.4} ± {tolerance_hpa} hPa, got {actual:.4} hPa"
    );
}

/// ISA sounding pressure at 1 km matches `p₀·(1 − Γz/T₀)^(g/(R·Γ))` = 898.745 hPa ± 0.02 hPa.
#[test]
fn isa_sounding_pressure_at_1km_matches_barometric_formula() {
    let sounding = isa_sounding();
    assert!(has_level_at(&sounding, 1_000.0), "1 km must be a level");
    assert_pressure_near(
        &sounding,
        1_000.0,
        barometric(1_000.0),
        898.745,
        0.02,
        "ISA pressure at 1 km",
    );
}

/// ISA sounding pressure at 5 km matches `p₀·(1 − Γz/T₀)^(g/(R·Γ))` = 540.195 hPa ± 0.02 hPa.
#[test]
fn isa_sounding_pressure_at_5km_matches_barometric_formula() {
    let sounding = isa_sounding();
    assert!(has_level_at(&sounding, 5_000.0), "5 km must be a level");
    assert_pressure_near(
        &sounding,
        5_000.0,
        barometric(5_000.0),
        540.195,
        0.02,
        "ISA pressure at 5 km",
    );
}

/// ISA sounding pressure at the 11 km tropopause (`T = 216.65 K`) matches 226.317 hPa ± 0.02 hPa.
#[test]
fn isa_sounding_pressure_at_tropopause_matches_barometric_formula() {
    let sounding = isa_sounding();
    assert!(
        has_level_at(&sounding, ISA_TROPOPAUSE_M),
        "11 km tropopause must be a level"
    );
    assert_pressure_near(
        &sounding,
        ISA_TROPOPAUSE_M,
        barometric(ISA_TROPOPAUSE_M),
        226.317,
        0.02,
        "ISA pressure at 11 km",
    );
}

/// Above the 11 km tropopause, the isothermal 216.65 K stratosphere decays exponentially to 141.015 hPa at 14 km ± 0.02 hPa.
#[test]
fn isa_stratosphere_decays_exponentially_above_the_tropopause() {
    let sounding = isa_sounding();
    assert!(
        has_level_at(&sounding, 14_000.0),
        "14 km stratosphere top must be a level"
    );
    let t_trop_k = ISA_SURFACE_TEMP_C + KELVIN_OFFSET - ISA_LAPSE_K_PER_M * ISA_TROPOPAUSE_M;
    let p_trop = barometric(ISA_TROPOPAUSE_M);
    let expected = isothermal(14_000.0, p_trop, ISA_TROPOPAUSE_M, t_trop_k);
    assert_pressure_near(
        &sounding,
        14_000.0,
        expected,
        141.015,
        0.02,
        "ISA stratosphere pressure at 14 km",
    );
}

/// Isothermal 20 °C column (`H = R·T/g = 8580.78 m`) matches `p₀·exp(−5000/H)` = 565.789 hPa at 5 km ± 0.02 hPa.
#[test]
fn isothermal_sounding_pressure_at_5km_matches_scale_height() {
    let sounding = isothermal_20c_sounding();
    assert!(has_level_at(&sounding, 5_000.0), "5 km must be a level");
    let t_k = 20.0 + KELVIN_OFFSET;
    let expected = isothermal(5_000.0, STANDARD_PRESSURE_HPA, 0.0, t_k);
    assert_pressure_near(
        &sounding,
        5_000.0,
        expected,
        565.789,
        0.02,
        "isothermal 20 °C pressure at 5 km",
    );
}

/// Isothermal 20 °C column matches `p₀·exp(−10000/H)` = 315.931 hPa at its 10 km top level ± 0.02 hPa.
#[test]
fn isothermal_sounding_pressure_at_10km_matches_scale_height() {
    let sounding = isothermal_20c_sounding();
    assert!(
        has_level_at(&sounding, 10_000.0),
        "10 km top must be a level"
    );
    let t_k = 20.0 + KELVIN_OFFSET;
    let expected = isothermal(10_000.0, STANDARD_PRESSURE_HPA, 0.0, t_k);
    assert_pressure_near(
        &sounding,
        10_000.0,
        expected,
        315.931,
        0.02,
        "isothermal 20 °C pressure at 10 km",
    );
}

/// Log-linear interpolation between the 5000 m and 5312.5 m levels of the isothermal 20 °C column matches 557.606 hPa at 5125 m ± 0.02 hPa.
#[test]
fn isothermal_sounding_interpolates_between_levels_exactly() {
    let sounding = isothermal_20c_sounding();
    assert!(
        has_level_at(&sounding, 5_000.0) && has_level_at(&sounding, 5_312.5),
        "expected bracketing levels at 5000 m and 5312.5 m"
    );
    assert!(
        !has_level_at(&sounding, 5_125.0),
        "5125 m must fall strictly between tabulated levels"
    );
    let t_k = 20.0 + KELVIN_OFFSET;
    let expected = isothermal(5_125.0, STANDARD_PRESSURE_HPA, 0.0, t_k);
    assert_pressure_near(
        &sounding,
        5_125.0,
        expected,
        557.606,
        0.02,
        "interpolated isothermal 20 °C pressure at 5125 m",
    );
}
