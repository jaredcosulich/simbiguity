//! Native-only flat-bedrock (`bedrock == 0`) active-queue D8 angle-of-repose
//! avalanching fast path.

use alloc::vec::Vec;

use simbiguity_math::float::tan;

use crate::avalanche_cell::{
    collect_and_redistribute_d8, grid_coords, redistribute_excess, seed_active_queue, D8_OFFSETS,
};
use crate::werner::{map_coord, BoundaryMode};

/// Fast-rejects and relaxes a single interior cell `idx` (`0 < ix < nx - 1`,
/// `0 < iz < nz - 1`) with direct index arithmetic and zero modulo divisions,
/// specialised for flat zero bedrock (`bedrock == 0` everywhere).
#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn relax_interior_cell_flat(
    idx: usize,
    nx: usize,
    crit_card: f64,
    crit_diag: f64,
    tol: f64,
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) -> bool {
    let hi = sand[idx];
    if hi <= 1e-12 {
        return false;
    }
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

    let h_l = sand[i_l];
    let h_r = sand[i_r];
    let h_u = sand[i_u];
    let h_d = sand[i_d];
    let min_card = h_l.min(h_r).min(h_u.min(h_d));

    let h_ul = sand[i_ul];
    let h_ur = sand[i_ur];
    let h_dl = sand[i_dl];
    let h_dr = sand[i_dr];
    let min_diag = h_ul.min(h_ur).min(h_dl.min(h_dr));

    if min_card >= card_thresh && min_diag >= diag_thresh {
        return false;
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

    collect_and_redistribute_d8(idx, hi, tol, &cands, sand, next_active, in_active)
}

/// Relaxes a single over-steepened cell `idx` toward its D8 neighbours on flat
/// zero bedrock, pushing any affected cells into `next_active`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn relax_cell_flat(
    idx: usize,
    nx: usize,
    nz: usize,
    crit_card: f64,
    crit_diag: f64,
    tol: f64,
    boundary: BoundaryMode,
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) -> bool {
    let (ix, iz) = grid_coords(idx, nx);
    if ix > 0 && ix + 1 < nx && iz > 0 && iz + 1 < nz {
        return relax_interior_cell_flat(
            idx,
            nx,
            crit_card,
            crit_diag,
            tol,
            sand,
            next_active,
            in_active,
        );
    }

    let hi = sand[idx];
    if hi <= 1e-12 {
        return false;
    }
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
            let ex = (hi - sand[ni]) - crit;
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
        return false;
    }

    redistribute_excess(
        idx,
        hi,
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
    true
}

