//! Between the particles and the grid: sharing the particles' velocity with
//! the faces (step 1 of the liquid step), and measuring how crowded the
//! particles are so bunched-up water can be pushed apart again.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

use super::extrapolate::face_touches_mask;
use super::Particle;
use crate::advect::face_position;
use crate::grid::{Face, Grid};

/// Crowding below this much over the fill density (after averaging with
/// the neighbours) is treated as the normal scatter of randomly placed
/// particles, not as lost volume.
pub(super) const CROWDING_SLACK: f64 = 0.05;

/// The lower corner and the fraction along each active axis of the 2×2×2
/// block of samples around `g` (a position in sample units, already
/// clamped to `[0, d − 1]`).
fn tent_base(grid: &Grid, g: [f64; 3], d: [usize; 3]) -> ([usize; 3], [f64; 3]) {
    let mut base = [0usize; 3];
    let mut t = [0.0; 3];
    for b in 0..3 {
        if !grid.active(b) {
            continue;
        }
        let i0 = (g[b] as usize).min(d[b].saturating_sub(2));
        base[b] = i0;
        t[b] = g[b] - i0 as f64;
    }
    (base, t)
}

/// Calls `visit(index, weight)` for each of the up to eight samples around
/// `base`, with the tent ("trilinear") weight of each. A flat axis has only
/// one sample, so corners that would step along it are skipped.
fn tent_corners(
    grid: &Grid,
    base: [usize; 3],
    t: [f64; 3],
    mut visit: impl FnMut([usize; 3], f64),
) {
    for dk in 0..2 {
        for dj in 0..2 {
            for di in 0..2 {
                let corner = [di, dj, dk];
                let mut w = 1.0;
                let mut idx = base;
                for b in 0..3 {
                    if !grid.active(b) {
                        if corner[b] == 1 {
                            w = 0.0;
                        }
                        continue;
                    }
                    w *= if corner[b] == 0 { 1.0 - t[b] } else { t[b] };
                    idx[b] += corner[b];
                }
                if w > 0.0 {
                    visit(idx, w);
                }
            }
        }
    }
}

/// Splats particle velocities onto the faces with tent weights. Returns
/// the weighted-average velocity and the total weight per face.
///
/// A face with no particle near it gets weight zero and velocity zero; the
/// caller extends the velocity into those faces afterwards.
/// Weighted-average velocity and total weight per face, writing into preallocated buffers
/// `sum` and `weight`.
pub(super) fn particles_to_grid_into(
    grid: &Grid,
    particles: &[Particle],
    sum: &mut [Vec<f64>; 3],
    weight: &mut [Vec<f64>; 3],
) {
    let h = grid.spacing();
    for a in 0..3 {
        sum[a].fill(0.0);
        weight[a].fill(0.0);
        if !grid.active(a) {
            continue;
        }
        let d = grid.face_dims(a);
        let mut offset = [0.5; 3];
        offset[a] = 0.0;
        for p in particles {
            // The lower face index and fraction along each axis.
            let mut g = [0.0; 3];
            for b in 0..3 {
                g[b] = simbiguity_math::clamp_f64(
                    p.position[b] / h - offset[b],
                    0.0,
                    (d[b] - 1) as f64,
                );
            }
            if !g.iter().all(|x| x.is_finite()) {
                continue;
            }
            let (base, t) = tent_base(grid, g, d);
            tent_corners(grid, base, t, |idx, w| {
                let f = grid.face(a, idx[0], idx[1], idx[2]);
                sum[a][f] += w * p.velocity[a];
                weight[a][f] += w;
            });
        }
        for (s, w) in sum[a].iter_mut().zip(&weight[a]) {
            if *w > 0.0 {
                *s /= w;
            }
        }
    }
}

#[allow(dead_code)]
pub(super) fn particles_to_grid(
    grid: &Grid,
    particles: &[Particle],
) -> ([Vec<f64>; 3], [Vec<f64>; 3]) {
    let mut sum: [Vec<f64>; 3] = [
        vec![0.0; grid.face_dims(0).iter().product()],
        vec![0.0; grid.face_dims(1).iter().product()],
        vec![0.0; grid.face_dims(2).iter().product()],
    ];
    let mut weight = sum.clone();
    particles_to_grid_into(grid, particles, &mut sum, &mut weight);
    (sum, weight)
}

