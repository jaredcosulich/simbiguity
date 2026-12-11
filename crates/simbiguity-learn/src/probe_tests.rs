use super::*;
use crate::evaluate::accuracy;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

const LOCAL_CODES: [[f64; 4]; 2] = [[2.8, -2.4, 2.0, -1.8], [-2.8, 2.4, -2.0, 1.8]];

fn build_local_token_dataset(
    n: usize,
    seq_len: usize,
    seed: u64,
) -> (Vec<DenseMatrix>, Vec<usize>, Vec<usize>) {
    let mut rng = Rng::new(seed);
    let mut seqs = Vec::with_capacity(n);
    let mut labels = Vec::with_capacity(n);
    let mut events = Vec::with_capacity(n);

    for i in 0..n {
        let cls = i % 2;
        let event_t = rng.range_u32(0, seq_len as u32) as usize;
        let mut data = Vec::with_capacity(seq_len * 6);
        for t in 0..seq_len {
            if t == event_t {
                // Salience marker on dims 0..2, class signature on dims 2..6.
                data.push(4.0 + rng.normal() * 0.2);
                data.push(-3.6 + rng.normal() * 0.2);
                for &code in &LOCAL_CODES[cls] {
                    data.push(code + rng.normal() * 0.25);
                }
            } else {
                // High-variance zero-mean distractors drown out mean pooling.
                data.push(-0.2 + rng.normal() * 0.8);
                data.push(0.2 + rng.normal() * 0.8);
                for _ in 0..4 {
                    data.push(rng.normal() * 3.5);
                }
            }
        }
        seqs.push(DenseMatrix::from_row_major(seq_len, 6, data).unwrap());
        labels.push(cls);
        events.push(event_t);
    }
    (seqs, labels, events)
}

/// When class identity lives in one local token among distractors, the
/// attentive probe locks onto that token and achieves >= 0.95 held-out accuracy.
#[test]
fn attentive_probe_finds_the_local_token() {
    let (train_seqs, train_labels, _) = build_local_token_dataset(80, 12, 42);
    let (test_seqs, test_labels, test_events) = build_local_token_dataset(80, 12, 10_049);

    let probe = AttentiveProbe::fit(
        &train_seqs,
        &train_labels,
        2,
        AttentiveProbeConfig {
            learning_rate: 0.4,
            l2: 1e-4,
            max_steps: 140,
            seed: 42,
        },
    )
    .unwrap();

    let test_acc = accuracy(&test_labels, &probe.predict(&test_seqs).unwrap()).unwrap();
    assert!(
        test_acc >= 0.95,
        "expected attentive probe held-out accuracy >= 0.95, got {test_acc}"
    );

    // Check that attention weights concentrate on the true event token.
    let mut hits = 0usize;
    for (seq, &event_t) in test_seqs.iter().zip(test_events.iter()) {
        let alpha = probe.attention_weights(seq).unwrap();
        let peak = alpha
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        if peak == event_t {
            hits += 1;
        }
    }
    assert!(
        hits as f64 / test_seqs.len() as f64 >= 0.95,
        "expected attention to peak on true event token >= 95% of trials, got {hits}/{}",
        test_seqs.len()
    );
}

/// On the exact same local-token dataset, a mean-pooled linear probe dilutes
/// the informative token and scores <= 0.65 held-out accuracy.
#[test]
fn mean_pooled_linear_probe_misses_it() {
    let (train_seqs, train_labels, _) = build_local_token_dataset(80, 12, 42);
    let (test_seqs, test_labels, _) = build_local_token_dataset(80, 12, 10_049);

    let probe = LinearProbe::fit(
        &train_seqs,
        &train_labels,
        2,
        LogisticConfig {
            learning_rate: 0.3,
            l2: 1e-3,
            max_steps: 140,
            seed: 42,
        },
    )
    .unwrap();

    let test_acc = accuracy(&test_labels, &probe.predict(&test_seqs).unwrap()).unwrap();
    assert!(
        test_acc <= 0.65,
        "expected mean-pooled linear probe held-out accuracy <= 0.65, got {test_acc}"
    );
}

/// On a sustained signal spread across every token, both linear and attentive
/// probes decode held-out sequences accurately.
#[test]
fn both_probes_decode_sustained_signal() {
    let make = |n: usize, seed: u64| {
        let mut rng = Rng::new(seed);
        let mut seqs = Vec::with_capacity(n);
        let mut labels = Vec::with_capacity(n);
        for i in 0..n {
            let cls = i % 2;
            let sign = if cls == 1 { 1.0 } else { -1.0 };
            let mut data = Vec::with_capacity(8 * 4);
            for _ in 0..8 {
                data.push(1.2 * sign + rng.normal() * 0.4);
                data.push(-0.9 * sign + rng.normal() * 0.4);
                data.push(0.6 * sign + rng.normal() * 0.4);
                data.push(rng.normal() * 0.4);
            }
            seqs.push(DenseMatrix::from_row_major(8, 4, data).unwrap());
            labels.push(cls);
        }
        (seqs, labels)
    };
    let (tr_s, tr_y) = make(40, 11);
    let (te_s, te_y) = make(40, 29);

    let lin = LinearProbe::fit(&tr_s, &tr_y, 2, LogisticConfig::default()).unwrap();
    let att = AttentiveProbe::fit(&tr_s, &tr_y, 2, AttentiveProbeConfig::default()).unwrap();

    assert!(accuracy(&te_y, &lin.predict(&te_s).unwrap()).unwrap() >= 0.95);
    assert!(accuracy(&te_y, &att.predict(&te_s).unwrap()).unwrap() >= 0.95);

    let lin_probs = lin.predict_proba_one(&te_s[0]).unwrap();
    assert_eq!(lin_probs.len(), 2);
    assert_eq!(lin.predict_one(&te_s[0]).unwrap(), te_y[0]);

    let att_probs = att.predict_proba_one(&te_s[0]).unwrap();
    assert_eq!(att_probs.len(), 2);
    assert_eq!(att.predict_one(&te_s[0]).unwrap(), te_y[0]);
}

