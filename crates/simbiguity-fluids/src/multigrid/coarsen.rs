//! Multigrid hierarchy coarsening: grid sizing, 1D interpolation tables,
//! McAdams cell-kind coarsening, and coarse Poisson stencil assembly.

use alloc::vec;
use alloc::vec::Vec;

use crate::grid::{Boundaries, Boundary};

use super::{AxisInterp, CellKind, MgLevel};

/// Whether `dims` can be coarsened another level while keeping every active
/// axis at least 2 cells wide.
pub(super) fn can_coarsen(dims: [usize; 3]) -> bool {
    let active_min = dims.iter().copied().filter(|&n| n > 1).min().unwrap_or(1);
    let cells = dims[0] * dims[1] * dims[2];
    active_min > 2 && cells > 16
}

/// Halves each active axis with ceiling rounding (`(n + 1) / 2`); a flat
/// axis (`n == 1`) stays `1`.
pub(super) fn coarsen_dims(dims: [usize; 3]) -> [usize; 3] {
    [
        if dims[0] > 1 { dims[0].div_ceil(2) } else { 1 },
        if dims[1] > 1 { dims[1].div_ceil(2) } else { 1 },
        if dims[2] > 1 { dims[2].div_ceil(2) } else { 1 },
    ]
}

/// Precomputes 1D trilinear weights `(c0, w0, c1, w1)` for each fine cell
/// along an axis of length `nf` coarsened to `nc`.
pub(super) fn build_axis_interp(nf: usize, nc: usize, bounds: [Boundary; 2]) -> Vec<AxisInterp> {
    if nf == 1 || nc == 1 {
        return vec![
            AxisInterp {
                c0: 0,
                w0: 1.0,
                c1: 0,
                w1: 0.0,
            };
            nf
        ];
    }
    let periodic = bounds[0] == Boundary::Periodic;
    let mut out = Vec::with_capacity(nf);
    for i in 0..nf {
        let parent = (i / 2).min(nc - 1);
        let even = i % 2 == 0;
        let (c1, w0, w1) = if even {
            if parent > 0 {
                (parent - 1, 0.75, 0.25)
            } else if periodic {
                (nc - 1, 0.75, 0.25)
            } else if bounds[0] == Boundary::Open {
                (0, 0.75, 0.0)
            } else {
                (0, 1.0, 0.0)
            }
        } else if parent + 1 < nc {
            (parent + 1, 0.75, 0.25)
        } else if periodic {
            (0, 0.75, 0.25)
        } else if bounds[1] == Boundary::Open {
            (parent, 0.75, 0.0)
        } else {
            (parent, 1.0, 0.0)
        };
        out.push(AxisInterp {
            c0: parent,
            w0,
            c1,
            w1,
        });
    }
    out
}

/// Classifies each coarse cell into `out` from its fine children without allocating.
pub(super) fn coarsen_kinds_into(
    fine: &[CellKind],
    fine_dims: [usize; 3],
    coarse_dims: [usize; 3],
    out: &mut [CellKind],
) {
    let [fnx, fny, fnz] = fine_dims;
    let [cnx, cny, cnz] = coarse_dims;
    for ck in 0..cnz {
        let fk_lo = if fnz > 1 { ck * 2 } else { 0 };
        let fk_hi = if fnz > 1 { (fk_lo + 2).min(fnz) } else { 1 };
        for cj in 0..cny {
            let fj_lo = if fny > 1 { cj * 2 } else { 0 };
            let fj_hi = if fny > 1 { (fj_lo + 2).min(fny) } else { 1 };
            for ci in 0..cnx {
                let fi_lo = if fnx > 1 { ci * 2 } else { 0 };
                let fi_hi = if fnx > 1 { (fi_lo + 2).min(fnx) } else { 1 };
                let mut has_dirichlet = false;
                let mut has_interior = false;
                for fk in fk_lo..fk_hi {
                    for fj in fj_lo..fj_hi {
                        let base = fnx * (fj + fny * fk);
                        for fi in fi_lo..fi_hi {
                            match fine[base + fi] {
                                CellKind::Dirichlet => has_dirichlet = true,
                                CellKind::Interior => has_interior = true,
                                CellKind::Neumann => {}
                            }
                        }
                    }
                }
                let c = ci + cnx * (cj + cny * ck);
                out[c] = if has_dirichlet {
                    CellKind::Dirichlet
                } else if has_interior {
                    CellKind::Interior
                } else {
                    CellKind::Neumann
                };
            }
        }
    }
}

