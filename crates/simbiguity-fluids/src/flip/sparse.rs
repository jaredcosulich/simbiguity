//! Sparse active-region packing for the liquid pressure solve.
//!
//! When water fills a small corner of a larger box (for example a glass or
//! basin in a 64³ or 128³ domain), solving Poisson over the whole grid wastes
//! work on empty air cells. This module extracts the 1-cell-padded bounding
//! box around the active liquid cells into a smaller [`Grid`], lets
//! [`crate::poisson::project_with_sources`] solve on that compact grid, and
//! scatters the pressure and face velocities back onto the full grid.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::{Boundaries, Boundary, Grid};

/// A compact sub-grid packed from the active liquid region of a full [`Grid`].
#[allow(dead_code)]
pub(super) struct SparseDomain {
    /// Lower corner `[i, j, k]` of the sub-grid inside the full grid.
    pub(super) lo: [usize; 3],
    /// The compact sub-grid spanning `lo..hi`.
    pub(super) grid: Grid,
    /// Liquid cell mask on the sub-grid.
    pub(super) liquid: Vec<bool>,
    /// Warm-start / solved pressure potential on the sub-grid.
    pub(super) phi: Vec<f64>,
    /// Divergence sources on the sub-grid (empty if the full solve has none).
    pub(super) sources: Vec<f64>,
    /// Ghost-fluid level set on the sub-grid (empty if ghost-fluid is off).
    pub(super) level: Vec<f64>,
    /// Face velocities on the sub-grid.
    pub(super) u: [Vec<f64>; 3],
}

/// Inclusive cell-index bounds `(lo, hi)` of all `true` cells in `liquid`,
/// or `None` when there is no liquid at all.
pub(super) fn active_bounds(grid: &Grid, liquid: &[bool]) -> Option<([usize; 3], [usize; 3])> {
    let mut lo = [usize::MAX; 3];
    let mut hi = [0usize; 3];
    let mut any = false;
    for (c, &is_liq) in liquid.iter().enumerate() {
        if is_liq {
            any = true;
            let ijk = grid.cell_ijk(c);
            for a in 0..3 {
                lo[a] = lo[a].min(ijk[a]);
                hi[a] = hi[a].max(ijk[a]);
            }
        }
    }
    any.then_some((lo, hi))
}

/// Pads an inclusive liquid box `(lo, hi)` by 1 cell on every active side,
/// clamped to `grid.dims()`, ensuring x and y are at least 2 cells wide so a
/// valid sub-[`Grid`] can be constructed. Returns half-open `(sub_lo, sub_hi)`.
#[allow(dead_code)]
pub(super) fn padded_subgrid_range(
    grid: &Grid,
    lo: [usize; 3],
    hi: [usize; 3],
) -> ([usize; 3], [usize; 3]) {
    let n = grid.dims();
    let mut sub_lo = [0usize; 3];
    let mut sub_hi = [0usize; 3];
    for a in 0..3 {
        if grid.active(a) {
            let mut l = lo[a].saturating_sub(1);
            let mut h = (hi[a] + 2).min(n[a]);
            if a < 2 && h - l < 2 {
                if h < n[a] {
                    h += 1;
                } else {
                    l = l.saturating_sub(1);
                }
            }
            sub_lo[a] = l;
            sub_hi[a] = h;
        } else {
            sub_lo[a] = 0;
            sub_hi[a] = 1;
        }
    }
    (sub_lo, sub_hi)
}

/// Computes the outer [`Boundaries`] of the sub-grid `[sub_lo, sub_hi)`:
/// faces touching the full box's wall keep the full box's boundary condition,
/// while interior cuts become [`Boundary::Open`] (air at `φ = 0`).
#[allow(dead_code)]
pub(super) fn subgrid_boundaries(
    grid: &Grid,
    sub_lo: [usize; 3],
    sub_hi: [usize; 3],
) -> Boundaries {
    let n = grid.dims();
    let full_b = grid.boundaries();
    let axis_b = |a: usize| {
        let [fb0, fb1] = full_b.axis(a);
        let b0 = if sub_lo[a] == 0 { fb0 } else { Boundary::Open };
        let b1 = if sub_hi[a] == n[a] {
            fb1
        } else {
            Boundary::Open
        };
        [b0, b1]
    };
    Boundaries {
        x: axis_b(0),
        y: axis_b(1),
        z: axis_b(2),
    }
}