/// Accumulates normalized tent-weighted particle crowding into `crowd`
/// without allocating.
fn accumulate_crowding_into(
    grid: &Grid,
    particles: &[Particle],
    per_cell: usize,
    crowd: &mut [f64],
) {
    let cells = grid.cell_count();
    let h = grid.spacing();
    let n = grid.dims();
    crowd[..cells].fill(0.0);
    for p in particles {
        let mut g = [0.0; 3];
        for a in 0..3 {
            g[a] = simbiguity_math::clamp_f64(p.position[a] / h - 0.5, 0.0, (n[a] - 1) as f64);
        }
        let (base, t) = tent_base(grid, g, n);
        tent_corners(grid, base, t, |idx, w| {
            crowd[grid.cell(idx[0], idx[1], idx[2])] += w;
        });
    }
    let full = per_cell.max(1) as f64;
    for s in &mut crowd[..cells] {
        *s /= full;
    }
}

/// How crowded each cell is, 1 meaning the fill density: the particles'
/// tent weights summed at the cell centre, divided by `per_cell`, the
/// particles a full cell holds.
pub(super) fn crowding(grid: &Grid, particles: &[Particle], per_cell: usize) -> Vec<f64> {
    let mut sum = vec![0.0; grid.cell_count()];
    accumulate_crowding_into(grid, particles, per_cell, &mut sum);
    sum
}

/// The divergence each water cell is asked for: enough to undo `k` (the
/// density correction, 0 to 1) of its crowding beyond the fill density in
/// one step of `dt` seconds.
///
/// Particles placed at random inside their sub-cells make the raw
/// crowding scatter by about ±15 % even in perfectly still water, so it
/// is first averaged over each cell and its water neighbours, and only
/// crowding more than [`CROWDING_SLACK`] above the fill density counts.
/// Cells at or below it (including the half-empty ones at the surface)
/// are left alone, so still water stays exactly still. Returns an empty
/// list (no sources at all) when `k` is zero.
#[cfg(test)]
pub(super) fn crowding_sources(
    grid: &Grid,
    particles: &[Particle],
    per_cell: usize,
    liquid: &[bool],
    k: f64,
    dt: f64,
) -> Vec<f64> {
    crowding_sources_narrow_band(grid, particles, &[], per_cell, liquid, k, dt)
}

/// Adds the tent-weight contribution of deep `interior` cells (which carry no
/// particles) onto neighbouring narrow-band cells so seam cells see normal
/// density `1.0` instead of an artificial drop beside the interior.
fn add_interior_crowding(grid: &Grid, interior: &[bool], crowd: &mut [f64]) {
    let n = grid.dims();
    let h = grid.spacing();
    let active_axes = (0..3).filter(|&a| grid.active(a)).count();
    let w_scale = 1.0 / (1usize << active_axes) as f64;
    let per = |a: usize| if grid.active(a) { 2usize } else { 1usize };

    for (c, &is_int) in interior.iter().enumerate() {
        if !is_int {
            continue;
        }
        let ijk = grid.cell_ijk(c);
        // Only interior cells on the boundary can touch a non-interior cell's tent.
        let on_boundary = (0..3).any(|a| {
            if !grid.active(a) {
                return false;
            }
            let lo_out = ijk[a] > 0 && {
                let mut nb = ijk;
                nb[a] -= 1;
                !interior[grid.cell(nb[0], nb[1], nb[2])]
            };
            let hi_out = ijk[a] + 1 < n[a] && {
                let mut nb = ijk;
                nb[a] += 1;
                !interior[grid.cell(nb[0], nb[1], nb[2])]
            };
            lo_out || hi_out
        });
        if !on_boundary {
            continue;
        }
        for sk in 0..per(2) {
            for sj in 0..per(1) {
                for si in 0..per(0) {
                    let s = [si, sj, sk];
                    let mut g = [0.0; 3];
                    for a in 0..3 {
                        let p = if grid.active(a) {
                            (ijk[a] as f64 + 0.25 + 0.5 * s[a] as f64) * h
                        } else {
                            0.5 * h
                        };
                        g[a] = (p / h - 0.5).clamp(0.0, (n[a] - 1) as f64);
                    }
                    let (base, t) = tent_base(grid, g, n);
                    tent_corners(grid, base, t, |idx, w| {
                        crowd[grid.cell(idx[0], idx[1], idx[2])] += w * w_scale;
                    });
                }
            }
        }
    }
    for (c, &is_int) in interior.iter().enumerate() {
        if is_int {
            crowd[c] = 1.0;
        }
    }
}

