use super::*;
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

/// Leakage checks pass on disjoint splits and catch any overlapping indices.
#[test]
fn leakage_check_catches_overlap() {
    assert!(check_no_leakage(&[0, 1, 2], &[3, 4, 5]).is_ok());
    assert_eq!(
        check_no_leakage(&[0, 1, 2, 3], &[2, 3, 4]),
        Err(LearnError::DataLeakage { overlap_count: 2 })
    );
}

/// Train/test and k-fold splits partition `0..n` deterministically with zero
/// overlap and complete coverage.
#[test]
fn train_test_and_k_fold_splits_partition_cleanly() {
    let s1 = train_test_split(20, 0.25, 42).unwrap();
    let s2 = train_test_split(20, 0.25, 42).unwrap();
    assert_eq!(s1, s2);
    assert_eq!(s1.train_indices.len(), 15);
    assert_eq!(s1.test_indices.len(), 5);
    check_no_leakage(&s1.train_indices, &s1.test_indices).unwrap();

    let folds = k_fold_splits(20, 5, 7).unwrap();
    assert_eq!(folds.len(), 5);
    let mut seen = alloc::vec![false; 20];
    for f in &folds {
        check_no_leakage(&f.train_indices, &f.test_indices).unwrap();
        assert_eq!(f.train_indices.len() + f.test_indices.len(), 20);
        for &idx in &f.test_indices {
            assert!(!seen[idx], "index {idx} appeared in two held-out folds");
            seen[idx] = true;
        }
    }
    assert!(seen.iter().all(|&v| v));
}

/// Accuracy, MSE, R^2, row slicing, cross-validation, and shuffled-label
/// baselines return exact textbook values and handle invalid inputs.
#[test]
fn metrics_slicing_cv_and_error_paths() {
    assert_eq!(accuracy(&[0, 1, 2, 1], &[0, 1, 0, 1]).unwrap(), 0.75);
    assert!(float::abs(mse(&[1.0, 2.0, 3.0], &[1.0, 4.0, 3.0]).unwrap() - 4.0 / 3.0) < 1e-12);
    assert_eq!(r_squared(&[1.0, 2.0, 3.0], &[1.0, 2.0, 3.0]).unwrap(), 1.0);
    assert_eq!(r_squared(&[5.0, 5.0], &[5.0, 5.0]).unwrap(), 1.0);
    assert_eq!(r_squared(&[5.0, 5.0], &[4.0, 6.0]).unwrap(), 0.0);

    let x = DenseMatrix::from_row_major(3, 2, alloc::vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0]).unwrap();
    let sub = slice_rows(&x, &[2, 0]).unwrap();
    assert_eq!(sub.row(0), &[5.0, 6.0]);
    assert_eq!(sub.row(1), &[1.0, 2.0]);
    assert_eq!(
        slice_values(&[10, 20, 30], &[2, 0]).unwrap(),
        alloc::vec![30, 10]
    );

    let labels = [0, 0, 1, 1, 2, 2, 3, 3];
    let shuf1 = shuffled_labels(&labels, 42);
    let shuf2 = shuffled_labels(&labels, 42);
    assert_eq!(shuf1, shuf2);
    let mut sorted = shuf1.clone();
    sorted.sort();
    assert_eq!(sorted, labels);

    let report = cross_validate(
        12,
        4,
        42,
        |split| Ok(split.test_indices.len() as f64 / 12.0),
    )
    .unwrap();
    assert_eq!(report.fold_scores.len(), 4);
    assert!(float::abs(report.mean - 0.25) < 1e-12);
    assert!(float::abs(report.std_dev) < 1e-12);

    assert!(matches!(
        train_test_split(1, 0.2, 1),
        Err(LearnError::InvalidParameter { name: "n", .. })
    ));
    assert!(matches!(
        train_test_split(10, 1.0, 1),
        Err(LearnError::InvalidRatio { .. })
    ));
    assert!(matches!(
        k_fold_splits(4, 1, 1),
        Err(LearnError::InvalidParameter { name: "k", .. })
    ));
    assert!(matches!(
        accuracy(&[], &[]),
        Err(LearnError::EmptyData { .. })
    ));
    assert!(matches!(
        mse(&[1.0], &[1.0, 2.0]),
        Err(LearnError::ShapeMismatch { .. })
    ));
}
