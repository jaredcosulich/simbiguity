//! Extending the water's velocity a few cells into the air (step 4 of the
//! liquid step), so a particle near the surface, or one that has just
//! left it as spray, reads a sensible velocity instead of zero.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::{Face, Grid};

/// How many cells into the air the velocity is extended each step. Two is
/// enough for a particle moving under a cell per step.
const EXTRAPOLATION_LAYERS: usize = 3;

/// Returns the padded bounding box `[lo, hi)` around all `valid` faces of
/// component `a`, or `None` when no face is valid.
fn valid_face_bounds(
    grid: &Grid,
    a: usize,
    valid: &[bool],
    layers: usize,
) -> Option<([usize; 3], [usize; 3])> {
    let d = grid.face_dims(a);
    let mut lo = [usize::MAX; 3];
    let mut hi = [0usize; 3];
    let mut any_valid = false;
    for (f, &ok) in valid.iter().enumerate() {
        if ok {
            any_valid = true;
            let ijk = grid.face_ijk(a, f);
            for b in 0..3 {
                lo[b] = lo[b].min(ijk[b]);
                hi[b] = hi[b].max(ijk[b]);
            }
        }
    }
    if !any_valid {
        return None;
    }
    for b in 0..3 {
        lo[b] = lo[b].saturating_sub(layers);
        hi[b] = (hi[b] + layers + 1).min(d[b]);
    }
    Some((lo, hi))
}

/// Runs one extrapolation layer inside `[lo, hi)`, averaging valid face
/// neighbours into each adjacent invalid free face. Returns `true` if any
/// face became valid.
#[allow(clippy::too_many_arguments)]
fn extrapolate_layer(
    d: [usize; 3],
    kinds: &[Face],
    lo: [usize; 3],
    hi: [usize; 3],
    field: &[f64],
    valid: &[bool],
    out: &mut [f64],
    next: &mut [bool],
) -> bool {
    let mut changed = false;
    for k in lo[2]..hi[2] {
        for j in lo[1]..hi[1] {
            for i in lo[0]..hi[0] {
                let f = i + d[0] * (j + d[1] * k);
                if valid[f] || kinds[f] != Face::Free {
                    continue;
                }
                let ijk = [i, j, k];
                let mut total = 0.0;
                let mut count = 0.0;
                for b in 0..3 {
                    for step in [-1i64, 1] {
                        let idx = ijk[b] as i64 + step;
                        if idx < 0 || idx >= d[b] as i64 {
                            continue;
                        }
                        let mut nb = ijk;
                        nb[b] = idx as usize;
                        let g = nb[0] + d[0] * (nb[1] + d[1] * nb[2]);
                        if valid[g] {
                            total += field[g];
                            count += 1.0;
                        }
                    }
                }
                if count > 0.0 {
                    out[f] = total / count;
                    next[f] = true;
                    changed = true;
                } else {
                    out[f] = 0.0;
                }
            }
        }
    }
    changed
}

/// Extends `field` (component `a`) from its `valid` faces into the others,
/// reusing scratch buffers `valid`, `next` and `out` so no allocations occur.
pub(super) fn extrapolate_with_scratch(
    grid: &Grid,
    a: usize,
    field: &mut [f64],
    valid: &mut [bool],
    next: &mut [bool],
    out: &mut [f64],
) {
    let d = grid.face_dims(a);
    let kinds = grid.face_kinds(a);
    let flen = kinds.len();
    let Some((lo, hi)) = valid_face_bounds(grid, a, &valid[..flen], EXTRAPOLATION_LAYERS) else {
        field.fill(0.0);
        return;
    };

    next[..flen].copy_from_slice(&valid[..flen]);
    out[..flen].copy_from_slice(field);
    for _ in 0..EXTRAPOLATION_LAYERS {
        let changed = extrapolate_layer(d, kinds, lo, hi, field, &valid[..flen], out, next);
        for k in lo[2]..hi[2] {
            for j in lo[1]..hi[1] {
                let row = d[0] * (j + d[1] * k);
                field[row + lo[0]..row + hi[0]].copy_from_slice(&out[row + lo[0]..row + hi[0]]);
                valid[row + lo[0]..row + hi[0]].copy_from_slice(&next[row + lo[0]..row + hi[0]]);
            }
        }
        if !changed {
            break;
        }
    }
    // Anything still unreached is still air: no velocity.
    for (v, ok) in field.iter_mut().zip(&valid[..flen]) {
        if !ok {
            *v = 0.0;
        }
    }
}

/// Extends `field` (component `a`) from its `valid` faces into the others,
/// a layer at a time: each invalid face next to a valid one becomes the
/// average of its valid neighbours. Faces held fixed by a wall are left
/// for [`Grid::impose`].
#[allow(dead_code)]
pub(super) fn extrapolate(grid: &Grid, a: usize, field: &mut [f64], mut valid: Vec<bool>) {
    let flen = valid.len();
    let mut next = vec![false; flen];
    let mut out = vec![0.0; flen];
    extrapolate_with_scratch(grid, a, field, &mut valid, &mut next, &mut out);
}

/// Whether face `ijk` of component `a` borders at least one cell marked `true`
/// in `mask` (used for both liquid masks and narrow-band interior masks).
pub(super) fn face_touches_mask(grid: &Grid, mask: &[bool], a: usize, ijk: [usize; 3]) -> bool {
    let n = grid.dims();
    let below = if ijk[a] > 0 {
        let mut lo = ijk;
        lo[a] -= 1;
        mask[grid.cell(lo[0], lo[1], lo[2])]
    } else {
        false
    };
    let above = ijk[a] < n[a] && mask[grid.cell(ijk[0], ijk[1], ijk[2])];
    below || above
}

