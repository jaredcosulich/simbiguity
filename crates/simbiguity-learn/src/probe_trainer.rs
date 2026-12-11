//! Iterative attentive-probe trainer implementing [`Simulation`] and [`Snapshot`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use super::{validate_sequences, AttentiveProbe, AttentiveProbeConfig};
use crate::error::LearnError;

/// Observable state of [`AttentiveProbeTrainer`].
#[derive(Debug, Clone, PartialEq)]
pub struct AttentiveProbeState {
    /// Completed gradient steps.
    pub step: usize,
    /// Mean regularised cross-entropy loss.
    pub loss: f64,
    /// Fraction of training sequences classified correctly.
    pub train_accuracy: f64,
    /// Current probe parameters.
    pub probe: AttentiveProbe,
}

/// Runtime input accepted by [`AttentiveProbeTrainer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AttentiveProbeInput {
    /// Update the learning rate for subsequent steps.
    SetLearningRate(f64),
    /// Update the L2 regularisation strength.
    SetL2(f64),
    /// Reset weights from a new deterministic seed.
    Reset(u64),
}

/// Iterative attentive-probe trainer implementing [`Simulation`] and [`Snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct AttentiveProbeTrainer {
    sequences: Vec<DenseMatrix>,
    labels: Vec<usize>,
    num_classes: usize,
    dim: usize,
    learning_rate: f64,
    l2: f64,
    vel_q: Vec<f64>,
    vel_w: DenseMatrix,
    vel_b: Vec<f64>,
    state: AttentiveProbeState,
}

impl AttentiveProbeTrainer {
    /// Creates a new deterministic attentive-probe trainer.
    pub fn new(
        sequences: Vec<DenseMatrix>,
        labels: Vec<usize>,
        num_classes: usize,
        config: AttentiveProbeConfig,
    ) -> Result<Self, LearnError> {
        let dim = validate_sequences(&sequences, &labels, num_classes)?;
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
        let probe = init_attentive_probe(num_classes, dim, config.seed);
        let (loss, _) = probe.loss_and_grad(&sequences, &labels, config.l2)?;
        let train_accuracy = probe_accuracy(&probe, &sequences, &labels);
        Ok(Self {
            sequences,
            labels,
            num_classes,
            dim,
            learning_rate: config.learning_rate,
            l2: config.l2,
            vel_q: vec![0.0; dim],
            vel_w: DenseMatrix::zeros(num_classes, dim),
            vel_b: vec![0.0; num_classes],
            state: AttentiveProbeState {
                step: 0,
                loss,
                train_accuracy,
                probe,
            },
        })
    }

    /// Consumes the trainer and returns the fitted [`AttentiveProbe`].
    pub fn into_probe(self) -> AttentiveProbe {
        self.state.probe
    }
}

impl Simulation for AttentiveProbeTrainer {
    type State = AttentiveProbeState;
    type Input = AttentiveProbeInput;

    fn step(&mut self, _dt: Seconds) {
        let Ok((_, grads)) = self
            .state
            .probe
            .loss_and_grad(&self.sequences, &self.labels, self.l2)
        else {
            return;
        };
        let momentum = 0.85;
        let lr = self.learning_rate;
        let c = self.num_classes;
        let d = self.dim;

        for j in 0..d {
            self.vel_q[j] = momentum * self.vel_q[j] + grads.d_query[j];
            self.state.probe.query[j] -= lr * self.vel_q[j];
        }
        for k in 0..c {
            self.vel_b[k] = momentum * self.vel_b[k] + grads.d_bias[k];
            self.state.probe.bias[k] -= lr * self.vel_b[k];
            for j in 0..d {
                let v = momentum * self.vel_w[(k, j)] + grads.d_weights[(k, j)];
                self.vel_w[(k, j)] = v;
                self.state.probe.weights[(k, j)] -= lr * v;
            }
        }
        self.state.step += 1;
        if let Ok((new_loss, _)) =
            self.state
                .probe
                .loss_and_grad(&self.sequences, &self.labels, self.l2)
        {
            self.state.loss = new_loss;
        }
        self.state.train_accuracy =
            probe_accuracy(&self.state.probe, &self.sequences, &self.labels);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            AttentiveProbeInput::SetLearningRate(lr) if lr.is_finite() && lr > 0.0 => {
                self.learning_rate = lr;
            }
            AttentiveProbeInput::SetL2(l2) if l2.is_finite() && l2 >= 0.0 => {
                self.l2 = l2;
            }
            AttentiveProbeInput::Reset(seed) => {
                self.state.probe = init_attentive_probe(self.num_classes, self.dim, seed);
                self.vel_q = vec![0.0; self.dim];
                self.vel_w = DenseMatrix::zeros(self.num_classes, self.dim);
                self.vel_b = vec![0.0; self.num_classes];
                self.state.step = 0;
                if let Ok((loss, _)) =
                    self.state
                        .probe
                        .loss_and_grad(&self.sequences, &self.labels, self.l2)
                {
                    self.state.loss = loss;
                }
                self.state.train_accuracy =
                    probe_accuracy(&self.state.probe, &self.sequences, &self.labels);
            }
            _ => {}
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for AttentiveProbeTrainer {
    type Snapshot = AttentiveProbeTrainer;

    fn snapshot(&self) -> Self::Snapshot {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.clone();
    }
}

fn init_attentive_probe(num_classes: usize, dim: usize, seed: u64) -> AttentiveProbe {
    let mut rng = Rng::new(seed);
    let scale = 0.2 / float::sqrt(dim as f64);
    let mut query = Vec::with_capacity(dim);
    for _ in 0..dim {
        query.push(rng.normal() * scale);
    }
    let mut weights = DenseMatrix::zeros(num_classes, dim);
    for k in 0..num_classes {
        for j in 0..dim {
            weights[(k, j)] = rng.normal() * scale;
        }
    }
    AttentiveProbe {
        query,
        weights,
        bias: vec![0.0; num_classes],
    }
}

fn probe_accuracy(probe: &AttentiveProbe, sequences: &[DenseMatrix], labels: &[usize]) -> f64 {
    if sequences.is_empty() {
        return 0.0;
    }
    let mut correct = 0usize;
    for (i, seq) in sequences.iter().enumerate() {
        if let Ok(pred) = probe.predict_one(seq) {
            if pred == labels[i] {
                correct += 1;
            }
        }
    }
    correct as f64 / sequences.len() as f64
}
