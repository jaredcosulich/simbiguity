//! Per-cell D8 angle-of-repose relaxation and active-queue seeding helpers.

use alloc::vec::Vec;

use crate::werner::{map_coord, BoundaryMode};

pub(crate) const D8_OFFSETS: [(isize, isize, bool); 8] = [
    (-1, -1, true),
    (0, -1, false),
    (1, -1, true),
    (-1, 0, false),
    (1, 0, false),
    (-1, 1, true),
    (0, 1, false),
    (1, 1, true),
];

/// Decomposes a flat cell index `idx` into `(ix, iz)` using bitmasks when `nx`
/// is a power of two.
#[inline(always)]
pub(crate) fn grid_coords(idx: usize, nx: usize) -> (usize, usize) {
    if nx.is_power_of_two() {
        (idx & (nx - 1), idx >> nx.trailing_zeros())
    } else {
        (idx % nx, idx / nx)
    }
}

/// Seeds the initial active queue for [`crate::avalanche::relax_repose`].
pub(crate) fn seed_active_queue(
    nx: usize,
    nz: usize,
    boundary: BoundaryMode,
    sand: &[f64],
    active_cells: &mut Vec<usize>,
    in_active: &mut [u8],
) {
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

/// Redistributes excess loose sand from `idx` proportionally across the `count`
/// over-steepened neighbours in `nbr_idx[..count]`, updating `next_active`.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn redistribute_excess(
    idx: usize,
    h_loose: f64,
    count: usize,
    nbr_idx: &[usize; 8],
    excess: &[f64; 8],
    total_excess: f64,
    max_excess: f64,
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) {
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
}

/// Collects over-steepened D8 candidate neighbours, redistributes excess sand
/// from `idx`, and enqueues active neighbours. Returns whether sand moved.
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn collect_and_redistribute_d8(
    idx: usize,
    h_loose: f64,
    tol: f64,
    cands: &[(usize, f64); 8],
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) -> bool {
    let mut nbr_idx = [0usize; 8];
    let mut excess = [0.0f64; 8];
    let mut count = 0usize;
    let mut total_excess = 0.0;
    let mut max_excess = 0.0;

    for &(ni, ex) in cands {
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
        return false;
    }

    redistribute_excess(
        idx,
        h_loose,
        count,
        &nbr_idx,
        &excess,
        total_excess,
        max_excess,
        sand,
        next_active,
        in_active,
    );
    for &(ni, _) in cands {
        if sand[ni] > 1e-12 && in_active[ni] == 0 {
            in_active[ni] = 1;
            next_active.push(ni);
        }
    }
    true
}

/// Fast-rejects and relaxes a single interior cell `idx` (`0 < ix < nx - 1`,
/// `0 < iz < nz - 1`) with direct index arithmetic and zero modulo divisions.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn relax_interior_cell(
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

    let _ = collect_and_redistribute_d8(idx, h_loose, tol, &cands, sand, next_active, in_active);
}

/// Relaxes a single over-steepened cell `idx` toward its D8 neighbours,
/// pushing any affected cells into `next_active`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn relax_cell(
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
    let (ix, iz) = grid_coords(idx, nx);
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

    redistribute_excess(
        idx,
        h_loose,
        count,
        &nbr_idx,
        &excess,
        total_excess,
        max_excess,
        sand,
        next_active,
        in_active,
    );
    for &(dx, dz, _) in &D8_OFFSETS {
        if let Some(ni) = map_coord(ix_i + dx, iz_i + dz, nx, nz, boundary) {
            if sand[ni] > 1e-12 && in_active[ni] == 0 {
                in_active[ni] = 1;
                next_active.push(ni);
            }
        }
    }
}
