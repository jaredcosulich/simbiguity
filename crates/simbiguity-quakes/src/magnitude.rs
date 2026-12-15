//! Seismic moment, Hanks–Kanamori moment magnitude, Gutenberg–Richter sampling,
//! Aki maximum-likelihood *b*-value estimation, and log–log power-law diagnostics.

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::{LN_10, LOG10_E};

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::error::{require_non_negative, require_positive, QuakesError};

/// A single earthquake event recorded in a fault's seismic catalogue.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QuakeEvent {
    /// Monotonically increasing 1-based event identifier.
    pub id: u64,
    /// Origin time of the earthquake in seconds since simulation start.
    pub time_s: f64,
    /// Hypocentre / epicentre location `(x, y, depth)` in kilometres.
    pub epicentre_km: Vec3,
    /// Scalar seismic moment `M0` in N·m (`mu * A * D`).
    pub seismic_moment_nm: f64,
    /// Hanks–Kanamori moment magnitude `Mw`.
    pub magnitude: f64,
    /// Number of fault patches (or blocks) that slipped during the rupture.
    pub rupture_cells: u32,
    /// Total integrated slip across all ruptured cells (in model slip units / metres).
    pub total_slip_m: f64,
}

/// Result of Aki's (1965) / Utsu's (1965) maximum-likelihood *b*-value estimator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BValueEstimate {
    /// Estimated Gutenberg–Richter *b*-value (`log10 N(>= M) = a - b M`).
    pub b_value: f64,
    /// Shi & Bolt (1982) / Aki asymptotic standard error on `b_value`.
    pub std_error: f64,
    /// Number of events at or above `completeness_mw`.
    pub count: usize,
    /// Arithmetic mean magnitude of the events at or above `completeness_mw`.
    pub mean_magnitude: f64,
    /// Completeness cutoff magnitude `M_min` used for the estimate.
    pub completeness_mw: f64,
}

/// One bin of a Gutenberg–Richter frequency–magnitude distribution.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MagnitudeBin {
    /// Lower edge magnitude `M` of the bin.
    pub magnitude: f64,
    /// Number of events with magnitude in `[M, M + bin_width)`.
    pub incremental: usize,
    /// Number of events with magnitude `>= M`.
    pub cumulative: usize,
}

/// Ordinary least-squares linear fit in `log10(y) = intercept + slope * x`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerLawFit {
    /// Fitted slope `d(log10 y)/dx`.
    pub slope: f64,
    /// Fitted intercept at `x = 0`.
    pub intercept: f64,
    /// Coefficient of determination `R^2` in `[0, 1]`.
    pub r_squared: f64,
    /// Width of the fitted `x` span (`x_max - x_min`).
    pub span: f64,
    /// Number of valid positive-`y` points included in the regression.
    pub points_used: usize,
}

/// Base-10 logarithm computed deterministically via [`simbiguity_math::float::ln`].
#[inline]
pub(crate) fn log10(x: f64) -> f64 {
    float::ln(x) / LN_10
}

/// `10^x` computed deterministically via [`simbiguity_math::float::exp`].
#[inline]
pub(crate) fn pow10(x: f64) -> f64 {
    float::exp(x * LN_10)
}

/// Computes scalar seismic moment `M0 = mu * A * D` in N·m (Aki 1966).
///
/// - `rigidity_pa`: shear modulus `mu` in Pa (typical crust `~3e10 Pa`).
/// - `area_m2`: ruptured fault area `A` in m².
/// - `average_slip_m`: average coseismic slip `D` in m.
pub fn seismic_moment(
    rigidity_pa: f64,
    area_m2: f64,
    average_slip_m: f64,
) -> Result<f64, QuakesError> {
    let mu = require_positive("rigidity_pa", rigidity_pa)?;
    let a = require_positive("area_m2", area_m2)?;
    let d = require_positive("average_slip_m", average_slip_m)?;
    let m0 = mu * a * d;
    if !m0.is_finite() || m0 <= 0.0 {
        return Err(QuakesError::NonFiniteParameter {
            name: "seismic_moment_nm",
        });
    }
    Ok(m0)
}

