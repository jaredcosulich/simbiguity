//! Assembly and in-place liquid rebuild for [`PressureSystem`].

use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

use crate::grid::{Face, Grid};
use crate::multigrid::MultigridHierarchy;

use super::{cg, Preconditioner, PressureSystem, NONE};

/// The smallest fraction of a cell the ghost-fluid method lets the water's
/// surface sit from a liquid cell's centre. Closer than this, `1/θ` would
/// grow without bound and the solve would stiffen.
pub(super) const THETA_MIN: f64 = 0.1;

impl PressureSystem {
    pub(super) fn assemble(
        grid: &Grid,
        liquid: Option<&[bool]>,
        level: &[f64],
        preconditioner: Preconditioner,
    ) -> PressureSystem {
        let cells = grid.cell_count();
        let n = grid.dims();
        let scale: [Vec<f64>; 3] = if level.len() == cells {
            [
                vec![1.0; grid.face_kinds(0).len()],
                vec![1.0; grid.face_kinds(1).len()],
                vec![1.0; grid.face_kinds(2).len()],
            ]
        } else {
            [Vec::new(), Vec::new(), Vec::new()]
        };
        let periodic = [grid.periodic(0), grid.periodic(1), grid.periodic(2)];
        let uniform_interior = !periodic[0]
            && !periodic[1]
            && !periodic[2]
            && liquid.is_none()
            && grid.solids().iter().all(|&s| !s);
        let mut system = PressureSystem {
            diag: vec![0.0; cells],
            plus: [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]],
            up: [vec![NONE; cells], vec![NONE; cells], vec![NONE; cells]],
            below: [vec![NONE; cells], vec![NONE; cells], vec![NONE; cells]],
            above: [vec![NONE; cells], vec![NONE; cells], vec![NONE; cells]],
            precon: Vec::new(),
            l_coeff: [Vec::new(), Vec::new(), Vec::new()],
            singular: true,
            uniform_interior,
            row_uniform: Vec::new(),
            dims: n,
            periodic,
            scale,
            preconditioner,
            multigrid: None,
            cg_scratch: RefCell::new(cg::CgScratch::new(cells)),
            b_scratch: RefCell::new(vec![0.0; cells]),
        };
        let level_opt = (level.len() == cells).then_some(level);
        let open = system.populate_stencil(grid, liquid, level_opt);
        system.populate_neighbors(grid);
        system.refresh_row_uniform();
        system.singular = !open;
        match preconditioner {
            Preconditioner::Mic0 => {
                system.precon = vec![0.0; cells];
                system.l_coeff = [vec![0.0; cells], vec![0.0; cells], vec![0.0; cells]];
                system.build_preconditioner();
            }
            Preconditioner::Multigrid => {
                system.multigrid = Some(MultigridHierarchy::build(
                    grid,
                    &system.diag,
                    &system.plus,
                    liquid,
                ));
            }
        }
        system
    }

    /// Populates `diag`, `plus`, and optional ghost-fluid `scale` in place.
    /// Returns `true` if any solved cell touches an open boundary or air cell.
    fn populate_stencil(
        &mut self,
        grid: &Grid,
        liquid: Option<&[bool]>,
        level: Option<&[f64]>,
    ) -> bool {
        let cells = grid.cell_count();
        let n = grid.dims();
        let mut open = false;
        let solved = |c: usize| match liquid {
            None => true,
            Some(l) => l.get(c).copied().unwrap_or(false),
        };
        for c in 0..cells {
            let ijk = grid.cell_ijk(c);
            if grid.solids()[c] || !solved(c) {
                continue;
            }
            for a in 0..3 {
                if !grid.active(a) {
                    continue;
                }
                let kinds = grid.face_kinds(a);
                for side in 0..2 {
                    let mut f = ijk;
                    f[a] += side;
                    let face = grid.face(a, f[0], f[1], f[2]);
                    if kinds[face] != Face::Free {
                        continue;
                    }
                    self.diag[c] += 1.0;
                    let at_edge = (side == 0 && ijk[a] == 0) || (side == 1 && ijk[a] == n[a] - 1);
                    if at_edge && !grid.periodic(a) {
                        open = true;
                        continue;
                    }
                    let mut nb = ijk;
                    nb[a] = if side == 1 {
                        (ijk[a] + 1) % n[a]
                    } else {
                        (ijk[a] + n[a] - 1) % n[a]
                    };
                    let m = grid.cell(nb[0], nb[1], nb[2]);
                    if !solved(m) {
                        open = true;
                        if let Some(lvl) = level {
                            if !self.scale[a].is_empty() {
                                let (lw, la) = (lvl[c], lvl[m]);
                                let theta = if lw < 0.0 && la > lw {
                                    (lw / (lw - la)).clamp(THETA_MIN, 1.0)
                                } else {
                                    THETA_MIN
                                };
                                self.diag[c] += 1.0 / theta - 1.0;
                                self.scale[a][face] = 1.0 / theta;
                            }
                        }
                    } else if side == 1 {
                        self.plus[a][c] = -1.0;
                    }
                }
            }
        }
        open
    }

    /// Populates `up`, `below`, and `above` neighbor index tables in place from
    /// `self.plus` (caller must pre-fill them with [`NONE`]).
    fn populate_neighbors(&mut self, grid: &Grid) {
        let cells = grid.cell_count();
        let n = grid.dims();
        for c in 0..cells {
            let ijk = grid.cell_ijk(c);
            for a in 0..3 {
                if !grid.active(a) {
                    continue;
                }
                if self.plus[a][c] != 0.0 {
                    let mut nb = ijk;
                    nb[a] = (ijk[a] + 1) % n[a];
                    self.up[a][c] = grid.cell(nb[0], nb[1], nb[2]) as u32;
                }
                if ijk[a] > 0 {
                    let mut lo = ijk;
                    lo[a] -= 1;
                    self.below[a][c] = grid.cell(lo[0], lo[1], lo[2]) as u32;
                }
                if ijk[a] + 1 < n[a] {
                    let mut hi = ijk;
                    hi[a] += 1;
                    self.above[a][c] = grid.cell(hi[0], hi[1], hi[2]) as u32;
                }
            }
        }
    }

    /// Computes per-row 7-point uniformity flags for fast 3D `apply`.
    fn refresh_row_uniform(&mut self) {
        let [nx, ny, nz] = self.dims;
        self.row_uniform.resize(ny * nz, false);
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

    /// Re-assembles matrix coefficients and preconditioners for a liquid with
    /// free surface in place without allocating memory.
    pub fn rebuild_liquid(&mut self, grid: &Grid, liquid: &[bool], level: Option<&[f64]>) {
        let cells = grid.cell_count();
        self.diag.fill(0.0);
        self.plus[0].fill(0.0);
        self.plus[1].fill(0.0);
        self.plus[2].fill(0.0);
        let level_opt = level.filter(|l| l.len() == cells);
        for a in 0..3 {
            if level_opt.is_some() {
                if self.scale[a].len() != grid.face_kinds(a).len() {
                    self.scale[a].resize(grid.face_kinds(a).len(), 1.0);
                } else {
                    self.scale[a].fill(1.0);
                }
            } else {
                self.scale[a].clear();
            }
        }
        let open = self.populate_stencil(grid, Some(liquid), level_opt);
        for a in 0..3 {
            self.up[a].fill(NONE);
            self.below[a].fill(NONE);
            self.above[a].fill(NONE);
        }
        self.populate_neighbors(grid);
        self.refresh_row_uniform();
        self.singular = !open;
        self.uniform_interior = false;
        match self.preconditioner {
            Preconditioner::Mic0 => {
                if self.precon.len() != cells {
                    self.precon.resize(cells, 0.0);
                    self.l_coeff[0].resize(cells, 0.0);
                    self.l_coeff[1].resize(cells, 0.0);
                    self.l_coeff[2].resize(cells, 0.0);
                } else {
                    self.precon.fill(0.0);
                    self.l_coeff[0].fill(0.0);
                    self.l_coeff[1].fill(0.0);
                    self.l_coeff[2].fill(0.0);
                }
                self.build_preconditioner();
            }
            Preconditioner::Multigrid => {
                if let Some(ref mut mg) = self.multigrid {
                    mg.rebuild(grid, &self.diag, &self.plus, Some(liquid));
                } else {
                    self.multigrid = Some(MultigridHierarchy::build(
                        grid,
                        &self.diag,
                        &self.plus,
                        Some(liquid),
                    ));
                }
            }
        }
    }
}
