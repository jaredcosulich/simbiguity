//! Multiple-Flow-Direction (Freeman 1991) contributing-area accumulation for
//! smooth river-width and rendering masks.

use alloc::vec::Vec;

use simbiguity_math::float;

use crate::d8::{D8_DX, D8_DY, D8_INV_DIST};
use crate::priority_flood::ordered_f64_key;

/// Sorts cell indices in `order` from highest `filled` elevation to lowest
/// (ties broken deterministically by ascending cell index) using an in-place
/// heapsort so WASM bridges avoid pulling in std's ~16 KB driftsort.
fn sort_cells_descending(filled: &[f64], order: &mut [u32]) {
    let n = order.len();
    if n < 2 {
        return;
    }
    let comes_before = |a: u32, b: u32| -> bool {
        let ka = ordered_f64_key(filled[a as usize]);
        let kb = ordered_f64_key(filled[b as usize]);
        ka > kb || (ka == kb && a < b)
    };
    let sift_down = |arr: &mut [u32], mut root: usize, len: usize| loop {
        let left = root * 2 + 1;
        if left >= len {
            break;
        }
        let right = left + 1;
        let mut target = root;
        if comes_before(arr[target], arr[left]) {
            target = left;
        }
        if right < len && comes_before(arr[target], arr[right]) {
            target = right;
        }
        if target == root {
            break;
        }
        arr.swap(root, target);
        root = target;
    };
    for start in (0..n / 2).rev() {
        sift_down(order, start, n);
    }
    for end in (1..n).rev() {
        order.swap(0, end);
        sift_down(order, 0, end);
    }
}

/// Computes Multiple-Flow-Direction (MFD, Freeman 1991) contributing cell
/// counts on a pit-free `filled` elevation grid using slope exponent `p`
/// (typically `1.1`).
///
/// Each interior cell distributes its accumulated flow among all strictly
/// lower D8 neighbours in proportion to `slope^p`, producing natural braided
/// fans and smooth river-width masks for rendering.
pub fn compute_mfd_accumulation(
    width: usize,
    height: usize,
    filled: &[f64],
    exponent: f64,
    out: &mut [f64],
) {
    let n = width * height;
    debug_assert_eq!(filled.len(), n);
    debug_assert_eq!(out.len(), n);

    out.fill(1.0);
    if width < 3 || height < 3 {
        return;
    }

    let mut order: Vec<u32> = (0..n as u32).collect();
    sort_cells_descending(filled, &mut order);

    let p = exponent.max(0.1);
    for &idx_u32 in &order {
        let i = idx_u32 as usize;
        let x = i % width;
        let y = i / width;
        if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
            continue;
        }
        let hi = filled[i];
        let mut weights = [0.0f64; 8];
        let mut w_sum = 0.0;
        let mut nbr_indices = [0usize; 8];

        for k in 0..8 {
            let nx = (x as isize + D8_DX[k]) as usize;
            let ny = (y as isize + D8_DY[k]) as usize;
            let ni = ny * width + nx;
            nbr_indices[k] = ni;
            let drop = hi - filled[ni];
            if drop > 0.0 {
                let s = drop * D8_INV_DIST[k];
                let wt = if (p - 1.0).abs() < 1e-9 {
                    s
                } else {
                    float::powf(s, p)
                };
                weights[k] = wt;
                w_sum += wt;
            }
        }

        if w_sum > 0.0 {
            let flow = out[i];
            let inv = flow / w_sum;
            for k in 0..8 {
                if weights[k] > 0.0 {
                    out[nbr_indices[k]] += weights[k] * inv;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `sort_cells_descending` orders negative and positive elevations highest
    /// first, breaks equal-elevation ties by ascending cell index, and handles
    /// 0- and 1-element slices cleanly.
    #[test]
    fn sort_cells_descending_orders_elevations_and_breaks_ties_deterministically() {
        let mut empty: Vec<u32> = vec![];
        sort_cells_descending(&[], &mut empty);
        assert!(empty.is_empty());

        let mut single = vec![0u32];
        sort_cells_descending(&[3.0], &mut single);
        assert_eq!(single, vec![0]);

        let filled = [-5.0, 2.0, 2.0, 10.0, -1.0];
        let mut order: Vec<u32> = (0..5).collect();
        sort_cells_descending(&filled, &mut order);
        assert_eq!(order, vec![3, 1, 2, 4, 0]);
    }

    /// `compute_mfd_accumulation` returns uniform 1.0 on degenerate `< 3×3` and
    /// flat grids, and conserves total cell count across the perimeter for both
    /// `p = 1.0` linear and `p = 1.1` nonlinear slope weighting.
    #[test]
    fn compute_mfd_accumulation_handles_degenerate_linear_and_nonlinear_grids() {
        let mut small_out = vec![0.0; 4];
        compute_mfd_accumulation(2, 2, &[1.0, 2.0, 3.0, 4.0], 1.1, &mut small_out);
        assert_eq!(small_out, vec![1.0; 4]);

        let mut flat_out = vec![0.0; 9];
        compute_mfd_accumulation(3, 3, &[5.0; 9], 1.0, &mut flat_out);
        assert_eq!(flat_out, vec![1.0; 9]);

        let mut peak = vec![0.0; 9];
        peak[4] = 10.0;
        for exponent in [1.0, 1.5] {
            let mut out = vec![0.0; 9];
            compute_mfd_accumulation(3, 3, &peak, exponent, &mut out);
            let edge_sum: f64 = out
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != 4)
                .map(|(_, &v)| v)
                .sum();
            assert!((edge_sum - 9.0).abs() < 1e-12);
        }
    }
}
