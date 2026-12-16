//! Active-queue D8 angle-of-repose avalanching and steepest-descent slope
//! measurement for aeolian heightfields.

use alloc::vec::Vec;

use simbiguity_math::float::{atan, tan};

use crate::werner::{map_coord, BoundaryMode};

const D8_OFFSETS: [(isize, isize, bool); 8] = [
    (-1, -1, true),
    (0, -1, false),
    (1, -1, true),
    (-1, 0, false),
    (1, 0, false),
    (-1, 1, true),
    (0, 1, false),
    (1, 1, true),
];

/// Seeds the initial active queue for [`relax_repose`].
fn seed_active_queue(
    nx: usize,
    nz: usize,
    boundary: BoundaryMode,
    sand: &[f64],
    active_cells: &mut Vec<usize>,
    in_active: &mut [u8],
) {
    // Also enqueue immediate neighbours of modified cells (a cell that lost
    // sand may leave an uphill neighbour over-steepened).
    let base_len = active_cells.len();
    for pos in 0..base_len {
        let idx = active_cells[pos];
        let ix = idx % nx;
        let iz = idx / nx;
        if ix > 0 && ix + 1 < nx && iz > 0 && iz + 1 < nz {
            let nbrs = [
                idx - nx - 1,
                idx - nx,
                idx - nx + 1,
                idx - 1,
                idx + 1,
                idx + nx - 1,
                idx + nx,
                idx + nx + 1,
            ];
            for ni in nbrs {
                if sand[ni] > 1e-12 && in_active[ni] == 0 {
                    in_active[ni] = 1;
                    active_cells.push(ni);
                }
            }
        } else {
            let ix_i = ix as isize;
            let iz_i = iz as isize;
            for &(dx, dz, _) in &D8_OFFSETS {
                if let Some(ni) = map_coord(ix_i + dx, iz_i + dz, nx, nz, boundary) {
                    if sand[ni] > 1e-12 && in_active[ni] == 0 {
                        in_active[ni] = 1;
                        active_cells.push(ni);
                    }
                }
            }
        }
    }
}

/// Fast-rejects and relaxes a single interior cell `idx` (`0 < ix < nx - 1`,
/// `0 < iz < nz - 1`) with direct index arithmetic and zero modulo divisions.
#[allow(clippy::too_many_arguments)]
#[inline]
fn relax_interior_cell(
    idx: usize,
    nx: usize,
    crit_card: f64,
    crit_diag: f64,
    tol: f64,
    bedrock: &[f64],
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) {
    let h_loose = sand[idx];
    if h_loose <= 1e-12 {
        return;
    }
    let hi = bedrock[idx] + h_loose;
    let card_thresh = hi - (crit_card + tol);
    let diag_thresh = hi - (crit_diag + tol);

    let i_l = idx - 1;
    let i_r = idx + 1;
    let i_u = idx - nx;
    let i_d = idx + nx;
    let i_ul = i_u - 1;
    let i_ur = i_u + 1;
    let i_dl = i_d - 1;
    let i_dr = i_d + 1;

    let h_l = bedrock[i_l] + sand[i_l];
    let h_r = bedrock[i_r] + sand[i_r];
    let h_u = bedrock[i_u] + sand[i_u];
    let h_d = bedrock[i_d] + sand[i_d];
    let min_card = h_l.min(h_r).min(h_u.min(h_d));

    let h_ul = bedrock[i_ul] + sand[i_ul];
    let h_ur = bedrock[i_ur] + sand[i_ur];
    let h_dl = bedrock[i_dl] + sand[i_dl];
    let h_dr = bedrock[i_dr] + sand[i_dr];
    let min_diag = h_ul.min(h_ur).min(h_dl.min(h_dr));

    // Common case (~99.9% of cells): no neighbour exceeds angle of repose.
    if min_card >= card_thresh && min_diag >= diag_thresh {
        return;
    }

    let cands = [
        (i_ul, hi - h_ul - crit_diag),
        (i_u, hi - h_u - crit_card),
        (i_ur, hi - h_ur - crit_diag),
        (i_l, hi - h_l - crit_card),
        (i_r, hi - h_r - crit_card),
        (i_dl, hi - h_dl - crit_diag),
        (i_d, hi - h_d - crit_card),
        (i_dr, hi - h_dr - crit_diag),
    ];

    let mut nbr_idx = [0usize; 8];
    let mut excess = [0.0f64; 8];
    let mut count = 0usize;
    let mut total_excess = 0.0;
    let mut max_excess = 0.0;

    for (ni, ex) in cands {
        if ex > tol {
            nbr_idx[count] = ni;
            excess[count] = ex;
            count += 1;
            total_excess += ex;
            if ex > max_excess {
                max_excess = ex;
            }
        }
    }

    if count == 0 || total_excess <= tol {
        return;
    }

    let moved = (0.5 * max_excess).min(h_loose);
    let scale = moved / total_excess;
    let mut actual_moved = 0.0;
    for k in 0..count {
        let share = excess[k] * scale;
        let ni = nbr_idx[k];
        sand[ni] += share;
        actual_moved += share;
        if in_active[ni] == 0 {
            in_active[ni] = 1;
            next_active.push(ni);
        }
    }
    let rem = sand[idx] - actual_moved;
    sand[idx] = if rem < 0.0 { 0.0 } else { rem };

    if sand[idx] > 1e-12 && in_active[idx] == 0 {
        in_active[idx] = 1;
        next_active.push(idx);
    }
    for (ni, _) in cands {
        if sand[ni] > 1e-12 && in_active[ni] == 0 {
            in_active[ni] = 1;
            next_active.push(ni);
        }
    }
}

