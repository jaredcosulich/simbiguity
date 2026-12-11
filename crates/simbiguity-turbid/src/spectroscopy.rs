//! Modified Beer–Lambert law (MBLL) and short-separation fNIRS spectroscopy.
//!
//! In functional near-infrared spectroscopy (fNIRS), changes in detected light
//! intensity `I` relative to baseline `I₀` at two or more wavelengths (most
//! commonly 760 nm and 850 nm, straddling the ~800 nm isosbestic point) are
//! converted into natural-log optical density changes:
//!
//! ```text
//! ΔOD(λ) = −ln(I(λ) / I₀(λ)) = Δμ_a(λ) · L(λ)
//!        = 100 · ln(10) · [ε_HbO₂(λ) · ΔHbO₂ + ε_HbR(λ) · ΔHbR] · L(λ)
//! ```
//!
//! Solving that linear system with [`simbiguity_math::lu_solve`] recovers
//! changes in oxy- and deoxyhaemoglobin concentrations (`ΔHbO₂`, `ΔHbR`).
//!
//! Because scalp blood flow contaminates long-separation channels (`30 mm`),
//! pairing them with a short-separation channel (`8 mm`, which stays almost
//! entirely in the scalp and skull) lets linear regression subtract out the
//! superficial physiological signal (Saager & Berger 2005).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::{float, lu_solve, DenseMatrix};

use crate::chromophores::{hbo2_extinction, hbr_extinction, LN_10};
use crate::error::TurbidError;

/// Recovered changes in oxy- and deoxyhaemoglobin concentrations (`mol/L`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HaemoglobinChange {
    /// Change in oxyhaemoglobin concentration `Δ[HbO₂]` (`mol/L`; multiply by
    /// `1e6` for `µM`).
    pub delta_hbo2_molar: f64,
    /// Change in deoxyhaemoglobin concentration `Δ[HbR]` (`mol/L`; multiply by
    /// `1e6` for `µM`).
    pub delta_hbr_molar: f64,
}

impl HaemoglobinChange {
    /// Total haemoglobin change `Δ[HbT] = Δ[HbO₂] + Δ[HbR]` (`mol/L`).
    #[inline]
    pub fn delta_total_molar(&self) -> f64 {
        self.delta_hbo2_molar + self.delta_hbr_molar
    }

    /// Oxyhaemoglobin change in micromolar (`µM`).
    #[inline]
    pub fn delta_hbo2_um(&self) -> f64 {
        self.delta_hbo2_molar * 1.0e6
    }

    /// Deoxyhaemoglobin change in micromolar (`µM`).
    #[inline]
    pub fn delta_hbr_um(&self) -> f64 {
        self.delta_hbr_molar * 1.0e6
    }
}

/// Natural-log optical density change `ΔOD = −ln(I / I₀)` from detected
/// intensity `intensity` and baseline intensity `baseline_intensity`.
pub fn optical_density_change(intensity: f64, baseline_intensity: f64) -> Result<f64, TurbidError> {
    if !intensity.is_finite() || intensity <= 0.0 {
        return Err(TurbidError::InvalidCoefficient {
            name: "intensity",
            value: intensity,
        });
    }
    if !baseline_intensity.is_finite() || baseline_intensity <= 0.0 {
        return Err(TurbidError::InvalidCoefficient {
            name: "baseline_intensity",
            value: baseline_intensity,
        });
    }
    Ok(-float::ln(intensity / baseline_intensity))
}

