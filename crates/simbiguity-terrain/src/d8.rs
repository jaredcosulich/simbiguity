//! D8 steepest-descent grid kernels: single-cell steepest-descent evaluation,
//! full raw D8 scan, local 1-ring receiver updates after Priority-Flood, pit
//! counting, and boundary outlet summation.

use alloc::vec::Vec;

/// Cardinal + diagonal D8 neighbour column offsets `(dx)`.
pub(crate) const D8_DX: [isize; 8] = [-1, 0, 1, -1, 1, -1, 0, 1];
/// Cardinal + diagonal D8 neighbour row offsets `(dy)`.
pub(crate) const D8_DY: [isize; 8] = [-1, -1, -1, 0, 0, 1, 1, 1];
const INV_SQRT_2: f64 = core::f64::consts::FRAC_1_SQRT_2;
const SQRT_2: f64 = core::f64::consts::SQRT_2;
pub(crate) const D8_INV_DIST: [f64; 8] = [
    INV_SQRT_2, 1.0, INV_SQRT_2, 1.0, 1.0, INV_SQRT_2, 1.0, INV_SQRT_2,
];
const D8_DIST: [f64; 8] = [SQRT_2, 1.0, SQRT_2, 1.0, 1.0, SQRT_2, 1.0, SQRT_2];

/// Evaluates steepest-descent D8 receiver `(best_idx, best_dist)` for strictly
/// interior cell `i` in a `w`-column elevation grid using exact `0..8`
/// neighbour tie-break order (`strict >`).
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn steepest_d8_at(w: usize, elev: &[f64], i: usize) -> (usize, f64) {
    let win = &elev[(i - w - 1)..=(i + w + 1)];
    let hi = win[w + 1];

    let mut best_slope = 0.0;
    let mut best_idx = i;
    let mut best_dist = 0.0;

    let s0 = (hi - win[0]) * INV_SQRT_2;
    if s0 > best_slope {
        best_slope = s0;
        best_idx = i - w - 1;
        best_dist = SQRT_2;
    }
    let s1 = hi - win[1];
    if s1 > best_slope {
        best_slope = s1;
        best_idx = i - w;
        best_dist = 1.0;
    }
    let s2 = (hi - win[2]) * INV_SQRT_2;
    if s2 > best_slope {
        best_slope = s2;
        best_idx = i - w + 1;
        best_dist = SQRT_2;
    }
    let s3 = hi - win[w];
    if s3 > best_slope {
        best_slope = s3;
        best_idx = i - 1;
        best_dist = 1.0;
    }
    let s4 = hi - win[w + 2];
    if s4 > best_slope {
        best_slope = s4;
        best_idx = i + 1;
        best_dist = 1.0;
    }
    let s5 = (hi - win[2 * w]) * INV_SQRT_2;
    if s5 > best_slope {
        best_slope = s5;
        best_idx = i + w - 1;
        best_dist = SQRT_2;
    }
    let s6 = hi - win[2 * w + 1];
    if s6 > best_slope {
        best_slope = s6;
        best_idx = i + w;
        best_dist = 1.0;
    }
    let s7 = (hi - win[2 * w + 2]) * INV_SQRT_2;
    if s7 > best_slope {
        best_idx = i + w + 1;
        best_dist = SQRT_2;
    }

    (best_idx, best_dist)
}

/// Computes steepest-descent D8 receivers directly on `elev`, appending every
/// interior pit cell index to `raw_pits` and returning the number of interior
/// pits (interior cells with no strictly lower neighbour).
pub(crate) fn compute_raw_d8_receivers(
    width: usize,
    height: usize,
    elev: &[f64],
    receiver: &mut [u32],
    receiver_dist: &mut [f64],
    raw_pits: &mut Vec<u32>,
) -> usize {
    let w = width;
    let h = height;
    raw_pits.clear();

    // Top and bottom boundary rows are outlets.
    for x in 0..w {
        receiver[x] = x as u32;
        receiver_dist[x] = 0.0;
        let b = (h - 1) * w + x;
        receiver[b] = b as u32;
        receiver_dist[b] = 0.0;
    }

    for y in 1..h.saturating_sub(1) {
        let row = y * w;
        // Left and right boundary columns are outlets.
        receiver[row] = row as u32;
        receiver_dist[row] = 0.0;
        let right = row + (w - 1);
        receiver[right] = right as u32;
        receiver_dist[right] = 0.0;

        for x in 1..w.saturating_sub(1) {
            let i = row + x;
            let (best_idx, best_dist) = steepest_d8_at(w, elev, i);
            if best_idx == i {
                raw_pits.push(i as u32);
            }
            receiver[i] = best_idx as u32;
            receiver_dist[i] = best_dist;
        }
    }

    raw_pits.len()
}

