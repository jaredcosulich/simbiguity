//! Multinomial (and binary) logistic regression with hand-written gradients
//! and an iterative [`Simulation`] / [`Snapshot`] trainer.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;

/// Configuration for multinomial (or binary) logistic regression.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogisticConfig {
    /// Gradient-descent step size (must be `> 0`).
    pub learning_rate: f64,
    /// L2 regularisation strength on weights (`>= 0`).
    pub l2: f64,
    /// Number of full-batch gradient steps for [`LogisticModel::fit`].
    pub max_steps: usize,
    /// Deterministic seed for initial weights (or `0` for zero init).
    pub seed: u64,
}

impl Default for LogisticConfig {
    fn default() -> Self {
        Self {
            learning_rate: 0.5,
            l2: 1e-3,
            max_steps: 250,
            seed: 42,
        }
    }
}

/// A fitted multinomial logistic regression classifier (`softmax(W x + b)`).
#[derive(Debug, Clone, PartialEq)]
pub struct LogisticModel {
    /// Class weight matrix of shape `(num_classes, num_features)`.
    pub weights: DenseMatrix,
    /// Class biases of length `num_classes`.
    pub bias: Vec<f64>,
}

impl LogisticModel {
    /// Fits a multinomial logistic regression model by deterministic gradient descent.
    pub fn fit(
        x: &DenseMatrix,
        labels: &[usize],
        num_classes: usize,
        config: LogisticConfig,
    ) -> Result<Self, LearnError> {
        let mut trainer = LogisticTrainer::new(x.clone(), labels.to_vec(), num_classes, config)?;
        for _ in 0..config.max_steps {
            trainer.step(Seconds(1.0));
        }
        Ok(trainer.into_model())
    }

    /// Number of classes.
    pub fn num_classes(&self) -> usize {
        self.weights.rows()
    }

    /// Number of input features.
    pub fn num_features(&self) -> usize {
        self.weights.cols()
    }

    /// Computes class probabilities for one feature vector.
    pub fn predict_proba_one(&self, x: &[f64]) -> Result<Vec<f64>, LearnError> {
        if x.len() != self.weights.cols() {
            return Err(LearnError::ShapeMismatch {
                expected: self.weights.cols(),
                got: x.len(),
                context: "logistic feature vector",
            });
        }
        let c = self.weights.rows();
        let mut logits = Vec::with_capacity(c);
        for k in 0..c {
            let row = self.weights.row(k);
            let mut s = self.bias[k];
            for j in 0..x.len() {
                s += row[j] * x[j];
            }
            logits.push(s);
        }
        Ok(softmax(&logits))
    }

    /// Predicts the most probable class for one feature vector (lowest index breaks ties).
    pub fn predict_one(&self, x: &[f64]) -> Result<usize, LearnError> {
        let probs = self.predict_proba_one(x)?;
        Ok(argmax(&probs))
    }

    /// Predicts classes for every row of `x`.
    pub fn predict(&self, x: &DenseMatrix) -> Result<Vec<usize>, LearnError> {
        if x.cols() != self.weights.cols() {
            return Err(LearnError::ShapeMismatch {
                expected: self.weights.cols(),
                got: x.cols(),
                context: "logistic feature matrix",
            });
        }
        let mut out = Vec::with_capacity(x.rows());
        for r in 0..x.rows() {
            out.push(self.predict_one(x.row(r))?);
        }
        Ok(out)
    }

