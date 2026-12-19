//! Narrow-band FLIP distance-to-air, reseeding, interior-boundary flux
//! balancing, and deep particle culling.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::Rng;

use crate::emitters::Drain;
use crate::grid::{Boundary, Grid};

use super::motion::{cell_of, mark_liquid_mask, seed_cell_particles, subcell_occupancy_into};
use super::Particle;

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

/// Reusable scratch buffers for motion, narrow-band rebalancing and culling
/// so simulation steps do zero heap allocations.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MotionScratch {
    /// Distance field from liquid to air.
    pub dist: Vec<u16>,
    /// BFS queue for distance computation.
    pub queue: Vec<usize>,
    /// Particle counts per cell.
    pub counts: Vec<usize>,
    /// Cells to reseed with particles.
    pub to_reseed: Vec<usize>,
    /// Candidates with `per_cell - 1` particles.
    pub under: Vec<usize>,
    /// Candidates with `per_cell + 1` particles.
    pub over: Vec<usize>,
    /// Outflow faces from deep interior into band cells.
    pub faces: Vec<(usize, usize, f64, [usize; 3], f64)>,
    /// Occupied sub-cell keys.
    pub occupied: Vec<usize>,
}

impl MotionScratch {
    /// Allocates scratch buffers sized for `cells` grid cells.
    pub fn new(cells: usize) -> Self {
        Self {
            dist: vec![u16::MAX; cells],
            queue: Vec::with_capacity(cells),
            counts: vec![0usize; cells],
            to_reseed: Vec::with_capacity(cells),
            under: Vec::with_capacity(cells),
            over: Vec::with_capacity(cells),
            faces: Vec::with_capacity(cells * 2),
            occupied: Vec::with_capacity(cells),
        }
    }
}

/// Computes the Manhattan distance (in cells) from each liquid cell to the
/// nearest air cell (or open outer boundary), capped at `max_dist`. Air cells
/// have distance `0`; liquid cells deeper than `max_dist` keep `u16::MAX`.
pub(super) fn distance_to_air_into(
    grid: &Grid,
    liquid: &[bool],
    max_dist: u16,
    dist: &mut [u16],
    queue: &mut Vec<usize>,
) {
    let cells = grid.cell_count();
    let n = grid.dims();
    let solids = grid.solids();
    dist.fill(u16::MAX);
    queue.clear();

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
}

/// Computes the Manhattan distance (in cells) from each liquid cell to the
/// nearest air cell (or open outer boundary), capped at `max_dist`. Air cells
/// have distance `0`; liquid cells deeper than `max_dist` keep `u16::MAX`.
#[cfg(test)]
pub(super) fn distance_to_air(grid: &Grid, liquid: &[bool], max_dist: u16) -> Vec<u16> {
    let cells = grid.cell_count();
    let mut dist = vec![u16::MAX; cells];
    let mut queue = Vec::new();
    distance_to_air_into(grid, liquid, max_dist, &mut dist, &mut queue);
    dist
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
    to_reseed: &mut Vec<usize>,
    occupied: &mut Vec<usize>,
) {
    to_reseed.clear();
    for (c, is_int) in interior.iter_mut().enumerate() {
        if *is_int && dist[c] <= band_limit {
            *is_int = false;
            to_reseed.push(c);
        }
    }
    if to_reseed.is_empty() {
        return;
    }
    subcell_occupancy_into(grid, per_axis, particles, occupied);
    for &c in to_reseed.iter() {
        seed_cell_particles(
            grid,
            c,
            per_axis,
            occupied,
            rng,
            particles,
            |_| true,
            |pos| sample_active_velocity(grid, u, pos),
        );
    }
}

