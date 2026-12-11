use super::*;

/// Clean sustained probe mode lets both mean-pooled linear and attentive probes
/// decode well above the shuffled-label chance baseline.
#[test]
fn probe_compare_clean_mode_both_succeed() {
    let (out, m, count) = run_probe_compare(0, 0.45, 42).unwrap();
    assert_eq!(count, 80);
    assert_eq!(out.len(), 80 * 3 + 12 + 12 * 8);
    assert!(m[1] >= 0.9, "linear test acc = {}", m[1]);
    assert!(m[3] >= 0.9, "attentive test acc = {}", m[3]);
    assert!(m[4] <= 0.45, "shuffled acc = {}", m[4]);
}

/// Local-token probe mode defeats mean pooling while the attentive probe locks
/// onto the true event token and decodes cleanly.
#[test]
fn probe_compare_local_token_attentive_wins() {
    let (_, m, _) = run_probe_compare(1, 0.45, 42).unwrap();
    assert!(m[3] >= 0.90, "attentive test acc = {}", m[3]);
    assert!(m[1] <= 0.65, "linear test acc = {}", m[1]);
    assert_eq!(m[7].round() as usize, m[8].round() as usize);
    assert!(m[9] >= 0.5, "peak attention = {}", m[9]);
}

/// Overfitting sweep reaches 100% training accuracy with 50 features and 20
/// examples at lambda=0 while held-out accuracy stays near chance.
#[test]
fn overfit_sweep_shows_memorisation_gap_and_ridge_shrinkage() {
    let (out0, m0, count) = run_overfit_sweep(50, 20, 0.0, 42).unwrap();
    assert_eq!(count, 10);
    assert_eq!(out0.len(), 10 * 3 + 50);
    assert_eq!(m0[2], 1.0, "train acc at l2=0 should be 1.0");
    assert!(
        m0[3] <= 0.68,
        "test acc at l2=0 should be near chance, got {}",
        m0[3]
    );

    let (out1, _, _) = run_overfit_sweep(50, 20, 1.0, 42).unwrap();
    let max_w0 = out0[30..].iter().map(|v| v.abs()).fold(0.0f64, f64::max);
    let max_w1 = out1[30..].iter().map(|v| v.abs()).fold(0.0f64, f64::max);
    assert!(max_w1 < max_w0, "ridge should shrink weight magnitudes");
}

/// Masked reconstruction restores 75% hidden cells with high R^2 and RVQ
/// distortion decreases strictly with each codebook level.
#[test]
fn masked_restore_and_rvq_behave_as_expected() {
    let (out, m, count) = run_masked_restore(0.75, 4, 0.15, 42).unwrap();
    assert_eq!(count, 96);
    assert_eq!(out.len(), 96 * 4 + 4);
    assert!(m[1] >= 0.70, "masked R^2 = {}", m[1]);
    assert_eq!(m[3].round() as usize, 72);
    let rvq_mses = &out[96 * 4..];
    for i in 0..3 {
        assert!(rvq_mses[i + 1] < rvq_mses[i], "RVQ MSE must strictly drop");
    }
}

/// Scaling law experiment fits a negative power-law exponent across five model
/// sizes and reruns bit-identically for the same seed.
#[test]
fn scaling_law_fits_negative_exponent_and_is_deterministic() {
    let r1 = run_scaling_law(0.25, 42).unwrap();
    let r2 = run_scaling_law(0.25, 42).unwrap();
    assert_eq!(r1, r2);
    let (out, m, count) = r1;
    assert_eq!(count, 5);
    assert_eq!(out.len(), 20);
    assert!(
        m[1] < 0.0,
        "expected negative scaling exponent, got {}",
        m[1]
    );
    assert!(m[2] >= 0.70, "expected strong log-log R^2, got {}", m[2]);
}