/// Relaxes a single over-steepened cell `idx` toward its D8 neighbours,
/// pushing any affected cells into `next_active`.
#[allow(clippy::too_many_arguments)]
fn relax_cell(
    idx: usize,
    nx: usize,
    nz: usize,
    crit_card: f64,
    crit_diag: f64,
    tol: f64,
    boundary: BoundaryMode,
    bedrock: &[f64],
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) {
    let ix = idx % nx;
    let iz = idx / nx;
    if ix > 0 && ix + 1 < nx && iz > 0 && iz + 1 < nz {
        relax_interior_cell(
            idx,
            nx,
            crit_card,
            crit_diag,
            tol,
            bedrock,
            sand,
            next_active,
            in_active,
        );
        return;
    }

    let h_loose = sand[idx];
    if h_loose <= 1e-12 {
        return;
    }
    let hi = bedrock[idx] + h_loose;
    let ix_i = ix as isize;
    let iz_i = iz as isize;

    let mut nbr_idx = [0usize; 8];
    let mut excess = [0.0f64; 8];
    let mut count = 0usize;
    let mut total_excess = 0.0;
    let mut max_excess = 0.0;

    for &(dx, dz, is_diag) in &D8_OFFSETS {
        if let Some(ni) = map_coord(ix_i + dx, iz_i + dz, nx, nz, boundary) {
            let crit = if is_diag { crit_diag } else { crit_card };
            let ex = (hi - (bedrock[ni] + sand[ni])) - crit;
            if ex > tol {
                nbr_idx[count] = ni;
                excess[count] = ex;
                count += 1;
                total_excess += ex;
                if ex > max_excess {
                    max_excess = ex;
                }
            }
        }
    }

    if count == 0 || total_excess <= tol {
        return;
    }

    let moved = (0.5 * max_excess).min(h_loose);
    let scale = moved / total_excess;
    let mut actual_moved = 0.0;
    for k in 0..count {
        let share = excess[k] * scale;
        let ni = nbr_idx[k];
        sand[ni] += share;
        actual_moved += share;
        if in_active[ni] == 0 {
            in_active[ni] = 1;
            next_active.push(ni);
        }
    }
    let rem = sand[idx] - actual_moved;
    sand[idx] = if rem < 0.0 { 0.0 } else { rem };

    if sand[idx] > 1e-12 && in_active[idx] == 0 {
        in_active[idx] = 1;
        next_active.push(idx);
    }
    for &(dx, dz, _) in &D8_OFFSETS {
        if let Some(ni) = map_coord(ix_i + dx, iz_i + dz, nx, nz, boundary) {
            if sand[ni] > 1e-12 && in_active[ni] == 0 {
                in_active[ni] = 1;
                next_active.push(ni);
            }
        }
    }
}

/// Runs one full-grid initial scan by `(iz, ix)` without `idx % nx` / `idx / nx`
/// divisions, pushing only cells that actually slumped into `next_active`.
#[allow(clippy::too_many_arguments)]
fn relax_full_grid_pass(
    nx: usize,
    nz: usize,
    crit_card: f64,
    crit_diag: f64,
    tol: f64,
    boundary: BoundaryMode,
    bedrock: &[f64],
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) {
    next_active.clear();
    in_active.fill(0);
    for iz in 0..nz {
        let row = iz * nx;
        if iz > 0 && iz + 1 < nz {
            relax_cell(
                row,
                nx,
                nz,
                crit_card,
                crit_diag,
                tol,
                boundary,
                bedrock,
                sand,
                next_active,
                in_active,
            );
            for ix in 1..(nx - 1) {
                relax_interior_cell(
                    row + ix,
                    nx,
                    crit_card,
                    crit_diag,
                    tol,
                    bedrock,
                    sand,
                    next_active,
                    in_active,
                );
            }
            relax_cell(
                row + nx - 1,
                nx,
                nz,
                crit_card,
                crit_diag,
                tol,
                boundary,
                bedrock,
                sand,
                next_active,
                in_active,
            );
        } else {
            for ix in 0..nx {
                relax_cell(
                    row + ix,
                    nx,
                    nz,
                    crit_card,
                    crit_diag,
                    tol,
                    boundary,
                    bedrock,
                    sand,
                    next_active,
                    in_active,
                );
            }
        }
    }
}