/// Forward Modified Beer–Lambert model: predicts natural-log optical density
/// changes `ΔOD(λ_i)` at each wavelength given effective photon pathlengths
/// `L_i = ρ · DPF_i` (metres) and haemoglobin changes (`mol/L`).
pub fn forward_optical_density(
    wavelengths_nm: &[f64],
    pathlengths_m: &[f64],
    delta_hbo2_molar: f64,
    delta_hbr_molar: f64,
) -> Result<Vec<f64>, TurbidError> {
    if wavelengths_nm.len() != pathlengths_m.len() {
        return Err(TurbidError::DimensionMismatch {
            expected: wavelengths_nm.len(),
            got: pathlengths_m.len(),
        });
    }
    if !delta_hbo2_molar.is_finite() {
        return Err(TurbidError::InvalidCoefficient {
            name: "delta_hbo2_molar",
            value: delta_hbo2_molar,
        });
    }
    if !delta_hbr_molar.is_finite() {
        return Err(TurbidError::InvalidCoefficient {
            name: "delta_hbr_molar",
            value: delta_hbr_molar,
        });
    }

    let scale = 100.0 * LN_10;
    let mut out = Vec::with_capacity(wavelengths_nm.len());
    for (&wl, &path) in wavelengths_nm.iter().zip(pathlengths_m.iter()) {
        if !path.is_finite() || path <= 0.0 {
            return Err(TurbidError::InvalidDistance {
                name: "pathlength_m",
                value: path,
            });
        }
        let eps_o2 = hbo2_extinction(wl)?;
        let eps_r = hbr_extinction(wl)?;
        let d_mu_a = scale * (eps_o2 * delta_hbo2_molar + eps_r * delta_hbr_molar);
        out.push(d_mu_a * path);
    }
    Ok(out)
}

/// Solves the Modified Beer–Lambert law at two or more wavelengths for
/// `(ΔHbO₂, ΔHbR)` (`mol/L`) using [`simbiguity_math::lu_solve`].
///
/// - For 2 wavelengths, solves the exact `2 × 2` system directly.
/// - For 3+ wavelengths, solves the `2 × 2` normal equations `Aᵀ A x = Aᵀ b`.
/// - Returns [`TurbidError::SingularWavelengths`] when wavelengths are
///   duplicate or yield a numerically singular extinction matrix.
pub fn solve_mbll(
    wavelengths_nm: &[f64],
    pathlengths_m: &[f64],
    delta_od: &[f64],
) -> Result<HaemoglobinChange, TurbidError> {
    let m = wavelengths_nm.len();
    if m < 2 {
        return Err(TurbidError::DimensionMismatch {
            expected: 2,
            got: m,
        });
    }
    if pathlengths_m.len() != m {
        return Err(TurbidError::DimensionMismatch {
            expected: m,
            got: pathlengths_m.len(),
        });
    }
    if delta_od.len() != m {
        return Err(TurbidError::DimensionMismatch {
            expected: m,
            got: delta_od.len(),
        });
    }

    let scale = 100.0 * LN_10;
    let mut rows = Vec::with_capacity(m);
    for i in 0..m {
        let path = pathlengths_m[i];
        if !path.is_finite() || path <= 0.0 {
            return Err(TurbidError::InvalidDistance {
                name: "pathlength_m",
                value: path,
            });
        }
        let od = delta_od[i];
        if !od.is_finite() {
            return Err(TurbidError::InvalidCoefficient {
                name: "delta_od",
                value: od,
            });
        }
        let a0 = scale * hbo2_extinction(wavelengths_nm[i])? * path;
        let a1 = scale * hbr_extinction(wavelengths_nm[i])? * path;
        rows.push((a0, a1, od));
    }

    let (mat, rhs) = if m == 2 {
        let mut a = DenseMatrix::zeros(2, 2);
        a[(0, 0)] = rows[0].0;
        a[(0, 1)] = rows[0].1;
        a[(1, 0)] = rows[1].0;
        a[(1, 1)] = rows[1].1;
        let det = a[(0, 0)] * a[(1, 1)] - a[(0, 1)] * a[(1, 0)];
        let norm_scale = (float::abs(a[(0, 0)]) + float::abs(a[(0, 1)]))
            * (float::abs(a[(1, 0)]) + float::abs(a[(1, 1)]));
        if norm_scale == 0.0 || float::abs(det) <= 1.0e-12 * norm_scale {
            return Err(TurbidError::SingularWavelengths);
        }
        (a, vec![rows[0].2, rows[1].2])
    } else {
        // Normal equations Aᵀ A x = Aᵀ b (2 × 2) solved by LU.
        let mut ata = DenseMatrix::zeros(2, 2);
        let mut atb = vec![0.0, 0.0];
        for &(a0, a1, od) in &rows {
            ata[(0, 0)] += a0 * a0;
            ata[(0, 1)] += a0 * a1;
            ata[(1, 0)] += a1 * a0;
            ata[(1, 1)] += a1 * a1;
            atb[0] += a0 * od;
            atb[1] += a1 * od;
        }
        let det = ata[(0, 0)] * ata[(1, 1)] - ata[(0, 1)] * ata[(1, 0)];
        let trace_sq = (ata[(0, 0)] + ata[(1, 1)]) * (ata[(0, 0)] + ata[(1, 1)]);
        if trace_sq == 0.0 || float::abs(det) <= 1.0e-12 * trace_sq {
            return Err(TurbidError::SingularWavelengths);
        }
        (ata, atb)
    };

    let sol = lu_solve(&mat, &rhs).map_err(|_| TurbidError::SingularWavelengths)?;
    Ok(HaemoglobinChange {
        delta_hbo2_molar: sol[0],
        delta_hbr_molar: sol[1],
    })
}

