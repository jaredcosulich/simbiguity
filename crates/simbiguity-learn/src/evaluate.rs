//! Evaluation helpers: deterministic splits, k-fold cross-validation,
//! held-out leakage checks, accuracy, R², MSE, and shuffled-label baselines.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;

/// A disjoint partition of example indices into training and held-out sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Split {
    /// Indices used for fitting.
    pub train_indices: Vec<usize>,
    /// Indices held out for evaluation.
    pub test_indices: Vec<usize>,
}

/// Summary of a k-fold cross-validation run.
#[derive(Debug, Clone, PartialEq)]
pub struct CvReport {
    /// Score recorded on each held-out fold, in fold order `0..k`.
    pub fold_scores: Vec<f64>,
    /// Arithmetic mean across all folds.
    pub mean: f64,
    /// Population standard deviation across folds.
    pub std_dev: f64,
}

/// Deterministically shuffles `0..n` with Fisher–Yates and splits into train
/// and held-out indices.
pub fn train_test_split(n: usize, test_ratio: f64, seed: u64) -> Result<Split, LearnError> {
    if n < 2 {
        return Err(LearnError::InvalidParameter {
            name: "n",
            detail: "need at least 2 examples to split into train and test",
        });
    }
    if !test_ratio.is_finite() || test_ratio <= 0.0 || test_ratio >= 1.0 {
        return Err(LearnError::InvalidRatio {
            name: "test_ratio",
            value: test_ratio,
        });
    }
    let mut order: Vec<usize> = (0..n).collect();
    let mut rng = Rng::new(seed);
    shuffle_indices(&mut order, &mut rng);

    let mut test_count = float::round(n as f64 * test_ratio) as usize;
    if test_count == 0 {
        test_count = 1;
    }
    if test_count >= n {
        test_count = n - 1;
    }
    let split_at = n - test_count;
    Ok(Split {
        train_indices: order[..split_at].to_vec(),
        test_indices: order[split_at..].to_vec(),
    })
}

/// Deterministically builds `k` disjoint held-out folds covering `0..n`.
pub fn k_fold_splits(n: usize, k: usize, seed: u64) -> Result<Vec<Split>, LearnError> {
    if k < 2 {
        return Err(LearnError::InvalidParameter {
            name: "k",
            detail: "k-fold cross-validation requires k >= 2",
        });
    }
    if n < k {
        return Err(LearnError::InvalidParameter {
            name: "n",
            detail: "need at least as many examples as folds",
        });
    }
    let mut order: Vec<usize> = (0..n).collect();
    let mut rng = Rng::new(seed);
    shuffle_indices(&mut order, &mut rng);

    let mut folds = Vec::with_capacity(k);
    for fold in 0..k {
        let start = fold * n / k;
        let end = (fold + 1) * n / k;
        let mut train = Vec::with_capacity(n - (end - start));
        let mut test = Vec::with_capacity(end - start);
        for (pos, &idx) in order.iter().enumerate() {
            if pos >= start && pos < end {
                test.push(idx);
            } else {
                train.push(idx);
            }
        }
        folds.push(Split {
            train_indices: train,
            test_indices: test,
        });
    }
    Ok(folds)
}

/// Verifies that no example index appears in both `train_indices` and
/// `test_indices`, guarding against benchmark leakage.
pub fn check_no_leakage(train_indices: &[usize], test_indices: &[usize]) -> Result<(), LearnError> {
    let mut overlap = 0usize;
    for &t in test_indices {
        if train_indices.contains(&t) {
            overlap += 1;
        }
    }
    if overlap > 0 {
        return Err(LearnError::DataLeakage {
            overlap_count: overlap,
        });
    }
    Ok(())
}

/// Extracts rows at `indices` from `x` into a new [`DenseMatrix`].
pub fn slice_rows(x: &DenseMatrix, indices: &[usize]) -> Result<DenseMatrix, LearnError> {
    let cols = x.cols();
    let mut data = Vec::with_capacity(indices.len() * cols);
    for &idx in indices {
        if idx >= x.rows() {
            return Err(LearnError::ShapeMismatch {
                expected: x.rows(),
                got: idx,
                context: "row index out of bounds",
            });
        }
        data.extend_from_slice(x.row(idx));
    }
    DenseMatrix::from_row_major(indices.len(), cols, data).ok_or(LearnError::EmptyData {
        context: "sliced matrix",
    })
}

/// Extracts values at `indices` from a slice.
pub fn slice_values<T: Copy>(values: &[T], indices: &[usize]) -> Result<Vec<T>, LearnError> {
    let mut out = Vec::with_capacity(indices.len());
    for &idx in indices {
        if idx >= values.len() {
            return Err(LearnError::ShapeMismatch {
                expected: values.len(),
                got: idx,
                context: "slice index out of bounds",
            });
        }
        out.push(values[idx]);
    }
    Ok(out)
}