impl SparseDomain {
    /// Packs the active liquid region `(lo, hi)` into a compact [`SparseDomain`]
    /// when the box is non-periodic and the padded sub-grid covers less than
    /// half the full grid. Returns `None` if solving on the full grid is better.
    #[allow(clippy::too_many_arguments)]
    #[allow(dead_code)]
    pub(super) fn pack(
        grid: &Grid,
        lo: [usize; 3],
        hi: [usize; 3],
        liquid: &[bool],
        pressure: &[f64],
        u: &[Vec<f64>; 3],
        sources: &[f64],
        level: Option<&[f64]>,
    ) -> Option<SparseDomain> {
        if grid.periodic(0) || grid.periodic(1) || grid.periodic(2) {
            return None;
        }
        let (sub_lo, sub_hi) = padded_subgrid_range(grid, lo, hi);
        let sub_n = [
            sub_hi[0] - sub_lo[0],
            sub_hi[1] - sub_lo[1],
            sub_hi[2] - sub_lo[2],
        ];
        let sub_cells = sub_n[0] * sub_n[1] * sub_n[2];
        if sub_n[0] < 2 || sub_n[1] < 2 || sub_cells * 2 >= grid.cell_count() {
            return None;
        }

        let sub_bounds = subgrid_boundaries(grid, sub_lo, sub_hi);
        let mut sub_grid =
            Grid::new(sub_n[0], sub_n[1], sub_n[2], grid.spacing(), sub_bounds).ok()?;

        let mut sub_solids = vec![false; sub_cells];
        let mut sub_liquid = vec![false; sub_cells];
        let mut sub_phi = vec![0.0; sub_cells];
        let has_sources = !sources.is_empty();
        let mut sub_sources = if has_sources {
            vec![0.0; sub_cells]
        } else {
            Vec::new()
        };
        let mut sub_level = if level.is_some() {
            vec![0.5; sub_cells]
        } else {
            Vec::new()
        };

        let full_solids = grid.solids();
        for sk in 0..sub_n[2] {
            for sj in 0..sub_n[1] {
                for si in 0..sub_n[0] {
                    let sc = sub_grid.cell(si, sj, sk);
                    let fc = grid.cell(sub_lo[0] + si, sub_lo[1] + sj, sub_lo[2] + sk);
                    sub_solids[sc] = full_solids[fc];
                    sub_liquid[sc] = liquid[fc];
                    sub_phi[sc] = pressure[fc];
                    if has_sources {
                        sub_sources[sc] = sources[fc];
                    }
                    if let Some(full_level) = level {
                        sub_level[sc] = full_level[fc];
                    }
                }
            }
        }
        sub_grid.set_solids(sub_solids);

        let mut sub_u = [
            vec![0.0; sub_grid.face_dims(0).iter().product()],
            vec![0.0; sub_grid.face_dims(1).iter().product()],
            vec![0.0; sub_grid.face_dims(2).iter().product()],
        ];
        for (a, field) in sub_u.iter_mut().enumerate() {
            if !sub_grid.active(a) {
                continue;
            }
            let sd = sub_grid.face_dims(a);
            for sk in 0..sd[2] {
                for sj in 0..sd[1] {
                    for si in 0..sd[0] {
                        let sf = sub_grid.face(a, si, sj, sk);
                        let ff = grid.face(a, sub_lo[0] + si, sub_lo[1] + sj, sub_lo[2] + sk);
                        field[sf] = u[a][ff];
                    }
                }
            }
        }

        Some(SparseDomain {
            lo: sub_lo,
            grid: sub_grid,
            liquid: sub_liquid,
            phi: sub_phi,
            sources: sub_sources,
            level: sub_level,
            u: sub_u,
        })
    }

