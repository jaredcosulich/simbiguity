//! Moving the water (step 6 of the liquid step): every particle rides the
//! grid's velocity, stays out of walls and solids, and leaves the water if
//! it falls into a drain or out through an open side. Also the small
//! three-vector helpers the liquid code shares.

use alloc::vec::Vec;
use simbiguity_core::Rng;

use super::transfer::subcell_key;
use super::Particle;
use crate::emitters::Drain;
use crate::grid::{Boundary, Grid};

/// Moves one particle position by an RK2 midpoint step of `dt` seconds along
/// `u`, keeping it out of walls and solid cells. Returns `None` if it leaves
/// through an open side or enters a drain.
fn advect_point(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    drains: &[Drain],
    start: [f64; 3],
    dt: f64,
) -> Option<[f64; 3]> {
    let size = grid.size();
    let margin = 1e-3 * grid.spacing();
    let v1 = grid.velocity_at(u, start);
    let mid = add3(start, scale3(v1, 0.5 * dt));
    let v2 = grid.velocity_at(u, mid);
    let mut next = add3(start, scale3(v2, dt));
    for a in 0..3 {
        if !grid.active(a) {
            next[a] = start[a];
            continue;
        }
        let [lo, hi] = grid.boundaries().axis(a);
        if next[a] < margin {
            if lo == Boundary::Open {
                return None;
            }
            next[a] = margin;
        } else if next[a] > size[a] - margin {
            if hi == Boundary::Open {
                return None;
            }
            next[a] = size[a] - margin;
        }
    }
    // Never into a solid: undo the move along whichever axes would enter one.
    if in_solid(grid, next) {
        for a in 0..3 {
            let mut trial = next;
            trial[a] = start[a];
            if !in_solid(grid, trial) {
                next = trial;
                break;
            }
        }
        if in_solid(grid, next) {
            next = start;
        }
    }
    if drains.iter().any(|d| d.contains(next)) {
        return None;
    }
    Some(next)
}

/// Moves every particle through the grid velocity `u` with a midpoint
/// (RK2) step of `dt` seconds, then keeps it out of walls and solids and
/// removes it if it is in one of `drains` or has left through an open
/// side. Returns how many particles were removed.
pub(super) fn move_particles(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    drains: &[Drain],
    particles: &mut Vec<Particle>,
    dt: f64,
) -> usize {
    let mut lost = 0usize;
    particles.retain_mut(|p| match advect_point(grid, u, drains, p.position, dt) {
        Some(next) => {
            p.position = next;
            true
        }
        None => {
            lost += 1;
            false
        }
    });
    lost
}

/// Recomputes `liquid` from surviving deep `interior` cells and `particles`,
/// excluding solid cells.
pub(super) fn mark_liquid_mask(
    grid: &Grid,
    particles: &[Particle],
    interior: &[bool],
    liquid: &mut [bool],
) {
    let solids = grid.solids();
    for (c, l) in liquid.iter_mut().enumerate() {
        *l = !solids[c] && interior[c];
    }
    for p in particles {
        if let Some(c) = cell_of(grid, p.position) {
            if !solids[c] {
                liquid[c] = true;
            }
        }
    }
}

/// Populates `keys` with sorted, deduplicated sub-cell keys already occupied by `particles`.
pub(super) fn subcell_occupancy_into(
    grid: &Grid,
    per_axis: usize,
    particles: &[Particle],
    keys: &mut Vec<usize>,
) {
    keys.clear();
    keys.extend(
        particles
            .iter()
            .map(|p| subcell_key(grid, per_axis, p.position)),
    );
    keys.sort_unstable();
    keys.dedup();
}

/// Sorted, deduplicated sub-cell keys already occupied by `particles`.
pub(super) fn subcell_occupancy(
    grid: &Grid,
    per_axis: usize,
    particles: &[Particle],
) -> Vec<usize> {
    let mut keys = Vec::with_capacity(particles.len());
    subcell_occupancy_into(grid, per_axis, particles, &mut keys);
    keys
}

/// Seeds jittered particles across the sub-cells of cell `c` whose sub-cell
/// key is not in `occupied` and whose position passes `accept`. Each seeded
/// particle takes `velocity(pos)`. Returns the number of particles added.
#[allow(clippy::too_many_arguments)]
pub(super) fn seed_cell_particles(
    grid: &Grid,
    c: usize,
    per_axis: usize,
    occupied: &[usize],
    rng: &mut Rng,
    particles: &mut Vec<Particle>,
    mut accept: impl FnMut([f64; 3]) -> bool,
    mut velocity: impl FnMut([f64; 3]) -> [f64; 3],
) -> usize {
    let h = grid.spacing();
    let sub = h / per_axis as f64;
    let n = grid.dims();
    let per = |a: usize| if grid.active(a) { per_axis } else { 1 };
    let ijk = grid.cell_ijk(c);
    let mut added = 0;
    for sk in 0..per(2) {
        for sj in 0..per(1) {
            for si in 0..per(0) {
                let s = [si, sj, sk];
                let mut pos = [0.0; 3];
                for a in 0..3 {
                    pos[a] = if grid.active(a) {
                        ijk[a] as f64 * h + (s[a] as f64 + rng.range(0.25, 0.75)) * sub
                    } else {
                        0.5 * h * n[a] as f64
                    };
                }
                if occupied
                    .binary_search(&subcell_key(grid, per_axis, pos))
                    .is_ok()
                {
                    continue;
                }
                if !accept(pos) {
                    continue;
                }
                particles.push(Particle {
                    position: pos,
                    velocity: velocity(pos),
                });
                added += 1;
            }
        }
    }
    added
}

