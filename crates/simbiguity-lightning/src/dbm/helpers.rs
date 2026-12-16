//! Lattice indexing, candidate-perimeter enqueueing, and radial initial guesses for DBM.

use alloc::vec::Vec;
use simbiguity_math::{float, Vec3};

use crate::laplace::LaplaceGrid2d;

pub(super) const CELL_EMPTY: u8 = 0;
pub(super) const CELL_DISCHARGE: u8 = 1;
pub(super) const CELL_TARGET: u8 = 2;
/// Fixed cloud-base boundary cell (`φ = 0`) that shapes the electric field
/// without acting as a growth seed itself.
pub(super) const CELL_CLOUD: u8 = 3;

#[inline]
pub(super) fn flat_idx(x: usize, y: usize, z: usize, width: usize, height: usize) -> usize {
    (z * height + y) * width + x
}

#[inline]
pub(super) fn unflatten_idx(idx: usize, width: usize, height: usize) -> [usize; 3] {
    let plane = width * height;
    let z = idx / plane;
    let rem = idx - z * plane;
    let y = rem / width;
    let x = rem - y * width;
    [x, y, z]
}

#[inline]
pub(super) fn cell_to_world(cell: [usize; 3], cell_size: f64) -> Vec3 {
    Vec3::new(
        cell[0] as f64 * cell_size,
        cell[1] as f64 * cell_size,
        cell[2] as f64 * cell_size,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn enqueue_neighbours(
    cx: usize,
    cy: usize,
    cz: usize,
    width: usize,
    height: usize,
    depth: usize,
    cell_kind: &[u8],
    bond_count: &mut [u8],
    in_candidates: &mut [u8],
    candidates: &mut Vec<usize>,
) {
    let mut try_push = |nx: usize, ny: usize, nz: usize| {
        let idx = flat_idx(nx, ny, nz, width, height);
        bond_count[idx] = bond_count[idx].saturating_add(1);
        if cell_kind[idx] == CELL_EMPTY && in_candidates[idx] == 0 {
            in_candidates[idx] = 1;
            candidates.push(idx);
        }
    };

    if cx > 0 {
        try_push(cx - 1, cy, cz);
    }
    if cx + 1 < width {
        try_push(cx + 1, cy, cz);
    }
    if cy > 0 {
        try_push(cx, cy - 1, cz);
    }
    if cy + 1 < height {
        try_push(cx, cy + 1, cz);
    }
    if depth > 1 {
        if cz > 0 {
            try_push(cx, cy, cz - 1);
        }
        if cz + 1 < depth {
            try_push(cx, cy, cz + 1);
        }
    }
}

pub(super) fn init_radial_guess_2d(grid: &mut LaplaceGrid2d, seed: &[usize; 3]) {
    let w = grid.width();
    let h = grid.height();
    let sx = seed[0] as f64;
    let sy = seed[1] as f64;
    let r_max = (w.min(h) as f64 * 0.5).max(2.0);
    let ln_r_max = float::ln(r_max);

    for y in 0..h {
        for x in 0..w {
            if grid.is_fixed(x, y) {
                continue;
            }
            let dx = x as f64 - sx;
            let dy = y as f64 - sy;
            let r = float::sqrt(dx * dx + dy * dy).max(1.0);
            let phi = float::clamp_f64(float::ln(r) / ln_r_max, 0.0, 1.0);
            let _ = grid.set_potential(x, y, phi);
        }
    }
}
