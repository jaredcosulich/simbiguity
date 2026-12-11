//! A small two-layer neural network (MLP) with `tanh` hidden activation,
//! softmax outputs, and hand-written analytic gradients.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;
use crate::linear::{argmax, softmax, validate_classification_data};

/// Configuration for [`Mlp`] and [`MlpTrainer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MlpConfig {
    /// Number of hidden units (`>= 1`).
    pub hidden_dim: usize,
    /// Gradient-descent step size (`> 0`).
    pub learning_rate: f64,
    /// L2 weight decay (`>= 0`).
    pub l2: f64,
    /// Number of full-batch gradient steps in [`Mlp::fit`].
    pub max_steps: usize,
    /// Deterministic seed for Xavier weight initialisation.
    pub seed: u64,
}

impl Default for MlpConfig {
    fn default() -> Self {
        Self {
            hidden_dim: 16,
            learning_rate: 0.3,
            l2: 1e-4,
            max_steps: 300,
            seed: 42,
        }
    }
}

/// Hand-written gradients for every parameter of [`Mlp`].
#[derive(Debug, Clone, PartialEq)]
pub struct MlpGrads {
    /// Gradient for first-layer weights `W1`.
    pub d_w1: DenseMatrix,
    /// Gradient for first-layer bias `b1`.
    pub d_b1: Vec<f64>,
    /// Gradient for second-layer weights `W2`.
    pub d_w2: DenseMatrix,
    /// Gradient for second-layer bias `b2`.
    pub d_b2: Vec<f64>,
}

/// A two-layer classifier `softmax(W2 · tanh(W1 · x + b1) + b2)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Mlp {
    /// First-layer weights of shape `(hidden_dim, input_dim)`.
    pub w1: DenseMatrix,
    /// First-layer bias of length `hidden_dim`.
    pub b1: Vec<f64>,
    /// Second-layer weights of shape `(num_classes, hidden_dim)`.
    pub w2: DenseMatrix,
    /// Second-layer bias of length `num_classes`.
    pub b2: Vec<f64>,
}

impl Mlp {
    /// Fits a two-layer network by deterministic full-batch gradient descent.
    pub fn fit(
        x: &DenseMatrix,
        labels: &[usize],
        num_classes: usize,
        config: MlpConfig,
    ) -> Result<Self, LearnError> {
        let mut trainer = MlpTrainer::new(x.clone(), labels.to_vec(), num_classes, config)?;
        for _ in 0..config.max_steps {
            trainer.step(Seconds(1.0));
        }
        Ok(trainer.into_model())
    }

    /// Total number of scalar trainable parameters (`W1 + b1 + W2 + b2`).
    pub fn parameter_count(&self) -> usize {
        self.w1.rows() * self.w1.cols()
            + self.b1.len()
            + self.w2.rows() * self.w2.cols()
            + self.b2.len()
    }

    /// Predicts class probabilities for one input feature vector.
    pub fn predict_proba_one(&self, x: &[f64]) -> Result<Vec<f64>, LearnError> {
        let (_, probs) = self.forward_one(x)?;
        Ok(probs)
    }

    /// Predicts the most probable class for one input vector.
    pub fn predict_one(&self, x: &[f64]) -> Result<usize, LearnError> {
        let probs = self.predict_proba_one(x)?;
        Ok(argmax(&probs))
    }

    /// Predicts classes for every row of `x`.
    pub fn predict(&self, x: &DenseMatrix) -> Result<Vec<usize>, LearnError> {
        if x.cols() != self.w1.cols() {
            return Err(LearnError::ShapeMismatch {
                expected: self.w1.cols(),
                got: x.cols(),
                context: "MLP input columns",
            });
        }
        let mut out = Vec::with_capacity(x.rows());
        for i in 0..x.rows() {
            out.push(self.predict_one(x.row(i))?);
        }
        Ok(out)
    }

