//! Masked reconstruction: hiding a fraction of a recording (e.g. 75%) and
//! predicting the hidden pieces from the visible ones.
//!
//! Learns the empirical mean `μ` and regularised covariance `Σ + λI` on training
//! recordings, then reconstructs any arbitrary subset of masked entries `M` from
//! the visible entries `V` via the closed-form linear conditional estimator:
//! `x̂_M = μ_M + Σ_{M, V} · Σ_{V, V}^{-1} · (x_V − μ_V)`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_math::linsolve::lu_solve;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;
use crate::evaluate::{mse, r_squared, shuffle_indices};

/// Generates a deterministic boolean mask of length `len` where `true` marks a
/// hidden (masked) entry, hiding approximately `mask_ratio` of entries.
///
/// Guarantees at least one visible and one masked entry when `len >= 2`.
pub fn generate_mask(len: usize, mask_ratio: f64, seed: u64) -> Result<Vec<bool>, LearnError> {
    if len == 0 {
        return Err(LearnError::EmptyData {
            context: "mask length",
        });
    }
    if !mask_ratio.is_finite() || mask_ratio <= 0.0 || mask_ratio >= 1.0 {
        return Err(LearnError::InvalidRatio {
            name: "mask_ratio",
            value: mask_ratio,
        });
    }
    let mut count = float::round(len as f64 * mask_ratio) as usize;
    if len >= 2 {
        count = count.clamp(1, len - 1);
    } else {
        count = 1;
    }
    let mut indices: Vec<usize> = (0..len).collect();
    let mut rng = Rng::new(seed);
    shuffle_indices(&mut indices, &mut rng);

    let mut mask = vec![false; len];
    for &idx in &indices[..count] {
        mask[idx] = true;
    }
    Ok(mask)
}

/// Zeroes out entries of `sample` wherever `mask[j]` is `true`.
pub fn apply_mask(sample: &[f64], mask: &[bool]) -> Result<Vec<f64>, LearnError> {
    if sample.len() != mask.len() {
        return Err(LearnError::ShapeMismatch {
            expected: sample.len(),
            got: mask.len(),
            context: "mask length",
        });
    }
    Ok(sample
        .iter()
        .zip(mask.iter())
        .map(|(&v, &hidden)| if hidden { 0.0 } else { v })
        .collect())
}

/// A ridge-regularised conditional linear reconstructor for masked recordings.
#[derive(Debug, Clone, PartialEq)]
pub struct MaskedReconstructor {
    mean: Vec<f64>,
    covariance: DenseMatrix,
    ridge: f64,
}

impl MaskedReconstructor {
    /// Fits feature means and covariance from training data `x` (shape `(n, d)`).
    pub fn fit(x: &DenseMatrix, ridge: f64) -> Result<Self, LearnError> {
        let n = x.rows();
        let d = x.cols();
        if n == 0 || d == 0 {
            return Err(LearnError::EmptyData {
                context: "masked reconstructor training data",
            });
        }
        if !ridge.is_finite() || ridge < 0.0 {
            return Err(LearnError::InvalidParameter {
                name: "ridge",
                detail: "must be finite and >= 0",
            });
        }

        let mut mean = vec![0.0; d];
        for i in 0..n {
            let row = x.row(i);
            for j in 0..d {
                mean[j] += row[j];
            }
        }
        let inv_n = 1.0 / n as f64;
        for m in &mut mean {
            *m *= inv_n;
        }

        let denom = if n > 1 { (n - 1) as f64 } else { 1.0 };
        let mut cov = DenseMatrix::zeros(d, d);
        for i in 0..n {
            let row = x.row(i);
            for a in 0..d {
                let da = row[a] - mean[a];
                for b in a..d {
                    cov[(a, b)] += da * (row[b] - mean[b]);
                }
            }
        }
        for a in 0..d {
            cov[(a, a)] /= denom;
            for b in (a + 1)..d {
                cov[(a, b)] /= denom;
                cov[(b, a)] = cov[(a, b)];
            }
        }

        Ok(Self {
            mean,
            covariance: cov,
            ridge,
        })
    }

    /// Feature dimensionality.
    pub fn dim(&self) -> usize {
        self.mean.len()
    }

    /// Learned empirical mean vector.
    pub fn mean(&self) -> &[f64] {
        &self.mean
    }

    /// Learned empirical covariance matrix (before ridge addition).
    pub fn covariance(&self) -> &DenseMatrix {
        &self.covariance
    }

