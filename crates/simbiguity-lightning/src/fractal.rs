//! Box-counting fractal dimension estimation for 2D and 3D discharge patterns.
//!
//! Measures the Minkowski–Bouligand (box-counting) dimension
//! `D = lim_{s -> 0} ln N(s) / ln(1 / s)` via ordinary least squares over
//! dyadic box sizes `s = 1, 2, 4, 8, ...` within the cluster's scaling range.

use alloc::vec::Vec;
use simbiguity_math::float;

use crate::error::LightningError;

/// Result of a box-counting fractal dimension fit.
#[derive(Debug, Clone, PartialEq)]
pub struct BoxCountResult {
    /// Estimated box-counting fractal dimension `D`.
    pub dimension: f64,
    /// Coefficient of determination (`R²`) of the log-log linear regression.
    pub r_squared: f64,
    /// Dyadic box sizes `s` (in grid cells) included in the fit.
    pub box_sizes: Vec<usize>,
    /// Number of occupied boxes `N(s)` at each size.
    pub box_counts: Vec<usize>,
}

/// Estimates the 2D box-counting fractal dimension of a set of occupied lattice cells.
///
/// Evaluates the Minkowski–Bouligand covering number `N(s)` by minimizing over
/// shifted grid origins at each box size `s`, eliminating fixed-grid boundary
/// overcounting, and fits `ln N(s) = a + D · ln(1 / s)` across the interior
/// scaling range.
pub fn box_counting_dimension_2d(cells: &[[usize; 2]]) -> Result<BoxCountResult, LightningError> {
    if cells.len() < 4 {
        return Err(LightningError::InsufficientFractalData {
            cell_count: cells.len(),
        });
    }

    let mut min_x = usize::MAX;
    let mut max_x = 0usize;
    let mut min_y = usize::MAX;
    let mut max_y = 0usize;
    for &[x, y] in cells {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
    }

    let span_x = max_x - min_x + 1;
    let span_y = max_y - min_y + 1;
    let span = span_x.max(span_y);
    let min_span = span_x.min(span_y);
    let fill_ratio = cells.len() as f64 / (span_x * span_y) as f64;

    // Select the self-similar scaling window:
    // - Compact clusters (fill_ratio >= 0.55, e.g. Eden η = 0 or solid shapes) have no 1-cell
    //   filament cutoff, so start at s = 1 and stop inside the bulk to avoid rim overcounting.
    // - Branching fractals (fill_ratio < 0.55, large 2D span) exhibit a 1-cell lattice
    //   thickness crossover at s = 1..3, so fit the inertial scaling range above the lattice cutoff.
    let (min_box, max_box) = if fill_ratio >= 0.55 || min_span < 32 {
        (1usize, (min_span / 12).max(span / 10).max(2))
    } else {
        let lo = (min_span / 28).max(4);
        let hi = (min_span / 4).max(lo * 3);
        (lo, hi)
    };

    let mut box_sizes = Vec::new();
    let mut box_counts = Vec::new();
    let mut keys: Vec<u64> = Vec::with_capacity(cells.len());

    let candidates: &[usize] = &[1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48];

    for &s in candidates {
        if s < min_box {
            continue;
        }
        if s > max_box {
            break;
        }
        let shifts = s.min(4);
        let mut best = usize::MAX;
        for sx in 0..shifts {
            let ox = (sx * s) / shifts;
            for sy in 0..shifts {
                let oy = (sy * s) / shifts;
                keys.clear();
                for &[x, y] in cells {
                    let bx = ((x - min_x + ox) / s) as u64;
                    let by = ((y - min_y + oy) / s) as u64;
                    keys.push((bx << 32) | by);
                }
                keys.sort_unstable();
                keys.dedup();
                if keys.len() < best {
                    best = keys.len();
                }
            }
        }
        if best > 2 && best < usize::MAX {
            box_sizes.push(s);
            box_counts.push(best);
        }
    }

    fit_log_log_slope(box_sizes, box_counts, cells.len())
}

