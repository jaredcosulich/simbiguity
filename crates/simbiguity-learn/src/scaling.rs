//! Power-law scaling curves `L(C) = a · C^exponent` fitted in log–log space.

use alloc::vec::Vec;

use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;
use crate::evaluate::r_squared;
use crate::linear::least_squares;

/// A fitted power law `L(C) = coeff · C^exponent` (for scaling laws where loss
/// falls with compute or model size, `exponent` is negative, e.g. `−0.1`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerLawFit {
    /// Multiplicative prefactor `a > 0`.
    pub coeff: f64,
    /// Power-law exponent `p` in `L = a · C^p` (negative for decaying loss).
    pub exponent: f64,
    /// Log–log coefficient of determination `R²` in `[−∞, 1]`.
    pub r_squared: f64,
}

impl PowerLawFit {
    /// Evaluates the fitted scaling law at positive scale `c`.
    pub fn predict(&self, c: f64) -> f64 {
        self.coeff * float::powf(c, self.exponent)
    }
}

/// Fits `L = a · C^exponent` by ordinary least squares on `(ln C, ln L)`.
///
/// Requires at least 2 points with strictly positive finite `scales` and
/// `losses`, and at least two distinct values in `scales`.
pub fn fit_power_law(scales: &[f64], losses: &[f64]) -> Result<PowerLawFit, LearnError> {
    let n = scales.len();
    if n < 2 {
        return Err(LearnError::InvalidParameter {
            name: "scales",
            detail: "power-law fit requires at least 2 points",
        });
    }
    if losses.len() != n {
        return Err(LearnError::ShapeMismatch {
            expected: n,
            got: losses.len(),
            context: "power-law losses",
        });
    }
    let mut log_x = Vec::with_capacity(n);
    let mut log_y = Vec::with_capacity(n);
    for i in 0..n {
        let c = scales[i];
        let l = losses[i];
        if !c.is_finite() || c <= 0.0 {
            return Err(LearnError::InvalidParameter {
                name: "scales",
                detail: "all scale values must be finite and > 0",
            });
        }
        if !l.is_finite() || l <= 0.0 {
            return Err(LearnError::InvalidParameter {
                name: "losses",
                detail: "all loss values must be finite and > 0",
            });
        }
        log_x.push(float::ln(c));
        log_y.push(float::ln(l));
    }

    let design = DenseMatrix::from_row_major(n, 1, log_x.clone()).ok_or(LearnError::EmptyData {
        context: "power-law design matrix",
    })?;
    let line = least_squares(&design, &log_y)?;
    let preds = line.predict(&design)?;
    let r2 = r_squared(&log_y, &preds)?;

    Ok(PowerLawFit {
        coeff: float::exp(line.bias),
        exponent: line.weights[0],
        r_squared: r2,
    })
}

#[cfg(test)]
#[path = "scaling_tests.rs"]
mod tests;
