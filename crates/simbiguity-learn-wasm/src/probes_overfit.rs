//! Deterministic probe comparison and overfitting sweep experiments.

use simbiguity_core::{Rng, Seconds, Simulation};
use simbiguity_learn::{
    accuracy, mean_pool, shuffled_labels, AttentiveProbeConfig, AttentiveProbeTrainer, LearnError,
    LinearProbe, LogisticConfig, LogisticModel, LogisticTrainer,
};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use crate::experiments::RunResult;

const PAINTING_PROTOTYPES: [[f64; 8]; 4] = [
    [1.4, -0.8, 0.9, 0.2, -1.1, 0.7, -0.4, 0.5],
    [-1.2, 1.3, -0.6, 0.9, 0.5, -0.8, 0.9, -0.3],
    [0.5, 0.9, -1.3, -1.0, 1.2, 0.4, -0.7, 0.8],
    [-0.6, -1.1, 0.8, 1.2, -0.4, -0.9, 1.1, -1.2],
];

const LOCAL_SIGNATURES: [[f64; 6]; 4] = [
    [2.4, -2.0, 1.8, -1.4, 1.2, -1.0],
    [-2.4, 2.0, 1.6, 1.4, -1.2, 1.0],
    [2.0, 2.2, -1.8, -1.4, -1.4, 1.2],
    [-2.0, -2.2, -1.6, 1.6, 1.4, -1.2],
];

fn build_probe_dataset(
    task_mode: i32,
    n_per_class: usize,
    seq_len: usize,
    noise: f64,
    seed: u64,
) -> (Vec<DenseMatrix>, Vec<usize>, Vec<usize>) {
    let mut rng = Rng::new(seed);
    let total = n_per_class * 4;
    let mut seqs = Vec::with_capacity(total);
    let mut labels = Vec::with_capacity(total);
    let mut event_positions = Vec::with_capacity(total);

    for i in 0..total {
        let cls = i % 4;
        let event_t = if task_mode == 0 {
            0
        } else {
            rng.range_u32(0, seq_len as u32) as usize
        };
        let mut data = Vec::with_capacity(seq_len * 8);
        for t in 0..seq_len {
            if task_mode == 0 {
                let proto = PAINTING_PROTOTYPES[cls];
                let env = 0.7 + 0.3 * float::sin(t as f64 * 0.55);
                for &p in &proto {
                    data.push(p * env + rng.normal() * noise);
                }
            } else if t == event_t {
                // Salience marker on channels 0..2, painting code on channels 2..8.
                data.push(3.8 + rng.normal() * (noise * 0.35));
                data.push(-3.4 + rng.normal() * (noise * 0.35));
                let sig = LOCAL_SIGNATURES[cls];
                for &s in &sig {
                    data.push(s + rng.normal() * (noise * 0.5));
                }
            } else {
                // Strong zero-mean distractor tokens drown out mean pooling.
                data.push(-0.2 + rng.normal() * (noise * 0.7 + 0.6));
                data.push(0.2 + rng.normal() * (noise * 0.7 + 0.6));
                for _ in 0..6 {
                    data.push(rng.normal() * (noise * 1.4 + 1.8));
                }
            }
        }
        let mat = DenseMatrix::from_row_major(seq_len, 8, data).unwrap();
        seqs.push(mat);
        labels.push(cls);
        event_positions.push(event_t);
    }
    (seqs, labels, event_positions)
}

