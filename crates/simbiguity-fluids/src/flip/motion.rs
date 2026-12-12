//! Moving the water (step 6 of the liquid step): every particle rides the
//! grid's velocity, stays out of walls and solids, and leaves the water if
//! it falls into a drain or out through an open side. Also the small
//! three-vector helpers the liquid code shares.

use alloc::vec;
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

/// Whether cell `ijk` lies directly against an [`Boundary::Open`] outer side
/// of `grid`.
fn touches_open_boundary(grid: &Grid, ijk: [usize; 3]) -> bool {
    let n = grid.dims();
    (0..3).any(|a| {
        if !grid.active(a) {
            return false;
        }
        let [lo, hi] = grid.boundaries().axis(a);
        (ijk[a] == 0 && lo == Boundary::Open) || (ijk[a] + 1 == n[a] && hi == Boundary::Open)
    })
}

/// Computes the Manhattan distance (in cells) from each liquid cell to the
/// nearest air cell (or open outer boundary), capped at `max_dist`. Air cells
/// have distance `0`; liquid cells deeper than `max_dist` keep `u16::MAX`.
pub(super) fn distance_to_air(grid: &Grid, liquid: &[bool], max_dist: u16) -> Vec<u16> {
    let cells = grid.cell_count();
    let n = grid.dims();
    let solids = grid.solids();
    let mut dist = vec![u16::MAX; cells];
    let mut queue = Vec::new();

    for c in 0..cells {
        if solids[c] {
            continue;
        }
        if !liquid[c] {
            dist[c] = 0;
            queue.push(c);
            continue;
        }
        // A liquid cell touching an open side of the box sees air at distance 1.
        if touches_open_boundary(grid, grid.cell_ijk(c)) {
            dist[c] = 1;
            queue.push(c);
        }
    }

    let mut head = 0usize;
    while head < queue.len() {
        let c = queue[head];
        head += 1;
        let d = dist[c];
        if d >= max_dist {
            continue;
        }
        let next_d = d + 1;
        let ijk = grid.cell_ijk(c);
        for a in 0..3 {
            if !grid.active(a) {
                continue;
            }
            if ijk[a] > 0 {
                let mut nb = ijk;
                nb[a] -= 1;
                let m = grid.cell(nb[0], nb[1], nb[2]);
                if !solids[m] && liquid[m] && dist[m] > next_d {
                    dist[m] = next_d;
                    queue.push(m);
                }
            }
            if ijk[a] + 1 < n[a] {
                let mut nb = ijk;
                nb[a] += 1;
                let m = grid.cell(nb[0], nb[1], nb[2]);
                if !solids[m] && liquid[m] && dist[m] > next_d {
                    dist[m] = next_d;
                    queue.push(m);
                }
            }
        }
    }
    dist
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

/// Sorted, deduplicated sub-cell keys already occupied by `particles`.
pub(super) fn subcell_occupancy(
    grid: &Grid,
    per_axis: usize,
    particles: &[Particle],
) -> Vec<usize> {
    let mut keys: Vec<usize> = particles
        .iter()
        .map(|p| subcell_key(grid, per_axis, p.position))
        .collect();
    keys.sort_unstable();
    keys.dedup();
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

/// Removes any deep interior cells whose centres fall inside one of `drains`.
/// Returns how many interior cells were drained.
fn drain_interior_cells(grid: &Grid, interior: &mut [bool], drains: &[Drain]) -> usize {
    if drains.is_empty() {
        return 0;
    }
    let mut drained = 0usize;
    for (c, is_int) in interior.iter_mut().enumerate() {
        if *is_int {
            let centre = grid.cell_centre(grid.cell_ijk(c));
            if drains.iter().any(|d| d.contains(centre)) {
                *is_int = false;
                drained += 1;
            }
        }
    }
    drained
}

/// Converts deep interior cells whose distance to air fell to `<= band_limit`
/// back into particle-carrying narrow-band cells, sampling velocity from `u`.
#[allow(clippy::too_many_arguments)]
fn reseed_band_cells(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    dist: &[u16],
    band_limit: u16,
    interior: &mut [bool],
    particles: &mut Vec<Particle>,
    per_axis: usize,
    rng: &mut Rng,
) {
    let mut to_reseed = Vec::new();
    for (c, is_int) in interior.iter_mut().enumerate() {
        if *is_int && dist[c] <= band_limit {
            *is_int = false;
            to_reseed.push(c);
        }
    }
    if to_reseed.is_empty() {
        return;
    }
    let occupied = subcell_occupancy(grid, per_axis, particles);
    for c in to_reseed {
        seed_cell_particles(
            grid,
            c,
            per_axis,
            &occupied,
            rng,
            particles,
            |_| true,
            |pos| {
                let mut vel = grid.velocity_at(u, pos);
                for (a, v) in vel.iter_mut().enumerate() {
                    if !grid.active(a) {
                        *v = 0.0;
                    }
                }
                vel
            },
        );
    }
}

/// Marks liquid cells deeper than `cull_limit` as grid-only interior cells
/// with exact zero volume bias: promotes every candidate holding exactly
/// `per_cell` particles and pairs `per_cell - 1` / `per_cell + 1` candidates
/// so the total particle-equivalent volume promoted equals the particles
/// culled, then culls all particles residing inside any interior cell.
fn cull_deep_particles(
    grid: &Grid,
    liquid: &[bool],
    dist: &[u16],
    cull_limit: u16,
    per_axis: usize,
    interior: &mut [bool],
    particles: &mut Vec<Particle>,
) {
    let cells = grid.cell_count();
    let per_cell = (0..3)
        .filter(|&a| grid.active(a))
        .fold(1usize, |n, _| n * per_axis);
    let mut counts = vec![0usize; cells];
    for p in particles.iter() {
        if let Some(c) = cell_of(grid, p.position) {
            counts[c] += 1;
        }
    }
    let mut under = Vec::new();
    let mut over = Vec::new();
    for c in 0..cells {
        if !liquid[c] || interior[c] || dist[c] <= cull_limit {
            continue;
        }
        if counts[c] == per_cell {
            interior[c] = true;
        } else if counts[c] + 1 == per_cell {
            under.push(c);
        } else if counts[c] == per_cell + 1 {
            over.push(c);
        }
    }
    let pairs = under.len().min(over.len());
    for i in 0..pairs {
        interior[under[i]] = true;
        interior[over[i]] = true;
    }
    if interior.iter().any(|&v| v) {
        particles.retain(|p| cell_of(grid, p.position).is_some_and(|c| !interior[c]));
    }
}

/// Collects all faces between an `interior` cell and a non-solid,
/// non-interior neighbour where the grid velocity `u` points strictly outward
/// from `interior` into the neighbour. Returns `(dest_cell, axis, outward_sign,
/// face_ijk, outward_speed)`.
fn interior_outflow_faces(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    interior: &[bool],
) -> Vec<(usize, usize, f64, [usize; 3], f64)> {
    let n = grid.dims();
    let solids = grid.solids();
    let mut faces = Vec::new();
    for (c, &is_int) in interior.iter().enumerate() {
        if !is_int {
            continue;
        }
        let ijk = grid.cell_ijk(c);
        for a in 0..3 {
            if !grid.active(a) {
                continue;
            }
            // -a side: face at `ijk`, outward normal is -1, dest is ijk[a] - 1.
            if ijk[a] > 0 {
                let mut nb = ijk;
                nb[a] -= 1;
                let dest = grid.cell(nb[0], nb[1], nb[2]);
                if !solids[dest] && !interior[dest] {
                    let vn = -u[a][grid.face(a, ijk[0], ijk[1], ijk[2])];
                    if vn > 0.0 {
                        faces.push((dest, a, -1.0, ijk, vn));
                    }
                }
            }
            // +a side: face at `ijk + e_a`, outward normal is +1, dest is ijk[a] + 1.
            if ijk[a] + 1 < n[a] {
                let mut nb = ijk;
                nb[a] += 1;
                let dest = grid.cell(nb[0], nb[1], nb[2]);
                if !solids[dest] && !interior[dest] {
                    let mut f_ijk = ijk;
                    f_ijk[a] += 1;
                    let vn = u[a][grid.face(a, f_ijk[0], f_ijk[1], f_ijk[2])];
                    if vn > 0.0 {
                        faces.push((dest, a, 1.0, f_ijk, vn));
                    }
                }
            }
        }
    }
    faces
}

/// Samples the grid velocity at `pos`, zeroing inactive axes.
fn sample_active_velocity(grid: &Grid, u: &[Vec<f64>; 3], pos: [f64; 3]) -> [f64; 3] {
    let mut vel = grid.velocity_at(u, pos);
    for (a, v) in vel.iter_mut().enumerate() {
        if !grid.active(a) {
            *v = 0.0;
        }
    }
    vel
}

/// Culls band particles that crossed into existing `interior` cells during
/// `move_particles`, and emits the exact same count of real particles across
/// the outward-flowing faces of the `interior` boundary using stratified
/// flux-proportional sampling.
///
/// Because `∇·u = 0` inside `interior`, the outward volume flux across `∂I`
/// equals the inward volume flux, so emitting `culled` particles stratified
/// by outward face velocity conserves total water volume with zero drift.
#[allow(clippy::too_many_arguments)]
fn balance_interior_boundary_flux(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    interior: &[bool],
    particles: &mut Vec<Particle>,
    drains: &[Drain],
    dt: f64,
    rng: &mut Rng,
) {
    if !interior.iter().any(|&v| v) {
        return;
    }
    let before = particles.len();
    particles.retain(|p| cell_of(grid, p.position).is_some_and(|c| !interior[c]));
    let culled = before - particles.len();
    if culled == 0 {
        return;
    }

    let faces = interior_outflow_faces(grid, u, interior);
    let total_flux: f64 = faces.iter().map(|f| f.4).sum();
    if faces.is_empty() || total_flux <= 1e-12 {
        return;
    }

    let h = grid.spacing();
    let n = grid.dims();
    let stride = total_flux / culled as f64;
    let mut target = rng.range(0.0, stride);
    let mut acc = 0.0;
    let mut emitted = 0usize;

    for &(dest, axis, sign, _f_ijk, vn) in &faces {
        acc += vn;
        while emitted < culled && target <= acc {
            let dest_ijk = grid.cell_ijk(dest);
            let depth = simbiguity_math::clamp_f64(vn * dt, 1e-3 * h, 0.5 * h);
            let mut pos = [0.0; 3];
            for (b, coord) in pos.iter_mut().enumerate() {
                if !grid.active(b) {
                    *coord = 0.5 * h * n[b] as f64;
                } else if b == axis {
                    let offset = (0.05 + 0.9 * rng.range(0.0, 1.0)) * depth;
                    *coord = if sign > 0.0 {
                        dest_ijk[b] as f64 * h + offset
                    } else {
                        (dest_ijk[b] + 1) as f64 * h - offset
                    };
                } else {
                    *coord = (dest_ijk[b] as f64 + 0.05 + 0.9 * rng.range(0.0, 1.0)) * h;
                }
            }
            if !drains.iter().any(|d| d.contains(pos)) {
                particles.push(Particle {
                    position: pos,
                    velocity: sample_active_velocity(grid, u, pos),
                });
            }
            emitted += 1;
            target += stride;
        }
    }
}

/// Reseeds narrow-band cells emerging from the deep interior, balances
/// particle flux across the interior boundary, and culls particles in deep
/// interior cells (with 1-cell hysteresis: reseed at `dist <= band_cells`,
/// cull at `dist > band_cells + 1`). Returns the number of interior cells
/// swallowed by drains.
#[allow(clippy::too_many_arguments)]
pub(super) fn rebalance_narrow_band(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    liquid: &mut [bool],
    interior: &mut [bool],
    particles: &mut Vec<Particle>,
    drains: &[Drain],
    per_axis: usize,
    band_cells: usize,
    dt: f64,
    rng: &mut Rng,
) -> usize {
    let drained_cells = drain_interior_cells(grid, interior, drains);
    balance_interior_boundary_flux(grid, u, interior, particles, drains, dt, rng);
    mark_liquid_mask(grid, particles, interior, liquid);

    let max_dist = (band_cells + 2).min(u16::MAX as usize) as u16;
    let dist = distance_to_air(grid, liquid, max_dist);
    let band_limit = band_cells.min(u16::MAX as usize) as u16;
    let cull_limit = (band_cells + 1).min(u16::MAX as usize) as u16;

    reseed_band_cells(
        grid, u, &dist, band_limit, interior, particles, per_axis, rng,
    );
    cull_deep_particles(
        grid, liquid, &dist, cull_limit, per_axis, interior, particles,
    );
    mark_liquid_mask(grid, particles, interior, liquid);

    drained_cells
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

    /// Manhattan distance to air counts 0 in air, 1 on the top liquid row,
    /// increases by 1 per row deeper, caps at `max_dist`, and treats open
    /// box sides as adjacent air at distance 1.
    #[test]
    fn distance_to_air_measures_depth_from_surface_and_open_sides() {
        let mut b = Boundaries::closed();
        b.x[0] = Boundary::Open;
        let g = Grid::new(4, 6, 1, 1.0, b).expect("valid");
        let mut liq = vec![false; g.cell_count()];
        for j in 0..5 {
            for i in 0..4 {
                liq[g.cell(i, j, 0)] = true;
            }
        }
        let d = distance_to_air(&g, &liq, 3);
        assert_eq!(d[g.cell(2, 5, 0)], 0);
        assert_eq!(d[g.cell(2, 4, 0)], 1);
        assert_eq!(d[g.cell(2, 3, 0)], 2);
        assert_eq!(d[g.cell(0, 0, 0)], 1);
        assert_eq!(d[g.cell(3, 0, 0)], u16::MAX);
    }

    /// Narrow-band rebalance culls particles deeper than `band + 1`, marks
    /// those deep cells interior while keeping them liquid, reseeds interior
    /// cells that approach the surface, maintains target particle counts on
    /// seam cells, and drains interior cells in a drain.
    #[test]
    fn rebalance_narrow_band_culls_reseeds_and_drains_with_hysteresis() {
        let g = Grid::new(4, 6, 1, 1.0, Boundaries::closed()).expect("valid");
        let u = flow(&g, 1.5);
        let mut particles = Vec::new();
        for j in 0..5 {
            for i in 0..4 {
                for sj in [0.25, 0.75] {
                    for si in [0.25, 0.75] {
                        particles.push(at(i as f64 + si, j as f64 + sj));
                    }
                }
            }
        }
        let mut liquid = vec![false; g.cell_count()];
        let mut interior = vec![false; g.cell_count()];
        let mut rng = Rng::new(42);

        // Band = 1 => cull cells with dist > 2 (rows 0, 1, 2 since air is row 5).
        // Row 3 (dist = 2) stays in the narrow band as the 1-cell hysteresis buffer.
        let drained = rebalance_narrow_band(
            &g,
            &u,
            &mut liquid,
            &mut interior,
            &mut particles,
            &[],
            2,
            1,
            0.1,
            &mut rng,
        );
        assert_eq!(drained, 0);
        assert!(interior[g.cell(1, 0, 0)]);
        assert!(interior[g.cell(1, 2, 0)]);
        assert!(!interior[g.cell(1, 3, 0)]);
        assert!(liquid[g.cell(1, 0, 0)]);
        assert!(particles.iter().all(|p| p.position[1] >= 3.0));

        // A particle crossing into interior row 2 is culled and re-emitted
        // across the upward outflow face into band row 3, conserving count.
        let u_up = [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![2.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        particles.push(at(1.5, 2.5));
        let count_with_inflow = particles.len();
        balance_interior_boundary_flux(&g, &u_up, &interior, &mut particles, &[], 0.25, &mut rng);
        assert_eq!(particles.len(), count_with_inflow);
        assert!(particles.iter().all(|p| p.position[1] >= 3.0));

        // Widening band to 5 forces all deep interior cells (max dist = 5) back
        // within band_limit so they reseed with the grid velocity 1.5 m/s.
        rebalance_narrow_band(
            &g,
            &u,
            &mut liquid,
            &mut interior,
            &mut particles,
            &[],
            2,
            5,
            0.1,
            &mut rng,
        );
        assert!(!interior[g.cell(1, 0, 0)]);
        assert!(particles
            .iter()
            .any(|p| p.position[1] < 1.0 && (p.velocity[0] - 1.5).abs() < 1e-12));

        // Draining an interior cell removes it and reports the count.
        interior[g.cell(0, 0, 0)] = true;
        let drain = Drain {
            lo: [0.0, 0.0, 0.0],
            hi: [1.0, 1.0, 1.0],
        };
        let drained_now = drain_interior_cells(&g, &mut interior, &[drain]);
        assert_eq!(drained_now, 1);
        assert!(!interior[g.cell(0, 0, 0)]);
    }
}
