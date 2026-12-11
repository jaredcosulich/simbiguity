//! Sequence probes: mean-pooled linear probe vs learned-query attentive probe.
//!
//! When a model produces a sequence of token embeddings `H ∈ R^{T × D}`, a
//! **mean-pooled linear probe** averages all `T` tokens into one vector before
//! classifying — washing out a signal that lives in a single token. An
//! **attentive probe** learns a query vector `q ∈ R^D` that scores each token,
//! pools via `α = softmax(H q / √D)`, and classifies `z = Σ_t α_t H_t` with
//! hand-written exact gradients.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;
use crate::linear::{argmax, softmax, LogisticConfig, LogisticModel};

#[path = "probe_trainer.rs"]
mod trainer;

pub use trainer::{AttentiveProbeInput, AttentiveProbeState, AttentiveProbeTrainer};

/// Averages the rows of a `(seq_len, dim)` token matrix into a `dim`-vector.
pub fn mean_pool(tokens: &DenseMatrix) -> Result<Vec<f64>, LearnError> {
    let t = tokens.rows();
    let d = tokens.cols();
    if t == 0 || d == 0 {
        return Err(LearnError::EmptyData {
            context: "token sequence",
        });
    }
    let inv_t = 1.0 / t as f64;
    let mut out = vec![0.0; d];
    for r in 0..t {
        let row = tokens.row(r);
        for j in 0..d {
            out[j] += row[j];
        }
    }
    for v in &mut out {
        *v *= inv_t;
    }
    Ok(out)
}

/// A mean-pooled linear probe: averages each sequence's tokens, then applies
/// multinomial logistic regression.
#[derive(Debug, Clone, PartialEq)]
pub struct LinearProbe {
    /// Classifier fitted on the mean-pooled token embeddings.
    pub classifier: LogisticModel,
}

impl LinearProbe {
    /// Fits a mean-pooled linear probe on a slice of `(seq_len, dim)` sequences.
    pub fn fit(
        sequences: &[DenseMatrix],
        labels: &[usize],
        num_classes: usize,
        config: LogisticConfig,
    ) -> Result<Self, LearnError> {
        let dim = validate_sequences(sequences, labels, num_classes)?;
        let n = sequences.len();
        let mut pooled = Vec::with_capacity(n * dim);
        for seq in sequences {
            pooled.extend_from_slice(&mean_pool(seq)?);
        }
        let design = DenseMatrix::from_row_major(n, dim, pooled).ok_or(LearnError::EmptyData {
            context: "pooled sequence matrix",
        })?;
        let classifier = LogisticModel::fit(&design, labels, num_classes, config)?;
        Ok(Self { classifier })
    }

    /// Predicts class probabilities for one token sequence.
    pub fn predict_proba_one(&self, tokens: &DenseMatrix) -> Result<Vec<f64>, LearnError> {
        let pooled = mean_pool(tokens)?;
        self.classifier.predict_proba_one(&pooled)
    }

    /// Predicts the most probable class for one token sequence.
    pub fn predict_one(&self, tokens: &DenseMatrix) -> Result<usize, LearnError> {
        let probs = self.predict_proba_one(tokens)?;
        Ok(argmax(&probs))
    }

    /// Predicts classes for every sequence.
    pub fn predict(&self, sequences: &[DenseMatrix]) -> Result<Vec<usize>, LearnError> {
        let mut out = Vec::with_capacity(sequences.len());
        for seq in sequences {
            out.push(self.predict_one(seq)?);
        }
        Ok(out)
    }
}

/// Configuration for [`AttentiveProbe`] and [`AttentiveProbeTrainer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttentiveProbeConfig {
    /// Step size for gradient descent with momentum (`> 0`).
    pub learning_rate: f64,
    /// L2 penalty on query and classifier weights (`>= 0`).
    pub l2: f64,
    /// Number of gradient steps in [`AttentiveProbe::fit`].
    pub max_steps: usize,
    /// Deterministic seed for initial parameters.
    pub seed: u64,
}

impl Default for AttentiveProbeConfig {
    fn default() -> Self {
        Self {
            learning_rate: 0.4,
            l2: 1e-4,
            max_steps: 300,
            seed: 42,
        }
    }
}