/// The flat index of the cell holding `p`, or `None` outside the box.
pub(super) fn cell_of(grid: &Grid, p: [f64; 3]) -> Option<usize> {
    grid.cell_at(p).ok().map(|c| grid.cell(c[0], c[1], c[2]))
}

/// Whether `p` is inside a solid cell (or outside the box altogether).
pub(super) fn in_solid(grid: &Grid, p: [f64; 3]) -> bool {
    cell_of(grid, p).map_or(true, |c| grid.solids()[c])
}

/// `a + b`.
pub(super) fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// `a − b`.
pub(super) fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `a·s`, every component scaled by `s`.
pub(super) fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

/// The dot product `a·b`.
pub(super) fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Boundaries;
    use alloc::vec;

    /// A 2D box of 4 × 4 one-metre cells.
    fn grid(boundaries: Boundaries) -> Grid {
        Grid::new(4, 4, 1, 1.0, boundaries).expect("valid grid")
    }

    /// A velocity field moving everything right at `vx` m/s.
    fn flow(g: &Grid, vx: f64) -> [Vec<f64>; 3] {
        [
            vec![vx; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ]
    }

    fn at(x: f64, y: f64) -> Particle {
        Particle {
            position: [x, y, 0.5],
            velocity: [0.0; 3],
        }
    }

    /// In a steady 1 m/s flow, half a second carries a particle half a
    /// metre: distance = speed × time.
    #[test]
    fn move_particles_rides_the_flow() {
        let g = grid(Boundaries::closed());
        let mut p = vec![at(1.0, 1.5)];
        assert_eq!(move_particles(&g, &flow(&g, 1.0), &[], &mut p, 0.5), 0);
        assert_eq!(p[0].position, [1.5, 1.5, 0.5]);
    }

    /// A wall stops the water: pushed into the right wall, a particle
    /// stops a thousandth of a cell short of it and stays in the water.
    #[test]
    fn move_particles_stops_at_a_wall() {
        let g = grid(Boundaries::closed());
        let mut p = vec![at(3.8, 1.5)];
        assert_eq!(move_particles(&g, &flow(&g, 1.0), &[], &mut p, 0.5), 0);
        assert_eq!(p[0].position[0], 4.0 - 1e-3);
    }

    /// An open side lets the water out: the particle leaves and is
    /// counted as lost.
    #[test]
    fn move_particles_loses_water_through_an_open_side() {
        let mut b = Boundaries::closed();
        b.x[1] = Boundary::Open;
        let g = grid(b);
        let mut p = vec![at(3.8, 1.5), at(1.0, 1.5)];
        assert_eq!(move_particles(&g, &flow(&g, 1.0), &[], &mut p, 0.5), 1);
        assert_eq!(p.len(), 1);
    }

    /// A drain swallows whatever lands in it, and only that.
    #[test]
    fn move_particles_drains_what_reaches_a_drain() {
        let g = grid(Boundaries::closed());
        let drain = Drain {
            lo: [2.0, 0.0, 0.0],
            hi: [4.0, 1.0, 1.0],
        };
        let mut p = vec![at(1.8, 0.5), at(1.8, 2.5)];
        assert_eq!(move_particles(&g, &flow(&g, 1.0), &[drain], &mut p, 0.5), 1);
        assert_eq!(p[0].position[1], 2.5);
    }

    /// A particle never enters a solid cell: its move along the axis that
    /// would take it in is undone.
    #[test]
    fn move_particles_keeps_out_of_solids() {
        let mut g = grid(Boundaries::closed());
        g.add_solid_box([2.0, 0.0, 0.0], [4.0, 4.0, 1.0]);
        let mut p = vec![at(1.8, 1.5)];
        move_particles(&g, &flow(&g, 1.0), &[], &mut p, 0.5);
        assert_eq!(p[0].position, [1.8, 1.5, 0.5]);
        assert!(in_solid(&g, [2.5, 1.5, 0.5]));
        assert!(!in_solid(&g, [1.5, 1.5, 0.5]));
        assert!(in_solid(&g, [-1.0, 1.5, 0.5]));
    }

    /// Which cell holds a point: (1.5, 2.5) is in column 1, row 2 (flat
    /// index 1 + 4 × 2 = 9), and a point outside the box is in none.
    #[test]
    fn cell_of_finds_the_cell_holding_a_point() {
        let g = grid(Boundaries::closed());
        assert_eq!(cell_of(&g, [1.5, 2.5, 0.5]), Some(9));
        assert_eq!(cell_of(&g, [4.5, 0.5, 0.5]), None);
    }

    /// The vector helpers on (1, 2, 3) and (4, 5, 6): sum (5, 7, 9),
    /// difference (−3, −3, −3), doubled (2, 4, 6), dot 4 + 10 + 18 = 32.
    #[test]
    fn vector_helpers_do_the_arithmetic() {
        let (a, b) = ([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]);
        assert_eq!(add3(a, b), [5.0, 7.0, 9.0]);
        assert_eq!(sub3(a, b), [-3.0, -3.0, -3.0]);
        assert_eq!(scale3(a, 2.0), [2.0, 4.0, 6.0]);
        assert_eq!(dot3(a, b), 32.0);
    }
}