/// Recomputes D8 steepest-descent receivers on `elev` only for cells in
/// `raised_cells` and their interior 8-neighbours, returning the number of
/// remaining interior pits. Cells outside this 1-ring neighbourhood had neither
/// their own elevation nor any neighbour's elevation changed by Priority-Flood,
/// so their raw receivers remain bit-for-bit exact.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn update_receivers_near_raised(
    width: usize,
    height: usize,
    elev: &[f64],
    raised_cells: &[u32],
    visited: &mut [u8],
    receiver: &mut [u32],
    receiver_dist: &mut [f64],
) -> usize {
    const MARK_UPDATED: u8 = 0xFF;
    let w = width;
    let last_row_start = (height - 1) * w;
    let mut remaining_pits = 0usize;

    // Every cell in `raised_cells` is strictly interior (perimeter cells are
    // never raised by Priority-Flood), so its 8 neighbours are always in bounds.
    for &r_u32 in raised_cells {
        let r = r_u32 as usize;
        let candidates = [
            r,
            r - w - 1,
            r - w,
            r - w + 1,
            r - 1,
            r + 1,
            r + w - 1,
            r + w,
            r + w + 1,
        ];
        for i in candidates {
            if visited[i] == MARK_UPDATED {
                continue;
            }
            visited[i] = MARK_UPDATED;
            if i < w || i >= last_row_start {
                continue;
            }
            let x = i % w;
            if x == 0 || x + 1 == w {
                continue;
            }

            let (best_idx, best_dist) = steepest_d8_at(w, elev, i);
            if best_idx == i {
                remaining_pits += 1;
            }
            receiver[i] = best_idx as u32;
            receiver_dist[i] = best_dist;
        }
    }

    remaining_pits
}

/// Counts interior pits in an elevation grid: interior cells that have no
/// strictly lower D8 neighbour. After Priority-Flood, this is guaranteed to
/// return `0`.
pub fn count_pits(width: usize, height: usize, elev: &[f64]) -> usize {
    if width < 3 || height < 3 || elev.len() != width * height {
        return 0;
    }
    let mut pits = 0usize;
    for y in 1..(height - 1) {
        let row = y * width;
        for x in 1..(width - 1) {
            let i = row + x;
            let hi = elev[i];
            let has_lower = elev[i - width - 1] < hi
                || elev[i - width] < hi
                || elev[i - width + 1] < hi
                || elev[i - 1] < hi
                || elev[i + 1] < hi
                || elev[i + width - 1] < hi
                || elev[i + width] < hi
                || elev[i + width + 1] < hi;
            if !has_lower {
                pits += 1;
            }
        }
    }
    pits
}

/// Sums D8 flow accumulation over all perimeter boundary outlet cells.
/// For any pit-free drainage network this equals `(width * height) as f64`.
pub fn boundary_outlet_sum(width: usize, height: usize, area_cells: &[f64]) -> f64 {
    let mut total = 0.0;
    for y in 0..height {
        for x in 0..width {
            if x == 0 || y == 0 || x + 1 == width || y + 1 == height {
                total += area_cells[y * width + x];
            }
        }
    }
    total
}

