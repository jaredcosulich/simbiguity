//! Structured 2D 5-point geometric multigrid level operator (`f64` exact
//! symmetry for preconditioned CG), cell-centred finite-volume coarsening,
//! red-black Gauss-Seidel smoother, and symmetric V-cycle.
//!
//! When every interior cell (`1..ny-1 × 1..nx-1`) is free and shares uniform
//! face conductances `(gx, gy)`, the hot interior sweeps bypass the 6 stencil
//! arrays entirely — cutting memory traffic on 256×256 grids by ~6× while
//! preserving bit-equivalent mathematics.

use alloc::vec;
use alloc::vec::Vec;

/// One `f64` level of the structured 2D 5-point geometric multigrid hierarchy.
#[derive(Debug, Clone)]
pub(super) struct MgLevel {
    pub(super) nx: usize,
    pub(super) ny: usize,
    pub(super) fixed: Vec<bool>,
    /// If every interior cell (`1..ny-1, 1..nx-1`) is free with uniform
    /// `(gx, gy, diag, inv_diag)`, stores those four constants for cache-light sweeps.
    uniform_interior: Option<(f64, f64, f64, f64)>,
    cw: Vec<f64>,
    ce: Vec<f64>,
    cs: Vec<f64>,
    cn: Vec<f64>,
    diag: Vec<f64>,
    inv_diag: Vec<f64>,
}

impl MgLevel {
    pub(super) fn from_fine(
        nx: usize,
        ny: usize,
        cx: &[f64],
        cy: &[f64],
        fixed: &[bool],
        s_coeff: f64,
    ) -> Self {
        let n = nx * ny;
        let mut cw = vec![0.0; n];
        let mut ce = vec![0.0; n];
        let mut cs = vec![0.0; n];
        let mut cn = vec![0.0; n];
        let mut diag = vec![0.0; n];
        let mut inv_diag = vec![0.0; n];

        for r in 0..ny {
            for c in 0..nx {
                let i = r * nx + c;
                if fixed[i] {
                    continue;
                }
                let mut d = s_coeff;
                if c > 0 {
                    let g = cx[r * (nx - 1) + (c - 1)];
                    d += g;
                    if !fixed[i - 1] {
                        cw[i] = g;
                    }
                }
                if c + 1 < nx {
                    let g = cx[r * (nx - 1) + c];
                    d += g;
                    if !fixed[i + 1] {
                        ce[i] = g;
                    }
                }
                if r > 0 {
                    let g = cy[(r - 1) * nx + c];
                    d += g;
                    if !fixed[i - nx] {
                        cs[i] = g;
                    }
                }
                if r + 1 < ny {
                    let g = cy[r * nx + c];
                    d += g;
                    if !fixed[i + nx] {
                        cn[i] = g;
                    }
                }
                diag[i] = d;
                inv_diag[i] = if d > 0.0 { 1.0 / d } else { 0.0 };
            }
        }

        let mut lvl = Self {
            nx,
            ny,
            fixed: fixed.to_vec(),
            uniform_interior: None,
            cw,
            ce,
            cs,
            cn,
            diag,
            inv_diag,
        };
        lvl.uniform_interior = lvl.detect_uniform_interior();
        lvl
    }

