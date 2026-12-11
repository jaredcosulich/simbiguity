//! Cited optical absorption spectra for biological chromophores.
//!
//! Covers the near-infrared optical window (**650–950 nm**) used by fNIRS,
//! plus a visible extension (**450–650 nm**) so transillumination demos
//! ("candlelight through a finger") can compare blue/green absorption against
//! deep red and near-infrared transmission using the same cited haemoglobin
//! tables.
//!
//! ## Sources
//!
//! - **Oxy- and deoxyhaemoglobin (`HbO₂`, `HbR`)**: Scott Prahl's compilation
//!   of Gratzer & Kollias data (`https://omlc.org/spectra/hemoglobin/`),
//!   tabulated as base-10 molar extinction coefficients `ε` in `cm⁻¹ / (mol/L)`
//!   (`cm⁻¹ M⁻¹`). Converting to SI natural-log absorption `μ_a` in `m⁻¹` for
//!   concentration `c` in `mol/L`:
//!   `μ_a = 100 · ln(10) · ε · c`.
//! - **Pure water**: Hale & Querry (1973) and Kou, Labrie & Chylek (1993) via
//!   `omlc.org/spectra/water/`, tabulated as natural-log absorption `μ_a` in
//!   `m⁻¹`.
//! - **Melanin (melanosomes)**: Jacques (1998, 2013),
//!   `μ_a,mel(λ) = 6.6×10¹³ · λ_nm⁻³·³³` in `m⁻¹` (`omlc.org/spectra/melanin/`).

use simbiguity_math::float;

use crate::error::TurbidError;

/// Natural logarithm of 10 (`ln(10) ≈ 2.302585092994046`), converting base-10
/// molar extinction (`cm⁻¹ M⁻¹`) into natural-log absorption (`m⁻¹` with a
/// factor of `100 cm/m`).
pub const LN_10: f64 = core::f64::consts::LN_10;

/// Minimum supported wavelength in nanometres (visible extension for hand/finger
/// transillumination).
pub const MIN_WAVELENGTH_NM: f64 = 450.0;

/// Start of the primary near-infrared tissue window in nanometres.
pub const NIR_MIN_WAVELENGTH_NM: f64 = 650.0;

/// End of the supported near-infrared tissue window in nanometres.
pub const MAX_WAVELENGTH_NM: f64 = 950.0;

/// Prahl's compiled molar extinction table `(wavelength_nm, eps_hbo2, eps_hbr)`
/// in `cm⁻¹ M⁻¹` (base-10) from 450 nm to 950 nm.
const HAEMOGLOBIN_TABLE: &[(f64, f64, f64)] = &[
    // Visible extension (450–640 nm): strong Soret tail & Q-bands explain why
    // blue and green light cannot pass through a finger.
    (450.0, 62_816.0, 103_292.0),
    (475.0, 24_500.0, 16_500.0),
    (500.0, 20_932.0, 20_862.0),
    (525.0, 31_400.0, 31_100.0),
    (540.0, 53_236.0, 42_600.0),
    (555.0, 37_500.0, 53_500.0),
    (575.0, 55_540.0, 38_500.0),
    (600.0, 3_200.0, 14_676.0),
    (625.0, 810.0, 5_200.0),
    // Core near-infrared optical window (650–950 nm, 10 nm grid; Prahl / omlc.org).
    (650.0, 368.0, 3_750.1),
    (660.0, 319.6, 3_226.6),
    (670.0, 294.0, 2_795.1),
    (680.0, 277.6, 2_407.9),
    (690.0, 276.0, 2_051.9),
    (700.0, 290.0, 1_794.3),
    (710.0, 314.0, 1_540.4),
    (720.0, 348.0, 1_325.9),
    (730.0, 390.0, 1_102.2),
    (740.0, 446.0, 1_115.9),
    (750.0, 518.0, 1_405.2),
    (760.0, 586.0, 1_548.5),
    (770.0, 650.0, 1_311.9),
    (780.0, 710.0, 1_075.4),
    (790.0, 766.0, 890.8),
    (800.0, 816.0, 761.7),
    (810.0, 864.0, 717.1),
    (820.0, 916.0, 693.8),
    (830.0, 974.0, 693.0),
    (840.0, 1_022.0, 692.4),
    (850.0, 1_058.0, 691.3),
    (860.0, 1_092.0, 694.3),
    (870.0, 1_128.0, 705.8),
    (880.0, 1_154.0, 726.4),
    (890.0, 1_178.0, 743.7),
    (900.0, 1_198.0, 761.8),
    (910.0, 1_214.0, 777.4),
    (920.0, 1_222.0, 778.0),
    (930.0, 1_222.0, 755.5),
    (940.0, 1_214.0, 693.4),
    (950.0, 1_204.0, 602.6),
];