/// D8 step distance multiplier (`1.0` or `√2`) for neighbour slot `k` (`0..8`).
#[inline]
pub const fn d8_distance_factor(k: usize) -> f64 {
    D8_DIST[k]
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    /// `steepest_d8_at` returns self for flat pits, breaks exact slope ties in
    /// `0..8` neighbour order, and chooses steeper diagonal drops over shallower
    /// cardinal drops.
    #[test]
    fn steepest_d8_at_handles_pits_ties_and_diagonals() {
        let flat = vec![5.0; 9];
        assert_eq!(steepest_d8_at(3, &flat, 4), (4, 0.0));

        // Equal cardinal drops at north (idx 1) and west (idx 3) -> north wins by 0..8 order.
        let mut tie = vec![10.0; 9];
        tie[1] = 8.0;
        tie[3] = 8.0;
        assert_eq!(steepest_d8_at(3, &tie, 4), (1, 1.0));

        // Diagonal drop at NW (idx 0) steeper than cardinal drop at N (idx 1).
        let mut diag = vec![10.0; 9];
        diag[0] = 5.0; // slope = 5 / sqrt(2) ~= 3.535
        diag[1] = 7.0; // slope = 3.0
        assert_eq!(steepest_d8_at(3, &diag, 4), (0, SQRT_2));
    }

    /// `update_receivers_near_raised` produces receivers and step lengths
    /// bit-identical to a full `compute_raw_d8_receivers` scan after raising
    /// interior cells, including perimeter-adjacent raised cells and empty lists.
    #[test]
    fn update_receivers_near_raised_matches_full_scan_after_pit_raise() {
        let (w, h) = (5, 5);
        let mut raw = vec![10.0; w * h];
        for x in 0..w {
            raw[x] = 5.0;
            raw[(h - 1) * w + x] = 5.0;
        }
        for y in 0..h {
            raw[y * w] = 5.0;
            raw[y * w + (w - 1)] = 5.0;
        }
        // Center cell (2,2) is a pit surrounded by 10.0; (1,1) is a perimeter-adjacent pit (< 5.0).
        raw[12] = 2.0;
        raw[6] = 1.0;

        let mut rec_inc = vec![0u32; w * h];
        let mut dist_inc = vec![0.0; w * h];
        let mut raw_pits_buf = Vec::new();
        assert_eq!(
            compute_raw_d8_receivers(w, h, &raw, &mut rec_inc, &mut dist_inc, &mut raw_pits_buf),
            1
        ); // (1,1) is the global minimum; (2,2) drains to (1,1)

        // Empty raised list leaves receivers untouched and returns 0 remaining pits.
        let mut visited = vec![0u8; w * h];
        assert_eq!(
            update_receivers_near_raised(
                w,
                h,
                &raw,
                &[],
                &mut visited,
                &mut rec_inc,
                &mut dist_inc
            ),
            0
        );

        // Raise both pits slightly above their spillways and run local 1-ring update.
        let mut filled = raw;
        filled[12] = 10.01;
        filled[6] = 10.02;
        visited.fill(0);
        let rem = update_receivers_near_raised(
            w,
            h,
            &filled,
            &[12, 6],
            &mut visited,
            &mut rec_inc,
            &mut dist_inc,
        );

        let mut rec_full = vec![0u32; w * h];
        let mut dist_full = vec![0.0; w * h];
        let full_pits = compute_raw_d8_receivers(
            w,
            h,
            &filled,
            &mut rec_full,
            &mut dist_full,
            &mut raw_pits_buf,
        );
        assert_eq!(rem, full_pits);
        assert_eq!(rec_inc, rec_full);
        assert_eq!(dist_inc, dist_full);
    }

    /// Verifies `d8_distance_factor` returns 1.0 for cardinal neighbours and
    /// √2 for diagonal neighbours across all eight D8 slots.
    #[test]
    fn d8_distance_factor_matches_cardinal_and_diagonal_steps() {
        let f: fn(usize) -> f64 = d8_distance_factor;
        let mut cardinals = 0;
        let mut diagonals = 0;
        for k in 0..8 {
            let d = core::hint::black_box(f)(k);
            if (d - 1.0).abs() < 1e-12 {
                cardinals += 1;
            } else if (d - core::f64::consts::SQRT_2).abs() < 1e-12 {
                diagonals += 1;
            } else {
                panic!("unexpected D8 distance {d} at slot {k}");
            }
        }
        assert_eq!(cardinals, 4);
        assert_eq!(diagonals, 4);
    }
}