/// Computes the Hanks & Kanamori (1979) moment magnitude from scalar seismic moment
/// `M0` in N·m:
///
/// `Mw = (2 / 3) * (log10(M0) - 9.1)`.
pub fn moment_magnitude(seismic_moment_nm: f64) -> Result<f64, QuakesError> {
    let m0 = require_positive("seismic_moment_nm", seismic_moment_nm)?;
    Ok((2.0 / 3.0) * (log10(m0) - 9.1))
}

/// Inverse of [`moment_magnitude`]: returns scalar seismic moment `M0` in N·m for `mw`.
///
/// `M0 = 10^(1.5 * Mw + 9.1)`.
pub fn seismic_moment_from_magnitude(mw: f64) -> Result<f64, QuakesError> {
    if !mw.is_finite() {
        return Err(QuakesError::NonFiniteParameter { name: "mw" });
    }
    let m0 = pow10(1.5 * mw + 9.1);
    if !m0.is_finite() || m0 <= 0.0 {
        return Err(QuakesError::NonFiniteParameter {
            name: "seismic_moment_nm",
        });
    }
    Ok(m0)
}

/// Aki's (1965) maximum-likelihood estimator for the Gutenberg–Richter *b*-value
/// on continuous magnitudes `M >= completeness_mw`:
///
/// `b = log10(e) / (mean(M) - completeness_mw)`.
pub fn aki_b_value(magnitudes: &[f64], completeness_mw: f64) -> Result<f64, QuakesError> {
    Ok(aki_b_value_estimate(magnitudes, completeness_mw, 0.0)?.b_value)
}

/// Aki (1965) / Utsu (1965) maximum-likelihood *b*-value estimator with optional
/// magnitude binning width `bin_width` (`0.0` for continuous magnitudes) and
/// Shi & Bolt (1982) uncertainty.
pub fn aki_b_value_estimate(
    magnitudes: &[f64],
    completeness_mw: f64,
    bin_width: f64,
) -> Result<BValueEstimate, QuakesError> {
    if !completeness_mw.is_finite() {
        return Err(QuakesError::NonFiniteParameter {
            name: "completeness_mw",
        });
    }
    let dm = require_non_negative("bin_width", bin_width)?;

    let mut count = 0usize;
    let mut sum = 0.0;
    for &m in magnitudes {
        if !m.is_finite() {
            return Err(QuakesError::NonFiniteParameter { name: "magnitudes" });
        }
        if m >= completeness_mw {
            count += 1;
            sum += m;
        }
    }
    if count < 2 {
        return Err(QuakesError::InsufficientData {
            reason: "at least 2 events at or above completeness_mw are required",
        });
    }

    let mean = sum / (count as f64);
    let denom = mean - (completeness_mw - 0.5 * dm);
    if denom <= 0.0 || !denom.is_finite() {
        return Err(QuakesError::InsufficientData {
            reason: "magnitudes above completeness_mw have zero spread",
        });
    }
    let b_value = LOG10_E / denom;

    // Shi & Bolt (1982) uncertainty: 2.302585 * b^2 * sqrt(sum((m_i - mean)^2) / (N*(N-1))).
    let mut ss = 0.0;
    for &m in magnitudes {
        if m >= completeness_mw {
            let d = m - mean;
            ss += d * d;
        }
    }
    let variance_mean = ss / ((count as f64) * ((count - 1) as f64));
    let std_error = LN_10 * b_value * b_value * float::sqrt(variance_mean);

    Ok(BValueEstimate {
        b_value,
        std_error,
        count,
        mean_magnitude: mean,
        completeness_mw,
    })
}

/// Draws one synthetic earthquake magnitude from the Gutenberg–Richter exponential
/// distribution `P(M >= m) = 10^(-b (m - completeness_mw))` using `rng`.
pub fn sample_gutenberg_richter(
    rng: &mut Rng,
    b_value: f64,
    completeness_mw: f64,
) -> Result<f64, QuakesError> {
    let b = require_positive("b_value", b_value)?;
    if !completeness_mw.is_finite() {
        return Err(QuakesError::NonFiniteParameter {
            name: "completeness_mw",
        });
    }
    // 1 - [0, 1) lies in (0, 1], so ln never sees zero.
    let u = 1.0 - rng.next_f64();
    Ok(completeness_mw - float::ln(u) / (b * LN_10))
}