/// Exact hand-written gradients for an [`AttentiveProbe`].
#[derive(Debug, Clone, PartialEq)]
pub struct AttentiveProbeGrads {
    /// Gradient with respect to the query vector `q`.
    pub d_query: Vec<f64>,
    /// Gradient with respect to the classifier weights `W`.
    pub d_weights: DenseMatrix,
    /// Gradient with respect to the classifier bias `b`.
    pub d_bias: Vec<f64>,
}

/// An attentive probe: a learned query `q ∈ R^D` pools tokens via scaled
/// dot-product softmax attention `α = softmax(H q / √D)`, followed by a linear
/// classifier `softmax(W z + b)` over the attended vector `z = Σ_t α_t H_t`.
#[derive(Debug, Clone, PartialEq)]
pub struct AttentiveProbe {
    /// Learned query vector of length `dim`.
    pub query: Vec<f64>,
    /// Classifier weight matrix of shape `(num_classes, dim)`.
    pub weights: DenseMatrix,
    /// Classifier bias of length `num_classes`.
    pub bias: Vec<f64>,
}

impl AttentiveProbe {
    /// Fits an attentive probe by deterministic gradient descent with momentum.
    pub fn fit(
        sequences: &[DenseMatrix],
        labels: &[usize],
        num_classes: usize,
        config: AttentiveProbeConfig,
    ) -> Result<Self, LearnError> {
        let mut trainer =
            AttentiveProbeTrainer::new(sequences.to_vec(), labels.to_vec(), num_classes, config)?;
        for _ in 0..config.max_steps {
            trainer.step(Seconds(1.0));
        }
        Ok(trainer.into_probe())
    }

    /// Computes softmax attention weights `α` over the tokens of one sequence.
    pub fn attention_weights(&self, tokens: &DenseMatrix) -> Result<Vec<f64>, LearnError> {
        let (alpha, _) = self.attend(tokens)?;
        Ok(alpha)
    }

    /// Predicts class probabilities for one token sequence.
    pub fn predict_proba_one(&self, tokens: &DenseMatrix) -> Result<Vec<f64>, LearnError> {
        let (_, z) = self.attend(tokens)?;
        let c = self.weights.rows();
        let d = self.weights.cols();
        let mut logits = Vec::with_capacity(c);
        for k in 0..c {
            let row = self.weights.row(k);
            let mut s = self.bias[k];
            for j in 0..d {
                s += row[j] * z[j];
            }
            logits.push(s);
        }
        Ok(softmax(&logits))
    }

    /// Predicts the most probable class for one token sequence.
    pub fn predict_one(&self, tokens: &DenseMatrix) -> Result<usize, LearnError> {
        let probs = self.predict_proba_one(tokens)?;
        Ok(argmax(&probs))
    }

    /// Predicts classes for every sequence.
    pub fn predict(&self, sequences: &[DenseMatrix]) -> Result<Vec<usize>, LearnError> {
        let mut out = Vec::with_capacity(sequences.len());
        for seq in sequences {
            out.push(self.predict_one(seq)?);
        }
        Ok(out)
    }

