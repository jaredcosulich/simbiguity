use super::*;
use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

/// Predicting a masked channel from a twin channel with correlation `rho = 0.9`
/// yields held-out `R^2 = rho^2 = 0.81 +/- 0.02`.
#[test]
fn masked_channel_from_its_twin() {
    let rho = 0.9;
    let noise_scale = float::sqrt(1.0 - rho * rho);

    let make = |n: usize, seed: u64| -> DenseMatrix {
        let mut rng = Rng::new(seed);
        let mut data = Vec::with_capacity(n * 2);
        for _ in 0..n {
            let x0 = rng.normal();
            let x1 = rho * x0 + noise_scale * rng.normal();
            data.push(x0);
            data.push(x1);
        }
        DenseMatrix::from_row_major(n, 2, data).unwrap()
    };

    let train = make(4000, 42);
    let test = make(4000, 999);
    let recon = MaskedReconstructor::fit(&train, 1e-6).unwrap();
    let mask = [false, true];
    let restored = recon.reconstruct_batch(&test, &mask).unwrap();
    let r2 = reconstruction_r2(&test, &restored, &mask).unwrap();
    assert!(
        float::abs(r2 - 0.81) <= 0.02,
        "expected masked twin R^2 in 0.81 +/- 0.02, got {r2}"
    );
    let rec_mse = reconstruction_mse(&test, &restored, &mask).unwrap();
    assert!(rec_mse < 0.25, "expected low masked MSE, got {rec_mse}");
}

/// Mask generation obeys the requested ratio, is deterministic by seed, and
/// apply_mask zeroes out only hidden positions.
#[test]
fn generate_and_apply_mask_determinism() {
    let m1 = generate_mask(100, 0.75, 42).unwrap();
    let m2 = generate_mask(100, 0.75, 42).unwrap();
    assert_eq!(m1, m2);
    let hidden = m1.iter().filter(|&&b| b).count();
    assert_eq!(hidden, 75);

    let sample: Vec<f64> = (1..=100).map(|v| v as f64).collect();
    let masked = apply_mask(&sample, &m1).unwrap();
    for (i, (&s, &h)) in sample.iter().zip(m1.iter()).enumerate() {
        if h {
            assert_eq!(masked[i], 0.0);
        } else {
            assert_eq!(masked[i], s);
        }
    }
}

/// MaskedReconstructor preserves visible entries verbatim, falls back to the
/// learned mean when all entries are masked, and reports shape/parameter errors.
#[test]
fn masked_reconstructor_edge_cases_and_errors() {
    let x = DenseMatrix::from_row_major(4, 2, alloc::vec![1.0, 2.0, 2.0, 4.0, 3.0, 6.0, 4.0, 8.0])
        .unwrap();
    let recon = MaskedReconstructor::fit(&x, 1e-4).unwrap();
    assert_eq!(recon.dim(), 2);
    assert_eq!(recon.mean().len(), 2);
    assert_eq!(recon.covariance().rows(), 2);

    // No masked entries -> returns sample unchanged.
    assert_eq!(
        recon
            .reconstruct_one(&[9.0, -3.0], &[false, false])
            .unwrap(),
        alloc::vec![9.0, -3.0]
    );
    // All masked entries -> returns learned mean.
    let all_masked = recon.reconstruct_one(&[9.0, -3.0], &[true, true]).unwrap();
    assert!(float::abs(all_masked[0] - 2.5) < 1e-12);
    assert!(float::abs(all_masked[1] - 5.0) < 1e-12);

    assert!(matches!(
        generate_mask(10, 0.0, 1),
        Err(LearnError::InvalidRatio { .. })
    ));
    assert!(matches!(
        generate_mask(10, 1.0, 1),
        Err(LearnError::InvalidRatio { .. })
    ));
    assert!(matches!(
        apply_mask(&[1.0, 2.0], &[true]),
        Err(LearnError::ShapeMismatch { .. })
    ));
    assert!(matches!(
        MaskedReconstructor::fit(&x, -0.1),
        Err(LearnError::InvalidParameter { name: "ridge", .. })
    ));
}