/// Mass-conserving active-queue D8 avalanching toward `angle_of_repose_deg`.
///
/// Only loose material (`sand[i] > 0.0`) slides downhill; `bedrock[i]` never
/// erodes. When `seed_all` is `true`, every cell is checked once (used when
/// relaxing an arbitrary initial heightfield); otherwise only cells in
/// `active_cells` and their cascading neighbours are relaxed for O(active) cost.
#[allow(clippy::too_many_arguments)]
pub fn relax_repose(
    nx: usize,
    nz: usize,
    cell_size: f64,
    angle_of_repose_deg: f64,
    boundary: BoundaryMode,
    bedrock: &[f64],
    sand: &mut [f64],
    active_cells: &mut Vec<usize>,
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
    seed_all: bool,
) {
    if nx < 2 || nz < 2 || cell_size <= 0.0 {
        return;
    }

    let tan_repose = tan(angle_of_repose_deg.to_radians());
    let crit_card = cell_size * tan_repose;
    let crit_diag = cell_size * core::f64::consts::SQRT_2 * tan_repose;
    let tol = 1e-6 * cell_size;

    let n = nx * nz;
    if seed_all || active_cells.len() >= n / 2 {
        relax_full_grid_pass(
            nx,
            nz,
            crit_card,
            crit_diag,
            tol,
            boundary,
            bedrock,
            sand,
            next_active,
            in_active,
        );
        core::mem::swap(active_cells, next_active);
    } else {
        seed_active_queue(nx, nz, boundary, sand, active_cells, in_active);
    }

    const MAX_ROUNDS: usize = 512;
    for _ in 0..MAX_ROUNDS {
        if active_cells.is_empty() {
            break;
        }
        next_active.clear();
        for &idx in active_cells.iter() {
            in_active[idx] = 0;
        }
        for &idx in active_cells.iter() {
            relax_cell(
                idx,
                nx,
                nz,
                crit_card,
                crit_diag,
                tol,
                boundary,
                bedrock,
                sand,
                next_active,
                in_active,
            );
        }
        core::mem::swap(active_cells, next_active);
    }

    for &idx in active_cells.iter() {
        in_active[idx] = 0;
    }
    active_cells.clear();
}

/// Computes the maximum D8 steepest-descent slope angle (degrees) across the
/// surface `bedrock + sand`, respecting `boundary`.
pub fn max_slope_deg(
    nx: usize,
    nz: usize,
    cell_size: f64,
    boundary: BoundaryMode,
    bedrock: &[f64],
    sand: &[f64],
) -> f64 {
    if nx < 2 || nz < 2 || cell_size <= 0.0 {
        return 0.0;
    }
    let inv_card = 1.0 / cell_size;
    let inv_diag = core::f64::consts::FRAC_1_SQRT_2 / cell_size;

    let mut max_card_diff = 0.0f64;
    let mut max_diag_diff = 0.0f64;

    for iz in 0..nz {
        let row = iz * nx;
        let next_row = if iz + 1 < nz {
            Some(row + nx)
        } else if boundary == BoundaryMode::Periodic {
            Some(0)
        } else {
            None
        };

        if let Some(nr) = next_row {
            for ix in 1..(nx - 1) {
                let idx = row + ix;
                let hi = bedrock[idx] + sand[idx];
                let d_e = (hi - (bedrock[idx + 1] + sand[idx + 1])).abs();
                let d_s = (hi - (bedrock[nr + ix] + sand[nr + ix])).abs();
                let d_se = (hi - (bedrock[nr + ix + 1] + sand[nr + ix + 1])).abs();
                let d_sw = (hi - (bedrock[nr + ix - 1] + sand[nr + ix - 1])).abs();
                let mc = d_e.max(d_s);
                let md = d_se.max(d_sw);
                if mc > max_card_diff {
                    max_card_diff = mc;
                }
                if md > max_diag_diff {
                    max_diag_diff = md;
                }
            }
        } else {
            for ix in 1..(nx - 1) {
                let idx = row + ix;
                let hi = bedrock[idx] + sand[idx];
                let d_e = (hi - (bedrock[idx + 1] + sand[idx + 1])).abs();
                if d_e > max_card_diff {
                    max_card_diff = d_e;
                }
            }
        }

        for ix in [0usize, nx - 1] {
            let idx = row + ix;
            let hi = bedrock[idx] + sand[idx];
            let ix_i = ix as isize;
            let iz_i = iz as isize;
            for &(dx, dz, is_diag) in &[
                (1isize, 0isize, false),
                (0, 1, false),
                (1, 1, true),
                (-1, 1, true),
            ] {
                if let Some(ni) = map_coord(ix_i + dx, iz_i + dz, nx, nz, boundary) {
                    let d = (hi - (bedrock[ni] + sand[ni])).abs();
                    if is_diag {
                        if d > max_diag_diff {
                            max_diag_diff = d;
                        }
                    } else if d > max_card_diff {
                        max_card_diff = d;
                    }
                }
            }
        }
    }

    let max_tan = (max_card_diff * inv_card).max(max_diag_diff * inv_diag);
    atan(max_tan).to_degrees()
}

