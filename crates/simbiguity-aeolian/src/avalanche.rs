//! Active-queue D8 angle-of-repose avalanching for aeolian heightfields.

use alloc::vec::Vec;

use simbiguity_math::float::tan;
use simbiguity_math::simd::F64x2;

use crate::avalanche_cell::{relax_cell, relax_interior_cell, seed_active_queue};
use crate::werner::BoundaryMode;

pub use crate::slope::max_slope_deg;

/// Scans interior columns `1..(nx - 1)` of row `row` two lanes at a time in
/// [`F64x2`], fast-rejecting stable pairs and calling [`relax_interior_cell`]
/// only when a cell exceeds the angle of repose.
#[allow(clippy::too_many_arguments)]
#[inline]
fn relax_interior_row_simd(
    row: usize,
    nx: usize,
    simd_len: usize,
    inner: usize,
    crit_card: f64,
    crit_diag: f64,
    tol: f64,
    bedrock: &[f64],
    sand: &mut [f64],
    next_active: &mut Vec<usize>,
    in_active: &mut [u8],
) {
    let card_lim_v = F64x2::splat(crit_card + tol);
    let diag_lim_v = F64x2::splat(crit_diag + tol);
    let loose_eps_v = F64x2::splat(1e-12);
    let row_u = row - nx;
    let row_d = row + nx;

    let mut off = 0;
    while off < simd_len {
        let ix = 1 + off;
        let idx = row + ix;
        let h_loose = F64x2::from_array([sand[idx], sand[idx + 1]]);
        let active_mask = h_loose.gt(loose_eps_v);
        if active_mask.any() {
            let hi = F64x2::from_array([bedrock[idx], bedrock[idx + 1]]) + h_loose;
            let card_thresh = hi - card_lim_v;
            let diag_thresh = hi - diag_lim_v;

            let h_l = F64x2::from_array([bedrock[idx - 1], bedrock[idx]])
                + F64x2::from_array([sand[idx - 1], sand[idx]]);
            let h_r = F64x2::from_array([bedrock[idx + 1], bedrock[idx + 2]])
                + F64x2::from_array([sand[idx + 1], sand[idx + 2]]);
            let h_u = F64x2::from_array([bedrock[row_u + ix], bedrock[row_u + ix + 1]])
                + F64x2::from_array([sand[row_u + ix], sand[row_u + ix + 1]]);
            let h_d = F64x2::from_array([bedrock[row_d + ix], bedrock[row_d + ix + 1]])
                + F64x2::from_array([sand[row_d + ix], sand[row_d + ix + 1]]);
            let min_card = h_l.min(h_r).min(h_u.min(h_d));

            let h_ul = F64x2::from_array([bedrock[row_u + ix - 1], bedrock[row_u + ix]])
                + F64x2::from_array([sand[row_u + ix - 1], sand[row_u + ix]]);
            let h_ur = F64x2::from_array([bedrock[row_u + ix + 1], bedrock[row_u + ix + 2]])
                + F64x2::from_array([sand[row_u + ix + 1], sand[row_u + ix + 2]]);
            let h_dl = F64x2::from_array([bedrock[row_d + ix - 1], bedrock[row_d + ix]])
                + F64x2::from_array([sand[row_d + ix - 1], sand[row_d + ix]]);
            let h_dr = F64x2::from_array([bedrock[row_d + ix + 1], bedrock[row_d + ix + 2]])
                + F64x2::from_array([sand[row_d + ix + 1], sand[row_d + ix + 2]]);
            let min_diag = h_ul.min(h_ur).min(h_dl.min(h_dr));

            let steep = min_card.lt(card_thresh).to_bools();
            let steep_d = min_diag.lt(diag_thresh).to_bools();
            let act = active_mask.to_bools();
            if (act[0] && (steep[0] || steep_d[0])) || (act[1] && (steep[1] || steep_d[1])) {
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
                relax_interior_cell(
                    idx + 1,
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
        }
        off += 2;
    }

    if simd_len < inner {
        let ix = 1 + simd_len;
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
}

/// Runs one full-grid initial scan by `(iz, ix)` without `idx % nx` / `idx / nx`
/// divisions, optionally using [`relax_interior_row_simd`] for interior pairs.
#[allow(clippy::too_many_arguments)]
fn relax_full_grid_pass<const USE_SIMD: bool>(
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

    let inner = nx.saturating_sub(2);
    let simd_len = inner & !1;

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
            if USE_SIMD {
                relax_interior_row_simd(
                    row,
                    nx,
                    simd_len,
                    inner,
                    crit_card,
                    crit_diag,
                    tol,
                    bedrock,
                    sand,
                    next_active,
                    in_active,
                );
            } else {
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

#[allow(clippy::too_many_arguments)]
fn relax_repose_impl<const USE_SIMD: bool>(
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
        relax_full_grid_pass::<USE_SIMD>(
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

/// Mass-conserving active-queue D8 avalanching toward `angle_of_repose_deg`.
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
    relax_repose_impl::<true>(
        nx,
        nz,
        cell_size,
        angle_of_repose_deg,
        boundary,
        bedrock,
        sand,
        active_cells,
        next_active,
        in_active,
        seed_all,
    );
}

/// Scalar reference twin of [`relax_repose`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn relax_repose_scalar(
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
    relax_repose_impl::<false>(
        nx,
        nz,
        cell_size,
        angle_of_repose_deg,
        boundary,
        bedrock,
        sand,
        active_cells,
        next_active,
        in_active,
        seed_all,
    );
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
        let mut active = vec![12];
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

    /// Verifies `relax_repose` (SIMD fast-reject interior pass) produces
    /// bit-identical relaxed sand heightfields to `relax_repose_scalar`.
    #[test]
    fn relax_repose_simd_matches_scalar_bit_for_bit() {
        let nx = 9;
        let nz = 7;
        let n = nx * nz;
        let bedrock = vec![0.0; n];
        let mut sand_simd = vec![0.2; n];
        sand_simd[3 * nx + 4] = 4.5;
        sand_simd[3 * nx + 5] = 2.0;
        let mut sand_scal = sand_simd.clone();
        let mut a1 = Vec::new();
        let mut n1 = Vec::new();
        let mut in1 = vec![0u8; n];
        let mut a2 = Vec::new();
        let mut n2 = Vec::new();
        let mut in2 = vec![0u8; n];
        relax_repose(
            nx,
            nz,
            1.0,
            34.0,
            BoundaryMode::Periodic,
            &bedrock,
            &mut sand_simd,
            &mut a1,
            &mut n1,
            &mut in1,
            true,
        );
        relax_repose_scalar(
            nx,
            nz,
            1.0,
            34.0,
            BoundaryMode::Periodic,
            &bedrock,
            &mut sand_scal,
            &mut a2,
            &mut n2,
            &mut in2,
            true,
        );
        assert!(sand_simd
            .iter()
            .zip(&sand_scal)
            .all(|(x, y)| x.to_bits() == y.to_bits()));
    }
}
