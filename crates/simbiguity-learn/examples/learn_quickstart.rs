//! # Learn quickstart: exact least-squares line fit and stepped logistic trainer
//!
//! Fits the exact line `y = 2x + 1` with ordinary least squares (`slope = 2.0`,
//! `intercept = 1.0`, `y(3.0) = 7.0`), matching the worked-example test
//! `least_squares_recovers_a_line` in `src/linear_tests.rs`, then steps a
//! deterministic `LogisticTrainer` through 20 gradient updates on a 6-point
//! separable dataset and takes a `Snapshot` (mirroring
//! `logistic_trainer_simulation_and_snapshot_roundtrip`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-learn --example learn_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_learn::{least_squares, LearnError, LogisticConfig, LogisticTrainer};
use simbiguity_math::mat::DenseMatrix;

struct Quickstart {
    slope: f64,
    intercept: f64,
    predicted_at_three: f64,
    initial_loss: f64,
    final_loss: f64,
    train_accuracy: f64,
    steps: usize,
}

fn run() -> Result<Quickstart, LearnError> {
    let xs = [-3.0, -1.0, 0.0, 2.0, 4.5, 7.0];
    let ys: Vec<f64> = xs.iter().map(|&x| 2.0 * x + 1.0).collect();
    let x =
        DenseMatrix::from_row_major(xs.len(), 1, xs.to_vec()).ok_or(LearnError::ShapeMismatch {
            expected: xs.len(),
            got: xs.len(),
            context: "linear design matrix",
        })?;

    let model = least_squares(&x, &ys)?;
    let predicted_at_three = model.predict_one(&[3.0])?;

    let cls_data = vec![
        -2.0, -1.5, -1.8, -2.2, -1.2, -1.7, 2.0, 1.5, 1.8, 2.2, 1.3, 1.9,
    ];
    let cx = DenseMatrix::from_row_major(6, 2, cls_data).ok_or(LearnError::ShapeMismatch {
        expected: 12,
        got: 12,
        context: "logistic design matrix",
    })?;
    let mut trainer =
        LogisticTrainer::new(cx, vec![0, 0, 0, 1, 1, 1], 2, LogisticConfig::default())?;
    let initial_loss = trainer.state().loss;
    for _ in 0..20 {
        trainer.step(Seconds(1.0));
    }
    let snap = trainer.snapshot();
    let final_loss = snap.state().loss;
    let train_accuracy = snap.state().train_accuracy;
    let steps = snap.state().step;

    Ok(Quickstart {
        slope: model.weights[0],
        intercept: model.bias,
        predicted_at_three,
        initial_loss,
        final_loss,
        train_accuracy,
        steps,
    })
}

fn main() -> Result<(), LearnError> {
    let q = run()?;
    println!("Ordinary least squares on y = 2x + 1");
    println!("  slope:          {:.6} (textbook 2.000000)", q.slope);
    println!("  intercept:      {:.6} (textbook 1.000000)", q.intercept);
    println!(
        "  predict(3.0):   {:.6} (textbook 7.000000)",
        q.predicted_at_three
    );
    println!("Stepped LogisticTrainer ({} gradient updates)", q.steps);
    println!(
        "  loss:           {:.4} -> {:.4} (monotonically lower)",
        q.initial_loss, q.final_loss
    );
    println!(
        "  train accuracy: {:.1}% (textbook 100.0% on separable pairs)",
        q.train_accuracy * 100.0
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ordinary least squares recovers the exact slope (2) and intercept (1) of
    /// `y = 2x + 1`, and 20 deterministic `LogisticTrainer` steps reduce
    /// cross-entropy loss and separate the 6-point dataset cleanly.
    #[test]
    fn least_squares_recovers_line_and_trainer_reduces_loss() {
        let q = run().expect("learn quickstart inputs are valid");
        assert!((q.slope - 2.0).abs() < 1e-12, "slope = {}", q.slope);
        assert!(
            (q.intercept - 1.0).abs() < 1e-12,
            "intercept = {}",
            q.intercept
        );
        assert!(
            (q.predicted_at_three - 7.0).abs() < 1e-12,
            "predicted_at_three = {}",
            q.predicted_at_three
        );
        assert_eq!(q.steps, 20);
        assert!(
            q.final_loss < q.initial_loss,
            "loss did not decrease: {} -> {}",
            q.initial_loss,
            q.final_loss
        );
        assert!(
            (q.train_accuracy - 1.0).abs() < 1e-12,
            "train_accuracy = {}",
            q.train_accuracy
        );
    }
}