/// Classifies each coarse cell from its up to 2×2×2 fine children using
/// McAdams' priority rule: `Dirichlet` > `Interior` > `Neumann`.
pub(super) fn coarsen_kinds(
    fine: &[CellKind],
    fine_dims: [usize; 3],
    coarse_dims: [usize; 3],
) -> Vec<CellKind> {
    let [cnx, cny, cnz] = coarse_dims;
    let mut out = vec![CellKind::Neumann; cnx * cny * cnz];
    coarsen_kinds_into(fine, fine_dims, coarse_dims, &mut out);
    out
}

/// Updates the coarse-level stencil in place without allocating.
pub(super) fn update_coarse_level(
    level: &mut MgLevel,
    boundaries: Boundaries,
    parent_uniform: bool,
) {
    let [nx, ny, nz] = level.dims;
    let active = [nx > 1, ny > 1, nz > 1];
    level.diag.fill(0.0);
    level.plus[0].fill(0.0);
    level.plus[1].fill(0.0);
    level.plus[2].fill(0.0);

    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let c = i + nx * (j + ny * k);
                if level.kinds[c] != CellKind::Interior {
                    continue;
                }
                let ijk = [i, j, k];
                for a in 0..3 {
                    if !active[a] {
                        continue;
                    }
                    let [lo_b, hi_b] = boundaries.axis(a);
                    for side in 0..2 {
                        let at_edge = (side == 0 && ijk[a] == 0)
                            || (side == 1 && ijk[a] == level.dims[a] - 1);
                        if at_edge && !level.periodic[a] {
                            let b = if side == 0 { lo_b } else { hi_b };
                            if b == Boundary::Open {
                                level.diag[c] += 1.0;
                            }
                            continue;
                        }
                        let mut nb = ijk;
                        nb[a] = if side == 1 {
                            (ijk[a] + 1) % level.dims[a]
                        } else {
                            (ijk[a] + level.dims[a] - 1) % level.dims[a]
                        };
                        let m = nb[0] + nx * (nb[1] + ny * nb[2]);
                        match level.kinds[m] {
                            CellKind::Interior => {
                                level.diag[c] += 1.0;
                                if side == 1 {
                                    level.plus[a][c] = -1.0;
                                }
                            }
                            CellKind::Dirichlet => {
                                level.diag[c] += 1.0;
                            }
                            CellKind::Neumann => {}
                        }
                    }
                }
            }
        }
    }

    for (inv, &d) in level.inv_diag.iter_mut().zip(&level.diag) {
        *inv = if d > 0.0 { 1.0 / d } else { 0.0 };
    }
    level.uniform_interior = parent_uniform && level.kinds.iter().all(|&k| k == CellKind::Interior);
    level.refresh_row_uniform();
}

impl MgLevel {
    /// Computes the per-row 7-point uniformity flag (`row_uniform`) for fast
    /// 3D stencil sweeps even when obstacles occupy a subset of rows.
    pub(super) fn refresh_row_uniform(&mut self) {
        let [nx, ny, nz] = self.dims;
        let rows = ny * nz;
        self.row_uniform.resize(rows, false);
        self.row_uniform.fill(false);
        if self.periodic[0] || self.periodic[1] || self.periodic[2] || nx < 4 || ny < 3 || nz < 3 {
            return;
        }
        let s1 = nx;
        let s2 = nx * ny;
        for k in 1..nz - 1 {
            for j in 1..ny - 1 {
                let row = nx * (j + ny * k);
                let mut ok = true;
                for i in 1..nx - 1 {
                    let c = row + i;
                    if self.diag[c] != 6.0
                        || self.plus[0][c - 1] != -1.0
                        || self.plus[0][c] != -1.0
                        || self.plus[1][c - s1] != -1.0
                        || self.plus[1][c] != -1.0
                        || self.plus[2][c - s2] != -1.0
                        || self.plus[2][c] != -1.0
                    {
                        ok = false;
                        break;
                    }
                }
                self.row_uniform[j + ny * k] = ok;
            }
        }
    }
}

