//! Deterministic masked-reconstruction, RVQ, and power-law scaling experiments.

use simbiguity_core::Rng;
use simbiguity_learn::{
    accuracy, apply_mask, fit_power_law, generate_mask, reconstruction_mse, reconstruction_r2,
    MaskedReconstructor, Mlp, MlpConfig, ResidualVectorQuantizer,
};
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

use crate::experiments::RunResult;

/// Runs masked reconstruction (hiding `mask_ratio`, e.g. 75%) on correlated
/// 8-channel recordings AND fits an RVQ tokeniser with `rvq_levels` levels.
///
/// Output layout:
/// - `8 * 12` original recording values (8 channels × 12 time points)
/// - `8 * 12` mask flags (`1.0` = hidden, `0.0` = visible)
/// - `8 * 12` masked input values (0 where hidden)
/// - `8 * 12` reconstructed values
/// - `rvq_levels` RVQ per-level MSE values
///
/// Metrics:
/// `[mask_ratio, masked_r2, masked_mse, hidden_count, total_cells,
///   rvq_levels, rvq_mse_lvl1, rvq_mse_last, channels, time_steps]`
pub fn run_masked_restore(mask_ratio: f64, rvq_levels: usize, noise: f64, seed: u64) -> RunResult {
    let channels = 8usize;
    let time_steps = 12usize;
    let total_cells = channels * time_steps;
    let ratio = mask_ratio.clamp(0.1, 0.9);
    let noise_lvl = noise.clamp(0.02, 1.0);

    // Spatial mixing matrix from 2 smooth cortical factors to 8 strongly correlated channels.
    let mix: [[f64; 2]; 8] = [
        [1.0, 0.15],
        [0.95, 0.35],
        [0.80, 0.60],
        [0.55, 0.85],
        [0.25, 0.98],
        [-0.10, 0.95],
        [-0.45, 0.80],
        [-0.75, 0.55],
    ];

    let make_recordings = |n: usize, s: u64| -> DenseMatrix {
        let mut rng = Rng::new(s);
        let mut data = Vec::with_capacity(n * total_cells);
        for _ in 0..n {
            let a1 = rng.range(0.6, 1.4);
            let a2 = rng.range(0.6, 1.4);
            let p1 = rng.range(0.0, core::f64::consts::TAU);
            let p2 = rng.range(0.0, core::f64::consts::TAU);
            for t in 0..time_steps {
                let phase = t as f64 * 0.45;
                let f1 = a1 * float::sin(phase + p1);
                let f2 = a2 * float::cos(phase * 0.8 + p2);
                for row in &mix {
                    let val = row[0] * f1 + row[1] * f2 + rng.normal() * noise_lvl;
                    data.push(val);
                }
            }
        }
        DenseMatrix::from_row_major(n, total_cells, data).unwrap()
    };

    let train_mat = make_recordings(180, seed);
    let test_mat = make_recordings(40, seed.wrapping_add(4099));

    let recon = MaskedReconstructor::fit(&train_mat, 1e-2)?;
    let mask = generate_mask(total_cells, ratio, seed.wrapping_add(7))?;
    let test_rec = recon.reconstruct_batch(&test_mat, &mask)?;
    let r2 = reconstruction_r2(&test_mat, &test_rec, &mask)?;
    let rec_mse = reconstruction_mse(&test_mat, &test_rec, &mask)?;

    let mut vec8_data = Vec::with_capacity(160 * channels);
    for i in 0..20 {
        let row = train_mat.row(i);
        for t in 0..8 {
            vec8_data.extend_from_slice(&row[t * channels..(t + 1) * channels]);
        }
    }
    let vec8_mat = DenseMatrix::from_row_major(160, channels, vec8_data).unwrap();
    let rvq = ResidualVectorQuantizer::fit(&vec8_mat, rvq_levels, 6, 25, seed)?;
    let rvq_mses = rvq.level_mse(&vec8_mat)?;

    let orig0 = test_mat.row(0);
    let masked0 = apply_mask(orig0, &mask)?;
    let rec0 = test_rec.row(0);
    let hidden_count = mask.iter().filter(|&&m| m).count();

    let mut out = Vec::with_capacity(total_cells * 4 + rvq_levels);
    out.extend_from_slice(orig0);
    for &m in &mask {
        out.push(if m { 1.0 } else { 0.0 });
    }
    out.extend_from_slice(&masked0);
    out.extend_from_slice(rec0);
    out.extend_from_slice(&rvq_mses);

    let metrics = [
        ratio,
        r2,
        rec_mse,
        hidden_count as f64,
        total_cells as f64,
        rvq_levels as f64,
        rvq_mses[0],
        *rvq_mses.last().unwrap_or(&0.0),
        channels as f64,
        time_steps as f64,
    ];
    Ok((out, metrics, total_cells as i32))
}

