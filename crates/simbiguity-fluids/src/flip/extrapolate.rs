//! Extending the water's velocity a few cells into the air (step 4 of the
//! liquid step), so a particle near the surface, or one that has just
//! left it as spray, reads a sensible velocity instead of zero.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::{Face, Grid};

/// How many cells into the air the velocity is extended each step. Two is
/// enough for a particle moving under a cell per step.
const EXTRAPOLATION_LAYERS: usize = 3;

/// Extends `field` (component `a`) from its `valid` faces into the others,
/// a layer at a time: each invalid face next to a valid one becomes the
/// average of its valid neighbours. Faces held fixed by a wall are left
/// for [`Grid::impose`].
pub(super) fn extrapolate(grid: &Grid, a: usize, field: &mut [f64], mut valid: Vec<bool>) {
    let d = grid.face_dims(a);
    let kinds = grid.face_kinds(a);
    for _ in 0..EXTRAPOLATION_LAYERS {
        let mut next = valid.clone();
        let mut out = field.to_vec();
        let mut changed = false;
        for f in 0..field.len() {
            if valid[f] || kinds[f] != Face::Free {
                continue;
            }
            let ijk = grid.face_ijk(a, f);
            let mut total = 0.0;
            let mut count = 0.0;
            for b in 0..3 {
                for step in [-1i64, 1] {
                    let j = ijk[b] as i64 + step;
                    if j < 0 || j >= d[b] as i64 {
                        continue;
                    }
                    let mut nb = ijk;
                    nb[b] = j as usize;
                    let g = grid.face(a, nb[0], nb[1], nb[2]);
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
        field.copy_from_slice(&out);
        valid = next;
        if !changed {
            break;
        }
    }
    // Anything still unreached is still air: no velocity.
    for (v, ok) in field.iter_mut().zip(&valid) {
        if !ok {
            *v = 0.0;
        }
    }
}

/// Faces of component `a` with water on at least one side: the faces the
/// pressure solve actually set. `liquid` marks the water cells.
pub(super) fn faces_touching_liquid(grid: &Grid, liquid: &[bool], a: usize) -> Vec<bool> {
    let d = grid.face_dims(a);
    let n = grid.dims();
    let mut valid = vec![false; d[0] * d[1] * d[2]];
    if !grid.active(a) {
        return valid;
    }
    for (f, v) in valid.iter_mut().enumerate() {
        let ijk = grid.face_ijk(a, f);
        let mut lo = ijk;
        let below = if ijk[a] > 0 {
            lo[a] -= 1;
            liquid[grid.cell(lo[0], lo[1], lo[2])]
        } else {
            false
        };
        let above = ijk[a] < n[a] && liquid[grid.cell(ijk[0], ijk[1], ijk[2])];
        *v = below || above;
    }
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
}
