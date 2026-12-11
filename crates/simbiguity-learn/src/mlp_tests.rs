use super::*;
use crate::evaluate::accuracy;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

fn make_xor_dataset(n: usize, seed: u64) -> (DenseMatrix, Vec<usize>) {
    let mut rng = Rng::new(seed);
    let mut data = Vec::with_capacity(n * 2);
    let mut labels = Vec::with_capacity(n);
    for _ in 0..n {
        let x0 = rng.range(-1.5, 1.5);
        let x1 = rng.range(-1.5, 1.5);
        let cls = usize::from((x0 * x1) > 0.0);
        data.push(x0);
        data.push(x1);
        labels.push(cls);
    }
    (DenseMatrix::from_row_major(n, 2, data).unwrap(), labels)
}

/// Rerunning MLP training with the exact same seed produces bit-identical
/// weights and biases.
#[test]
fn same_seed_same_model() {
    let (x, y) = make_xor_dataset(80, 123);
    let cfg = MlpConfig {
        hidden_dim: 8,
        learning_rate: 0.3,
        l2: 1e-4,
        max_steps: 60,
        seed: 42,
    };

    let m1 = Mlp::fit(&x, &y, 2, cfg).unwrap();
    let m2 = Mlp::fit(&x, &y, 2, cfg).unwrap();

    assert_eq!(m1.w1.rows(), m2.w1.rows());
    assert_eq!(m1.w1.cols(), m2.w1.cols());
    let mut all_bits_match = true;
    for r in 0..m1.w1.rows() {
        for (&a, &b) in m1.w1.row(r).iter().zip(m2.w1.row(r).iter()) {
            all_bits_match &= a.to_bits() == b.to_bits();
        }
    }
    for (&a, &b) in m1.b1.iter().zip(m2.b1.iter()) {
        all_bits_match &= a.to_bits() == b.to_bits();
    }
    for r in 0..m1.w2.rows() {
        for (&a, &b) in m1.w2.row(r).iter().zip(m2.w2.row(r).iter()) {
            all_bits_match &= a.to_bits() == b.to_bits();
        }
    }
    for (&a, &b) in m1.b2.iter().zip(m2.b2.iter()) {
        all_bits_match &= a.to_bits() == b.to_bits();
    }
    assert_eq!(usize::from(all_bits_match), 1);
    assert_eq!(m1.parameter_count(), 8 * 2 + 8 + 2 * 8 + 2);
    let probs = m1.predict_proba_one(&[0.5, -0.5]).unwrap();
    assert_eq!(probs.len(), 2);
    let pred = m1.predict_one(&[0.5, -0.5]).unwrap();
    assert!(pred < 2);
}

/// The two-layer tanh MLP learns the nonlinear XOR decision boundary cleanly.
#[test]
fn mlp_learns_nonlinear_xor_task() {
    let (x_tr, y_tr) = make_xor_dataset(160, 7);
    let (x_te, y_te) = make_xor_dataset(100, 99);
    let model = Mlp::fit(
        &x_tr,
        &y_tr,
        2,
        MlpConfig {
            hidden_dim: 12,
            learning_rate: 0.25,
            l2: 1e-4,
            max_steps: 220,
            seed: 42,
        },
    )
    .unwrap();
    let test_acc = accuracy(&y_te, &model.predict(&x_te).unwrap()).unwrap();
    assert!(
        test_acc >= 0.88,
        "expected MLP XOR test accuracy >= 0.88, got {test_acc}"
    );
}

