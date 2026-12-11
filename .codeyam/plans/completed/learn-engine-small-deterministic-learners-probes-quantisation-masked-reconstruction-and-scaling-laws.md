---
title: "Learn engine: small deterministic learners, probes, quantisation, masked reconstruction and scaling laws"
mode: ui
createdAt: "2026-12-10T13:23:41Z"
source: manual
---

## Summary

A new engine, `simbiguity-learn`, makes small, deterministic learning machines that a learner can read line by line: least squares and ridge regression (the linear probe), logistic regression, an attentive probe (a learned query that weighs tokens), k-means and residual vector quantisation (the tokeniser the Universal Brain Model uses for its targets), PCA, masked reconstruction (predicting hidden pieces from visible ones, the model's whole training objective, at a size you can watch), cross-validation, and power-law fitting for scaling laws. It answers "what is this model actually doing?" for Meta FAIR's Universal Brain Model with toy versions of each of its ideas, and each idea is checked by a test with a hand-computed answer. In the House of Ambiguity it drives "The reading machine", from "The brain and the heart" in `ambiguity-house/docs/puzzle-brainstorm.md`: from A.'s recordings of Mira looking at her own paintings, build a rule that says which painting from a new recording, and restore a water-damaged roll. Beyond the house it is a general base for any simbiguity lesson about fitting, overfitting and prediction.

## Key Decisions

- **Small and exact, not a deep-learning framework.** Closed forms where they exist (least squares, ridge, PCA by power iteration on a covariance matrix), fixed-iteration gradient descent elsewhere, all from `simbiguity-math`. No autodiff library: the few models with gradients (logistic regression, the attentive probe, a two-layer network) have hand-written, tested gradients.
- **Deterministic by construction:** k-means++ seeding, data splits and initial weights come from `simbiguity-core::Rng` with an explicit seed; the order of every sum is fixed, so runs are bit-identical across native and WASM.
- **The paper's ideas, each as a function a learner can call:**
  - linear probe against attentive probe (the paper found linear probes discard most of what foundation models know)
  - masked reconstruction with a chosen mask ratio (the paper hides 75%)
  - residual vector quantisation with several levels
  - power-law fit L = a·C^(−b) with R² (scaling laws)
  - held-out evaluation and leakage checks (the paper keeps benchmark data out of pretraining)
- **Implements `Simulation`** for iterative trainers (one optimiser step per `step`), so a demo can animate training; closed-form fits are pure functions.
- **Errors:** `LearnError` for empty data, mismatched shapes, singular systems (with a suggestion to add ridge) and invalid ratios.

## Implementation

### 1. The engine

**New file**: `crates/simbiguity-learn/src/lib.rs`
**New file**: `crates/simbiguity-learn/src/linear.rs` — least squares, ridge, logistic regression
**New file**: `crates/simbiguity-learn/src/probe.rs` — mean-pooled linear probe, attentive probe
**New file**: `crates/simbiguity-learn/src/cluster.rs` — k-means++, residual vector quantisation
**New file**: `crates/simbiguity-learn/src/pca.rs`
**New file**: `crates/simbiguity-learn/src/masked.rs` — masking, reconstruction, reconstruction error
**New file**: `crates/simbiguity-learn/src/mlp.rs` — a two-layer network with hand-written gradients
**New file**: `crates/simbiguity-learn/src/evaluate.rs` — splits, k-fold cross-validation, accuracy, R², shuffled-label baselines
**New file**: `crates/simbiguity-learn/src/scaling.rs` — power-law fit
**New file**: `crates/simbiguity-learn/src/error.rs`
**New file**: `crates/simbiguity-learn/capabilities.toml`

### 2. Wiring

**File**: `Cargo.toml`
**File**: `crates/simbiguity/Cargo.toml`
**File**: `xtask/src/architecture_tests.rs`
**File**: `ARCHITECTURE.md`
**File**: `.codeyam/editor.json`

Workspace member, `learn` umbrella feature, `Layer::Engine`, layer-table row, `testPartitions` entry.

### 3. Bridge and demo

**New file**: `crates/simbiguity-learn-wasm/src/lib.rs`
**New file**: `site/demos/learn/index.html` (with `demo.js`, `state.js` and tests)

Synthetic "recordings": eight channels whose pattern depends on which of four pictures was shown, plus noise. The visitor trains a linear probe and an attentive probe and compares held-out accuracy; adds more features than examples and watches training accuracy reach 100% while held-out accuracy falls to chance; hides 75% of a recording and sees it reconstructed from the channels' correlations; and fits a scaling curve to models of growing size.

### 4. Records

**File**: `CHANGELOG.md`
**File**: `xtask/src/capabilities.rs`

Model card. Assumptions: small dense data in memory; convex losses converge, non-convex ones (the MLP, the attentive probe) reach a seed-dependent local minimum; no GPU. References: Hastie, Tibshirani & Friedman, *The Elements of Statistical Learning* (free PDF, https://hastie.su.domains/ElemStatLearn/), He et al. 2022, masked autoencoders (https://arxiv.org/abs/2111.06377), Zeghidour et al. 2021, residual vector quantisation in SoundStream (https://arxiv.org/abs/2107.03312), the Universal Brain Model paper (https://github.com/facebookresearch/universal-brain/blob/main/paper/universal_brain_model.pdf).

## Reused existing code

- `DenseMatrix` from `crates/simbiguity-math/src/mat.rs` and `lu_solve` from `crates/simbiguity-math/src/linsolve.rs`
- `exp`, `ln`, `sqrt` from `crates/simbiguity-math/src/float.rs`
- `Simulation` and `Rng` from `crates/simbiguity-core/src/simulation.rs` and `crates/simbiguity-core/src/rng.rs`
- Nothing equivalent exists: no regression, clustering, PCA or classifier code in `crates/` (searched for regression, kmeans, k_means, pca, logistic, probe, quantiz).

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `least_squares_recovers_a_line` | 2 | ±1e-12 | required | slope of exact y = 2x + 1 (the intercept, 1, in the same test) |
| `ridge_shrinks_by_the_formula` | 0 | ±1e-12 | required | 1-D: w − Σxy/(Σx² + λ) |
| `power_law_fit` | −0.1 | ±1e-9 | required | exponent of exact L = 5·C^(−0.1); R² = 1 |
| `masked_channel_from_its_twin` | 0.81 | ±0.02 | target | R² predicting a masked channel from one with correlation 0.9 |
| `kmeans_finds_separated_clusters` | 1.0 | exact | required | purity on three well-separated seeded clusters |
| `rvq_levels_reduce_error` | 1 | exact | required | reconstruction error strictly falls with each level |
| `attentive_probe_finds_the_local_token` | ≥ 0.95 | — | target | held-out accuracy when the label lives in one token |
| `mean_pooled_linear_probe_misses_it` | ≤ 0.65 | — | target | same task |
| `too_many_features_fit_training_perfectly` | 1.0 | exact | target | 50 features, 20 examples, 2 balanced classes: training accuracy |
| `too_many_features_fail_held_out` | ≤ 0.65 | — | target | same model: held-out accuracy |
| `same_seed_same_model` | 1 | exact | required | bit-identical rerun |

## Scenarios to Demonstrate

- A clean decoding task where both probes succeed
- A task where only the attentive probe succeeds, and why
- Overfitting: perfect on the training set, chance on new data
- A recording with 75% hidden, then restored
- A scaling curve: five model sizes on a log-log line