/// Marks liquid cells deeper than `cull_limit` as grid-only interior cells
/// with exact zero volume bias: promotes every candidate holding exactly
/// `per_cell` particles and pairs `per_cell - 1` / `per_cell + 1` candidates
/// so the total particle-equivalent volume promoted equals the particles
/// culled, then culls all particles residing inside any interior cell.
#[allow(clippy::too_many_arguments)]
fn cull_deep_particles(
    grid: &Grid,
    liquid: &[bool],
    dist: &[u16],
    cull_limit: u16,
    per_axis: usize,
    interior: &mut [bool],
    particles: &mut Vec<Particle>,
    counts: &mut [usize],
    under: &mut Vec<usize>,
    over: &mut Vec<usize>,
) {
    let cells = grid.cell_count();
    let per_cell = (0..3)
        .filter(|&a| grid.active(a))
        .fold(1usize, |n, _| n * per_axis);
    counts.fill(0);
    for p in particles.iter() {
        if let Some(c) = cell_of(grid, p.position) {
            counts[c] += 1;
        }
    }
    under.clear();
    over.clear();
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
/// from `interior` into the neighbour. Populates `faces` with
/// `(dest_cell, axis, outward_sign, face_ijk, outward_speed)`.
fn interior_outflow_faces_into(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    interior: &[bool],
    faces: &mut Vec<(usize, usize, f64, [usize; 3], f64)>,
) {
    let n = grid.dims();
    let solids = grid.solids();
    faces.clear();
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
#[allow(clippy::too_many_arguments)]
fn balance_interior_boundary_flux(
    grid: &Grid,
    u: &[Vec<f64>; 3],
    interior: &[bool],
    particles: &mut Vec<Particle>,
    drains: &[Drain],
    dt: f64,
    rng: &mut Rng,
    faces: &mut Vec<(usize, usize, f64, [usize; 3], f64)>,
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

    interior_outflow_faces_into(grid, u, interior, faces);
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

    for &(dest, axis, sign, _f_ijk, vn) in faces.iter() {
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
/// cull at `dist > band_cells + 1`). Uses reusable scratch storage so no
/// allocations happen during the step. Returns the number of interior cells
/// swallowed by drains.
#[allow(clippy::too_many_arguments)]
pub(super) fn rebalance_narrow_band_with_scratch(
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
    scratch: &mut MotionScratch,
) -> usize {
    let drained_cells = drain_interior_cells(grid, interior, drains);
    balance_interior_boundary_flux(
        grid,
        u,
        interior,
        particles,
        drains,
        dt,
        rng,
        &mut scratch.faces,
    );
    mark_liquid_mask(grid, particles, interior, liquid);

    let max_dist = (band_cells + 2).min(u16::MAX as usize) as u16;
    distance_to_air_into(
        grid,
        liquid,
        max_dist,
        &mut scratch.dist,
        &mut scratch.queue,
    );
    let band_limit = band_cells.min(u16::MAX as usize) as u16;
    let cull_limit = (band_cells + 1).min(u16::MAX as usize) as u16;

    reseed_band_cells(
        grid,
        u,
        &scratch.dist,
        band_limit,
        interior,
        particles,
        per_axis,
        rng,
        &mut scratch.to_reseed,
        &mut scratch.occupied,
    );
    cull_deep_particles(
        grid,
        liquid,
        &scratch.dist,
        cull_limit,
        per_axis,
        interior,
        particles,
        &mut scratch.counts,
        &mut scratch.under,
        &mut scratch.over,
    );
    mark_liquid_mask(grid, particles, interior, liquid);

    drained_cells
}

/// Allocating convenience wrapper around [`rebalance_narrow_band_with_scratch`].
#[cfg(test)]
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
    let mut scratch = MotionScratch::new(grid.cell_count());
    rebalance_narrow_band_with_scratch(
        grid,
        u,
        liquid,
        interior,
        particles,
        drains,
        per_axis,
        band_cells,
        dt,
        rng,
        &mut scratch,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Boundaries;
    use alloc::vec;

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

        let u_up = [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![2.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        particles.push(at(1.5, 2.5));
        let count_with_inflow = particles.len();
        let mut faces = Vec::new();
        balance_interior_boundary_flux(
            &g,
            &u_up,
            &interior,
            &mut particles,
            &[],
            0.25,
            &mut rng,
            &mut faces,
        );
        assert_eq!(particles.len(), count_with_inflow);
        assert!(particles.iter().all(|p| p.position[1] >= 3.0));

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
