use super::*;
use simbiguity_core::Rng;
use simbiguity_math::float;
use simbiguity_math::mat::DenseMatrix;

/// PCA recovers the dominant axis of an elongated 2-D cloud and orders
/// explained variances from largest to smallest.
#[test]
fn pca_recovers_dominant_axis() {
    let mut rng = Rng::new(42);
    let n = 400usize;
    let theta = 0.6;
    let ux = float::cos(theta);
    let uy = float::sin(theta);

    let mut data = Vec::with_capacity(n * 2);
    for _ in 0..n {
        let major = rng.normal() * 5.0;
        let minor = rng.normal() * 0.4;
        data.push(1.5 + major * ux - minor * uy);
        data.push(-2.0 + major * uy + minor * ux);
    }
    let x = DenseMatrix::from_row_major(n, 2, data).unwrap();
    let pca = Pca::fit(&x, 2, 17).unwrap();

    let pc0 = pca.components().row(0);
    let cos_angle = float::abs(pc0[0] * ux + pc0[1] * uy);
    assert!(
        cos_angle > 0.999,
        "dominant axis cosine alignment = {cos_angle}"
    );
    assert!(pca.explained_variance()[0] > pca.explained_variance()[1] * 50.0);
    let ratio_sum: f64 = pca.explained_variance_ratio().iter().sum();
    assert!(float::abs(ratio_sum - 1.0) < 1e-12);
}

/// Full-rank PCA transform followed by inverse_transform reconstructs the
/// original dataset accurately.
#[test]
fn pca_transform_inverse_transform_roundtrip() {
    let x = DenseMatrix::from_row_major(
        5,
        3,
        alloc::vec![1.0, 2.0, -1.0, 2.5, 0.5, 0.2, -1.2, 3.1, 1.8, 0.4, -0.7, 2.2, 3.3, 1.4, -0.5,],
    )
    .unwrap();
    let pca = Pca::fit(&x, 3, 99).unwrap();
    let scores = pca.transform(&x).unwrap();
    let rec = pca.inverse_transform(&scores).unwrap();
    for r in 0..x.rows() {
        for c in 0..x.cols() {
            assert!(
                float::abs(x[(r, c)] - rec[(r, c)]) < 1e-9,
                "mismatch at ({r},{c}): {} vs {}",
                x[(r, c)],
                rec[(r, c)]
            );
        }
    }
}

/// PCA rejects empty matrices, invalid component counts, and wrong input widths.
#[test]
fn pca_error_paths() {
    let empty = DenseMatrix::zeros(0, 3);
    assert!(matches!(
        Pca::fit(&empty, 1, 1),
        Err(LearnError::EmptyData { .. })
    ));
    let x = DenseMatrix::from_row_major(3, 2, alloc::vec![1.0, 2.0, 3.0, 4.0, 5.0, 7.0]).unwrap();
    assert!(matches!(
        Pca::fit(&x, 0, 1),
        Err(LearnError::InvalidParameter {
            name: "n_components",
            ..
        })
    ));
    assert!(matches!(
        Pca::fit(&x, 3, 1),
        Err(LearnError::InvalidParameter {
            name: "n_components",
            ..
        })
    ));
    let pca = Pca::fit(&x, 1, 1).unwrap();
    let wrong = DenseMatrix::zeros(2, 4);
    assert!(matches!(
        pca.transform(&wrong),
        Err(LearnError::ShapeMismatch { .. })
    ));
    assert!(matches!(
        pca.inverse_transform(&wrong),
        Err(LearnError::ShapeMismatch { .. })
    ));
}
