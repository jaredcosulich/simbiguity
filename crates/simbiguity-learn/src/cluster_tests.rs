use super::*;
use simbiguity_core::Rng;
use simbiguity_math::mat::DenseMatrix;

/// K-means++ achieves exact purity 1.0 on three well-separated seeded clusters.
#[test]
fn kmeans_finds_separated_clusters() {
    let centers = [[-8.0, -8.0], [0.0, 9.0], [9.0, -4.0]];
    let mut rng = Rng::new(42);
    let mut data = Vec::with_capacity(90 * 2);
    let mut labels = Vec::with_capacity(90);
    for (cls, &[cx, cy]) in centers.iter().enumerate() {
        for _ in 0..30 {
            data.push(cx + rng.normal() * 0.4);
            data.push(cy + rng.normal() * 0.4);
            labels.push(cls);
        }
    }
    let x = DenseMatrix::from_row_major(90, 2, data).unwrap();
    let km = KMeans::fit(&x, 3, 50, 123).unwrap();
    let assignments = km.assign(&x).unwrap();
    assert_eq!(km.assign_one(x.row(0)).unwrap(), assignments[0]);
    assert!(matches!(
        km.assign_one(&[0.0]),
        Err(LearnError::ShapeMismatch { .. })
    ));
    let purity = cluster_purity(&assignments, &labels).unwrap();
    assert_eq!(purity, 1.0, "expected exact purity 1.0, got {purity}");
    assert!(km.iterations() >= 1);
    assert!(km.inertia(&x).unwrap() > 0.0);
}

/// Multi-level residual vector quantisation strictly reduces reconstruction MSE
/// with every additional codebook level.
#[test]
fn rvq_levels_reduce_error() {
    let mut rng = Rng::new(77);
    let n = 120usize;
    let d = 6usize;
    let mut data = Vec::with_capacity(n * d);
    for _ in 0..n {
        for _ in 0..d {
            data.push(rng.normal() * 1.5);
        }
    }
    let x = DenseMatrix::from_row_major(n, d, data).unwrap();
    let rvq = ResidualVectorQuantizer::fit(&x, 4, 6, 30, 42).unwrap();
    assert_eq!(rvq.levels(), 4);
    assert_eq!(rvq.codebooks().len(), 4);

    let mses = rvq.level_mse(&x).unwrap();
    assert_eq!(mses.len(), 4);
    for i in 0..3 {
        assert!(
            mses[i + 1] < mses[i],
            "RVQ error must strictly decrease: level {} ({}) vs level {} ({})",
            i + 1,
            mses[i],
            i + 2,
            mses[i + 1]
        );
    }

    let rec = rvq.reconstruct(&x, 4).unwrap();
    assert_eq!(rec.rows(), n);
    assert_eq!(rec.cols(), d);
}

/// K-means++ and RVQ produce bit-identical centroids and codes when given the same seed.
#[test]
fn clustering_and_rvq_are_deterministic() {
    let mut rng = Rng::new(5);
    let data: Vec<f64> = (0..60).map(|_| rng.normal()).collect();
    let x = DenseMatrix::from_row_major(20, 3, data).unwrap();

    let km1 = KMeans::fit(&x, 4, 25, 99).unwrap();
    let km2 = KMeans::fit(&x, 4, 25, 99).unwrap();
    assert_eq!(km1, km2);

    let rvq1 = ResidualVectorQuantizer::fit(&x, 3, 4, 20, 99).unwrap();
    let rvq2 = ResidualVectorQuantizer::fit(&x, 3, 4, 20, 99).unwrap();
    assert_eq!(rvq1, rvq2);
}

/// Clustering and RVQ validate empty inputs, invalid k/levels, and dimension mismatches.
#[test]
fn cluster_error_paths() {
    let empty = DenseMatrix::zeros(0, 2);
    assert!(matches!(
        KMeans::fit(&empty, 1, 10, 1),
        Err(LearnError::EmptyData { .. })
    ));
    let x = DenseMatrix::from_row_major(3, 2, alloc::vec![0.0, 0.0, 1.0, 1.0, 2.0, 2.0]).unwrap();
    assert!(matches!(
        KMeans::fit(&x, 0, 10, 1),
        Err(LearnError::InvalidParameter { name: "k", .. })
    ));
    assert!(matches!(
        KMeans::fit(&x, 4, 10, 1),
        Err(LearnError::InvalidParameter { name: "k", .. })
    ));
    assert!(matches!(
        KMeans::fit(&x, 2, 0, 1),
        Err(LearnError::InvalidParameter {
            name: "max_iters",
            ..
        })
    ));
    assert!(matches!(
        ResidualVectorQuantizer::fit(&x, 0, 2, 10, 1),
        Err(LearnError::InvalidParameter { name: "levels", .. })
    ));
    assert!(matches!(
        cluster_purity(&[0, 1], &[0]),
        Err(LearnError::ShapeMismatch { .. })
    ));
    let centroids = DenseMatrix::from_row_major(1, 2, alloc::vec![0.0, 0.0]).unwrap();
    assert_eq!(farthest_point_index(&x, &centroids, &[0, 0, 0]), 2);
}