/// Classification accuracy: fraction of predictions equal to `y_true`.
pub fn accuracy(y_true: &[usize], y_pred: &[usize]) -> Result<f64, LearnError> {
    if y_true.is_empty() {
        return Err(LearnError::EmptyData {
            context: "accuracy targets",
        });
    }
    if y_true.len() != y_pred.len() {
        return Err(LearnError::ShapeMismatch {
            expected: y_true.len(),
            got: y_pred.len(),
            context: "accuracy predictions",
        });
    }
    let mut correct = 0usize;
    for i in 0..y_true.len() {
        if y_true[i] == y_pred[i] {
            correct += 1;
        }
    }
    Ok(correct as f64 / y_true.len() as f64)
}

/// Mean squared error `(1 / n) Σ (y_true − y_pred)²`.
pub fn mse(y_true: &[f64], y_pred: &[f64]) -> Result<f64, LearnError> {
    if y_true.is_empty() {
        return Err(LearnError::EmptyData {
            context: "mse targets",
        });
    }
    if y_true.len() != y_pred.len() {
        return Err(LearnError::ShapeMismatch {
            expected: y_true.len(),
            got: y_pred.len(),
            context: "mse predictions",
        });
    }
    let mut sum = 0.0;
    for i in 0..y_true.len() {
        let diff = y_true[i] - y_pred[i];
        sum += diff * diff;
    }
    Ok(sum / y_true.len() as f64)
}

/// Coefficient of determination `R² = 1 − SS_res / SS_tot`.
///
/// Returns `1.0` when both `SS_res` and `SS_tot` are zero (exact constant fit)
/// and `0.0` when `y_true` is constant while predictions differ.
pub fn r_squared(y_true: &[f64], y_pred: &[f64]) -> Result<f64, LearnError> {
    if y_true.is_empty() {
        return Err(LearnError::EmptyData {
            context: "r_squared targets",
        });
    }
    if y_true.len() != y_pred.len() {
        return Err(LearnError::ShapeMismatch {
            expected: y_true.len(),
            got: y_pred.len(),
            context: "r_squared predictions",
        });
    }
    let n = y_true.len() as f64;
    let mut mean = 0.0;
    for &y in y_true {
        mean += y;
    }
    mean /= n;

    let mut ss_res = 0.0;
    let mut ss_tot = 0.0;
    for i in 0..y_true.len() {
        let r = y_true[i] - y_pred[i];
        let t = y_true[i] - mean;
        ss_res += r * r;
        ss_tot += t * t;
    }
    if ss_tot == 0.0 {
        return Ok(if ss_res == 0.0 { 1.0 } else { 0.0 });
    }
    Ok(1.0 - ss_res / ss_tot)
}

/// Returns a deterministic permutation of `labels` for a shuffled-label chance
/// baseline check.
pub fn shuffled_labels(labels: &[usize], seed: u64) -> Vec<usize> {
    let mut out = labels.to_vec();
    let mut rng = Rng::new(seed);
    shuffle_indices(&mut out, &mut rng);
    out
}

/// Runs `k`-fold cross-validation by calling `evaluate_fold(split)` on each fold.
pub fn cross_validate<F>(
    n: usize,
    k: usize,
    seed: u64,
    mut evaluate_fold: F,
) -> Result<CvReport, LearnError>
where
    F: FnMut(&Split) -> Result<f64, LearnError>,
{
    let folds = k_fold_splits(n, k, seed)?;
    let mut fold_scores = Vec::with_capacity(k);
    for split in &folds {
        check_no_leakage(&split.train_indices, &split.test_indices)?;
        fold_scores.push(evaluate_fold(split)?);
    }
    let mut mean = 0.0;
    for &s in &fold_scores {
        mean += s;
    }
    mean /= k as f64;
    let mut var = 0.0;
    for &s in &fold_scores {
        let d = s - mean;
        var += d * d;
    }
    var /= k as f64;
    Ok(CvReport {
        fold_scores,
        mean,
        std_dev: float::sqrt(var),
    })
}

/// Deterministic Fisher–Yates shuffle using [`Rng`].
pub(crate) fn shuffle_indices(items: &mut [usize], rng: &mut Rng) {
    let n = items.len();
    for i in (1..n).rev() {
        let j = rng.range_u32(0, (i + 1) as u32) as usize;
        items.swap(i, j);
    }
}

#[cfg(test)]
#[path = "evaluate_tests.rs"]
mod tests;
