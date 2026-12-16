use alloc::format;
use alloc::vec::Vec;

use simbiguity_math::Vec2;

use super::{
    from_fn, from_vec_fn, rasterize, rasterize_vector, ConstantField2, ConstantVector2, FieldError,
    GridField2, ScalarField2, VectorField2, VectorGrid2,
};

/// Verifies GridField2 returns values[row * width + col] bit-for-bit at every
/// cell centre ((col + 0.5) * dx, (row + 0.5) * dx) so cell-centred round-trips
/// never drift.
#[test]
fn grid_field_samples_cell_centres_exactly() {
    let width = 3;
    let height = 2;
    let dx = 10.0;
    let values = [1.25, -3.5, 42.0, 0.0, 7.75, 100.125];
    let grid = GridField2::new(width, height, dx, &values).expect("valid 3x2 grid");
    assert_eq!(grid.width(), width);
    assert_eq!(grid.height(), height);
    assert_eq!(grid.cell_size_m(), dx);
    assert_eq!(grid.values(), &values);

    let mut bit_diffs = 0usize;
    for row in 0..height {
        for col in 0..width {
            let c = grid.cell_centre(col, row);
            assert_eq!(c.x, (col as f64 + 0.5) * dx);
            assert_eq!(c.y, (row as f64 + 0.5) * dx);
            let got = grid.sample(c.x, c.y);
            let expected = values[row * width + col];
            if got.to_bits() != expected.to_bits() {
                bit_diffs += 1;
            }
        }
    }
    assert_eq!(
        bit_diffs, 0,
        "cell centre lookups must match slice entries bit-for-bit"
    );
}

/// Verifies bilinear interpolation at the midpoint of four cell centres on a
/// 2x2 grid [1, 2, 3, 4] equals their exact mean 2.5 within 1e-12.
#[test]
fn grid_field_bilinear_midpoint() {
    let values = [1.0, 2.0, 3.0, 4.0];
    let dx = 10.0;
    let grid = GridField2::new(2, 2, dx, &values).expect("valid 2x2 grid");
    let mid = grid.sample(dx, dx);
    assert!(
        (mid - 2.5).abs() <= 1e-12,
        "expected midpoint 2.5 ± 1e-12, got {mid}"
    );
    // Horizontal midpoint between (5, 5)=1.0 and (15, 5)=2.0.
    assert!((grid.sample(10.0, 5.0) - 1.5).abs() <= 1e-12);
    // Vertical midpoint between (5, 5)=1.0 and (5, 15)=3.0.
    assert!((grid.sample(5.0, 10.0) - 2.0).abs() <= 1e-12);
}

/// Verifies GridField2::new rejects a backing slice whose length does not equal
/// width * height with FieldError::LengthMismatch.
#[test]
fn grid_field_rejects_length_mismatch() {
    let short = [1.0, 2.0, 3.0, 4.0, 5.0];
    let err = GridField2::new(3, 2, 10.0, &short).expect_err("length mismatch must fail");
    assert_eq!(
        err,
        FieldError::LengthMismatch {
            expected: 6,
            actual: 5,
        }
    );
    assert!(format!("{err}").contains("expected 6, got 5"));
}

/// Verifies rasterize(GridField2(v)) reproduces the backing slice bit-for-bit,
/// confirming grid-to-field-to-slice conversions are lossless.
#[test]
fn rasterize_round_trips_grid() {
    let width = 5;
    let height = 4;
    let dx = 7.5;
    let values: Vec<f64> = (0..(width * height))
        .map(|i| (i as f64 * 1.375) - 6.25)
        .collect();
    let grid = GridField2::new(width, height, dx, &values).expect("valid 5x4 grid");
    let round_trip = rasterize(&grid, width, height, dx);
    assert_eq!(round_trip.len(), values.len());
    let bit_diffs = values
        .iter()
        .zip(round_trip.iter())
        .filter(|(a, b)| a.to_bits() != b.to_bits())
        .count();
    assert_eq!(
        bit_diffs, 0,
        "rasterize must round-trip GridField2 bit-for-bit"
    );
}