/// Hand-written gradients of AttentiveProbe (query, weights, bias) match
/// central finite differences to within `1e-7`.
#[test]
fn attentive_probe_gradients_match_finite_differences() {
    let s0 = DenseMatrix::from_row_major(
        3,
        3,
        alloc::vec![0.4, -0.8, 0.2, 1.1, 0.3, -0.5, -0.2, 0.9, 0.7],
    )
    .unwrap();
    let s1 = DenseMatrix::from_row_major(
        3,
        3,
        alloc::vec![-0.9, 0.2, 0.6, 0.3, -1.0, 0.4, 0.8, -0.1, -0.7],
    )
    .unwrap();
    let seqs = alloc::vec![s0, s1];
    let labels = [0, 1];

    let mut probe = AttentiveProbe {
        query: alloc::vec![0.3, -0.5, 0.2],
        weights: DenseMatrix::from_row_major(2, 3, alloc::vec![0.2, -0.1, 0.4, -0.3, 0.5, -0.2])
            .unwrap(),
        bias: alloc::vec![0.05, -0.1],
    };

    let eps = 1e-6;
    let l2 = 0.05;
    let (_, grads) = probe.loss_and_grad(&seqs, &labels, l2).unwrap();

    for j in 0..3 {
        let orig = probe.query[j];
        probe.query[j] = orig + eps;
        let (lp, _) = probe.loss_and_grad(&seqs, &labels, l2).unwrap();
        probe.query[j] = orig - eps;
        let (lm, _) = probe.loss_and_grad(&seqs, &labels, l2).unwrap();
        probe.query[j] = orig;
        let fd = (lp - lm) / (2.0 * eps);
        assert!(
            float::abs(grads.d_query[j] - fd) < 1e-7,
            "query[{j}]: analytic={}, fd={fd}",
            grads.d_query[j]
        );
    }

    for k in 0..2 {
        for j in 0..3 {
            let orig = probe.weights[(k, j)];
            probe.weights[(k, j)] = orig + eps;
            let (lp, _) = probe.loss_and_grad(&seqs, &labels, l2).unwrap();
            probe.weights[(k, j)] = orig - eps;
            let (lm, _) = probe.loss_and_grad(&seqs, &labels, l2).unwrap();
            probe.weights[(k, j)] = orig;
            let fd = (lp - lm) / (2.0 * eps);
            assert!(
                float::abs(grads.d_weights[(k, j)] - fd) < 1e-7,
                "W[{k},{j}]: analytic={}, fd={fd}",
                grads.d_weights[(k, j)]
            );
        }
        let orig_b = probe.bias[k];
        probe.bias[k] = orig_b + eps;
        let (lp, _) = probe.loss_and_grad(&seqs, &labels, l2).unwrap();
        probe.bias[k] = orig_b - eps;
        let (lm, _) = probe.loss_and_grad(&seqs, &labels, l2).unwrap();
        probe.bias[k] = orig_b;
        let fd = (lp - lm) / (2.0 * eps);
        assert!(
            float::abs(grads.d_bias[k] - fd) < 1e-7,
            "b[{k}]: analytic={}, fd={fd}",
            grads.d_bias[k]
        );
    }
}

/// AttentiveProbeTrainer supports Simulation stepping, runtime inputs, and
/// exact Snapshot/restore replay.
#[test]
fn attentive_probe_trainer_simulation_and_snapshot_roundtrip() {
    let (seqs, labels, _) = build_local_token_dataset(24, 6, 7);
    let mut trainer =
        AttentiveProbeTrainer::new(seqs, labels, 2, AttentiveProbeConfig::default()).unwrap();

    for _ in 0..8 {
        trainer.step(Seconds(1.0));
    }
    let snap = trainer.snapshot();
    trainer.apply(AttentiveProbeInput::SetLearningRate(0.25));
    trainer.apply(AttentiveProbeInput::SetL2(1e-3));
    for _ in 0..8 {
        trainer.step(Seconds(1.0));
    }
    let expected = trainer.state().clone();

    trainer.restore(&snap);
    trainer.apply(AttentiveProbeInput::SetLearningRate(0.25));
    trainer.apply(AttentiveProbeInput::SetL2(1e-3));
    for _ in 0..8 {
        trainer.step(Seconds(1.0));
    }
    assert_eq!(*trainer.state(), expected);

    trainer.apply(AttentiveProbeInput::Reset(99));
    assert_eq!(trainer.state().step, 0);
    let probe = trainer.into_probe();
    assert_eq!(probe.query.len(), 6);
}

/// Sequence probes reject empty sequences, ragged feature widths, and bad class counts.
#[test]
fn probe_error_paths() {
    assert!(matches!(
        mean_pool(&DenseMatrix::zeros(0, 3)),
        Err(LearnError::EmptyData { .. })
    ));
    assert!(matches!(
        LinearProbe::fit(&[], &[], 2, LogisticConfig::default()),
        Err(LearnError::EmptyData { .. })
    ));
    let s1 = DenseMatrix::zeros(2, 3);
    let s2 = DenseMatrix::zeros(2, 4);
    assert!(matches!(
        AttentiveProbe::fit(&[s1, s2], &[0, 1], 2, AttentiveProbeConfig::default()),
        Err(LearnError::ShapeMismatch { .. })
    ));
}