/// Pure water absorption `(wavelength_nm, mu_a_per_m)` in `m⁻¹`
/// (Hale & Querry 1973; Kou et al. 1993).
const WATER_TABLE: &[(f64, f64)] = &[
    (450.0, 0.015),
    (500.0, 0.026),
    (550.0, 0.064),
    (600.0, 0.244),
    (650.0, 0.340),
    (680.0, 0.450),
    (700.0, 0.620),
    (720.0, 1.170),
    (740.0, 2.380),
    (760.0, 2.600),
    (780.0, 2.360),
    (800.0, 2.000),
    (820.0, 2.400),
    (840.0, 3.600),
    (850.0, 4.300),
    (870.0, 5.100),
    (900.0, 6.800),
    (920.0, 10.60),
    (940.0, 26.80),
    (950.0, 38.80),
];

/// Validates that `wavelength_nm` lies in `[MIN_WAVELENGTH_NM, MAX_WAVELENGTH_NM]`.
fn check_wavelength(wavelength_nm: f64) -> Result<(), TurbidError> {
    if !wavelength_nm.is_finite()
        || !(MIN_WAVELENGTH_NM..=MAX_WAVELENGTH_NM).contains(&wavelength_nm)
    {
        return Err(TurbidError::WavelengthOutOfRange {
            wavelength_nm,
            min_nm: MIN_WAVELENGTH_NM,
            max_nm: MAX_WAVELENGTH_NM,
        });
    }
    Ok(())
}

/// Linearly interpolates `(eps_hbo2, eps_hbr)` from [`HAEMOGLOBIN_TABLE`].
fn interp_haemoglobin(wavelength_nm: f64) -> Result<(f64, f64), TurbidError> {
    check_wavelength(wavelength_nm)?;
    for pair in HAEMOGLOBIN_TABLE.windows(2) {
        let (w0, o0, d0) = pair[0];
        let (w1, o1, d1) = pair[1];
        if wavelength_nm <= w1 {
            let t = (wavelength_nm - w0) / (w1 - w0);
            return Ok((o0 + t * (o1 - o0), d0 + t * (d1 - d0)));
        }
    }
    let last = HAEMOGLOBIN_TABLE[HAEMOGLOBIN_TABLE.len() - 1];
    Ok((last.1, last.2))
}

/// Molar extinction coefficient `ε_HbO₂` of oxyhaemoglobin in `cm⁻¹ M⁻¹`
/// (base-10, Prahl's compilation) at `wavelength_nm` in `[450, 950]` nm.
pub fn hbo2_extinction(wavelength_nm: f64) -> Result<f64, TurbidError> {
    Ok(interp_haemoglobin(wavelength_nm)?.0)
}

/// Molar extinction coefficient `ε_HbR` of deoxyhaemoglobin in `cm⁻¹ M⁻¹`
/// (base-10, Prahl's compilation) at `wavelength_nm` in `[450, 950]` nm.
pub fn hbr_extinction(wavelength_nm: f64) -> Result<f64, TurbidError> {
    Ok(interp_haemoglobin(wavelength_nm)?.1)
}

/// Converts a base-10 molar extinction coefficient `ε` (`cm⁻¹ M⁻¹`) and molar
/// concentration `c` (`mol/L`) into an SI absorption coefficient `μ_a` (`m⁻¹`).
#[inline]
pub fn molar_to_mu_a(extinction_cm_inv_molar: f64, concentration_molar: f64) -> f64 {
    100.0 * LN_10 * extinction_cm_inv_molar * concentration_molar
}

/// Pure water absorption coefficient `μ_a,water(λ)` in `m⁻¹` at
/// `wavelength_nm` in `[450, 950]` nm.
pub fn water_absorption(wavelength_nm: f64) -> Result<f64, TurbidError> {
    check_wavelength(wavelength_nm)?;
    for pair in WATER_TABLE.windows(2) {
        let (w0, a0) = pair[0];
        let (w1, a1) = pair[1];
        if wavelength_nm <= w1 {
            let t = (wavelength_nm - w0) / (w1 - w0);
            return Ok(a0 + t * (a1 - a0));
        }
    }
    Ok(WATER_TABLE[WATER_TABLE.len() - 1].1)
}