#[inline]
fn find_next_steep_flat(
    r_u: &[f64],
    r_c: &[f64],
    r_d: &[f64],
    start_ix: usize,
    end_ix: usize,
    card_lim: f64,
    diag_lim: f64,
) -> Option<usize> {
    let mut ix = start_ix;
    while ix < end_ix {
        let hi = r_c[ix];
        if hi > 1e-12 {
            let min_card = r_c[ix - 1].min(r_c[ix + 1]).min(r_u[ix].min(r_d[ix]));
            if min_card < hi - card_lim {
                return Some(ix);
            }
            let min_diag = r_u[ix - 1]
                .min(r_u[ix + 1])
                .min(r_d[ix - 1].min(r_d[ix + 1]));
            if min_diag < hi - diag_lim {
                return Some(ix);
            }
        }
        ix += 1;
    }
    None
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn relax_interior_row_simd_flat(
    row: usize,
    nx: usize,
    crit_card: f64,
    crit_diag: f64,
    tol: f64,
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) -> bool {
    let row_u = row - nx;
    let row_d = row + nx;
    let card_lim = crit_card + tol;
    let diag_lim = crit_diag + tol;
    let end_ix = nx - 1;
    let mut ix = 1usize;
    let mut moved = false;

    while ix < end_ix {
        let found = {
            let r_u = &sand[row_u..row_u + nx];
            let r_c = &sand[row..row + nx];
            let r_d = &sand[row_d..row_d + nx];
            find_next_steep_flat(r_u, r_c, r_d, ix, end_ix, card_lim, diag_lim)
        };
        let Some(steep_ix) = found else {
            break;
        };
        moved |= relax_interior_cell_flat(
            row + steep_ix,
            nx,
            crit_card,
            crit_diag,
            tol,
            sand,
            next_active,
            in_active,
        );
        ix = steep_ix + 1;
    }
    moved
}

#[allow(clippy::too_many_arguments)]
fn relax_full_grid_pass_flat<const USE_SIMD: bool>(
    nx: usize,
    nz: usize,
    crit_card: f64,
    crit_diag: f64,
    tol: f64,
    boundary: BoundaryMode,
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) -> bool {
    next_active.clear();
    in_active.fill(0);
    let mut moved = false;

    for iz in 0..nz {
        let row = iz * nx;
        if iz > 0 && iz + 1 < nz {
            moved |= relax_cell_flat(
                row,
                nx,
                nz,
                crit_card,
                crit_diag,
                tol,
                boundary,
                sand,
                next_active,
                in_active,
            );
            if USE_SIMD {
                moved |= relax_interior_row_simd_flat(
                    row,
                    nx,
                    crit_card,
                    crit_diag,
                    tol,
                    sand,
                    next_active,
                    in_active,
                );
            } else {
                for ix in 1..(nx - 1) {
                    moved |= relax_interior_cell_flat(
                        row + ix,
                        nx,
                        crit_card,
                        crit_diag,
                        tol,
                        sand,
                        next_active,
                        in_active,
                    );
                }
            }
            moved |= relax_cell_flat(
                row + nx - 1,
                nx,
                nz,
                crit_card,
                crit_diag,
                tol,
                boundary,
                sand,
                next_active,
                in_active,
            );
        } else {
            for ix in 0..nx {
                moved |= relax_cell_flat(
                    row + ix,
                    nx,
                    nz,
                    crit_card,
                    crit_diag,
                    tol,
                    boundary,
                    sand,
                    next_active,
                    in_active,
                );
            }
        }
    }
    moved
}

#[allow(clippy::too_many_arguments)]
fn relax_repose_flat_impl<const USE_SIMD: bool>(
    nx: usize,
    nz: usize,
    cell_size: f64,
    angle_of_repose_deg: f64,
    boundary: BoundaryMode,
    sand: &mut [f64],
    active_cells: &mut Vec<usize>,
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
    seed_all: bool,
) -> bool {
    if nx < 2 || nz < 2 || cell_size <= 0.0 {
        return false;
    }

    let tan_repose = tan(angle_of_repose_deg.to_radians());
    let crit_card = cell_size * tan_repose;
    let crit_diag = cell_size * core::f64::consts::SQRT_2 * tan_repose;
    let tol = 1e-6 * cell_size;
    let mut any_moved = false;

    let n = nx * nz;
    if seed_all || active_cells.len() >= n / 2 {
        any_moved |= relax_full_grid_pass_flat::<USE_SIMD>(
            nx,
            nz,
            crit_card,
            crit_diag,
            tol,
            boundary,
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
            any_moved |= relax_cell_flat(
                idx,
                nx,
                nz,
                crit_card,
                crit_diag,
                tol,
                boundary,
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
    any_moved
}

/// Flat-bedrock (`bedrock == 0`) fast path of [`crate::avalanche::relax_repose`],
/// returning whether any cell transferred sand.
#[allow(clippy::too_many_arguments)]
pub(crate) fn relax_repose_flat(
    nx: usize,
    nz: usize,
    cell_size: f64,
    angle_of_repose_deg: f64,
    boundary: BoundaryMode,
    sand: &mut [f64],
    active_cells: &mut Vec<usize>,
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
    seed_all: bool,
) -> bool {
    relax_repose_flat_impl::<true>(
        nx,
        nz,
        cell_size,
        angle_of_repose_deg,
        boundary,
        sand,
        active_cells,
        next_active,
        in_active,
        seed_all,
    )
}

/// Scalar reference twin of [`relax_repose_flat`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn relax_repose_flat_scalar(
    nx: usize,
    nz: usize,
    cell_size: f64,
    angle_of_repose_deg: f64,
    boundary: BoundaryMode,
    sand: &mut [f64],
    active_cells: &mut Vec<usize>,
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
    seed_all: bool,
) -> bool {
    relax_repose_flat_impl::<false>(
        nx,
        nz,
        cell_size,
        angle_of_repose_deg,
        boundary,
        sand,
        active_cells,
        next_active,
        in_active,
        seed_all,
    )
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::avalanche::{relax_repose, relax_repose_scalar};

    /// Verifies `relax_repose_flat` and `relax_repose_flat_scalar` match the
    /// general bedrock-aware `relax_repose` bit-for-bit on steep interior and
    /// border mounds across both periodic and closed boundaries.
    #[test]
    fn relax_repose_flat_matches_general_bit_for_bit() {
        for boundary in [BoundaryMode::Periodic, BoundaryMode::Closed] {
            for (nx, nz) in [(8usize, 8usize), (9, 7)] {
                let n = nx * nz;
                let bedrock = vec![0.0; n];
                let mut base = vec![0.25; n];
                base[0] = 3.8;
                base[3 * nx + 4] = 4.6;
                base[(nz - 1) * nx + (nx - 1)] = 3.2;

                let mut sand_gen = base.clone();
                let mut sand_flat = base.clone();
                let mut sand_flat_sc = base.clone();
                let (mut a1, mut n1, mut in1) = (Vec::new(), Vec::new(), vec![0u8; n]);
                let (mut a2, mut n2, mut in2) = (Vec::new(), Vec::new(), vec![0u8; n]);
                let (mut a3, mut n3, mut in3) = (Vec::new(), Vec::new(), vec![0u8; n]);

                relax_repose(
                    nx,
                    nz,
                    1.0,
                    34.0,
                    boundary,
                    &bedrock,
                    &mut sand_gen,
                    &mut a1,
                    &mut n1,
                    &mut in1,
                    true,
                );
                let moved_simd = relax_repose_flat(
                    nx,
                    nz,
                    1.0,
                    34.0,
                    boundary,
                    &mut sand_flat,
                    &mut a2,
                    &mut n2,
                    &mut in2,
                    true,
                );
                let moved_sc = relax_repose_flat_scalar(
                    nx,
                    nz,
                    1.0,
                    34.0,
                    boundary,
                    &mut sand_flat_sc,
                    &mut a3,
                    &mut n3,
                    &mut in3,
                    true,
                );

                assert!(moved_simd);
                assert!(moved_sc);
                for i in 0..n {
                    assert_eq!(sand_flat[i].to_bits(), sand_gen[i].to_bits());
                    assert_eq!(sand_flat_sc[i].to_bits(), sand_gen[i].to_bits());
                }
            }
        }
    }

    /// Verifies `relax_repose_flat` returns `false` on a stable flat bed, an
    /// invalid grid dimension, or a non-positive cell size, and supports
    /// active-queue seeding when `seed_all` is `false`.
    #[test]
    fn relax_repose_flat_reports_idle_and_handles_active_queue() {
        let nx = 8;
        let nz = 8;
        let n = nx * nz;
        let mut flat = vec![0.5; n];
        let (mut a, mut next, mut in_a) = (Vec::new(), Vec::new(), vec![0u8; n]);
        assert!(!relax_repose_flat(
            nx,
            nz,
            1.0,
            34.0,
            BoundaryMode::Periodic,
            &mut flat,
            &mut a,
            &mut next,
            &mut in_a,
            true,
        ));
        assert!(!relax_repose_flat(
            1,
            nz,
            1.0,
            34.0,
            BoundaryMode::Periodic,
            &mut flat,
            &mut a,
            &mut next,
            &mut in_a,
            true,
        ));
        assert!(!relax_repose_flat(
            nx,
            nz,
            0.0,
            34.0,
            BoundaryMode::Periodic,
            &mut flat,
            &mut a,
            &mut next,
            &mut in_a,
            true,
        ));

        // Seed a single steep cell via active_cells with seed_all = false.
        let mut queued_flat = vec![0.2; n];
        queued_flat[2 * nx + 3] = 3.5;
        let mut queued_gen = queued_flat.clone();
        let bedrock = vec![0.0; n];
        let mut a1 = vec![2 * nx + 3];
        let mut n1 = Vec::new();
        let mut in1 = vec![0u8; n];
        in1[2 * nx + 3] = 1;
        let mut a2 = a1.clone();
        let mut n2 = Vec::new();
        let mut in2 = in1.clone();

        let moved = relax_repose_flat(
            nx,
            nz,
            1.0,
            34.0,
            BoundaryMode::Periodic,
            &mut queued_flat,
            &mut a1,
            &mut n1,
            &mut in1,
            false,
        );
        relax_repose_scalar(
            nx,
            nz,
            1.0,
            34.0,
            BoundaryMode::Periodic,
            &bedrock,
            &mut queued_gen,
            &mut a2,
            &mut n2,
            &mut in2,
            false,
        );
        assert!(moved);
        for i in 0..n {
            assert_eq!(queued_flat[i].to_bits(), queued_gen[i].to_bits());
        }
    }

    /// Verifies `find_next_steep_flat` detects both cardinal and diagonal
    /// exceedances and skips dry cells (`hi <= 1e-12`).
    #[test]
    fn find_next_steep_flat_detects_cardinal_and_diagonal_slopes() {
        let r_u = [0.5, 0.5, 0.5, 0.0, 0.5];
        let r_c = [0.5, 0.0, 1.5, 0.5, 0.5];
        let r_d = [0.5, 0.5, 0.5, 0.5, 0.5];
        // Cardinal exceedance at ix = 2 (1.5 - 0.5 = 1.0 > 0.7).
        assert_eq!(
            find_next_steep_flat(&r_u, &r_c, &r_d, 1, 4, 0.7, 1.0),
            Some(2)
        );
        // Diagonal exceedance at ix = 2 (1.5 - 0.0 = 1.5 > 1.2) when cardinal limit is high.
        assert_eq!(
            find_next_steep_flat(&r_u, &r_c, &r_d, 1, 4, 2.0, 1.2),
            Some(2)
        );
        // Stable when both thresholds exceed the actual drop.
        assert_eq!(find_next_steep_flat(&r_u, &r_c, &r_d, 1, 4, 2.0, 2.0), None);
    }
}