    /// Computes mean regularised cross-entropy loss and exact hand-written
    /// gradients over `(x, labels)`.
    pub fn loss_and_grad(
        &self,
        x: &DenseMatrix,
        labels: &[usize],
        l2: f64,
    ) -> Result<(f64, MlpGrads), LearnError> {
        let c = self.w2.rows();
        let h = self.w1.rows();
        let d = self.w1.cols();
        validate_classification_data(x, labels, c)?;
        if x.cols() != d {
            return Err(LearnError::ShapeMismatch {
                expected: d,
                got: x.cols(),
                context: "MLP gradient input columns",
            });
        }
        let inv_n = 1.0 / x.rows() as f64;
        let mut loss = 0.0;
        let mut d_w1 = DenseMatrix::zeros(h, d);
        let mut d_b1 = vec![0.0; h];
        let mut d_w2 = DenseMatrix::zeros(c, h);
        let mut d_b2 = vec![0.0; c];
        let mut d_h = vec![0.0; h];

        for (i, &yi) in labels.iter().enumerate().take(x.rows()) {
            let xi = x.row(i);
            let (hidden, probs) = self.forward_one(xi)?;
            loss -= float::ln(probs[yi].max(1e-15)) * inv_n;

            d_h.fill(0.0);
            for k in 0..c {
                let err = (probs[k] - if k == yi { 1.0 } else { 0.0 }) * inv_n;
                d_b2[k] += err;
                let w2_row = self.w2.row(k);
                for u in 0..h {
                    d_w2[(k, u)] += err * hidden[u];
                    d_h[u] += w2_row[u] * err;
                }
            }
            for u in 0..h {
                let dt = d_h[u] * (1.0 - hidden[u] * hidden[u]);
                d_b1[u] += dt;
                for j in 0..d {
                    d_w1[(u, j)] += dt * xi[j];
                }
            }
        }

        if l2 > 0.0 {
            let mut reg = 0.0;
            for u in 0..h {
                for j in 0..d {
                    let w = self.w1[(u, j)];
                    reg += 0.5 * l2 * w * w;
                    d_w1[(u, j)] += l2 * w;
                }
            }
            for k in 0..c {
                for u in 0..h {
                    let w = self.w2[(k, u)];
                    reg += 0.5 * l2 * w * w;
                    d_w2[(k, u)] += l2 * w;
                }
            }
            loss += reg;
        }

        Ok((
            loss,
            MlpGrads {
                d_w1,
                d_b1,
                d_w2,
                d_b2,
            },
        ))
    }

    fn forward_one(&self, x: &[f64]) -> Result<(Vec<f64>, Vec<f64>), LearnError> {
        let d = self.w1.cols();
        if x.len() != d {
            return Err(LearnError::ShapeMismatch {
                expected: d,
                got: x.len(),
                context: "MLP feature vector",
            });
        }
        let h = self.w1.rows();
        let c = self.w2.rows();
        let mut hidden = Vec::with_capacity(h);
        for u in 0..h {
            let row = self.w1.row(u);
            let mut s = self.b1[u];
            for j in 0..d {
                s += row[j] * x[j];
            }
            hidden.push(float::tanh(s));
        }
        let mut logits = Vec::with_capacity(c);
        for k in 0..c {
            let row = self.w2.row(k);
            let mut s = self.b2[k];
            for u in 0..h {
                s += row[u] * hidden[u];
            }
            logits.push(s);
        }
        Ok((hidden, softmax(&logits)))
    }
}

/// Observable state of [`MlpTrainer`].
#[derive(Debug, Clone, PartialEq)]
pub struct MlpState {
    /// Completed optimiser steps.
    pub step: usize,
    /// Mean regularised cross-entropy loss.
    pub loss: f64,
    /// Training accuracy in `[0, 1]`.
    pub train_accuracy: f64,
    /// Current network weights.
    pub model: Mlp,
}

/// Runtime input accepted by [`MlpTrainer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MlpInput {
    /// Update the learning rate.
    SetLearningRate(f64),
    /// Update the L2 weight decay.
    SetL2(f64),
    /// Reset weights with a new deterministic seed.
    Reset(u64),
}

/// Iterative two-layer MLP trainer implementing [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct MlpTrainer {
    x: DenseMatrix,
    labels: Vec<usize>,
    num_classes: usize,
    hidden_dim: usize,
    learning_rate: f64,
    l2: f64,
    vel_w1: DenseMatrix,
    vel_b1: Vec<f64>,
    vel_w2: DenseMatrix,
    vel_b2: Vec<f64>,
    state: MlpState,
}

impl MlpTrainer {
    /// Builds a new deterministic MLP trainer on `(x, labels)`.
    pub fn new(
        x: DenseMatrix,
        labels: Vec<usize>,
        num_classes: usize,
        config: MlpConfig,
    ) -> Result<Self, LearnError> {
        validate_classification_data(&x, &labels, num_classes)?;
        if config.hidden_dim == 0 {
            return Err(LearnError::InvalidParameter {
                name: "hidden_dim",
                detail: "must be >= 1",
            });
        }
        if !config.learning_rate.is_finite() || config.learning_rate <= 0.0 {
            return Err(LearnError::InvalidParameter {
                name: "learning_rate",
                detail: "must be finite and > 0",
            });
        }
        if !config.l2.is_finite() || config.l2 < 0.0 {
            return Err(LearnError::InvalidParameter {
                name: "l2",
                detail: "must be finite and >= 0",
            });
        }
        let d = x.cols();
        let h = config.hidden_dim;
        let model = init_mlp(d, h, num_classes, config.seed);
        let (loss, _) = model.loss_and_grad(&x, &labels, config.l2)?;
        let train_accuracy = mlp_accuracy(&model, &x, &labels);
        Ok(Self {
            x,
            labels,
            num_classes,
            hidden_dim: h,
            learning_rate: config.learning_rate,
            l2: config.l2,
            vel_w1: DenseMatrix::zeros(h, d),
            vel_b1: vec![0.0; h],
            vel_w2: DenseMatrix::zeros(num_classes, h),
            vel_b2: vec![0.0; num_classes],
            state: MlpState {
                step: 0,
                loss,
                train_accuracy,
                model,
            },
        })
    }