/// Builds an incremental and cumulative Gutenberg–Richter frequency–magnitude
/// histogram over `[min_mw, min_mw + bin_count * bin_width)`.
pub fn magnitude_histogram(
    magnitudes: &[f64],
    min_mw: f64,
    bin_width: f64,
    bin_count: usize,
) -> Result<Vec<MagnitudeBin>, QuakesError> {
    if !min_mw.is_finite() {
        return Err(QuakesError::NonFiniteParameter { name: "min_mw" });
    }
    let dm = require_positive("bin_width", bin_width)?;
    if bin_count == 0 {
        return Err(QuakesError::InsufficientData {
            reason: "bin_count must be at least 1",
        });
    }

    let mut inc = vec![0usize; bin_count];
    let mut above_top = 0usize;
    for &m in magnitudes {
        if !m.is_finite() {
            return Err(QuakesError::NonFiniteParameter { name: "magnitudes" });
        }
        if m < min_mw {
            continue;
        }
        let idx = float::floor((m - min_mw) / dm) as usize;
        if idx < bin_count {
            inc[idx] += 1;
        } else {
            above_top += 1;
        }
    }

    let mut bins = Vec::with_capacity(bin_count);
    let mut cum = above_top;
    let mut cum_counts = vec![0usize; bin_count];
    for i in (0..bin_count).rev() {
        cum += inc[i];
        cum_counts[i] = cum;
    }
    for i in 0..bin_count {
        bins.push(MagnitudeBin {
            magnitude: min_mw + (i as f64) * dm,
            incremental: inc[i],
            cumulative: cum_counts[i],
        });
    }
    Ok(bins)
}

/// Fits a straight line `log10(y) = intercept + slope * x` by ordinary least squares
/// over all pairs `(x_i, y_i)` with finite `x_i` and `y_i > 0`.
pub fn log_linear_fit(xs: &[f64], ys: &[f64]) -> Result<PowerLawFit, QuakesError> {
    if xs.len() != ys.len() {
        return Err(QuakesError::InsufficientData {
            reason: "xs and ys must have equal length",
        });
    }

    let mut valid_x = Vec::new();
    let mut valid_ly = Vec::new();
    let mut x_min = f64::INFINITY;
    let mut x_max = f64::NEG_INFINITY;

    for (&x, &y) in xs.iter().zip(ys.iter()) {
        if x.is_finite() && y.is_finite() && y > 0.0 {
            valid_x.push(x);
            valid_ly.push(log10(y));
            if x < x_min {
                x_min = x;
            }
            if x > x_max {
                x_max = x;
            }
        }
    }

    let n = valid_x.len();
    if n < 2 {
        return Err(QuakesError::InsufficientData {
            reason: "at least 2 positive points are required for log-linear fit",
        });
    }

    let nf = n as f64;
    let mean_x = valid_x.iter().sum::<f64>() / nf;
    let mean_y = valid_ly.iter().sum::<f64>() / nf;

    let mut sxx = 0.0;
    let mut sxy = 0.0;
    let mut syy = 0.0;
    for i in 0..n {
        let dx = valid_x[i] - mean_x;
        let dy = valid_ly[i] - mean_y;
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
    }
    if sxx <= 0.0 {
        return Err(QuakesError::InsufficientData {
            reason: "x values have zero variance",
        });
    }

    let slope = sxy / sxx;
    let intercept = mean_y - slope * mean_x;
    let r_squared = if syy <= 0.0 {
        1.0
    } else {
        let mut sse = 0.0;
        for i in 0..n {
            let resid = valid_ly[i] - (intercept + slope * valid_x[i]);
            sse += resid * resid;
        }
        float::clamp_f64(1.0 - sse / syy, 0.0, 1.0)
    };

    Ok(PowerLawFit {
        slope,
        intercept,
        r_squared,
        span: x_max - x_min,
        points_used: n,
    })
}