/// Like [`crowding_sources`], treating deep grid-only `interior` cells as
/// having normal fill density (`1.0`) and requiring no particle-crowding
/// push, so narrow-band particles beside the interior stay balanced.
/// Like [`crowding_sources_narrow_band`], populating `crowd` and `sources` scratch buffers
/// without allocating.
#[allow(clippy::too_many_arguments)]
pub(super) fn crowding_sources_narrow_band_into(
    grid: &Grid,
    particles: &[Particle],
    interior: &[bool],
    per_cell: usize,
    liquid: &[bool],
    k: f64,
    dt: f64,
    crowd: &mut [f64],
    sources: &mut [f64],
) {
    let cells = grid.cell_count();
    if k == 0.0 {
        sources[..cells].fill(0.0);
        return;
    }
    let n = grid.dims();
    accumulate_crowding_into(grid, particles, per_cell, crowd);
    let has_interior = interior.len() == cells && interior.iter().any(|&v| v);
    if has_interior {
        add_interior_crowding(grid, interior, &mut crowd[..cells]);
    }
    for c in 0..cells {
        if !liquid[c] || (has_interior && interior[c]) {
            sources[c] = 0.0;
            continue;
        }
        let ijk = grid.cell_ijk(c);
        let (mut total, mut count) = (crowd[c], 1.0);
        for a in 0..3 {
            for up in [false, true] {
                let mut nb = ijk;
                if up && ijk[a] + 1 < n[a] {
                    nb[a] += 1;
                } else if !up && ijk[a] > 0 {
                    nb[a] -= 1;
                } else {
                    continue;
                }
                let m = grid.cell(nb[0], nb[1], nb[2]);
                if liquid[m] {
                    total += crowd[m];
                    count += 1.0;
                }
            }
        }
        let excess = total / count - 1.0 - CROWDING_SLACK;
        sources[c] = if excess > 0.0 { k * excess / dt } else { 0.0 };
    }
}

#[allow(dead_code)]
pub(super) fn crowding_sources_narrow_band(
    grid: &Grid,
    particles: &[Particle],
    interior: &[bool],
    per_cell: usize,
    liquid: &[bool],
    k: f64,
    dt: f64,
) -> Vec<f64> {
    if k == 0.0 {
        return Vec::new();
    }
    let cells = grid.cell_count();
    let mut crowd = vec![0.0; cells];
    let mut sources = vec![0.0; cells];
    crowding_sources_narrow_band_into(
        grid,
        particles,
        interior,
        per_cell,
        liquid,
        k,
        dt,
        &mut crowd,
        &mut sources,
    );
    sources
}

/// RK2 midpoint backtrace of face `ijk` of component `a` through `old_u` over `dt`.
fn backtrace_face(
    grid: &Grid,
    old_u: &[Vec<f64>; 3],
    a: usize,
    ijk: [usize; 3],
    dt: f64,
) -> [f64; 3] {
    let p = face_position(grid, a, ijk);
    let v1 = grid.velocity_at(old_u, p);
    let mid = [
        p[0] - 0.5 * dt * v1[0],
        p[1] - 0.5 * dt * v1[1],
        p[2] - 0.5 * dt * v1[2],
    ];
    let v2 = grid.velocity_at(old_u, mid);
    [p[0] - dt * v2[0], p[1] - dt * v2[1], p[2] - dt * v2[2]]
}