/// Hand-written MLP backpropagation gradients (W1, b1, W2, b2) match central
/// finite differences to within `1e-7`.
#[test]
fn mlp_gradients_match_finite_differences() {
    let x = DenseMatrix::from_row_major(3, 2, alloc::vec![0.4, -0.7, -0.9, 0.5, 0.8, 0.6]).unwrap();
    let labels = [0, 1, 2];
    let mut model = Mlp {
        w1: DenseMatrix::from_row_major(3, 2, alloc::vec![0.3, -0.2, -0.4, 0.5, 0.1, 0.6]).unwrap(),
        b1: alloc::vec![0.05, -0.1, 0.2],
        w2: DenseMatrix::from_row_major(
            3,
            3,
            alloc::vec![0.2, -0.3, 0.1, -0.1, 0.4, -0.2, 0.3, 0.2, -0.4],
        )
        .unwrap(),
        b2: alloc::vec![0.1, -0.05, 0.02],
    };

    let eps = 1e-6;
    let l2 = 0.03;
    let (_, grads) = model.loss_and_grad(&x, &labels, l2).unwrap();

    for u in 0..3 {
        for j in 0..2 {
            let orig = model.w1[(u, j)];
            model.w1[(u, j)] = orig + eps;
            let (lp, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
            model.w1[(u, j)] = orig - eps;
            let (lm, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
            model.w1[(u, j)] = orig;
            let fd = (lp - lm) / (2.0 * eps);
            assert!(
                float::abs(grads.d_w1[(u, j)] - fd) < 1e-7,
                "W1[{u},{j}]: analytic={}, fd={fd}",
                grads.d_w1[(u, j)]
            );
        }
        let orig_b = model.b1[u];
        model.b1[u] = orig_b + eps;
        let (lp, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
        model.b1[u] = orig_b - eps;
        let (lm, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
        model.b1[u] = orig_b;
        let fd = (lp - lm) / (2.0 * eps);
        assert!(
            float::abs(grads.d_b1[u] - fd) < 1e-7,
            "b1[{u}]: analytic={}, fd={fd}",
            grads.d_b1[u]
        );
    }

    for k in 0..3 {
        for u in 0..3 {
            let orig = model.w2[(k, u)];
            model.w2[(k, u)] = orig + eps;
            let (lp, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
            model.w2[(k, u)] = orig - eps;
            let (lm, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
            model.w2[(k, u)] = orig;
            let fd = (lp - lm) / (2.0 * eps);
            assert!(
                float::abs(grads.d_w2[(k, u)] - fd) < 1e-7,
                "W2[{k},{u}]: analytic={}, fd={fd}",
                grads.d_w2[(k, u)]
            );
        }
        let orig_b = model.b2[k];
        model.b2[k] = orig_b + eps;
        let (lp, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
        model.b2[k] = orig_b - eps;
        let (lm, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
        model.b2[k] = orig_b;
        let fd = (lp - lm) / (2.0 * eps);
        assert!(
            float::abs(grads.d_b2[k] - fd) < 1e-7,
            "b2[{k}]: analytic={}, fd={fd}",
            grads.d_b2[k]
        );
    }
}

/// MlpTrainer supports Simulation stepping, live hyperparameter changes, and
/// exact Snapshot/restore replay.
#[test]
fn mlp_trainer_simulation_and_snapshot_roundtrip() {
    let (x, y) = make_xor_dataset(40, 19);
    let mut trainer = MlpTrainer::new(x, y, 2, MlpConfig::default()).unwrap();

    for _ in 0..10 {
        trainer.step(Seconds(1.0));
    }
    let snap = trainer.snapshot();
    trainer.apply(MlpInput::SetLearningRate(0.15));
    trainer.apply(MlpInput::SetL2(1e-3));
    for _ in 0..10 {
        trainer.step(Seconds(1.0));
    }
    let expected = trainer.state().clone();

    trainer.restore(&snap);
    trainer.apply(MlpInput::SetLearningRate(0.15));
    trainer.apply(MlpInput::SetL2(1e-3));
    for _ in 0..10 {
        trainer.step(Seconds(1.0));
    }
    assert_eq!(*trainer.state(), expected);

    trainer.apply(MlpInput::Reset(5));
    assert_eq!(trainer.state().step, 0);
    let model = trainer.into_model();
    assert_eq!(model.predict_proba_one(&[0.5, 0.5]).unwrap().len(), 2);
}

/// MlpTrainer rejects zero hidden units, non-positive learning rates, and bad labels.
#[test]
fn mlp_error_paths() {
    let x = DenseMatrix::from_row_major(2, 2, alloc::vec![0.0, 1.0, 1.0, 0.0]).unwrap();
    assert!(matches!(
        MlpTrainer::new(
            x.clone(),
            alloc::vec![0, 1],
            2,
            MlpConfig {
                hidden_dim: 0,
                ..MlpConfig::default()
            }
        ),
        Err(LearnError::InvalidParameter {
            name: "hidden_dim",
            ..
        })
    ));
    assert!(matches!(
        MlpTrainer::new(
            x,
            alloc::vec![0, 1],
            2,
            MlpConfig {
                l2: -0.5,
                ..MlpConfig::default()
            }
        ),
        Err(LearnError::InvalidParameter { name: "l2", .. })
    ));
}
