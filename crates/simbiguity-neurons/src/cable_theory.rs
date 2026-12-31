//! Analytic reference formulas from Rall's linear passive cable theory.
//!
//! Provides exact closed-form solutions for a uniform cylindrical passive
//! cable with sealed ends (Rall 1959, 1969; Jack, Noble & Tsien 1975, ch. 3;
//! Koch 1999, eq. 2.20):
//!
//! - [`semi_infinite_input_resistance_mohm`]: sealed-end input resistance
//!   `R_∞ = (2/π) · √(R_m · R_i) · d^(−3/2)` of a semi-infinite cylinder.
//! - [`finite_sealed_input_resistance_mohm`]: sealed-end input resistance
//!   `R_in = R_∞ · coth(L / λ)` of a finite cylinder of length `L`.
//! - [`semi_infinite_charging_fraction`]: normalised step response
//!   `V(0, t) / V(0, ∞) = erf(√(t / τ_m))` at the sealed end of a
//!   semi-infinite cable.

use crate::error::{check_positive, NeuronError};
use crate::tridiagonal::length_constant_mm;
use core::f64::consts::PI;
use simbiguity_math::float;

/// Computes the steady-state input resistance `R_∞` (in MΩ) at the sealed
/// end (`x = 0`) of a semi-infinite uniform passive cable:
///
/// ```text
///   R_∞ = (2 / π) · √(R_m · R_i) · d^(−3/2)
/// ```
///
/// with inner `diameter_um` in µm, specific membrane resistance `r_m_ohm_cm2`
/// in Ω·cm², and axial cytoplasmic resistivity `r_i_ohm_cm` in Ω·cm
/// (Rall 1959; Jack, Noble & Tsien 1975, ch. 3; Koch 1999, eq. 2.20).
///
/// For `d = 1 µm`, `R_m = 20 000 Ω·cm²`, and `R_i = 100 Ω·cm`,
/// `R_∞ ≈ 900.32 MΩ`.
pub fn semi_infinite_input_resistance_mohm(
    diameter_um: f64,
    r_m_ohm_cm2: f64,
    r_i_ohm_cm: f64,
) -> Result<f64, NeuronError> {
    check_positive("diameter_um", diameter_um)?;
    check_positive("r_m_ohm_cm2", r_m_ohm_cm2)?;
    check_positive("r_i_ohm_cm", r_i_ohm_cm)?;
    let d_cm = diameter_um * 1e-4;
    let d_three_halves = d_cm * float::sqrt(d_cm);
    let r_inf_ohm = (2.0 / PI) * float::sqrt(r_m_ohm_cm2 * r_i_ohm_cm) / d_three_halves;
    Ok(r_inf_ohm * 1e-6)
}

/// Computes the steady-state input resistance `R_in` (in MΩ) at the sealed
/// end (`x = 0`) of a finite uniform passive cable of length `length_mm` (mm)
/// sealed at both ends:
///
/// ```text
///   R_in = R_∞ · coth(L / λ)
/// ```
///
/// where `R_∞` is [`semi_infinite_input_resistance_mohm`] and `λ` is
/// [`length_constant_mm`]. In the short-cable limit `L ≪ λ`, this approaches
/// the isopotential membrane resistance `R_m / (π · d · L)`.
///
/// For `d = 1 µm`, `R_m = 20 000 Ω·cm²`, `R_i = 100 Ω·cm`, and
/// `L = λ = 0.7071 mm`, `R_in ≈ 1182.15 MΩ`.
pub fn finite_sealed_input_resistance_mohm(
    diameter_um: f64,
    r_m_ohm_cm2: f64,
    r_i_ohm_cm: f64,
    length_mm: f64,
) -> Result<f64, NeuronError> {
    check_positive("length_mm", length_mm)?;
    let r_inf = semi_infinite_input_resistance_mohm(diameter_um, r_m_ohm_cm2, r_i_ohm_cm)?;
    let lambda_mm = length_constant_mm(diameter_um, r_m_ohm_cm2, r_i_ohm_cm)?;
    let electrotonic_length = length_mm / lambda_mm;
    if electrotonic_length < 1e-7 {
        Ok(r_inf / electrotonic_length)
    } else {
        Ok(r_inf / float::tanh(electrotonic_length))
    }
}

/// Normalised voltage step response at the sealed end (`x = 0`) of a
/// semi-infinite passive cable as a function of dimensionless time
/// `T = t / τ_m`:
///
/// ```text
///   V(0, t) / V(0, ∞) = erf(√(t / τ_m))
/// ```
///
/// (Rall 1969; Jack, Noble & Tsien 1975, eq. 3.28). At `t = τ_m` the cable
/// end reaches `erf(1) ≈ 0.84270` (compared to `1 − e⁻¹ ≈ 0.63212` for an
/// isopotential RC cell). Non-positive `t_over_tau` returns `0.0`; `NaN`
/// propagates as `NaN`.
pub fn semi_infinite_charging_fraction(t_over_tau: f64) -> f64 {
    if t_over_tau.is_nan() {
        return f64::NAN;
    }
    if t_over_tau <= 0.0 {
        return 0.0;
    }
    crate::erf::erf(float::sqrt(t_over_tau))
}