/// Trains five two-layer MLP models of growing width (`hidden_dim = 2, 4, 8, 16, 32`)
/// on a nonlinear 4-class painting task and fits `L = a · C^exponent`.
///
/// Output layout:
/// - 5 quadruples `[param_count, test_loss, test_acc, fitted_loss]`
///
/// Metrics:
/// `[coeff, exponent, r_squared, min_loss, max_loss, best_acc, 5, 0, 0, 0]`
pub fn run_scaling_law(noise: f64, seed: u64) -> RunResult {
    let noise_lvl = noise.clamp(0.05, 0.8);
    let make_nonlinear = |n: usize, s: u64| -> (DenseMatrix, Vec<usize>) {
        let mut rng = Rng::new(s);
        let mut data = Vec::with_capacity(n * 8);
        let mut labels = Vec::with_capacity(n);
        for _ in 0..n {
            let x0 = rng.range(-1.8, 1.8);
            let x1 = rng.range(-1.8, 1.8);
            let x2 = rng.range(-1.8, 1.8);
            let x3 = rng.range(-1.8, 1.8);
            let bit0 = usize::from((x0 * x1) > 0.0);
            let bit1 = usize::from((x2 * x2 + x3 * x3) > 2.0);
            let cls = (bit0 << 1) | bit1;
            labels.push(cls);

            let base = [
                x0,
                x1,
                x2,
                x3,
                0.5 * (x0 - x1),
                0.5 * (x2 + x3),
                0.35 * float::sin(x0 + x2),
                0.35 * float::cos(x1 - x3),
            ];
            for v in base {
                data.push(v + rng.normal() * noise_lvl);
            }
        }
        (DenseMatrix::from_row_major(n, 8, data).unwrap(), labels)
    };

    let (x_train, y_train) = make_nonlinear(240, seed);
    let (x_test, y_test) = make_nonlinear(160, seed.wrapping_add(8191));

    let widths = [2usize, 4, 8, 16, 32];
    let mut scales = Vec::with_capacity(widths.len());
    let mut losses = Vec::with_capacity(widths.len());
    let mut accs = Vec::with_capacity(widths.len());

    for (idx, &h) in widths.iter().enumerate() {
        let steps = 50 + idx * 45;
        let model = Mlp::fit(
            &x_train,
            &y_train,
            4,
            MlpConfig {
                hidden_dim: h,
                learning_rate: 0.22,
                l2: 5e-4,
                max_steps: steps,
                seed: seed.wrapping_add(idx as u64 * 17),
            },
        )?;
        let (test_loss, _) = model.loss_and_grad(&x_test, &y_test, 0.0)?;
        let test_acc = accuracy(&y_test, &model.predict(&x_test)?)?;
        scales.push(model.parameter_count() as f64);
        losses.push(test_loss.max(1e-6));
        accs.push(test_acc);
    }

    let fit = fit_power_law(&scales, &losses)?;
    let mut out = Vec::with_capacity(widths.len() * 4);
    let mut min_loss = f64::INFINITY;
    let mut max_loss = 0.0f64;
    let mut best_acc = 0.0f64;
    for i in 0..widths.len() {
        let pred_loss = fit.predict(scales[i]);
        out.push(scales[i]);
        out.push(losses[i]);
        out.push(accs[i]);
        out.push(pred_loss);
        if losses[i] < min_loss {
            min_loss = losses[i];
        }
        if losses[i] > max_loss {
            max_loss = losses[i];
        }
        if accs[i] > best_acc {
            best_acc = accs[i];
        }
    }

    let metrics = [
        fit.coeff,
        fit.exponent,
        fit.r_squared,
        min_loss,
        max_loss,
        best_acc,
        widths.len() as f64,
        0.0,
        0.0,
        0.0,
    ];
    Ok((out, metrics, widths.len() as i32))
}
