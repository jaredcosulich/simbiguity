//! Between the particles and the grid: sharing the particles' velocity with
//! the faces (step 1 of the liquid step), and measuring how crowded the
//! particles are so bunched-up water can be pushed apart again.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

use super::Particle;
use crate::grid::Grid;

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
pub(super) fn particles_to_grid(
    grid: &Grid,
    particles: &[Particle],
) -> ([Vec<f64>; 3], [Vec<f64>; 3]) {
    let h = grid.spacing();
    let mut sum: [Vec<f64>; 3] = [
        vec![0.0; grid.face_dims(0).iter().product()],
        vec![0.0; grid.face_dims(1).iter().product()],
        vec![0.0; grid.face_dims(2).iter().product()],
    ];
    let mut weight = sum.clone();
    for a in 0..3 {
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
                g[b] = (p.position[b] / h - offset[b]).clamp(0.0, (d[b] - 1) as f64);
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
    (sum, weight)
}

/// How crowded each cell is, 1 meaning the fill density: the particles'
/// tent weights summed at the cell centre, divided by `per_cell`, the
/// particles a full cell holds.
pub(super) fn crowding(grid: &Grid, particles: &[Particle], per_cell: usize) -> Vec<f64> {
    let h = grid.spacing();
    let n = grid.dims();
    let mut sum = vec![0.0; grid.cell_count()];
    for p in particles {
        let mut g = [0.0; 3];
        for a in 0..3 {
            g[a] = (p.position[a] / h - 0.5).clamp(0.0, (n[a] - 1) as f64);
        }
        let (base, t) = tent_base(grid, g, n);
        tent_corners(grid, base, t, |idx, w| {
            sum[grid.cell(idx[0], idx[1], idx[2])] += w;
        });
    }
    let full = per_cell as f64;
    sum.iter_mut().for_each(|s| *s /= full);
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
pub(super) fn crowding_sources(
    grid: &Grid,
    particles: &[Particle],
    per_cell: usize,
    liquid: &[bool],
    k: f64,
    dt: f64,
) -> Vec<f64> {
    if k == 0.0 {
        return Vec::new();
    }
    let crowd = crowding(grid, particles, per_cell);
    let n = grid.dims();
    (0..crowd.len())
        .map(|c| {
            if !liquid[c] {
                return 0.0;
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
            if excess > 0.0 {
                k * excess / dt
            } else {
                0.0
            }
        })
        .collect()
}

/// How full each cell is, 0 (no particle) to 1 (at least `per_cell`, the
/// particles a freshly filled cell holds): a plain count of the particles
/// inside the cell. Particles outside the box count nowhere.
pub(super) fn fill_fractions(grid: &Grid, particles: &[Particle], per_cell: usize) -> Vec<f64> {
    let mut count = vec![0usize; grid.cell_count()];
    for p in particles {
        if let Some(c) = super::motion::cell_of(grid, p.position) {
            count[c] += 1;
        }
    }
    let full = per_cell.max(1) as f64;
    count.iter().map(|&n| (n as f64 / full).min(1.0)).collect()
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
}