/// Result of regressing out a short-separation superficial channel from a
/// long-separation fNIRS channel (Saager & Berger 2005).
#[derive(Debug, Clone, PartialEq)]
pub struct ShortChannelResult {
    /// Regression weight `α = (short · long) / (short · short)` applied to the
    /// short channel before subtraction.
    pub scale_factor: f64,
    /// Cleaned long-channel signal `long[i] − α · short[i]`.
    pub cleaned: Vec<f64>,
}

/// Subtracts superficial scalp/skull interference from a long-separation
/// channel (`~30 mm`) using linear least-squares regression against a
/// simultaneously recorded short-separation channel (`~8 mm`).
pub fn subtract_short_channel(
    long_signal: &[f64],
    short_signal: &[f64],
) -> Result<ShortChannelResult, TurbidError> {
    if long_signal.is_empty() {
        return Err(TurbidError::DimensionMismatch {
            expected: 1,
            got: 0,
        });
    }
    if long_signal.len() != short_signal.len() {
        return Err(TurbidError::DimensionMismatch {
            expected: long_signal.len(),
            got: short_signal.len(),
        });
    }
    let mut dot_sl = 0.0;
    let mut dot_ss = 0.0;
    for (&l, &s) in long_signal.iter().zip(short_signal.iter()) {
        if !l.is_finite() || !s.is_finite() {
            return Err(TurbidError::InvalidCoefficient {
                name: "signal",
                value: if !l.is_finite() { l } else { s },
            });
        }
        dot_sl += s * l;
        dot_ss += s * s;
    }
    let alpha = if dot_ss > 1.0e-30 {
        dot_sl / dot_ss
    } else {
        0.0
    };
    let cleaned = long_signal
        .iter()
        .zip(short_signal.iter())
        .map(|(&l, &s)| l - alpha * s)
        .collect();
    Ok(ShortChannelResult {
        scale_factor: alpha,
        cleaned,
    })
}

/// Single-sample superficial subtraction using the known ratio of superficial
/// pathlengths `L_long_scalp / L_short_scalp`:
/// `ΔOD_brain_est = ΔOD_long − ratio · ΔOD_short`.
#[inline]
pub fn subtract_superficial_od(
    long_delta_od: f64,
    short_delta_od: f64,
    superficial_path_ratio: f64,
) -> f64 {
    long_delta_od - superficial_path_ratio * short_delta_od
}

#[cfg(test)]
#[path = "spectroscopy_tests.rs"]
mod tests;