    /// Cell-centred 2×2 finite-volume coarsening with exact 0.5 geometric scaling.
    pub(super) fn coarsen(&self) -> Self {
        let cnx = self.nx.div_ceil(2);
        let cny = self.ny.div_ceil(2);
        let cn_cells = cnx * cny;
        let mut fixed = vec![true; cn_cells];
        let mut cw = vec![0.0; cn_cells];
        let mut ce = vec![0.0; cn_cells];
        let mut cs = vec![0.0; cn_cells];
        let mut cn = vec![0.0; cn_cells];
        let mut diag = vec![0.0; cn_cells];
        let mut inv_diag = vec![0.0; cn_cells];

        for r in 0..self.ny {
            for c in 0..self.nx {
                if !self.fixed[r * self.nx + c] {
                    fixed[(r / 2) * cnx + (c / 2)] = false;
                }
            }
        }

        for r in 0..self.ny {
            let cr = r / 2;
            for c in 0..self.nx {
                let cc = c / 2;
                let fi = r * self.nx + c;
                let ci = cr * cnx + cc;
                if self.fixed[fi] {
                    continue;
                }
                let fine_leak =
                    self.diag[fi] - self.cw[fi] - self.ce[fi] - self.cs[fi] - self.cn[fi];
                diag[ci] += 0.5 * fine_leak.max(0.0);

                if c + 1 < self.nx && c % 2 == 1 && !self.fixed[fi + 1] {
                    let g = 0.5 * self.ce[fi];
                    ce[ci] += g;
                    cw[ci + 1] += g;
                    diag[ci] += g;
                    diag[ci + 1] += g;
                }
                if r + 1 < self.ny && r % 2 == 1 && !self.fixed[fi + self.nx] {
                    let g = 0.5 * self.cn[fi];
                    cn[ci] += g;
                    cs[ci + cnx] += g;
                    diag[ci] += g;
                    diag[ci + cnx] += g;
                }
            }
        }

        for i in 0..cn_cells {
            if !fixed[i] && diag[i] > 0.0 {
                inv_diag[i] = 1.0 / diag[i];
            } else {
                fixed[i] = true;
                diag[i] = 0.0;
                cw[i] = 0.0;
                ce[i] = 0.0;
                cs[i] = 0.0;
                cn[i] = 0.0;
            }
        }

        let mut lvl = Self {
            nx: cnx,
            ny: cny,
            fixed,
            uniform_interior: None,
            cw,
            ce,
            cs,
            cn,
            diag,
            inv_diag,
        };
        lvl.uniform_interior = lvl.detect_uniform_interior();
        lvl
    }

    #[inline(always)]
    fn apply_cell(&self, i: usize, nx: usize, x: &[f64]) -> f64 {
        self.diag[i] * x[i]
            - self.cw[i] * x[i - 1]
            - self.ce[i] * x[i + 1]
            - self.cs[i] * x[i - nx]
            - self.cn[i] * x[i + nx]
    }

    #[inline(always)]
    fn smooth_cell(&self, i: usize, nx: usize, rhs: &[f64], x: &[f64]) -> f64 {
        (rhs[i]
            + self.cw[i] * x[i - 1]
            + self.ce[i] * x[i + 1]
            + self.cs[i] * x[i - nx]
            + self.cn[i] * x[i + nx])
            * self.inv_diag[i]
    }

    pub(super) fn apply(&self, x: &[f64], out: &mut [f64]) {
        let nx = self.nx;
        let ny = self.ny;
        for r in 0..ny {
            let row = r * nx;
            if r == 0 || r + 1 == ny {
                for c in 0..nx {
                    let i = row + c;
                    let mut v = self.diag[i] * x[i];
                    if c > 0 {
                        v -= self.cw[i] * x[i - 1];
                    }
                    if c + 1 < nx {
                        v -= self.ce[i] * x[i + 1];
                    }
                    if r > 0 {
                        v -= self.cs[i] * x[i - nx];
                    }
                    if r + 1 < ny {
                        v -= self.cn[i] * x[i + nx];
                    }
                    out[i] = v;
                }
            } else {
                let i0 = row;
                let i1 = row + 1;
                out[i0] = self.diag[i0] * x[i0]
                    - self.ce[i0] * x[i0 + 1]
                    - self.cs[i0] * x[i0 - nx]
                    - self.cn[i0] * x[i0 + nx];
                if let Some((gx, gy, d, _)) = (r >= 2 && r + 2 < ny)
                    .then_some(self.uniform_interior)
                    .flatten()
                {
                    out[i1] = self.apply_cell(i1, nx, x);
                    for i in (row + 2)..(row + nx - 2) {
                        out[i] =
                            d * x[i] - gx * (x[i - 1] + x[i + 1]) - gy * (x[i - nx] + x[i + nx]);
                    }
                    let ip = row + nx - 2;
                    out[ip] = self.apply_cell(ip, nx, x);
                } else {
                    for (offset, dst) in out[(row + 1)..(row + nx - 1)].iter_mut().enumerate() {
                        *dst = self.apply_cell(row + 1 + offset, nx, x);
                    }
                }
                let il = row + nx - 1;
                out[il] = self.diag[il] * x[il]
                    - self.cw[il] * x[il - 1]
                    - self.cs[il] * x[il - nx]
                    - self.cn[il] * x[il + nx];
            }
        }
    }