    /// Consumes the trainer and returns the fitted [`Mlp`].
    pub fn into_model(self) -> Mlp {
        self.state.model
    }
}

impl Simulation for MlpTrainer {
    type State = MlpState;
    type Input = MlpInput;

    fn step(&mut self, _dt: Seconds) {
        let Ok((_, grads)) = self
            .state
            .model
            .loss_and_grad(&self.x, &self.labels, self.l2)
        else {
            return;
        };
        let momentum = 0.85;
        let lr = self.learning_rate;
        let h = self.hidden_dim;
        let d = self.x.cols();
        let c = self.num_classes;

        for u in 0..h {
            self.vel_b1[u] = momentum * self.vel_b1[u] + grads.d_b1[u];
            self.state.model.b1[u] -= lr * self.vel_b1[u];
            for j in 0..d {
                let v = momentum * self.vel_w1[(u, j)] + grads.d_w1[(u, j)];
                self.vel_w1[(u, j)] = v;
                self.state.model.w1[(u, j)] -= lr * v;
            }
        }
        for k in 0..c {
            self.vel_b2[k] = momentum * self.vel_b2[k] + grads.d_b2[k];
            self.state.model.b2[k] -= lr * self.vel_b2[k];
            for u in 0..h {
                let v = momentum * self.vel_w2[(k, u)] + grads.d_w2[(k, u)];
                self.vel_w2[(k, u)] = v;
                self.state.model.w2[(k, u)] -= lr * v;
            }
        }
        self.state.step += 1;
        if let Ok((new_loss, _)) = self
            .state
            .model
            .loss_and_grad(&self.x, &self.labels, self.l2)
        {
            self.state.loss = new_loss;
        }
        self.state.train_accuracy = mlp_accuracy(&self.state.model, &self.x, &self.labels);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            MlpInput::SetLearningRate(lr) if lr.is_finite() && lr > 0.0 => {
                self.learning_rate = lr;
            }
            MlpInput::SetL2(l2) if l2.is_finite() && l2 >= 0.0 => {
                self.l2 = l2;
            }
            MlpInput::Reset(seed) => {
                let d = self.x.cols();
                let h = self.hidden_dim;
                self.state.model = init_mlp(d, h, self.num_classes, seed);
                self.vel_w1 = DenseMatrix::zeros(h, d);
                self.vel_b1 = vec![0.0; h];
                self.vel_w2 = DenseMatrix::zeros(self.num_classes, h);
                self.vel_b2 = vec![0.0; self.num_classes];
                self.state.step = 0;
                if let Ok((loss, _)) =
                    self.state
                        .model
                        .loss_and_grad(&self.x, &self.labels, self.l2)
                {
                    self.state.loss = loss;
                }
                self.state.train_accuracy = mlp_accuracy(&self.state.model, &self.x, &self.labels);
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for MlpTrainer {
    type Snapshot = MlpTrainer;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

fn init_mlp(input_dim: usize, hidden_dim: usize, num_classes: usize, seed: u64) -> Mlp {
    let mut rng = Rng::new(seed);
    let s1 = float::sqrt(2.0 / (input_dim + hidden_dim) as f64);
    let mut w1 = DenseMatrix::zeros(hidden_dim, input_dim);
    for u in 0..hidden_dim {
        for j in 0..input_dim {
            w1[(u, j)] = rng.normal() * s1;
        }
    }
    let s2 = float::sqrt(2.0 / (hidden_dim + num_classes) as f64);
    let mut w2 = DenseMatrix::zeros(num_classes, hidden_dim);
    for k in 0..num_classes {
        for u in 0..hidden_dim {
            w2[(k, u)] = rng.normal() * s2;
        }
    }
    Mlp {
        w1,
        b1: vec![0.0; hidden_dim],
        w2,
        b2: vec![0.0; num_classes],
    }
}

fn mlp_accuracy(model: &Mlp, x: &DenseMatrix, labels: &[usize]) -> f64 {
    if x.rows() == 0 {
        return 0.0;
    }
    let mut correct = 0usize;
    for (i, &lbl) in labels.iter().enumerate().take(x.rows()) {
        if let Ok(pred) = model.predict_one(x.row(i)) {
            if pred == lbl {
                correct += 1;
            }
        }
    }
    correct as f64 / x.rows() as f64
}

#[cfg(test)]
#[path = "mlp_tests.rs"]
mod tests;