/// Estimates the 3D box-counting fractal dimension of a set of occupied lattice cells.
pub fn box_counting_dimension_3d(cells: &[[usize; 3]]) -> Result<BoxCountResult, LightningError> {
    if cells.len() < 4 {
        return Err(LightningError::InsufficientFractalData {
            cell_count: cells.len(),
        });
    }

    let mut min_x = usize::MAX;
    let mut max_x = 0usize;
    let mut min_y = usize::MAX;
    let mut max_y = 0usize;
    let mut min_z = usize::MAX;
    let mut max_z = 0usize;
    for &[x, y, z] in cells {
        min_x = min_x.min(x);
        max_x = max_x.max(x);
        min_y = min_y.min(y);
        max_y = max_y.max(y);
        min_z = min_z.min(z);
        max_z = max_z.max(z);
    }

    let span = (max_x - min_x + 1)
        .max(max_y - min_y + 1)
        .max(max_z - min_z + 1);
    let max_box = (span / 4).max(2);

    let mut box_sizes = Vec::new();
    let mut box_counts = Vec::new();
    let mut keys: Vec<u64> = Vec::with_capacity(cells.len());

    let mut s = 1usize;
    while s <= max_box {
        keys.clear();
        for &[x, y, z] in cells {
            let bx = ((x - min_x) / s) as u64;
            let by = ((y - min_y) / s) as u64;
            let bz = ((z - min_z) / s) as u64;
            // Pack three 21-bit box coordinates (supports grids up to 2M cells per axis).
            keys.push((bx << 42) | (by << 21) | bz);
        }
        keys.sort_unstable();
        keys.dedup();
        let count = keys.len();
        if count > 1 {
            box_sizes.push(s);
            box_counts.push(count);
        }
        s = s.saturating_mul(2);
        if s == 0 {
            break;
        }
    }

    fit_log_log_slope(box_sizes, box_counts, cells.len())
}

/// Fits `ln N(s) = a + D * ln(1 / s)` via ordinary least squares.
fn fit_log_log_slope(
    box_sizes: Vec<usize>,
    box_counts: Vec<usize>,
    cell_count: usize,
) -> Result<BoxCountResult, LightningError> {
    let n = box_sizes.len();
    if n < 2 {
        return Err(LightningError::InsufficientFractalData { cell_count });
    }

    let mut xs = Vec::with_capacity(n);
    let mut ys = Vec::with_capacity(n);
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;

    for i in 0..n {
        let x = -float::ln(box_sizes[i] as f64);
        let y = float::ln(box_counts[i] as f64);
        xs.push(x);
        ys.push(y);
        sum_x += x;
        sum_y += y;
    }

    let mean_x = sum_x / n as f64;
    let mean_y = sum_y / n as f64;

    let mut sxx = 0.0;
    let mut sxy = 0.0;
    let mut syy = 0.0;
    for i in 0..n {
        let dx = xs[i] - mean_x;
        let dy = ys[i] - mean_y;
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
    }

    if sxx <= 0.0 {
        return Err(LightningError::InsufficientFractalData { cell_count });
    }

    let dimension = sxy / sxx;
    let intercept = mean_y - dimension * mean_x;
    let mut ss_res = 0.0;
    for i in 0..n {
        let pred = intercept + dimension * xs[i];
        let diff = ys[i] - pred;
        ss_res += diff * diff;
    }
    let r_squared = if syy > 0.0 {
        float::clamp_f64(1.0 - ss_res / syy, 0.0, 1.0)
    } else {
        1.0
    };

    Ok(BoxCountResult {
        dimension,
        r_squared,
        box_sizes,
        box_counts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that a solid 64x64 lattice square yields a 2D box-counting dimension near 2.0.
    #[test]
    fn filled_square_has_dimension_near_two() {
        let mut cells = Vec::new();
        for y in 0..64 {
            for x in 0..64 {
                cells.push([x, y]);
            }
        }
        let res = box_counting_dimension_2d(&cells).expect("filled square fit");
        assert!(
            (res.dimension - 2.0).abs() <= 0.05,
            "expected D ≈ 2.0, got {:.3}",
            res.dimension
        );
        assert!(res.r_squared > 0.99);
    }

    /// Verifies that a 1-cell-wide line of 64 cells yields a 2D box-counting dimension near 1.0.
    #[test]
    fn straight_line_has_dimension_near_one() {
        let cells: Vec<[usize; 2]> = (0..64).map(|x| [x, 10]).collect();
        let res = box_counting_dimension_2d(&cells).expect("line fit");
        assert!(
            (res.dimension - 1.0).abs() <= 0.05,
            "expected D ≈ 1.0, got {:.3}",
            res.dimension
        );
    }

    /// Verifies that a solid 16x16x16 lattice cube yields a 3D box-counting dimension near 3.0.
    #[test]
    fn filled_cube_3d_has_dimension_near_three() {
        let mut cells = Vec::new();
        for z in 0..16 {
            for y in 0..16 {
                for x in 0..16 {
                    cells.push([x, y, z]);
                }
            }
        }
        let res = box_counting_dimension_3d(&cells).expect("cube 3d fit");
        assert!(
            (res.dimension - 3.0).abs() <= 0.1,
            "expected 3D D ≈ 3.0, got {:.3}",
            res.dimension
        );
    }

    /// Verifies that too few occupied cells returns InsufficientFractalData instead of panicking.
    #[test]
    fn insufficient_cells_returns_error() {
        assert_eq!(
            box_counting_dimension_2d(&[[0, 0], [1, 1]]).unwrap_err(),
            LightningError::InsufficientFractalData { cell_count: 2 }
        );
        assert_eq!(
            box_counting_dimension_3d(&[[0, 0, 0]]).unwrap_err(),
            LightningError::InsufficientFractalData { cell_count: 1 }
        );
    }
}