/// Runs the mean-pooled linear probe vs attentive probe comparison.
///
/// Output layout:
/// - `steps` triples `[step_idx, linear_loss, attentive_loss]` (`steps = 80`)
/// - `seq_len` attention weights `alpha[0..seq_len]` for held-out example 0 (`seq_len = 12`)
/// - `seq_len * 8` recording values of held-out example 0
///
/// Metrics:
/// `[linear_train_acc, linear_test_acc, att_train_acc, att_test_acc, shuffled_acc,
///   steps, seq_len, sample_true_event_t, sample_peak_alpha_t, sample_peak_alpha]`
pub fn run_probe_compare(task_mode: i32, noise: f64, seed: u64) -> RunResult {
    let seq_len = 12usize;
    let noise_clamped = noise.clamp(0.05, 2.5);
    let (train_seqs, train_labels, _) =
        build_probe_dataset(task_mode, 28, seq_len, noise_clamped, seed);
    let (test_seqs, test_labels, test_events) = build_probe_dataset(
        task_mode,
        24,
        seq_len,
        noise_clamped,
        seed.wrapping_add(10_007),
    );

    let mut pooled_train = Vec::with_capacity(train_seqs.len() * 8);
    for seq in &train_seqs {
        pooled_train.extend_from_slice(&mean_pool(seq)?);
    }
    let x_train = DenseMatrix::from_row_major(train_seqs.len(), 8, pooled_train).ok_or(
        LearnError::EmptyData {
            context: "pooled train",
        },
    )?;
    let mut pooled_test = Vec::with_capacity(test_seqs.len() * 8);
    for seq in &test_seqs {
        pooled_test.extend_from_slice(&mean_pool(seq)?);
    }
    let x_test = DenseMatrix::from_row_major(test_seqs.len(), 8, pooled_test).ok_or(
        LearnError::EmptyData {
            context: "pooled test",
        },
    )?;

    let steps = 80usize;
    let mut lin_trainer = LogisticTrainer::new(
        x_train.clone(),
        train_labels.clone(),
        4,
        LogisticConfig {
            learning_rate: 0.25,
            l2: 1e-3,
            max_steps: steps,
            seed,
        },
    )?;
    let mut att_trainer = AttentiveProbeTrainer::new(
        train_seqs.clone(),
        train_labels.clone(),
        4,
        AttentiveProbeConfig {
            learning_rate: 0.35,
            l2: 1e-4,
            max_steps: steps,
            seed,
        },
    )?;

    let mut out = Vec::with_capacity(steps * 3 + seq_len + seq_len * 8);
    for s in 0..steps {
        lin_trainer.step(Seconds(1.0));
        att_trainer.step(Seconds(1.0));
        out.push((s + 1) as f64);
        out.push(lin_trainer.state().loss);
        out.push(att_trainer.state().loss);
    }

    let lin_train_acc = lin_trainer.state().train_accuracy;
    let lin_model = lin_trainer.into_model();
    let lin_test_acc = accuracy(&test_labels, &lin_model.predict(&x_test)?)?;

    let att_train_acc = att_trainer.state().train_accuracy;
    let att_probe = att_trainer.into_probe();
    let att_test_acc = accuracy(&test_labels, &att_probe.predict(&test_seqs)?)?;

    let shuf = shuffled_labels(&train_labels, seed.wrapping_add(99));
    let shuf_probe = LinearProbe::fit(
        &train_seqs,
        &shuf,
        4,
        LogisticConfig {
            learning_rate: 0.25,
            l2: 1e-3,
            max_steps: 60,
            seed,
        },
    )?;
    let shuffled_acc = accuracy(&test_labels, &shuf_probe.predict(&test_seqs)?)?;

    let sample = &test_seqs[0];
    let alpha = att_probe.attention_weights(sample)?;
    let mut peak_t = 0usize;
    let mut peak_a = -1.0;
    for (t, &a) in alpha.iter().enumerate() {
        out.push(a);
        if a > peak_a {
            peak_a = a;
            peak_t = t;
        }
    }
    for t in 0..seq_len {
        out.extend_from_slice(sample.row(t));
    }

    let metrics = [
        lin_train_acc,
        lin_test_acc,
        att_train_acc,
        att_test_acc,
        shuffled_acc,
        steps as f64,
        seq_len as f64,
        test_events[0] as f64,
        peak_t as f64,
        peak_a,
    ];
    Ok((out, metrics, steps as i32))
}

