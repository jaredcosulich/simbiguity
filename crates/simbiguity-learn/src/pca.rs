//! Principal Component Analysis (PCA) via deterministic power iteration with
//! Hotelling deflation on the empirical covariance matrix.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;

/// A fitted PCA projection holding feature means, principal axes, and explained
/// variances.
#[derive(Debug, Clone, PartialEq)]
pub struct Pca {
    mean: Vec<f64>,
    /// Principal axes stored as rows of shape `(components, features)`.
    components: DenseMatrix,
    explained_variance: Vec<f64>,
    explained_variance_ratio: Vec<f64>,
}

impl Pca {
    /// Fits the top `n_components` principal axes of `x` deterministically.
    pub fn fit(x: &DenseMatrix, n_components: usize, seed: u64) -> Result<Self, LearnError> {
        let n = x.rows();
        let d = x.cols();
        if n == 0 || d == 0 {
            return Err(LearnError::EmptyData {
                context: "PCA dataset",
            });
        }
        if n_components == 0 || n_components > d {
            return Err(LearnError::InvalidParameter {
                name: "n_components",
                detail: "must be in 1..=x.cols()",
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
        let mut total_variance = 0.0;
        for a in 0..d {
            cov[(a, a)] /= denom;
            total_variance += cov[(a, a)];
            for b in (a + 1)..d {
                cov[(a, b)] /= denom;
                cov[(b, a)] = cov[(a, b)];
            }
        }

        let mut rng = Rng::new(seed);
        let mut deflated = cov;
        let mut axes: Vec<Vec<f64>> = Vec::with_capacity(n_components);
        let mut explained_variance = Vec::with_capacity(n_components);

        for _ in 0..n_components {
            let (eigvec, eigval) = power_iteration(&deflated, &axes, &mut rng);
            let eigval_clamped = eigval.max(0.0);
            // Hotelling deflation: C' = C - λ v v^T
            for a in 0..d {
                for b in 0..d {
                    deflated[(a, b)] -= eigval_clamped * eigvec[a] * eigvec[b];
                }
            }
            axes.push(eigvec);
            explained_variance.push(eigval_clamped);
        }

        let explained_variance_ratio: Vec<f64> = explained_variance
            .iter()
            .map(|&v| {
                if total_variance > 0.0 {
                    v / total_variance
                } else {
                    0.0
                }
            })
            .collect();

        let mut comp_data = Vec::with_capacity(n_components * d);
        for axis in &axes {
            comp_data.extend_from_slice(axis);
        }
        let components = DenseMatrix::from_row_major(n_components, d, comp_data).ok_or(
            LearnError::EmptyData {
                context: "PCA components",
            },
        )?;

        Ok(Self {
            mean,
            components,
            explained_variance,
            explained_variance_ratio,
        })
    }

    /// Feature means computed from the training data.
    pub fn mean(&self) -> &[f64] {
        &self.mean
    }

    /// Principal axes of shape `(n_components, features)`.
    pub fn components(&self) -> &DenseMatrix {
        &self.components
    }

    /// Variance explained by each principal component, in descending order.
    pub fn explained_variance(&self) -> &[f64] {
        &self.explained_variance
    }

    /// Fraction of total variance explained by each component.
    pub fn explained_variance_ratio(&self) -> &[f64] {
        &self.explained_variance_ratio
    }

    /// Projects `x` onto the principal axes, returning shape `(x.rows(), n_components)`.
    pub fn transform(&self, x: &DenseMatrix) -> Result<DenseMatrix, LearnError> {
        let d = self.mean.len();
        if x.cols() != d {
            return Err(LearnError::ShapeMismatch {
                expected: d,
                got: x.cols(),
                context: "PCA transform columns",
            });
        }
        let k = self.components.rows();
        let mut data = Vec::with_capacity(x.rows() * k);
        for i in 0..x.rows() {
            let row = x.row(i);
            for c in 0..k {
                let axis = self.components.row(c);
                let mut dot = 0.0;
                for j in 0..d {
                    dot += (row[j] - self.mean[j]) * axis[j];
                }
                data.push(dot);
            }
        }
        DenseMatrix::from_row_major(x.rows(), k, data).ok_or(LearnError::EmptyData {
            context: "PCA projection",
        })
    }

    /// Reconstructs feature vectors from PCA coordinates of shape `(n, n_components)`.
    pub fn inverse_transform(&self, scores: &DenseMatrix) -> Result<DenseMatrix, LearnError> {
        let k = self.components.rows();
        let d = self.mean.len();
        if scores.cols() != k {
            return Err(LearnError::ShapeMismatch {
                expected: k,
                got: scores.cols(),
                context: "PCA inverse_transform columns",
            });
        }
        let mut data = Vec::with_capacity(scores.rows() * d);
        for i in 0..scores.rows() {
            let s_row = scores.row(i);
            for j in 0..d {
                let mut val = self.mean[j];
                for (c, &sc) in s_row.iter().enumerate().take(k) {
                    val += sc * self.components[(c, j)];
                }
                data.push(val);
            }
        }
        DenseMatrix::from_row_major(scores.rows(), d, data).ok_or(LearnError::EmptyData {
            context: "PCA inverse transform",
        })
    }
}

fn power_iteration(mat: &DenseMatrix, prev_axes: &[Vec<f64>], rng: &mut Rng) -> (Vec<f64>, f64) {
    let d = mat.rows();
    let mut v = Vec::with_capacity(d);
    for _ in 0..d {
        v.push(rng.normal());
    }
    orthogonalise(&mut v, prev_axes);
    if !normalise(&mut v) {
        // Fallback deterministic unit basis vector orthogonal to previous axes.
        for candidate in 0..d {
            v = vec![0.0; d];
            v[candidate] = 1.0;
            orthogonalise(&mut v, prev_axes);
            if normalise(&mut v) {
                break;
            }
        }
    }

    let mut next = vec![0.0; d];
    for _ in 0..200 {
        for (r, slot) in next.iter_mut().enumerate().take(d) {
            let row = mat.row(r);
            let mut s = 0.0;
            for c in 0..d {
                s += row[c] * v[c];
            }
            *slot = s;
        }
        orthogonalise(&mut next, prev_axes);
        if !normalise(&mut next) {
            break;
        }
        let mut diff = 0.0;
        for j in 0..d {
            let delta = float::abs(next[j]) - float::abs(v[j]);
            diff += delta * delta;
        }
        v.copy_from_slice(&next);
        if diff < 1e-24 {
            break;
        }
    }

    // Canonicalise sign so the largest-magnitude entry is positive.
    let mut max_idx = 0;
    let mut max_abs = -1.0;
    for (j, &val) in v.iter().enumerate() {
        let a = float::abs(val);
        if a > max_abs {
            max_abs = a;
            max_idx = j;
        }
    }
    if v[max_idx] < 0.0 {
        for val in &mut v {
            *val = -*val;
        }
    }

    // Rayleigh quotient v^T C v
    let mut eigval = 0.0;
    for r in 0..d {
        let row = mat.row(r);
        let mut mv = 0.0;
        for c in 0..d {
            mv += row[c] * v[c];
        }
        eigval += v[r] * mv;
    }
    (v, eigval)
}

fn orthogonalise(v: &mut [f64], basis: &[Vec<f64>]) {
    for u in basis {
        let mut dot = 0.0;
        for j in 0..v.len() {
            dot += v[j] * u[j];
        }
        for j in 0..v.len() {
            v[j] -= dot * u[j];
        }
    }
}

fn normalise(v: &mut [f64]) -> bool {
    let mut norm_sq = 0.0;
    for &x in v.iter() {
        norm_sq += x * x;
    }
    let norm = float::sqrt(norm_sq);
    if norm <= 1e-15 {
        return false;
    }
    let inv = 1.0 / norm;
    for x in v.iter_mut() {
        *x *= inv;
    }
    true
}

#[cfg(test)]
#[path = "pca_tests.rs"]
mod tests;