/// Semi-Lagrangian RK2 grid velocity advection for faces touching deep
/// `interior` liquid cells that carry no particles. Every free face bordering
/// an `interior` cell takes the backtraced grid velocity directly so faces on
/// the band/interior seam never suffer a one-sided particle-splat bias.
pub(super) fn advect_interior_faces(
    grid: &Grid,
    old_u: &[Vec<f64>; 3],
    interior: &[bool],
    u: &mut [Vec<f64>; 3],
    weight: &mut [Vec<f64>; 3],
    dt: f64,
) {
    if interior.len() != grid.cell_count() || !interior.iter().any(|&v| v) {
        return;
    }
    for a in 0..3 {
        if !grid.active(a) {
            continue;
        }
        let d = grid.face_dims(a);
        let kinds = grid.face_kinds(a);
        for k in 0..d[2] {
            for j in 0..d[1] {
                for i in 0..d[0] {
                    let f = i + d[0] * (j + d[1] * k);
                    if kinds[f] != Face::Free {
                        continue;
                    }
                    let ijk = [i, j, k];
                    if !face_touches_mask(grid, interior, a, ijk) {
                        continue;
                    }
                    let back = backtrace_face(grid, old_u, a, ijk, dt);
                    u[a][f] = grid.sample_face(a, &old_u[a], back);
                    weight[a][f] = 1.0;
                }
            }
        }
    }
}

/// How full each cell is, 0 (no particle) to 1 (at least `per_cell`, the
/// particles a freshly filled cell holds): a plain count of the particles
/// inside the cell. Particles outside the box count nowhere.
#[cfg(test)]
pub(super) fn fill_fractions(grid: &Grid, particles: &[Particle], per_cell: usize) -> Vec<f64> {
    fill_fractions_narrow_band(grid, particles, &[], per_cell)
}

/// Fills `fractions` (and uses `count` scratch buffer) without allocating.
pub(super) fn fill_fractions_narrow_band_into(
    grid: &Grid,
    particles: &[Particle],
    interior: &[bool],
    per_cell: usize,
    count: &mut [usize],
    fractions: &mut [f64],
) {
    let cells = grid.cell_count();
    count[..cells].fill(0);
    for p in particles {
        if let Some(c) = super::motion::cell_of(grid, p.position) {
            count[c] += 1;
        }
    }
    let full = per_cell.max(1) as f64;
    let has_interior = interior.len() == cells;
    for c in 0..cells {
        fractions[c] = if has_interior && interior[c] {
            1.0
        } else {
            (count[c] as f64 / full).min(1.0)
        };
    }
}

/// Like [`fill_fractions`], reporting `1.0` for deep grid-only `interior`
/// liquid cells.
#[allow(dead_code)]
pub(super) fn fill_fractions_narrow_band(
    grid: &Grid,
    particles: &[Particle],
    interior: &[bool],
    per_cell: usize,
) -> Vec<f64> {
    let cells = grid.cell_count();
    let mut count = vec![0usize; cells];
    let mut fractions = vec![0.0; cells];
    fill_fractions_narrow_band_into(
        grid,
        particles,
        interior,
        per_cell,
        &mut count,
        &mut fractions,
    );
    fractions
}

