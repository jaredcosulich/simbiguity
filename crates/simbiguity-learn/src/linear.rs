//! Linear models: ordinary least squares, ridge regression, and multinomial
//! logistic regression with hand-written gradients.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::linsolve::lu_solve;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;

#[path = "logistic.rs"]
mod logistic;

pub(crate) use logistic::{argmax, softmax, validate_classification_data};
pub use logistic::{LogisticConfig, LogisticInput, LogisticModel, LogisticState, LogisticTrainer};

/// A fitted linear regression model `y_hat = w · x + bias`.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearModel {
    /// Feature weights, one per input column.
    pub weights: Vec<f64>,
    /// Intercept term (`0.0` when fit without an intercept).
    pub bias: f64,
}

impl LinearModel {
    /// Predicts a single scalar output for feature vector `x`.
    pub fn predict_one(&self, x: &[f64]) -> Result<f64, LearnError> {
        if x.len() != self.weights.len() {
            return Err(LearnError::ShapeMismatch {
                expected: self.weights.len(),
                got: x.len(),
                context: "linear model feature vector",
            });
        }
        let mut sum = self.bias;
        for (&w, &xi) in self.weights.iter().zip(x.iter()) {
            sum += w * xi;
        }
        Ok(sum)
    }

    /// Predicts scalar outputs for every row of `x`.
    pub fn predict(&self, x: &DenseMatrix) -> Result<Vec<f64>, LearnError> {
        if x.cols() != self.weights.len() {
            return Err(LearnError::ShapeMismatch {
                expected: self.weights.len(),
                got: x.cols(),
                context: "linear model feature columns",
            });
        }
        let mut out = Vec::with_capacity(x.rows());
        for r in 0..x.rows() {
            out.push(self.predict_one(x.row(r))?);
        }
        Ok(out)
    }
}

/// Ordinary least squares with an intercept: solves `[X, 1]^T [X, 1] θ = [X, 1]^T y`.
///
/// Fails with [`LearnError::SingularSystem`] if the columns are collinear or
/// `x.rows() <= x.cols()`; use [`ridge`] in that case.
pub fn least_squares(x: &DenseMatrix, y: &[f64]) -> Result<LinearModel, LearnError> {
    fit_linear_system(x, y, 0.0, true)
}

/// Ridge regression with an unpenalised intercept: minimises
/// `Σ (y_i − w·x_i − b)² + lambda · ‖w‖²`.
pub fn ridge(x: &DenseMatrix, y: &[f64], lambda: f64) -> Result<LinearModel, LearnError> {
    fit_linear_system(x, y, lambda, true)
}

/// Ridge regression through the origin (no intercept): solves
/// `(X^T X + lambda · I) w = X^T y`.
///
/// In 1-D this equals `Σ x_i y_i / (Σ x_i² + lambda)` directly.
pub fn ridge_no_intercept(
    x: &DenseMatrix,
    y: &[f64],
    lambda: f64,
) -> Result<LinearModel, LearnError> {
    fit_linear_system(x, y, lambda, false)
}

fn fit_linear_system(
    x: &DenseMatrix,
    y: &[f64],
    lambda: f64,
    fit_intercept: bool,
) -> Result<LinearModel, LearnError> {
    let n = x.rows();
    let d = x.cols();
    if n == 0 || d == 0 {
        return Err(LearnError::EmptyData {
            context: "linear regression design matrix",
        });
    }
    if y.len() != n {
        return Err(LearnError::ShapeMismatch {
            expected: n,
            got: y.len(),
            context: "linear regression targets",
        });
    }
    if !lambda.is_finite() || lambda < 0.0 {
        return Err(LearnError::InvalidParameter {
            name: "lambda",
            detail: "must be finite and >= 0",
        });
    }

    let p = if fit_intercept { d + 1 } else { d };
    let mut xtx = DenseMatrix::zeros(p, p);
    let mut xty = vec![0.0; p];

    for (i, &yi) in y.iter().enumerate().take(n) {
        let row = x.row(i);
        for a in 0..d {
            let xa = row[a];
            xty[a] += xa * yi;
            for b in a..d {
                xtx[(a, b)] += xa * row[b];
            }
            if fit_intercept {
                xtx[(a, d)] += xa;
            }
        }
        if fit_intercept {
            xty[d] += yi;
            xtx[(d, d)] += 1.0;
        }
    }

    for a in 0..p {
        for b in 0..a {
            xtx[(a, b)] = xtx[(b, a)];
        }
    }
    for a in 0..d {
        xtx[(a, a)] += lambda;
    }

    let sol = lu_solve(&xtx, &xty)?;
    let weights = sol[..d].to_vec();
    let bias = if fit_intercept { sol[d] } else { 0.0 };
    Ok(LinearModel { weights, bias })
}

#[cfg(test)]
#[path = "linear_tests.rs"]
mod tests;