/// Runs the overfitting feature-count sweep on a binary classification problem.
///
/// Output layout:
/// - `n_points` triples `[feature_count, train_acc, test_acc]`
/// - `selected_features` class-1 minus class-0 weight magnitudes for the active setting
///
/// Metrics:
/// `[selected_features, n_train, selected_train_acc, selected_test_acc,
///   shuffled_test_acc, l2, n_points, 0, 0, 0]`
pub fn run_overfit_sweep(features: usize, n_train: usize, l2: f64, seed: u64) -> RunResult {
    let selected_d = features.clamp(2, 60);
    let n_tr = (n_train.clamp(8, 80) / 2) * 2;
    let n_te = 80usize;
    let max_d = selected_d.max(50);
    let reg = l2.clamp(0.0, 5.0);

    let mut rng = Rng::new(seed);
    let mut train_all = Vec::with_capacity(n_tr * max_d);
    let mut train_labels = Vec::with_capacity(n_tr);
    for i in 0..n_tr {
        let cls = i % 2;
        train_labels.push(cls);
        let sign = if cls == 1 { 1.0 } else { -1.0 };
        for j in 0..max_d {
            let sig = if j < 2 { 0.25 * sign } else { 0.0 };
            train_all.push(sig + rng.normal());
        }
    }

    let mut test_all = Vec::with_capacity(n_te * max_d);
    let mut test_labels = Vec::with_capacity(n_te);
    for i in 0..n_te {
        let cls = i % 2;
        test_labels.push(cls);
        let sign = if cls == 1 { 1.0 } else { -1.0 };
        for j in 0..max_d {
            let sig = if j < 2 { 0.25 * sign } else { 0.0 };
            test_all.push(sig + rng.normal());
        }
    }

    let sweep_counts = [2usize, 4, 8, 12, 16, 20, 28, 36, 44, 50];
    let mut out = Vec::new();

    let fit_for_d = |d: usize, reg_val: f64| -> Result<(f64, f64, LogisticModel), LearnError> {
        let mut tr_sub = Vec::with_capacity(n_tr * d);
        for i in 0..n_tr {
            tr_sub.extend_from_slice(&train_all[i * max_d..i * max_d + d]);
        }
        let mut te_sub = Vec::with_capacity(n_te * d);
        for i in 0..n_te {
            te_sub.extend_from_slice(&test_all[i * max_d..i * max_d + d]);
        }
        let x_tr = DenseMatrix::from_row_major(n_tr, d, tr_sub).unwrap();
        let x_te = DenseMatrix::from_row_major(n_te, d, te_sub).unwrap();
        let model = LogisticModel::fit(
            &x_tr,
            &train_labels,
            2,
            LogisticConfig {
                learning_rate: 0.4,
                l2: reg_val,
                max_steps: 220,
                seed,
            },
        )?;
        let tr_acc = accuracy(&train_labels, &model.predict(&x_tr)?)?;
        let te_acc = accuracy(&test_labels, &model.predict(&x_te)?)?;
        Ok((tr_acc, te_acc, model))
    };

    for &d in &sweep_counts {
        let (tr_acc, te_acc, _) = fit_for_d(d, reg)?;
        out.push(d as f64);
        out.push(tr_acc);
        out.push(te_acc);
    }

    let (sel_tr, sel_te, sel_model) = fit_for_d(selected_d, reg)?;
    for j in 0..selected_d {
        out.push(sel_model.weights[(1, j)] - sel_model.weights[(0, j)]);
    }

    let mut tr_sub = Vec::with_capacity(n_tr * selected_d);
    for i in 0..n_tr {
        tr_sub.extend_from_slice(&train_all[i * max_d..i * max_d + selected_d]);
    }
    let mut te_sub = Vec::with_capacity(n_te * selected_d);
    for i in 0..n_te {
        te_sub.extend_from_slice(&test_all[i * max_d..i * max_d + selected_d]);
    }
    let x_tr = DenseMatrix::from_row_major(n_tr, selected_d, tr_sub).unwrap();
    let x_te = DenseMatrix::from_row_major(n_te, selected_d, te_sub).unwrap();
    let shuf = shuffled_labels(&train_labels, seed.wrapping_add(31));
    let shuf_model = LogisticModel::fit(
        &x_tr,
        &shuf,
        2,
        LogisticConfig {
            learning_rate: 0.4,
            l2: reg,
            max_steps: 120,
            seed,
        },
    )?;
    let shuf_te = accuracy(&test_labels, &shuf_model.predict(&x_te)?)?;

    let metrics = [
        selected_d as f64,
        n_tr as f64,
        sel_tr,
        sel_te,
        shuf_te,
        reg,
        sweep_counts.len() as f64,
        0.0,
        0.0,
        0.0,
    ];
    Ok((out, metrics, sweep_counts.len() as i32))
}