/// Assembles the coarse-level Poisson stencil (`diag`, `inv_diag`, `plus`)
/// from the coarse [`CellKind`] flags and box [`Boundaries`].
pub(super) fn assemble_coarse_level(
    dims: [usize; 3],
    boundaries: Boundaries,
    periodic: [bool; 3],
    kinds: Vec<CellKind>,
    parent_uniform: bool,
) -> MgLevel {
    let cells = dims[0] * dims[1] * dims[2];
    let mut level = MgLevel {
        dims,
        periodic,
        uniform_interior: false,
        row_uniform: Vec::new(),
        kinds,
        diag: vec![0.0; cells],
        inv_diag: vec![0.0; cells],
        plus: [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]],
        interp: [Vec::new(), Vec::new(), Vec::new()],
        restrict_scale: 1.0,
    };
    update_coarse_level(&mut level, boundaries, parent_uniform);
    level
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `can_coarsen` stops once any active axis hits 2 or total cells drop to
    /// 16, and `coarsen_dims` halves active axes with ceiling rounding while
    /// keeping a flat z axis at 1.
    #[test]
    fn coarsen_dims_and_can_coarsen_handle_2d_3d_and_odd_sizes() {
        assert!(can_coarsen([16, 16, 16]));
        assert!(can_coarsen([16, 16, 1]));
        assert!(!can_coarsen([2, 16, 16]));
        assert!(!can_coarsen([4, 4, 1]));
        assert_eq!(coarsen_dims([15, 16, 1]), [8, 8, 1]);
        assert_eq!(coarsen_dims([9, 7, 5]), [5, 4, 3]);
    }

    /// 1D interpolation weights clamp at walls (w0=1, w1=0), zero the ghost
    /// neighbor at open boundaries (w0=0.75, w1=0), wrap on periodic axes,
    /// and collapse to identity on flat axes.
    #[test]
    fn build_axis_interp_respects_wall_open_periodic_and_flat() {
        let wall = build_axis_interp(4, 2, [Boundary::Wall, Boundary::Wall]);
        assert_eq!((wall[0].c0, wall[0].w0, wall[0].w1), (0, 1.0, 0.0));
        assert_eq!(
            (wall[1].c0, wall[1].c1, wall[1].w0, wall[1].w1),
            (0, 1, 0.75, 0.25)
        );
        assert_eq!((wall[3].c0, wall[3].w0, wall[3].w1), (1, 1.0, 0.0));

        let open = build_axis_interp(4, 2, [Boundary::Open, Boundary::Open]);
        assert_eq!((open[0].w0, open[0].w1), (0.75, 0.0));
        assert_eq!((open[3].w0, open[3].w1), (0.75, 0.0));

        let per = build_axis_interp(4, 2, [Boundary::Periodic, Boundary::Periodic]);
        assert_eq!((per[0].c0, per[0].c1, per[0].w1), (0, 1, 0.25));
        assert_eq!((per[3].c0, per[3].c1, per[3].w1), (1, 0, 0.25));

        let flat = build_axis_interp(1, 1, [Boundary::Wall, Boundary::Wall]);
        assert_eq!(flat.len(), 1);
        assert_eq!((flat[0].w0, flat[0].w1), (1.0, 0.0));
    }

    /// McAdams coarsening gives Dirichlet priority over Interior, and Interior
    /// priority over Neumann, so coarse cells never trap pressure behind solids.
    #[test]
    fn coarsen_kinds_follows_mcadams_priority() {
        let fine = vec![
            CellKind::Neumann,
            CellKind::Neumann,
            CellKind::Neumann,
            CellKind::Interior,
            CellKind::Interior,
            CellKind::Dirichlet,
            CellKind::Neumann,
            CellKind::Neumann,
        ];
        let coarse = coarsen_kinds(&fine, [4, 2, 1], [2, 1, 1]);
        assert_eq!(coarse, vec![CellKind::Dirichlet, CellKind::Interior]);
    }
}