/// Fills `valid` for faces of component `a` with water on at least one side.
pub(super) fn fill_faces_touching_liquid(
    grid: &Grid,
    liquid: &[bool],
    a: usize,
    valid: &mut [bool],
) {
    let count = grid.face_kinds(a).len();
    if !grid.active(a) {
        valid[..count].fill(false);
        return;
    }
    for (f, v) in valid[..count].iter_mut().enumerate() {
        *v = face_touches_mask(grid, liquid, a, grid.face_ijk(a, f));
    }
}

/// Faces of component `a` with water on at least one side: the faces the
/// pressure solve actually set. `liquid` marks the water cells.
#[allow(dead_code)]
pub(super) fn faces_touching_liquid(grid: &Grid, liquid: &[bool], a: usize) -> Vec<bool> {
    let d = grid.face_dims(a);
    let mut valid = vec![false; d[0] * d[1] * d[2]];
    fill_faces_touching_liquid(grid, liquid, a, &mut valid);
    valid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Boundaries;

    /// A 2D box of 6 × 6 one-metre cells with walls all round.
    fn grid() -> Grid {
        Grid::new(6, 6, 1, 1.0, Boundaries::closed()).expect("valid grid")
    }

    /// One known face at 4 m/s spreads one layer per pass, up to three
    /// faces away: the face three steps up still reads 4, the one four
    /// steps up is beyond reach and is set to zero, like still air.
    #[test]
    fn extrapolate_reaches_three_layers_into_the_air() {
        let g = grid();
        let mut field = vec![0.0; g.face_dims(0).iter().product()];
        let mut valid = vec![false; field.len()];
        let f = g.face(0, 2, 0, 0);
        field[f] = 4.0;
        valid[f] = true;
        extrapolate(&g, 0, &mut field, valid);
        assert_eq!(field[g.face(0, 3, 0, 0)], 4.0);
        assert_eq!(field[g.face(0, 2, 3, 0)], 4.0);
        assert_eq!(field[g.face(0, 2, 4, 0)], 0.0);
    }

    /// A face between two known faces, 2 m/s and 6 m/s, takes their
    /// average, 4 m/s; the known faces themselves are never changed.
    #[test]
    fn extrapolate_averages_known_neighbours() {
        let g = grid();
        let mut field = vec![0.0; g.face_dims(0).iter().product()];
        let mut valid = vec![false; field.len()];
        for (i, v) in [(2, 2.0), (4, 6.0)] {
            let f = g.face(0, i, 2, 0);
            field[f] = v;
            valid[f] = true;
        }
        extrapolate(&g, 0, &mut field, valid);
        assert_eq!(field[g.face(0, 3, 2, 0)], 4.0);
        assert_eq!(field[g.face(0, 2, 2, 0)], 2.0);
        assert_eq!(field[g.face(0, 4, 2, 0)], 6.0);
    }

    /// With nothing known there is nothing to extend: every free face ends
    /// at zero, whatever stale value it held.
    #[test]
    fn extrapolate_with_no_known_faces_clears_the_air() {
        let g = grid();
        let mut field = vec![9.0; g.face_dims(1).iter().product()];
        let valid = vec![false; field.len()];
        extrapolate(&g, 1, &mut field, valid);
        assert_eq!(field[g.face(1, 3, 3, 0)], 0.0);
    }

    /// A single water cell sets the two faces on its sides along each
    /// axis, and no others; the flat z axis of a 2D grid has none at all.
    #[test]
    fn faces_touching_liquid_are_the_sides_of_water_cells() {
        let g = grid();
        let mut liquid = vec![false; g.cell_count()];
        liquid[g.cell(1, 1, 0)] = true;
        let x = faces_touching_liquid(&g, &liquid, 0);
        assert!(x[g.face(0, 1, 1, 0)] && x[g.face(0, 2, 1, 0)]);
        assert_eq!(x.iter().filter(|v| **v).count(), 2);
        let y = faces_touching_liquid(&g, &liquid, 1);
        assert!(y[g.face(1, 1, 1, 0)] && y[g.face(1, 1, 2, 0)]);
        assert!(faces_touching_liquid(&g, &liquid, 2).iter().all(|v| !v));
    }

    /// Valid face bounds returns None for an empty mask and pads a single
    /// valid face by `layers` clamped to the face dimensions.
    #[test]
    fn valid_face_bounds_pads_and_handles_empty() {
        let g = grid();
        let mut valid = vec![false; g.face_dims(0).iter().product()];
        assert_eq!(valid_face_bounds(&g, 0, &valid, 2), None);
        valid[g.face(0, 1, 1, 0)] = true;
        assert_eq!(
            valid_face_bounds(&g, 0, &valid, 2),
            Some(([0, 0, 0], [4, 4, 1]))
        );
    }

    /// `face_touches_mask` reports true when either adjacent cell is marked
    /// and false for faces surrounded by unmarked cells.
    #[test]
    fn face_touches_mask_checks_both_adjacent_cells() {
        let g = grid();
        let mut mask = vec![false; g.cell_count()];
        mask[g.cell(2, 2, 0)] = true;
        assert!(face_touches_mask(&g, &mask, 0, [2, 2, 0]));
        assert!(face_touches_mask(&g, &mask, 0, [3, 2, 0]));
        assert!(!face_touches_mask(&g, &mask, 0, [1, 2, 0]));
        assert!(!face_touches_mask(&g, &mask, 0, [0, 2, 0]));
    }
}