    fn smooth_rb(&self, rhs: &[f64], x: &mut [f64], sweeps: usize, reverse: bool) {
        let nx = self.nx;
        let ny = self.ny;
        let order = if reverse { [1usize, 0] } else { [0usize, 1] };
        for _ in 0..sweeps {
            for color in order {
                for r in 0..ny {
                    let row = r * nx;
                    let start = (r + color) & 1;
                    if r > 0 && r + 1 < ny {
                        let mut c = start;
                        if c == 0 {
                            let i = row;
                            x[i] = (rhs[i]
                                + self.ce[i] * x[i + 1]
                                + self.cs[i] * x[i - nx]
                                + self.cn[i] * x[i + nx])
                                * self.inv_diag[i];
                            c = 2;
                        }
                        if let Some((gx, gy, _, inv_d)) = (r >= 2 && r + 2 < ny)
                            .then_some(self.uniform_interior)
                            .flatten()
                        {
                            if c == 1 {
                                x[row + 1] = self.smooth_cell(row + 1, nx, rhs, x);
                                c = 3;
                            }
                            while c + 2 < nx {
                                let i = row + c;
                                x[i] = (rhs[i]
                                    + gx * (x[i - 1] + x[i + 1])
                                    + gy * (x[i - nx] + x[i + nx]))
                                    * inv_d;
                                c += 2;
                            }
                            if c + 1 < nx {
                                x[row + c] = self.smooth_cell(row + c, nx, rhs, x);
                                c += 2;
                            }
                        } else {
                            while c + 1 < nx {
                                x[row + c] = self.smooth_cell(row + c, nx, rhs, x);
                                c += 2;
                            }
                        }
                        if c < nx {
                            let i = row + c;
                            x[i] = (rhs[i]
                                + self.cw[i] * x[i - 1]
                                + self.cs[i] * x[i - nx]
                                + self.cn[i] * x[i + nx])
                                * self.inv_diag[i];
                        }
                    } else {
                        let mut c = start;
                        while c < nx {
                            let i = row + c;
                            let mut s = rhs[i];
                            if c > 0 {
                                s += self.cw[i] * x[i - 1];
                            }
                            if c + 1 < nx {
                                s += self.ce[i] * x[i + 1];
                            }
                            if r > 0 {
                                s += self.cs[i] * x[i - nx];
                            }
                            if r + 1 < ny {
                                s += self.cn[i] * x[i + nx];
                            }
                            x[i] = s * self.inv_diag[i];
                            c += 2;
                        }
                    }
                }
            }
        }
    }
    fn detect_uniform_interior(&self) -> Option<(f64, f64, f64, f64)> {
        let nx = self.nx;
        let ny = self.ny;
        if nx < 6 || ny < 6 {
            return None;
        }
        let i_ref = 2 * nx + 2;
        if self.fixed[i_ref] || self.diag[i_ref] <= 0.0 {
            return None;
        }
        let gx = self.ce[i_ref];
        let gy = self.cn[i_ref];
        let d = self.diag[i_ref];
        for r in 2..(ny - 2) {
            let row = r * nx;
            for c in 2..(nx - 2) {
                let i = row + c;
                if self.fixed[i]
                    || self.cw[i] != gx
                    || self.ce[i] != gx
                    || self.cs[i] != gy
                    || self.cn[i] != gy
                    || self.diag[i] != d
                {
                    return None;
                }
            }
        }
        Some((gx, gy, d, 1.0 / d))
    }
}