/// A unique number for the sub-cell (of `m` per axis) holding `p`.
pub(super) fn subcell_key(grid: &Grid, m: usize, p: [f64; 3]) -> usize {
    let sub = grid.spacing() / m as f64;
    let n = grid.dims();
    let mut key = 0usize;
    for a in (0..3).rev() {
        let span = n[a] * m;
        let i = (float::floor(p[a] / sub).max(0.0) as usize).min(span - 1);
        key = key * span + i;
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::Boundaries;

    /// A 2D grid of 4 × 4 one-metre cells, so positions read as cell units.
    fn grid() -> Grid {
        Grid::new(4, 4, 1, 1.0, Boundaries::closed()).expect("valid grid")
    }

    fn still(x: f64, y: f64) -> Particle {
        Particle {
            position: [x, y, 0.5],
            velocity: [0.0; 3],
        }
    }

    /// Four particles in every cell, at the quarter points: the evenly
    /// spread water a fresh fill makes.
    fn even_fill() -> Vec<Particle> {
        let mut out = Vec::new();
        for j in 0..8 {
            for i in 0..8 {
                out.push(still(0.25 + 0.5 * i as f64, 0.25 + 0.5 * j as f64));
            }
        }
        out
    }

    /// One particle in the middle of a cell, moving right at 2 m/s, lies
    /// halfway between the cell's left and right faces, so each takes half
    /// its weight; both read its velocity, and faces it does not touch get
    /// no weight at all.
    #[test]
    fn particles_to_grid_shares_a_velocity_between_the_nearest_faces() {
        let g = grid();
        let mut p = still(1.5, 1.5);
        p.velocity = [2.0, 0.0, 0.0];
        let (u, w) = particles_to_grid(&g, &[p]);
        let (left, right) = (g.face(0, 1, 1, 0), g.face(0, 2, 1, 0));
        assert_eq!((w[0][left], w[0][right]), (0.5, 0.5));
        assert_eq!((u[0][left], u[0][right]), (2.0, 2.0));
        assert_eq!(w[0].iter().sum::<f64>(), 1.0);
        assert_eq!(w[0][g.face(0, 0, 0, 0)], 0.0);
    }

    /// Two particles at the same spot, at 1 m/s and 3 m/s, give the faces
    /// their weighted average, 2 m/s: the grid sees the mean motion.
    #[test]
    fn particles_to_grid_averages_particles_on_a_face() {
        let g = grid();
        let mut a = still(2.0, 1.5);
        a.velocity = [1.0, 0.0, 0.0];
        let mut b = a;
        b.velocity = [3.0, 0.0, 0.0];
        let (u, w) = particles_to_grid(&g, &[a, b]);
        let f = g.face(0, 2, 1, 0);
        assert_eq!(w[0][f], 2.0);
        assert_eq!(u[0][f], 2.0);
    }

    /// No particles, no weight: every face is empty and reads zero, and the
    /// flat z axis of a 2D grid is never touched.
    #[test]
    fn particles_to_grid_with_no_water_is_empty() {
        let (u, w) = particles_to_grid(&grid(), &[]);
        for a in 0..3 {
            assert!(u[a].iter().all(|v| *v == 0.0));
            assert!(w[a].iter().all(|v| *v == 0.0));
        }
    }

    /// Evenly spread water is exactly as crowded as a fresh fill, 1, in
    /// every cell, the walls included; doubling the particles doubles it.
    #[test]
    fn crowding_of_an_even_fill_is_one_everywhere() {
        let g = grid();
        let mut water = even_fill();
        for c in crowding(&g, &water, 4) {
            assert!((c - 1.0).abs() < 1e-12, "crowding {c}");
        }
        water.extend(even_fill());
        for c in crowding(&g, &water, 4) {
            assert!((c - 2.0).abs() < 1e-12, "crowding {c}");
        }
    }

    /// Water at its normal density asks for no correction, and neither
    /// does a correction strength of zero, which skips the work entirely.
    #[test]
    fn crowding_sources_leave_evenly_spread_water_alone() {
        let g = grid();
        let water = even_fill();
        let liquid = vec![true; g.cell_count()];
        assert!(crowding_sources(&g, &water, 4, &liquid, 0.5, 0.1)
            .iter()
            .all(|s| *s == 0.0));
        assert!(crowding_sources(&g, &water, 4, &liquid, 0.0, 0.1).is_empty());
    }

    /// Twice as crowded as it should be: the excess beyond the 5 % slack is
    /// 0.95, and asking to undo half of it (k = 0.5) in a 0.1 s step means
    /// a divergence of 0.5 × 0.95 / 0.1 = 4.75 per second. Air cells ask for
    /// nothing.
    #[test]
    fn crowding_sources_push_doubled_up_water_apart() {
        let g = grid();
        let mut water = even_fill();
        water.extend(even_fill());
        let mut liquid = vec![true; g.cell_count()];
        liquid[0] = false;
        let s = crowding_sources(&g, &water, 4, &liquid, 0.5, 0.1);
        assert_eq!(s[0], 0.0);
        assert!((s[5] - 4.75).abs() < 1e-12, "source {}", s[5]);
    }

    /// How full a cell is counts the particles in it: four is full, two is
    /// half, more than four still reads full, and a particle outside the
    /// box counts nowhere.
    #[test]
    fn fill_fractions_count_particles_per_cell() {
        let g = grid();
        let mut water = vec![still(0.2, 0.2), still(0.7, 0.2), still(5.0, 0.5)];
        for _ in 0..6 {
            water.push(still(3.5, 3.5));
        }
        let f = fill_fractions(&g, &water, 4);
        assert_eq!(f[g.cell(0, 0, 0)], 0.5);
        assert_eq!(f[g.cell(3, 3, 0)], 1.0);
        assert_eq!(f.iter().sum::<f64>(), 1.5);
    }

    /// Sub-cell keys: two points in the same quarter of a cell share a
    /// key, a point in the next quarter does not, and a point a hair
    /// outside the box is counted in the nearest sub-cell.
    #[test]
    fn subcell_key_names_each_quarter_cell() {
        let g = grid();
        let k = |x, y| subcell_key(&g, 2, [x, y, 0.5]);
        assert_eq!(k(0.1, 0.1), k(0.4, 0.4));
        assert_ne!(k(0.1, 0.1), k(0.6, 0.1));
        assert_ne!(k(0.1, 0.1), k(0.1, 0.6));
        assert_eq!(k(-0.01, 0.1), k(0.1, 0.1));
    }

    /// Deep grid-only interior cells report fill fraction 1.0 even with zero
    /// particles, and request zero crowding divergence while shielding
    /// adjacent band cells from under-counting density.
    #[test]
    fn narrow_band_fill_and_crowding_treat_interior_as_full() {
        let g = grid();
        let mut interior = vec![false; g.cell_count()];
        interior[g.cell(1, 1, 0)] = true;
        let f = fill_fractions_narrow_band(&g, &[], &interior, 4);
        assert_eq!(f[g.cell(1, 1, 0)], 1.0);
        assert_eq!(f[g.cell(0, 0, 0)], 0.0);

        let mut water = even_fill();
        water.extend(even_fill());
        let liquid = vec![true; g.cell_count()];
        let s = crowding_sources_narrow_band(&g, &water, &interior, 4, &liquid, 0.5, 0.1);
        assert_eq!(s[g.cell(1, 1, 0)], 0.0);
        assert!(s[g.cell(3, 3, 0)] > 0.0);
    }

    /// Every free face bordering an `interior` cell takes the RK2-backtraced
    /// grid velocity directly and becomes valid, preventing one-sided particle
    /// bias on the band/interior seam while leaving non-interior faces untouched.
    #[test]
    fn advect_interior_faces_advects_and_blends_seam_faces() {
        let g = grid();
        let old_u = [
            vec![2.0; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        let mut interior = vec![false; g.cell_count()];
        interior[g.cell(1, 1, 0)] = true;
        let mut u = [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        let mut w = u.clone();
        let f_zero = g.face(0, 1, 1, 0);
        let f_seam = g.face(0, 2, 1, 0);
        let f_band = g.face(0, 3, 1, 0);
        u[0][f_seam] = 4.0;
        w[0][f_seam] = 0.5;
        u[0][f_band] = 5.0;
        w[0][f_band] = 1.0;
        advect_interior_faces(&g, &old_u, &interior, &mut u, &mut w, 0.1);
        assert_eq!(u[0][f_zero], 2.0);
        assert_eq!(w[0][f_zero], 1.0);
        assert_eq!(u[0][f_seam], 2.0);
        assert_eq!(w[0][f_seam], 1.0);
        assert_eq!(u[0][f_band], 5.0);
    }
}
