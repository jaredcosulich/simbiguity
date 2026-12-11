use super::*;
use crate::evaluate::accuracy;
use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

/// Ordinary least squares recovers the exact slope (2) and intercept (1) of
/// `y = 2x + 1` to within `1e-12`.
#[test]
fn least_squares_recovers_a_line() {
    let xs = [-3.0, -1.0, 0.0, 2.0, 4.5, 7.0];
    let ys: Vec<f64> = xs.iter().map(|&x| 2.0 * x + 1.0).collect();
    let x = DenseMatrix::from_row_major(xs.len(), 1, xs.to_vec()).unwrap();

    let model = least_squares(&x, &ys).unwrap();
    assert!(
        float::abs(model.weights[0] - 2.0) < 1e-12,
        "slope = {}",
        model.weights[0]
    );
    assert!(
        float::abs(model.bias - 1.0) < 1e-12,
        "intercept = {}",
        model.bias
    );
    let preds = model.predict(&x).unwrap();
    assert!(float::abs(model.predict_one(&[3.0]).unwrap() - 7.0) < 1e-12);
    for (p, y) in preds.iter().zip(ys.iter()) {
        assert!(float::abs(p - y) < 1e-12);
    }
}

/// In 1-D without an intercept, ridge regression equals `sum(x*y) / (sum(x^2) + lambda)`
/// to within `1e-12`.
#[test]
fn ridge_shrinks_by_the_formula() {
    let xs = [-2.0, -0.5, 1.0, 2.5, 4.0];
    let ys = [-3.1, -0.4, 2.3, 4.8, 7.9];
    let x = DenseMatrix::from_row_major(xs.len(), 1, xs.to_vec()).unwrap();

    let sum_xy: f64 = xs.iter().zip(ys.iter()).map(|(a, b)| a * b).sum();
    let sum_x2: f64 = xs.iter().map(|a| a * a).sum();

    for lambda in [0.0, 0.5, 3.0, 12.5] {
        let model = ridge_no_intercept(&x, &ys, lambda).unwrap();
        let expected = sum_xy / (sum_x2 + lambda);
        assert!(
            float::abs(model.weights[0] - expected) < 1e-12,
            "lambda={lambda}: got {}, expected {expected}",
            model.weights[0]
        );
        assert_eq!(model.bias, 0.0);
    }

    // Intercept-bearing ridge also shrinks weights compared to OLS.
    let ols = least_squares(&x, &ys).unwrap();
    let r = ridge(&x, &ys, 5.0).unwrap();
    assert!(float::abs(r.weights[0]) < float::abs(ols.weights[0]));
}

fn build_overfit_dataset() -> (DenseMatrix, Vec<usize>, DenseMatrix, Vec<usize>) {
    let n_train = 20usize;
    let n_test = 100usize;
    let d = 50usize;
    let mut rng = Rng::new(42);

    let mut make = |n: usize| -> (DenseMatrix, Vec<usize>) {
        let mut data = Vec::with_capacity(n * d);
        let mut labels = Vec::with_capacity(n);
        for i in 0..n {
            let cls = i % 2;
            labels.push(cls);
            let sign = if cls == 1 { 1.0 } else { -1.0 };
            for j in 0..d {
                let signal = if j < 2 { 0.15 * sign } else { 0.0 };
                data.push(signal + rng.normal());
            }
        }
        (DenseMatrix::from_row_major(n, d, data).unwrap(), labels)
    };

    let (x_tr, y_tr) = make(n_train);
    let (x_te, y_te) = make(n_test);
    (x_tr, y_tr, x_te, y_te)
}

/// With 50 features, 20 balanced examples and no L2 penalty, logistic regression
/// memorises 100% of training labels.
#[test]
fn too_many_features_fit_training_perfectly() {
    let (x_tr, y_tr, _, _) = build_overfit_dataset();
    let model = LogisticModel::fit(
        &x_tr,
        &y_tr,
        2,
        LogisticConfig {
            learning_rate: 0.5,
            l2: 0.0,
            max_steps: 250,
            seed: 42,
        },
    )
    .unwrap();
    let train_acc = accuracy(&y_tr, &model.predict(&x_tr).unwrap()).unwrap();
    assert_eq!(
        train_acc, 1.0,
        "expected 100% train accuracy, got {train_acc}"
    );
}

/// The same overparameterised 50-feature / 20-example model falls back near
/// chance (<= 0.65) on held-out test data.
#[test]
fn too_many_features_fail_held_out() {
    let (x_tr, y_tr, x_te, y_te) = build_overfit_dataset();
    let model = LogisticModel::fit(
        &x_tr,
        &y_tr,
        2,
        LogisticConfig {
            learning_rate: 0.5,
            l2: 0.0,
            max_steps: 250,
            seed: 42,
        },
    )
    .unwrap();
    let test_acc = accuracy(&y_te, &model.predict(&x_te).unwrap()).unwrap();
    assert!(
        test_acc <= 0.65,
        "expected held-out overfitting <= 0.65, got {test_acc}"
    );
}