    /// Computes the regularised mean cross-entropy loss and exact hand-written
    /// gradients `(loss, d_weights, d_bias)` over dataset `(x, labels)`.
    pub fn loss_and_grad(
        &self,
        x: &DenseMatrix,
        labels: &[usize],
        l2: f64,
    ) -> Result<(f64, DenseMatrix, Vec<f64>), LearnError> {
        let n = x.rows();
        let d = x.cols();
        let c = self.weights.rows();
        validate_classification_data(x, labels, c)?;
        if d != self.weights.cols() {
            return Err(LearnError::ShapeMismatch {
                expected: self.weights.cols(),
                got: d,
                context: "logistic gradient feature columns",
            });
        }
        let inv_n = 1.0 / n as f64;
        let mut loss = 0.0;
        let mut grad_w = DenseMatrix::zeros(c, d);
        let mut grad_b = vec![0.0; c];
        let mut logits = vec![0.0; c];

        for (i, &yi) in labels.iter().enumerate().take(n) {
            let xi = x.row(i);
            for (k, logit) in logits.iter_mut().enumerate().take(c) {
                let row = self.weights.row(k);
                let mut s = self.bias[k];
                for j in 0..d {
                    s += row[j] * xi[j];
                }
                *logit = s;
            }
            let probs = softmax(&logits);
            let p_true = probs[yi].max(1e-15);
            loss -= float::ln(p_true) * inv_n;

            for k in 0..c {
                let err = (probs[k] - if k == yi { 1.0 } else { 0.0 }) * inv_n;
                grad_b[k] += err;
                for j in 0..d {
                    grad_w[(k, j)] += err * xi[j];
                }
            }
        }

        if l2 > 0.0 {
            let mut reg = 0.0;
            for k in 0..c {
                for j in 0..d {
                    let w = self.weights[(k, j)];
                    reg += 0.5 * l2 * w * w;
                    grad_w[(k, j)] += l2 * w;
                }
            }
            loss += reg;
        }
        Ok((loss, grad_w, grad_b))
    }
}

/// Observable state of [`LogisticTrainer`] after each optimiser step.
#[derive(Debug, Clone, PartialEq)]
pub struct LogisticState {
    /// Completed gradient steps.
    pub step: usize,
    /// Mean regularised cross-entropy loss.
    pub loss: f64,
    /// Fraction of training examples classified correctly.
    pub train_accuracy: f64,
    /// Current fitted model weights and biases.
    pub model: LogisticModel,
}

/// Runtime input accepted by [`LogisticTrainer`] between steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LogisticInput {
    /// Change the learning rate for subsequent steps.
    SetLearningRate(f64),
    /// Change the L2 regularisation strength for subsequent steps.
    SetL2(f64),
    /// Re-initialise weights deterministically with a new seed and reset step count.
    Reset(u64),
}

/// Iterative logistic-regression trainer implementing [`Simulation`] and [`Snapshot`].
///
/// Each [`Simulation::step`] executes one deterministic full-batch gradient
/// descent update with momentum, so demos can animate training loss and decision
/// boundaries step by step.
#[derive(Debug, Clone, PartialEq)]
pub struct LogisticTrainer {
    x: DenseMatrix,
    labels: Vec<usize>,
    num_classes: usize,
    learning_rate: f64,
    l2: f64,
    vel_w: DenseMatrix,
    vel_b: Vec<f64>,
    state: LogisticState,
}

impl LogisticTrainer {
    /// Builds a new deterministic trainer on `(x, labels)`.
    pub fn new(
        x: DenseMatrix,
        labels: Vec<usize>,
        num_classes: usize,
        config: LogisticConfig,
    ) -> Result<Self, LearnError> {
        validate_classification_data(&x, &labels, num_classes)?;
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
        let model = init_logistic_model(num_classes, d, config.seed);
        let (loss, _, _) = model.loss_and_grad(&x, &labels, config.l2)?;
        let train_accuracy = compute_accuracy(&model, &x, &labels);
        Ok(Self {
            x,
            labels,
            num_classes,
            learning_rate: config.learning_rate,
            l2: config.l2,
            vel_w: DenseMatrix::zeros(num_classes, d),
            vel_b: vec![0.0; num_classes],
            state: LogisticState {
                step: 0,
                loss,
                train_accuracy,
                model,
            },
        })
    }

    /// Consumes the trainer and returns the fitted [`LogisticModel`].
    pub fn into_model(self) -> LogisticModel {
        self.state.model
    }
}

impl Simulation for LogisticTrainer {
    type State = LogisticState;
    type Input = LogisticInput;