/// Melanosome absorption coefficient `μ_a,mel(λ)` in `m⁻¹` using Jacques'
/// (1998) empirical power law `6.6×10¹³ · λ_nm⁻³·³³` for unit melanosome
/// volume fraction.
///
/// Multiply by the epidermis melanosome volume fraction (typically `0.01–0.04`
/// for light skin, `0.10–0.16` for medium skin, `0.25–0.40` for dark skin) to
/// obtain epidermal melanin absorption.
pub fn melanin_absorption(wavelength_nm: f64) -> Result<f64, TurbidError> {
    check_wavelength(wavelength_nm)?;
    Ok(6.6e13 * float::powf(wavelength_nm, -3.33))
}

/// Wavelength in nanometres where the oxy- and deoxyhaemoglobin extinction
/// curves cross in the near-infrared (the isosbestic point, near 800 nm).
///
/// Below this wavelength `HbR` absorbs more strongly than `HbO₂`; above it
/// `HbO₂` absorbs more strongly than `HbR`. That crossover is why pairing a
/// wavelength below 800 nm (such as 760 nm) with one above 800 nm (such as
/// 850 nm) cleanly separates oxygenated from deoxygenated blood.
pub fn haemoglobin_isosbestic_nm() -> f64 {
    for pair in HAEMOGLOBIN_TABLE.windows(2) {
        let (w0, o0, d0) = pair[0];
        let (w1, o1, d1) = pair[1];
        if w0 >= 750.0 && w1 <= 850.0 {
            let diff0 = o0 - d0;
            let diff1 = o1 - d1;
            if diff0 <= 0.0 && diff1 >= 0.0 && (diff1 - diff0) > 0.0 {
                let t = -diff0 / (diff1 - diff0);
                return w0 + t * (w1 - w0);
            }
        }
    }
    800.0
}

/// Composite tissue absorption coefficient `μ_a(λ)` in `m⁻¹` summed across
/// oxyhaemoglobin (`mol/L`), deoxyhaemoglobin (`mol/L`), water volume fraction
/// (`0..=1`), and melanosome volume fraction (`0..=1`).
pub fn tissue_absorption(
    wavelength_nm: f64,
    hbo2_molar: f64,
    hbr_molar: f64,
    water_fraction: f64,
    melanosome_fraction: f64,
) -> Result<f64, TurbidError> {
    for (name, v) in [
        ("hbo2_molar", hbo2_molar),
        ("hbr_molar", hbr_molar),
        ("water_fraction", water_fraction),
        ("melanosome_fraction", melanosome_fraction),
    ] {
        if !v.is_finite() || v < 0.0 {
            return Err(TurbidError::InvalidCoefficient { name, value: v });
        }
    }
    let (eps_o2, eps_r) = interp_haemoglobin(wavelength_nm)?;
    let mu_w = water_absorption(wavelength_nm)?;
    let mu_m = melanin_absorption(wavelength_nm)?;
    Ok(molar_to_mu_a(eps_o2, hbo2_molar)
        + molar_to_mu_a(eps_r, hbr_molar)
        + water_fraction * mu_w
        + melanosome_fraction * mu_m)
}

/// Number of 5 nm samples in the 650–780 nm overlap shared with
/// `simbiguity-colour` (`650, 655, …, 780` nm).
pub const SKIN_OVERLAP_SAMPLES: usize = 27;

/// Skin tissue absorption spectrum (`m⁻¹`) on the 5 nm grid from 650 nm to
/// 780 nm (inclusive), matching `simbiguity-colour`'s spectral spacing so
/// skin-rendering pipelines can consume the overlap directly without depending
/// on `simbiguity-colour`.
///
/// Each entry is `(wavelength_nm, mu_a_per_m)`.
pub fn skin_overlap_650_780_nm(
    hbo2_molar: f64,
    hbr_molar: f64,
    water_fraction: f64,
    melanosome_fraction: f64,
) -> Result<[(f64, f64); SKIN_OVERLAP_SAMPLES], TurbidError> {
    let mut out = [(0.0, 0.0); SKIN_OVERLAP_SAMPLES];
    for (i, slot) in out.iter_mut().enumerate() {
        let wl = 650.0 + 5.0 * i as f64;
        let mu_a = tissue_absorption(
            wl,
            hbo2_molar,
            hbr_molar,
            water_fraction,
            melanosome_fraction,
        )?;
        *slot = (wl, mu_a);
    }
    Ok(out)
}

#[cfg(test)]
#[path = "chromophores_tests.rs"]
mod tests;