    /// Computes mean regularised cross-entropy loss and exact hand-written
    /// gradients with respect to `query`, `weights`, and `bias`.
    pub fn loss_and_grad(
        &self,
        sequences: &[DenseMatrix],
        labels: &[usize],
        l2: f64,
    ) -> Result<(f64, AttentiveProbeGrads), LearnError> {
        let c = self.weights.rows();
        let d = validate_sequences(sequences, labels, c)?;
        if d != self.query.len() || d != self.weights.cols() {
            return Err(LearnError::ShapeMismatch {
                expected: self.query.len(),
                got: d,
                context: "attentive probe token dimension",
            });
        }
        let inv_n = 1.0 / sequences.len() as f64;
        let inv_sqrt_d = 1.0 / float::sqrt(d as f64);

        let mut loss = 0.0;
        let mut d_query = vec![0.0; d];
        let mut d_weights = DenseMatrix::zeros(c, d);
        let mut d_bias = vec![0.0; c];
        let mut logits = vec![0.0; c];
        let mut d_z = vec![0.0; d];

        for (i, seq) in sequences.iter().enumerate() {
            let (alpha, z) = self.attend(seq)?;
            for (k, logit) in logits.iter_mut().enumerate().take(c) {
                let row = self.weights.row(k);
                let mut s = self.bias[k];
                for j in 0..d {
                    s += row[j] * z[j];
                }
                *logit = s;
            }
            let probs = softmax(&logits);
            let yi = labels[i];
            loss -= float::ln(probs[yi].max(1e-15)) * inv_n;

            d_z.fill(0.0);
            for k in 0..c {
                let err = (probs[k] - if k == yi { 1.0 } else { 0.0 }) * inv_n;
                d_bias[k] += err;
                let w_row = self.weights.row(k);
                for j in 0..d {
                    d_weights[(k, j)] += err * z[j];
                    d_z[j] += w_row[j] * err;
                }
            }

            let t = seq.rows();
            let mut d_alpha = Vec::with_capacity(t);
            let mut dot_alpha = 0.0;
            for (r, &a_r) in alpha.iter().enumerate().take(t) {
                let tok = seq.row(r);
                let mut g = 0.0;
                for j in 0..d {
                    g += tok[j] * d_z[j];
                }
                dot_alpha += a_r * g;
                d_alpha.push(g);
            }
            for (r, &a_r) in alpha.iter().enumerate().take(t) {
                let d_e = a_r * (d_alpha[r] - dot_alpha) * inv_sqrt_d;
                let tok = seq.row(r);
                for j in 0..d {
                    d_query[j] += d_e * tok[j];
                }
            }
        }

        if l2 > 0.0 {
            let mut reg = 0.0;
            for (dq, &q) in d_query.iter_mut().zip(self.query.iter()) {
                reg += 0.5 * l2 * q * q;
                *dq += l2 * q;
            }
            for k in 0..c {
                for j in 0..d {
                    let w = self.weights[(k, j)];
                    reg += 0.5 * l2 * w * w;
                    d_weights[(k, j)] += l2 * w;
                }
            }
            loss += reg;
        }

        Ok((
            loss,
            AttentiveProbeGrads {
                d_query,
                d_weights,
                d_bias,
            },
        ))
    }

    fn attend(&self, tokens: &DenseMatrix) -> Result<(Vec<f64>, Vec<f64>), LearnError> {
        let t = tokens.rows();
        let d = tokens.cols();
        if t == 0 || d == 0 {
            return Err(LearnError::EmptyData {
                context: "attentive probe token sequence",
            });
        }
        if d != self.query.len() {
            return Err(LearnError::ShapeMismatch {
                expected: self.query.len(),
                got: d,
                context: "attentive probe token dimension",
            });
        }
        let inv_sqrt_d = 1.0 / float::sqrt(d as f64);
        let mut scores = Vec::with_capacity(t);
        for r in 0..t {
            let tok = tokens.row(r);
            let mut s = 0.0;
            for (&tv, &qv) in tok.iter().zip(self.query.iter()) {
                s += tv * qv;
            }
            scores.push(s * inv_sqrt_d);
        }
        let alpha = softmax(&scores);
        let mut z = vec![0.0; d];
        for (r, &a) in alpha.iter().enumerate().take(t) {
            let tok = tokens.row(r);
            for j in 0..d {
                z[j] += a * tok[j];
            }
        }
        Ok((alpha, z))
    }
}

pub(super) fn validate_sequences(
    sequences: &[DenseMatrix],
    labels: &[usize],
    num_classes: usize,
) -> Result<usize, LearnError> {
    if sequences.is_empty() {
        return Err(LearnError::EmptyData {
            context: "probe sequences",
        });
    }
    if labels.len() != sequences.len() {
        return Err(LearnError::ShapeMismatch {
            expected: sequences.len(),
            got: labels.len(),
            context: "probe labels",
        });
    }
    if num_classes < 2 {
        return Err(LearnError::InvalidClassCount { found: num_classes });
    }
    let dim = sequences[0].cols();
    if dim == 0 {
        return Err(LearnError::EmptyData {
            context: "probe token features",
        });
    }
    for seq in sequences {
        if seq.rows() == 0 {
            return Err(LearnError::EmptyData {
                context: "probe sequence tokens",
            });
        }
        if seq.cols() != dim {
            return Err(LearnError::ShapeMismatch {
                expected: dim,
                got: seq.cols(),
                context: "probe token feature dimension",
            });
        }
    }
    for &lbl in labels {
        if lbl >= num_classes {
            return Err(LearnError::InvalidClassCount { found: lbl });
        }
    }
    Ok(dim)
}

#[cfg(test)]
#[path = "probe_tests.rs"]
mod tests;