/// Hand-written logistic regression gradients match central finite differences
/// on both weights and biases, with and without L2 regularisation.
#[test]
fn logistic_gradients_match_finite_differences() {
    let x = DenseMatrix::from_row_major(
        4,
        3,
        alloc::vec![0.5, -1.2, 0.3, -0.7, 0.9, 1.1, 1.4, 0.2, -0.8, -1.1, -0.4, 0.6,],
    )
    .unwrap();
    let labels = [0, 1, 2, 1];
    let mut model = LogisticModel {
        weights: DenseMatrix::from_row_major(
            3,
            3,
            alloc::vec![0.2, -0.3, 0.5, -0.1, 0.4, -0.2, 0.3, 0.1, -0.4],
        )
        .unwrap(),
        bias: alloc::vec![0.1, -0.2, 0.05],
    };

    let eps = 1e-6;
    for l2 in [0.0, 0.15] {
        let (_, gw, gb) = model.loss_and_grad(&x, &labels, l2).unwrap();
        for k in 0..3 {
            for j in 0..3 {
                let orig = model.weights[(k, j)];
                model.weights[(k, j)] = orig + eps;
                let (lp, _, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
                model.weights[(k, j)] = orig - eps;
                let (lm, _, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
                model.weights[(k, j)] = orig;
                let fd = (lp - lm) / (2.0 * eps);
                assert!(
                    float::abs(gw[(k, j)] - fd) < 1e-7,
                    "l2={l2} W[{k},{j}]: analytic={}, fd={fd}",
                    gw[(k, j)]
                );
            }
            let orig_b = model.bias[k];
            model.bias[k] = orig_b + eps;
            let (lp, _, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
            model.bias[k] = orig_b - eps;
            let (lm, _, _) = model.loss_and_grad(&x, &labels, l2).unwrap();
            model.bias[k] = orig_b;
            let fd = (lp - lm) / (2.0 * eps);
            assert!(
                float::abs(gb[k] - fd) < 1e-7,
                "l2={l2} b[{k}]: analytic={}, fd={fd}",
                gb[k]
            );
        }
    }
}

/// LogisticTrainer implements Simulation and Snapshot cleanly: loss drops on
/// linearly separable data, inputs mutate parameters, and snapshot/restore
/// replays identical states.
#[test]
fn logistic_trainer_simulation_and_snapshot_roundtrip() {
    let x = DenseMatrix::from_row_major(
        6,
        2,
        alloc::vec![-2.0, -1.5, -1.8, -2.2, -1.2, -1.7, 2.0, 1.5, 1.8, 2.2, 1.3, 1.9],
    )
    .unwrap();
    let labels = alloc::vec![0, 0, 0, 1, 1, 1];
    let mut trainer = LogisticTrainer::new(x, labels, 2, LogisticConfig::default()).unwrap();

    let loss0 = trainer.state().loss;
    for _ in 0..10 {
        trainer.step(Seconds(1.0));
    }
    assert_eq!(trainer.state().step, 10);
    assert!(trainer.state().loss < loss0);

    let snap = trainer.snapshot();
    trainer.apply(LogisticInput::SetLearningRate(0.2));
    trainer.apply(LogisticInput::SetL2(0.05));
    for _ in 0..15 {
        trainer.step(Seconds(1.0));
    }
    let after_25 = trainer.state().clone();

    trainer.restore(&snap);
    assert_eq!(trainer.state().step, 10);
    trainer.apply(LogisticInput::SetLearningRate(0.2));
    trainer.apply(LogisticInput::SetL2(0.05));
    for _ in 0..15 {
        trainer.step(Seconds(1.0));
    }
    assert_eq!(*trainer.state(), after_25);

    trainer.apply(LogisticInput::Reset(7));
    assert_eq!(trainer.state().step, 0);

    let model = trainer.into_model();
    assert_eq!(model.num_classes(), 2);
    assert_eq!(model.num_features(), 2);
    let probs = model.predict_proba_one(&[2.0, 1.5]).unwrap();
    assert_eq!(probs.len(), 2);
    let pred = model.predict_one(&[2.0, 1.5]).unwrap();
    assert!(pred < 2);
}

/// Linear and logistic routines surface structured LearnError variants on
/// invalid shapes, singular matrices, and out-of-domain hyperparameters.
#[test]
fn linear_and_logistic_error_paths() {
    let empty = DenseMatrix::zeros(0, 2);
    assert!(matches!(
        least_squares(&empty, &[]),
        Err(LearnError::EmptyData { .. })
    ));

    let x = DenseMatrix::from_row_major(2, 2, alloc::vec![1.0, 2.0, 2.0, 4.0]).unwrap();
    assert!(matches!(
        least_squares(&x, &[1.0]),
        Err(LearnError::ShapeMismatch { .. })
    ));
    assert!(matches!(
        least_squares(&x, &[1.0, 2.0]),
        Err(LearnError::SingularSystem { .. })
    ));
    assert!(matches!(
        ridge(&x, &[1.0, 2.0], -1.0),
        Err(LearnError::InvalidParameter { name: "lambda", .. })
    ));

    assert!(matches!(
        LogisticModel::fit(&x, &[0, 1], 1, LogisticConfig::default()),
        Err(LearnError::InvalidClassCount { found: 1 })
    ));
    assert!(matches!(
        LogisticModel::fit(&x, &[0, 2], 2, LogisticConfig::default()),
        Err(LearnError::InvalidClassCount { found: 2 })
    ));
    assert!(matches!(
        LogisticTrainer::new(
            x,
            alloc::vec![0, 1],
            2,
            LogisticConfig {
                learning_rate: 0.0,
                ..LogisticConfig::default()
            }
        ),
        Err(LearnError::InvalidParameter {
            name: "learning_rate",
            ..
        })
    ));
}