/// Fast-path [`max_slope_deg`] when bedrock is identically flat zero everywhere,
/// reading only `sand` to halve memory bandwidth.
pub(crate) fn max_slope_deg_flat(
    nx: usize,
    nz: usize,
    cell_size: f64,
    boundary: BoundaryMode,
    sand: &[f64],
) -> f64 {
    if nx < 2 || nz < 2 || cell_size <= 0.0 {
        return 0.0;
    }
    let inv_card = 1.0 / cell_size;
    let inv_diag = core::f64::consts::FRAC_1_SQRT_2 / cell_size;

    let mut max_card_diff = 0.0f64;
    let mut max_diag_diff = 0.0f64;

    for iz in 0..nz {
        let row = iz * nx;
        let next_row = if iz + 1 < nz {
            Some(row + nx)
        } else if boundary == BoundaryMode::Periodic {
            Some(0)
        } else {
            None
        };

        if let Some(nr) = next_row {
            let s_curr = &sand[row..(row + nx)];
            let s_next = &sand[nr..(nr + nx)];
            for ix in 1..(nx - 1) {
                let hi = s_curr[ix];
                let d_e = (hi - s_curr[ix + 1]).abs();
                let d_s = (hi - s_next[ix]).abs();
                let d_se = (hi - s_next[ix + 1]).abs();
                let d_sw = (hi - s_next[ix - 1]).abs();
                let mc = d_e.max(d_s);
                let md = d_se.max(d_sw);
                if mc > max_card_diff {
                    max_card_diff = mc;
                }
                if md > max_diag_diff {
                    max_diag_diff = md;
                }
            }
        } else {
            let s_curr = &sand[row..(row + nx)];
            for ix in 1..(nx - 1) {
                let d_e = (s_curr[ix] - s_curr[ix + 1]).abs();
                if d_e > max_card_diff {
                    max_card_diff = d_e;
                }
            }
        }

        for ix in [0usize, nx - 1] {
            let idx = row + ix;
            let hi = sand[idx];
            let ix_i = ix as isize;
            let iz_i = iz as isize;
            for &(dx, dz, is_diag) in &[
                (1isize, 0isize, false),
                (0, 1, false),
                (1, 1, true),
                (-1, 1, true),
            ] {
                if let Some(ni) = map_coord(ix_i + dx, iz_i + dz, nx, nz, boundary) {
                    let d = (hi - sand[ni]).abs();
                    if is_diag {
                        if d > max_diag_diff {
                            max_diag_diff = d;
                        }
                    } else if d > max_card_diff {
                        max_card_diff = d;
                    }
                }
            }
        }
    }

    let max_tan = (max_card_diff * inv_card).max(max_diag_diff * inv_diag);
    atan(max_tan).to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Exercises `seed_active_queue` directly on an interior cell and verifies D8 neighbours are queued.
    #[test]
    fn seed_active_queue_enqueues_d8_neighbours() {
        type SeedFn = fn(usize, usize, BoundaryMode, &[f64], &mut Vec<usize>, &mut [u8]);
        let f: SeedFn = seed_active_queue;
        let nx = 5;
        let nz = 5;
        let sand = vec![1.0; nx * nz];
        let mut active = vec![12]; // centre cell (2, 2)
        let mut in_active = vec![0u8; nx * nz];
        in_active[12] = 1;
        core::hint::black_box(f)(
            nx,
            nz,
            BoundaryMode::Periodic,
            &sand,
            &mut active,
            &mut in_active,
        );
        assert_eq!(active.len(), 9);
    }
}
