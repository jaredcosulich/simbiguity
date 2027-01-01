//! Single-level Sherman (1978) elliptic operator and pre-factored vertical
//! column Thomas tridiagonal smoother.

use alloc::vec;
use alloc::vec::Vec;

/// One horizontal-coarsening level of the Sherman elliptic operator with
/// pre-factored vertical Thomas tridiagonal columns.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShermanLevel {
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub d_eta: Vec<f64>,
    cy_unit: Vec<f64>,
    j_inv: Vec<f64>,
    jx: Vec<f64>,
    jz: Vec<f64>,
    diag: Vec<f64>,
    thomas_c_prime: Vec<f64>,
    thomas_inv_denom: Vec<f64>,
}

impl ShermanLevel {
    /// Assembles the Sherman operator and vertical Thomas factors for a grid
    /// level of size `(nx, ny, nz)` with horizontal spacing `cell_size`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn build(
        nx: usize,
        ny: usize,
        nz: usize,
        cell_size: f64,
        eta_centers: &[f64],
        d_eta: &[f64],
        j_col: &[f64],
        k_v: f64,
    ) -> Self {
        let n = nx * ny * nz;
        let dx2 = cell_size * cell_size;

        let mut cy_unit = vec![0.0; ny + 1];
        for iy in 1..ny {
            cy_unit[iy] = dx2 * k_v / (eta_centers[iy] - eta_centers[iy - 1]);
        }
        cy_unit[ny] = dx2 * k_v / (1.0 - eta_centers[ny - 1]);

        let j_inv: Vec<f64> = j_col.iter().map(|&j| 1.0 / j).collect();

        let mut jx = vec![0.0; (nx + 1) * nz];
        for iz in 0..nz {
            for ix in 0..=nx {
                let cl = ix.saturating_sub(1);
                let cr = ix.min(nx - 1);
                jx[iz * (nx + 1) + ix] = 0.5 * (j_col[iz * nx + cl] + j_col[iz * nx + cr]);
            }
        }
        let mut jz = vec![0.0; nx * (nz + 1)];
        for iz in 0..=nz {
            let rl = iz.saturating_sub(1);
            let rr = iz.min(nz - 1);
            for ix in 0..nx {
                jz[iz * nx + ix] = 0.5 * (j_col[rl * nx + ix] + j_col[rr * nx + ix]);
            }
        }

        let mut diag = vec![0.0; n];
        let mut thomas_c_prime = vec![0.0; n];
        let mut thomas_inv_denom = vec![0.0; n];

        for iz in 0..nz {
            for ix in 0..nx {
                let ji = j_inv[iz * nx + ix];
                let j_horiz = jx[iz * (nx + 1) + ix]
                    + jx[iz * (nx + 1) + ix + 1]
                    + jz[iz * nx + ix]
                    + jz[(iz + 1) * nx + ix];
                let base = (iz * nx + ix) * ny;
                let mut prev_c = 0.0;
                for iy in 0..ny {
                    let c_dn = if iy == 0 { 0.0 } else { cy_unit[iy] * ji };
                    let c_up = cy_unit[iy + 1] * ji;
                    let d = d_eta[iy] * j_horiz + c_dn + c_up;
                    diag[base + iy] = d;

                    let a_sub = -c_dn;
                    let c_sup = if iy + 1 == ny { 0.0 } else { -c_up };
                    let inv_d = 1.0 / (d - a_sub * prev_c);
                    thomas_inv_denom[base + iy] = inv_d;
                    prev_c = c_sup * inv_d;
                    thomas_c_prime[base + iy] = prev_c;
                }
            }
        }

        Self {
            nx,
            ny,
            nz,
            d_eta: d_eta.to_vec(),
            cy_unit,
            j_inv,
            jx,
            jz,
            diag,
            thomas_c_prime,
            thomas_inv_denom,
        }
    }

    /// Total unknown count `nx * ny * nz`.
    pub(crate) fn len(&self) -> usize {
        self.diag.len()
    }

    /// Evaluates `ax = A x` on this grid level.
    pub(crate) fn apply_a(&self, x: &[f64], ax: &mut [f64]) {
        let nx = self.nx;
        let ny = self.ny;
        let nz = self.nz;
        let stride_z = nx * ny;
        let d_eta = &self.d_eta[..ny];
        let cy_unit = &self.cy_unit[..=ny];
        for iz in 0..nz {
            let has_zb = iz > 0;
            let has_zf = iz + 1 < nz;
            for ix in 0..nx {
                let ji = self.j_inv[iz * nx + ix];
                let jxl = self.jx[iz * (nx + 1) + ix];
                let jxr = self.jx[iz * (nx + 1) + ix + 1];
                let jzb = self.jz[iz * nx + ix];
                let jzf = self.jz[(iz + 1) * nx + ix];
                let base = (iz * nx + ix) * ny;
                let xc = &x[base..base + ny];
                let diag = &self.diag[base..base + ny];
                let out = &mut ax[base..base + ny];
                #[cfg(not(target_arch = "wasm32"))]
                if ix > 0 && ix + 1 < nx && has_zb && has_zf {
                    let xl = &x[base - ny..base];
                    let xr = &x[base + ny..base + 2 * ny];
                    let xb = &x[base - stride_z..base - stride_z + ny];
                    let xf = &x[base + stride_z..base + stride_z + ny];
                    for iy in 0..ny {
                        let de = d_eta[iy];
                        let mut acc = diag[iy] * xc[iy];
                        acc -= de * jxl * xl[iy];
                        acc -= de * jxr * xr[iy];
                        acc -= de * jzb * xb[iy];
                        acc -= de * jzf * xf[iy];
                        if iy > 0 {
                            acc -= cy_unit[iy] * ji * xc[iy - 1];
                        }
                        if iy + 1 < ny {
                            acc -= cy_unit[iy + 1] * ji * xc[iy + 1];
                        }
                        out[iy] = acc;
                    }
                    continue;
                }
                for iy in 0..ny {
                    let idx = base + iy;
                    let de = d_eta[iy];
                    let mut acc = diag[iy] * xc[iy];
                    if ix > 0 {
                        acc -= de * jxl * x[idx - ny];
                    }
                    if ix + 1 < nx {
                        acc -= de * jxr * x[idx + ny];
                    }
                    if has_zb {
                        acc -= de * jzb * x[idx - stride_z];
                    }
                    if has_zf {
                        acc -= de * jzf * x[idx + stride_z];
                    }
                    if iy > 0 {
                        acc -= cy_unit[iy] * ji * xc[iy - 1];
                    }
                    if iy + 1 < ny {
                        acc -= cy_unit[iy + 1] * ji * xc[iy + 1];
                    }
                    out[iy] = acc;
                }
            }
        }
    }

    /// Applies exact vertical column Thomas solve `out = omega * L⁻¹ r`.
    pub(crate) fn line_solve_scaled(&self, r: &[f64], out: &mut [f64], omega: f64) {
        let ny = self.ny;
        let cols = self.nx * self.nz;
        let cy_unit = &self.cy_unit[..=ny];
        for col in 0..cols {
            let ji = self.j_inv[col];
            let base = col * ny;
            let rc = &r[base..base + ny];
            let oc = &mut out[base..base + ny];
            let inv_d = &self.thomas_inv_denom[base..base + ny];
            let cp = &self.thomas_c_prime[base..base + ny];
            oc[0] = (omega * rc[0]) * inv_d[0];
            for iy in 1..ny {
                let a_sub = -cy_unit[iy] * ji;
                oc[iy] = (omega * rc[iy] - a_sub * oc[iy - 1]) * inv_d[iy];
            }
            for iy in (0..(ny - 1)).rev() {
                oc[iy] -= cp[iy] * oc[iy + 1];
            }
        }
    }

    /// One damped vertical-line Jacobi step: `out = x + omega * L⁻¹ (b - A x)`.
    pub(crate) fn smooth_step(
        &self,
        x: &[f64],
        b: &[f64],
        out: &mut [f64],
        res_buf: &mut [f64],
        omega: f64,
    ) {
        self.apply_a(x, res_buf);
        for (r, &bi) in res_buf.iter_mut().zip(b) {
            *r = bi - *r;
        }
        self.line_solve_scaled(res_buf, out, omega);
        for (o, &xi) in out.iter_mut().zip(x) {
            *o += xi;
        }
    }

    /// Computes `res = b - A x`.
    pub(crate) fn compute_residual(&self, x: &[f64], b: &[f64], res: &mut [f64]) {
        self.apply_a(x, res);
        for (r, &bi) in res.iter_mut().zip(b) {
            *r = bi - *r;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::stretched_eta_faces;

    /// Verifies that the Sherman operator `A` is symmetric positive-definite
    /// (`<u, A v> == <A u, v>` and `<u, A u> > 0`) on stretched terrain columns.
    #[test]
    fn sherman_level_operator_is_symmetric_positive_definite() {
        let (nx, ny, nz) = (6, 6, 5);
        let faces = stretched_eta_faces(ny, 1.75);
        let eta_centers: Vec<f64> = (0..ny).map(|i| 0.5 * (faces[i] + faces[i + 1])).collect();
        let d_eta: Vec<f64> = (0..ny).map(|i| faces[i + 1] - faces[i]).collect();
        let j_col: Vec<f64> = (0..(nx * nz))
            .map(|i| 200.0 - 25.0 * ((i as f64) * 0.3).sin())
            .collect();
        let lvl = ShermanLevel::build(nx, ny, nz, 20.0, &eta_centers, &d_eta, &j_col, 0.64);
        let n = lvl.len();
        let u: Vec<f64> = (0..n).map(|i| ((i as f64) * 0.41).sin()).collect();
        let v: Vec<f64> = (0..n).map(|i| ((i as f64) * 0.67).cos()).collect();
        let mut au = vec![0.0; n];
        let mut av = vec![0.0; n];
        lvl.apply_a(&u, &mut au);
        lvl.apply_a(&v, &mut av);
        let u_av = simbiguity_math::cg::dot(&u, &av);
        let au_v = simbiguity_math::cg::dot(&au, &v);
        let u_au = simbiguity_math::cg::dot(&u, &au);
        assert!((u_av - au_v).abs() / u_av.abs().max(1.0) < 1e-13);
        assert!(u_au > 0.0);
    }
}