    /// Scatters the solved pressure and updated face velocities back into the
    /// full grid and re-imposes outer wall boundary conditions.
    #[allow(dead_code)]
    pub(super) fn scatter_back(
        &self,
        full_grid: &Grid,
        full_pressure: &mut [f64],
        full_u: &mut [Vec<f64>; 3],
    ) {
        let sub_n = self.grid.dims();
        full_pressure.fill(0.0);
        for sk in 0..sub_n[2] {
            for sj in 0..sub_n[1] {
                for si in 0..sub_n[0] {
                    let sc = self.grid.cell(si, sj, sk);
                    let fc = full_grid.cell(self.lo[0] + si, self.lo[1] + sj, self.lo[2] + sk);
                    full_pressure[fc] = self.phi[sc];
                }
            }
        }
        for (a, field) in self.u.iter().enumerate() {
            if !self.grid.active(a) {
                continue;
            }
            let sd = self.grid.face_dims(a);
            for sk in 0..sd[2] {
                for sj in 0..sd[1] {
                    for si in 0..sd[0] {
                        let sf = self.grid.face(a, si, sj, sk);
                        let ff =
                            full_grid.face(a, self.lo[0] + si, self.lo[1] + sj, self.lo[2] + sk);
                        full_u[a][ff] = field[sf];
                    }
                }
            }
            full_grid.impose(a, &mut full_u[a]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_16() -> Grid {
        Grid::new(16, 16, 1, 0.1, Boundaries::closed()).expect("valid 16x16 grid")
    }

    /// An empty liquid mask has no active bounds, while a cluster of liquid
    /// cells reports its exact inclusive min/max cell coordinates.
    #[test]
    fn active_bounds_finds_liquid_extent_or_none() {
        let g = box_16();
        let mut liq = vec![false; g.cell_count()];
        assert_eq!(active_bounds(&g, &liq), None);
        liq[g.cell(3, 4, 0)] = true;
        liq[g.cell(6, 8, 0)] = true;
        assert_eq!(active_bounds(&g, &liq), Some(([3, 4, 0], [6, 8, 0])));
    }

    /// Padding expands each active axis by one cell on both sides, clamps to
    /// the box walls, and keeps a flat z axis at `[0, 1)`.
    #[test]
    fn padded_subgrid_range_pads_and_clamps() {
        let g = box_16();
        assert_eq!(
            padded_subgrid_range(&g, [0, 5, 0], [2, 5, 0]),
            ([0, 4, 0], [4, 7, 1])
        );
        assert_eq!(
            padded_subgrid_range(&g, [15, 15, 0], [15, 15, 0]),
            ([14, 14, 0], [16, 16, 1])
        );
    }

    /// Sides of the sub-grid flush with the outer box keep the box's wall
    /// condition; interior cuts become open air boundaries.
    #[test]
    fn subgrid_boundaries_preserves_walls_and_opens_interior_cuts() {
        let g = box_16();
        let b = subgrid_boundaries(&g, [0, 4, 0], [5, 16, 1]);
        assert_eq!(b.x, [Boundary::Wall, Boundary::Open]);
        assert_eq!(b.y, [Boundary::Open, Boundary::Wall]);
    }

    /// Packing succeeds when liquid fills a small corner of a non-periodic
    /// box, skips when liquid covers more than half or on a periodic grid,
    /// and scatters pressure and velocities back to exact full-grid cells.
    #[test]
    fn pack_and_scatter_round_trip_fields_and_skip_dense_or_periodic() {
        let mut g = box_16();
        g.set_solid([2, 2, 0], true).expect("solid");
        let mut liq = vec![false; g.cell_count()];
        liq[g.cell(1, 1, 0)] = true;
        liq[g.cell(2, 1, 0)] = true;
        let mut p = vec![0.0; g.cell_count()];
        p[g.cell(1, 1, 0)] = 3.5;
        let mut u = [
            vec![0.0; g.face_dims(0).iter().product()],
            vec![0.0; g.face_dims(1).iter().product()],
            vec![0.0; g.face_dims(2).iter().product()],
        ];
        u[0][g.face(0, 2, 1, 0)] = 1.25;
        let sources = vec![0.5; g.cell_count()];
        let level = vec![-0.25; g.cell_count()];

        let (lo, hi) = active_bounds(&g, &liq).expect("non-empty");
        let mut dom = SparseDomain::pack(&g, lo, hi, &liq, &p, &u, &sources, Some(&level))
            .expect("sparse region packs");
        assert_eq!(dom.lo, [0, 0, 0]);
        assert_eq!(dom.grid.dims(), [4, 3, 1]);
        assert!(dom.grid.solids()[dom.grid.cell(2, 2, 0)]);
        assert_eq!(dom.phi[dom.grid.cell(1, 1, 0)], 3.5);
        assert_eq!(dom.u[0][dom.grid.face(0, 2, 1, 0)], 1.25);

        dom.phi[dom.grid.cell(2, 1, 0)] = -2.0;
        dom.u[0][dom.grid.face(0, 2, 1, 0)] = 4.0;
        dom.scatter_back(&g, &mut p, &mut u);
        assert_eq!(p[g.cell(2, 1, 0)], -2.0);
        assert_eq!(u[0][g.face(0, 2, 1, 0)], 4.0);

        // Dense liquid skips sparse packing.
        let dense = vec![true; g.cell_count()];
        let (dlo, dhi) = active_bounds(&g, &dense).expect("dense");
        assert!(SparseDomain::pack(&g, dlo, dhi, &dense, &p, &u, &[], None).is_none());

        // Periodic grid skips sparse packing.
        let mut pb = Boundaries::closed();
        pb.x = [Boundary::Periodic; 2];
        let pg = Grid::new(16, 16, 1, 0.1, pb).expect("periodic");
        assert!(SparseDomain::pack(&pg, lo, hi, &liq, &p, &u, &[], None).is_none());
    }
}