/// Verifies GridField2 clamps out-of-bounds world coordinates to edge cell centres
/// and rejects zero dimensions, non-positive or non-finite cell size, and overflow.
#[test]
fn grid_field_clamps_outside_domain_and_validates_dimensions() {
    let values = [10.0, 20.0, 30.0, 40.0];
    let grid = GridField2::new(2, 2, 4.0, &values).expect("valid 2x2 grid");
    assert_eq!(grid.sample(-100.0, -50.0), 10.0);
    assert_eq!(grid.sample(100.0, -50.0), 20.0);
    assert_eq!(grid.sample(-100.0, 100.0), 30.0);
    assert_eq!(grid.sample(100.0, 100.0), 40.0);

    let err_zero_w = GridField2::new(0, 2, 1.0, &[]).expect_err("zero width must fail");
    assert_eq!(
        err_zero_w,
        FieldError::InvalidDimensions {
            width: 0,
            height: 2,
        }
    );
    assert!(format!("{err_zero_w}").contains("0x2"));

    let err_overflow =
        GridField2::new(usize::MAX, 2, 1.0, &[]).expect_err("dimension overflow must fail");
    assert_eq!(
        err_overflow,
        FieldError::InvalidDimensions {
            width: usize::MAX,
            height: 2,
        }
    );

    for bad_dx in [0.0, -2.0, f64::NAN, f64::INFINITY] {
        let err = GridField2::new(1, 1, bad_dx, &[1.0]).expect_err("invalid cell size must fail");
        match err {
            FieldError::InvalidCellSize { .. } => {
                assert!(format!("{err}").contains("cell_size_m"));
            }
            other => panic!("expected InvalidCellSize, got {other:?}"),
        }
    }
}

/// Verifies VectorGrid2 validates both component slices, samples bilinearly,
/// exposes metadata accessors, and round-trips bit-for-bit through rasterize_vector.
#[test]
fn vector_grid_samples_bilinear_and_round_trips_rasterize_vector() {
    let xs = [1.0, 3.0, 5.0, 7.0];
    let zs = [-2.0, -4.0, -6.0, -8.0];
    let grid = VectorGrid2::new(2, 2, 10.0, &xs, &zs).expect("valid 2x2 vector grid");
    assert_eq!(grid.width(), 2);
    assert_eq!(grid.height(), 2);
    assert_eq!(grid.cell_size_m(), 10.0);
    assert_eq!(grid.x_values(), &xs);
    assert_eq!(grid.z_values(), &zs);
    assert_eq!(grid.cell_centre(1, 0), Vec2::new(15.0, 5.0));

    let mid = grid.sample(10.0, 10.0);
    assert!((mid.x - 4.0).abs() <= 1e-12);
    assert!((mid.y - (-5.0)).abs() <= 1e-12);

    let (rt_x, rt_z) = rasterize_vector(&grid, 2, 2, 10.0);
    assert_eq!(rt_x, xs);
    assert_eq!(rt_z, zs);

    assert_eq!(
        VectorGrid2::new(2, 2, 10.0, &[1.0], &zs).expect_err("short x slice must fail"),
        FieldError::LengthMismatch {
            expected: 4,
            actual: 1,
        }
    );
    assert_eq!(
        VectorGrid2::new(2, 2, 10.0, &xs, &[1.0, 2.0]).expect_err("short z slice must fail"),
        FieldError::LengthMismatch {
            expected: 4,
            actual: 2,
        }
    );
}

/// Verifies ConstantField2, ConstantVector2, from_fn, and from_vec_fn evaluate
/// deterministically across world coordinates and feed rasterize helpers.
#[test]
fn constant_and_closure_fields_evaluate_at_world_coords() {
    let c_scalar = ConstantField2(3.25);
    assert_eq!(c_scalar.sample(0.0, 0.0), 3.25);
    assert_eq!(c_scalar.sample(-99.0, 42.5), 3.25);
    assert_eq!(rasterize(&c_scalar, 2, 2, 5.0), [3.25; 4]);

    let c_vec = ConstantVector2(Vec2::new(4.0, -1.5));
    assert_eq!(c_vec.sample(12.0, 34.0), Vec2::new(4.0, -1.5));
    let (vx, vz) = rasterize_vector(&c_vec, 2, 1, 5.0);
    assert_eq!(vx, [4.0, 4.0]);
    assert_eq!(vz, [-1.5, -1.5]);

    let slope = from_fn(|x, z| 0.5 * x - 0.25 * z);
    assert!((slope.sample(10.0, 4.0) - 4.0).abs() <= 1e-12);

    let swirl = from_vec_fn(|x, z| Vec2::new(-z, x));
    assert_eq!(swirl.sample(3.0, 7.0), Vec2::new(-7.0, 3.0));
}