    /// Reconstructs one sample, copying visible entries (`mask[j] == false`)
    /// verbatim and predicting masked entries (`mask[j] == true`) from them.
    pub fn reconstruct_one(&self, sample: &[f64], mask: &[bool]) -> Result<Vec<f64>, LearnError> {
        let d = self.mean.len();
        if sample.len() != d {
            return Err(LearnError::ShapeMismatch {
                expected: d,
                got: sample.len(),
                context: "masked sample length",
            });
        }
        if mask.len() != d {
            return Err(LearnError::ShapeMismatch {
                expected: d,
                got: mask.len(),
                context: "mask length",
            });
        }

        let mut visible = Vec::new();
        let mut masked = Vec::new();
        for (j, &hidden) in mask.iter().enumerate() {
            if hidden {
                masked.push(j);
            } else {
                visible.push(j);
            }
        }

        let mut out = sample.to_vec();
        if masked.is_empty() {
            return Ok(out);
        }
        if visible.is_empty() {
            for &m in &masked {
                out[m] = self.mean[m];
            }
            return Ok(out);
        }

        let v_len = visible.len();
        let mut cov_vv = DenseMatrix::zeros(v_len, v_len);
        let mut delta_v = Vec::with_capacity(v_len);
        for (a, &vi) in visible.iter().enumerate() {
            delta_v.push(sample[vi] - self.mean[vi]);
            for (b, &vj) in visible.iter().enumerate() {
                cov_vv[(a, b)] = self.covariance[(vi, vj)];
            }
            cov_vv[(a, a)] += self.ridge;
        }

        let weights = lu_solve(&cov_vv, &delta_v)?;
        for &m in &masked {
            let mut pred = self.mean[m];
            for (b, &vj) in visible.iter().enumerate() {
                pred += self.covariance[(m, vj)] * weights[b];
            }
            out[m] = pred;
        }
        Ok(out)
    }

    /// Reconstructs every row of `x` under the same `mask`.
    pub fn reconstruct_batch(
        &self,
        x: &DenseMatrix,
        mask: &[bool],
    ) -> Result<DenseMatrix, LearnError> {
        let d = self.mean.len();
        if x.cols() != d {
            return Err(LearnError::ShapeMismatch {
                expected: d,
                got: x.cols(),
                context: "masked batch columns",
            });
        }
        let mut data = Vec::with_capacity(x.rows() * d);
        for i in 0..x.rows() {
            let rec = self.reconstruct_one(x.row(i), mask)?;
            data.extend_from_slice(&rec);
        }
        DenseMatrix::from_row_major(x.rows(), d, data).ok_or(LearnError::EmptyData {
            context: "reconstructed batch",
        })
    }
}

/// Evaluates mean squared error strictly over the masked entries (`mask[j] == true`).
pub fn reconstruction_mse(
    original: &DenseMatrix,
    reconstructed: &DenseMatrix,
    mask: &[bool],
) -> Result<f64, LearnError> {
    let (y_true, y_pred) = collect_masked_entries(original, reconstructed, mask)?;
    mse(&y_true, &y_pred)
}

/// Evaluates coefficient of determination `R²` strictly over the masked entries
/// (`mask[j] == true`).
pub fn reconstruction_r2(
    original: &DenseMatrix,
    reconstructed: &DenseMatrix,
    mask: &[bool],
) -> Result<f64, LearnError> {
    let (y_true, y_pred) = collect_masked_entries(original, reconstructed, mask)?;
    r_squared(&y_true, &y_pred)
}

fn collect_masked_entries(
    original: &DenseMatrix,
    reconstructed: &DenseMatrix,
    mask: &[bool],
) -> Result<(Vec<f64>, Vec<f64>), LearnError> {
    if original.rows() != reconstructed.rows() || original.cols() != reconstructed.cols() {
        return Err(LearnError::ShapeMismatch {
            expected: original.rows() * original.cols(),
            got: reconstructed.rows() * reconstructed.cols(),
            context: "reconstruction comparison shape",
        });
    }
    if mask.len() != original.cols() {
        return Err(LearnError::ShapeMismatch {
            expected: original.cols(),
            got: mask.len(),
            context: "reconstruction mask length",
        });
    }
    let mut y_true = Vec::new();
    let mut y_pred = Vec::new();
    for i in 0..original.rows() {
        let o_row = original.row(i);
        let r_row = reconstructed.row(i);
        for (j, &hidden) in mask.iter().enumerate() {
            if hidden {
                y_true.push(o_row[j]);
                y_pred.push(r_row[j]);
            }
        }
    }
    if y_true.is_empty() {
        return Err(LearnError::EmptyData {
            context: "masked entries",
        });
    }
    Ok((y_true, y_pred))
}

#[cfg(test)]
#[path = "masked_tests.rs"]
mod tests;
