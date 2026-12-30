#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-learn
//!
//! Small, deterministic learning machines you can read line by line:
//!
//! - **Linear models** ([`linear`]): ordinary least squares, ridge regression,
//!   and multinomial logistic regression with hand-written gradients.
//! - **Probes** ([`probe`]): mean-pooled linear probes vs learned-query
//!   attentive probes over token sequences.
//! - **Clustering & quantisation** ([`cluster`]): deterministic k-means++ and
//!   multi-level residual vector quantisation (RVQ).
//! - **PCA** ([`pca`]): principal component analysis by power iteration with
//!   Hotelling deflation.
//! - **Masked reconstruction** ([`masked`]): hiding a fraction of channels or
//!   patches (e.g. 75%) and restoring them from visible correlations.
//! - **Two-layer MLP** ([`mlp`]): a small `tanh` neural network with
//!   hand-written gradients.
//! - **Evaluation & scaling** ([`evaluate`], [`scaling`]): deterministic
//!   splits, k-fold cross-validation, data-leakage checks, shuffled-label
//!   baselines, and log–log power-law fits `L = a · C^p`.
//!
//! Iterative trainers ([`LogisticTrainer`], [`AttentiveProbeTrainer`],
//! [`MlpTrainer`]) implement [`simbiguity_core::Simulation`] and
//! [`simbiguity_core::Snapshot`], stepping one deterministic gradient update
//! per [`Simulation::step`](simbiguity_core::Simulation::step).
//!
//! # Quickstart
//!
//! See `examples/learn_quickstart.rs` for the full OLS and stepped
//! `LogisticTrainer` example (`cargo run -p simbiguity-learn --example learn_quickstart`).
//!
//! ```
//! use simbiguity_learn::least_squares;
//! use simbiguity_math::mat::DenseMatrix;
//!
//! let xs = [-3.0, -1.0, 0.0, 2.0, 4.5, 7.0];
//! let ys: Vec<f64> = xs.iter().map(|&x| 2.0 * x + 1.0).collect();
//! let x = DenseMatrix::from_row_major(xs.len(), 1, xs.to_vec()).unwrap();
//! let model = least_squares(&x, &ys).unwrap();
//! assert!((model.weights[0] - 2.0).abs() < 1e-12);
//! assert!((model.bias - 1.0).abs() < 1e-12);
//! assert!((model.predict_one(&[3.0]).unwrap() - 7.0).abs() < 1e-12);
//! ```

#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod cluster;
pub mod error;
pub mod evaluate;
pub mod linear;
pub mod masked;
pub mod mlp;
pub mod pca;
pub mod probe;
pub mod scaling;

pub use cluster::{cluster_purity, KMeans, ResidualVectorQuantizer};
pub use error::LearnError;
pub use evaluate::{
    accuracy, check_no_leakage, cross_validate, k_fold_splits, mse, r_squared, shuffled_labels,
    slice_rows, slice_values, train_test_split, CvReport, Split,
};
pub use linear::{
    least_squares, ridge, ridge_no_intercept, LinearModel, LogisticConfig, LogisticInput,
    LogisticModel, LogisticState, LogisticTrainer,
};
pub use masked::{
    apply_mask, generate_mask, reconstruction_mse, reconstruction_r2, MaskedReconstructor,
};
pub use mlp::{Mlp, MlpConfig, MlpGrads, MlpInput, MlpState, MlpTrainer};
pub use pca::Pca;
pub use probe::{
    mean_pool, AttentiveProbe, AttentiveProbeConfig, AttentiveProbeGrads, AttentiveProbeInput,
    AttentiveProbeState, AttentiveProbeTrainer, LinearProbe,
};
pub use scaling::{fit_power_law, PowerLawFit};