/// Exact symmetric `f64` V-cycle preconditioner with reusable scratch buffers.
pub(super) fn v_cycle(
    levels: &[MgLevel],
    depth: usize,
    rhs: &[f64],
    x: &mut [f64],
    r_bufs: &mut [Vec<f64>],
    e_bufs: &mut [Vec<f64>],
) {
    let lvl = &levels[depth];
    if depth + 1 == levels.len() {
        lvl.smooth_rb(rhs, x, 10, false);
        lvl.smooth_rb(rhs, x, 10, true);
        return;
    }

    lvl.smooth_rb(rhs, x, 1, false);

    let coarse = &levels[depth + 1];
    let cnx = coarse.nx;
    let nx = lvl.nx;
    let ny = lvl.ny;

    let (r_head, r_tail) = r_bufs.split_at_mut(1);
    let (e_head, e_tail) = e_bufs.split_at_mut(1);
    let r_c = &mut r_head[0];
    let e_c = &mut e_head[0];
    r_c.fill(0.0);
    e_c.fill(0.0);

    for r in 0..ny {
        let row = r * nx;
        let crow = (r >> 1) * cnx;
        if r > 0 && r + 1 < ny {
            if !lvl.fixed[row] {
                let ax = lvl.diag[row] * x[row]
                    - lvl.ce[row] * x[row + 1]
                    - lvl.cs[row] * x[row - nx]
                    - lvl.cn[row] * x[row + nx];
                r_c[crow] += rhs[row] - ax;
            }
            if let Some((gx, gy, d, _)) = (r >= 2 && r + 2 < ny)
                .then_some(lvl.uniform_interior)
                .flatten()
            {
                let i1 = row + 1;
                if !lvl.fixed[i1] {
                    r_c[crow] += rhs[i1] - lvl.apply_cell(i1, nx, x);
                }
                for c in 2..(nx - 2) {
                    let i = row + c;
                    let ax = d * x[i] - gx * (x[i - 1] + x[i + 1]) - gy * (x[i - nx] + x[i + nx]);
                    r_c[crow + (c >> 1)] += rhs[i] - ax;
                }
                let ip = row + nx - 2;
                if !lvl.fixed[ip] {
                    r_c[crow + ((nx - 2) >> 1)] += rhs[ip] - lvl.apply_cell(ip, nx, x);
                }
            } else {
                for c in 1..(nx - 1) {
                    let i = row + c;
                    if !lvl.fixed[i] {
                        r_c[crow + (c >> 1)] += rhs[i] - lvl.apply_cell(i, nx, x);
                    }
                }
            }
            let il = row + nx - 1;
            if !lvl.fixed[il] {
                let ax = lvl.diag[il] * x[il]
                    - lvl.cw[il] * x[il - 1]
                    - lvl.cs[il] * x[il - nx]
                    - lvl.cn[il] * x[il + nx];
                r_c[crow + ((nx - 1) >> 1)] += rhs[il] - ax;
            }
        } else {
            for c in 0..nx {
                let i = row + c;
                if lvl.fixed[i] {
                    continue;
                }
                let mut ax = lvl.diag[i] * x[i];
                if c > 0 {
                    ax -= lvl.cw[i] * x[i - 1];
                }
                if c + 1 < nx {
                    ax -= lvl.ce[i] * x[i + 1];
                }
                if r > 0 {
                    ax -= lvl.cs[i] * x[i - nx];
                }
                if r + 1 < ny {
                    ax -= lvl.cn[i] * x[i + nx];
                }
                r_c[crow + (c >> 1)] += rhs[i] - ax;
            }
        }
    }

    v_cycle(levels, depth + 1, r_c, e_c, r_tail, e_tail);

    for r in 0..ny {
        let row = r * nx;
        let crow = (r >> 1) * cnx;
        for c in 0..nx {
            let i = row + c;
            if !lvl.fixed[i] {
                x[i] += e_c[crow + (c >> 1)];
            }
        }
    }

    lvl.smooth_rb(rhs, x, 1, true);
}