    fn step(&mut self, _dt: Seconds) {
        let Ok((_loss, grad_w, grad_b)) =
            self.state
                .model
                .loss_and_grad(&self.x, &self.labels, self.l2)
        else {
            return;
        };
        let momentum = 0.8;
        let lr = self.learning_rate;
        let c = self.num_classes;
        let d = self.x.cols();

        for k in 0..c {
            self.vel_b[k] = momentum * self.vel_b[k] + grad_b[k];
            self.state.model.bias[k] -= lr * self.vel_b[k];
            for j in 0..d {
                let v = momentum * self.vel_w[(k, j)] + grad_w[(k, j)];
                self.vel_w[(k, j)] = v;
                self.state.model.weights[(k, j)] -= lr * v;
            }
        }
        self.state.step += 1;
        if let Ok((new_loss, _, _)) = self
            .state
            .model
            .loss_and_grad(&self.x, &self.labels, self.l2)
        {
            self.state.loss = new_loss;
        }
        self.state.train_accuracy = compute_accuracy(&self.state.model, &self.x, &self.labels);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            LogisticInput::SetLearningRate(lr) if lr.is_finite() && lr > 0.0 => {
                self.learning_rate = lr;
            }
            LogisticInput::SetL2(l2) if l2.is_finite() && l2 >= 0.0 => {
                self.l2 = l2;
            }
            LogisticInput::Reset(seed) => {
                let d = self.x.cols();
                self.state.model = init_logistic_model(self.num_classes, d, seed);
                self.vel_w = DenseMatrix::zeros(self.num_classes, d);
                self.vel_b = vec![0.0; self.num_classes];
                self.state.step = 0;
                if let Ok((loss, _, _)) =
                    self.state
                        .model
                        .loss_and_grad(&self.x, &self.labels, self.l2)
                {
                    self.state.loss = loss;
                }
                self.state.train_accuracy =
                    compute_accuracy(&self.state.model, &self.x, &self.labels);
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for LogisticTrainer {
    type Snapshot = LogisticTrainer;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

fn init_logistic_model(num_classes: usize, num_features: usize, seed: u64) -> LogisticModel {
    let mut rng = Rng::new(seed);
    let scale = 0.05 / float::sqrt(num_features as f64);
    let mut weights = DenseMatrix::zeros(num_classes, num_features);
    for k in 0..num_classes {
        for j in 0..num_features {
            weights[(k, j)] = rng.normal() * scale;
        }
    }
    LogisticModel {
        weights,
        bias: vec![0.0; num_classes],
    }
}

fn compute_accuracy(model: &LogisticModel, x: &DenseMatrix, labels: &[usize]) -> f64 {
    let n = x.rows();
    if n == 0 {
        return 0.0;
    }
    let mut correct = 0usize;
    for (i, &lbl) in labels.iter().enumerate().take(n) {
        if let Ok(pred) = model.predict_one(x.row(i)) {
            if pred == lbl {
                correct += 1;
            }
        }
    }
    correct as f64 / n as f64
}

pub(crate) fn validate_classification_data(
    x: &DenseMatrix,
    labels: &[usize],
    num_classes: usize,
) -> Result<(), LearnError> {
    if x.rows() == 0 || x.cols() == 0 {
        return Err(LearnError::EmptyData {
            context: "classification design matrix",
        });
    }
    if labels.len() != x.rows() {
        return Err(LearnError::ShapeMismatch {
            expected: x.rows(),
            got: labels.len(),
            context: "classification labels",
        });
    }
    if num_classes < 2 {
        return Err(LearnError::InvalidClassCount { found: num_classes });
    }
    for &lbl in labels {
        if lbl >= num_classes {
            return Err(LearnError::InvalidClassCount { found: lbl });
        }
    }
    Ok(())
}

/// Numerically stable softmax using deterministic `simbiguity_math::float::exp`.
pub(crate) fn softmax(logits: &[f64]) -> Vec<f64> {
    let mut max_v = f64::NEG_INFINITY;
    for &v in logits {
        if v > max_v {
            max_v = v;
        }
    }
    let mut out = Vec::with_capacity(logits.len());
    let mut sum = 0.0;
    for &v in logits {
        let e = float::exp(v - max_v);
        sum += e;
        out.push(e);
    }
    let inv = 1.0 / sum;
    for v in &mut out {
        *v *= inv;
    }
    out
}

/// Index of the maximum element (earliest index breaks ties).
pub(crate) fn argmax(values: &[f64]) -> usize {
    let mut best_i = 0;
    let mut best_v = f64::NEG_INFINITY;
    for (i, &v) in values.iter().enumerate() {
        if v > best_v {
            best_v = v;
            best_i = i;
        }
    }
    best_i
}
