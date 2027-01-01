//! Periodic-axis Laplacian apply kernels for [`super::MgLevel`].
//!
//! For 2D channels periodic only in `y` (`nz == 1`, `!periodic[0]`,
//! `periodic[1]`), interior rows `1..ny-1` never wrap and reuse the vectorised
//! `F64x2` interior kernel from [`super::smooth`].

#[cfg(not(target_arch = "wasm32"))]
use super::smooth::apply_level_general_interior;
use super::MgLevel;

/// Periodic-axis path for `out = A x`.
pub(super) fn apply_level_periodic(level: &MgLevel, x: &[f64], out: &mut [f64]) {
    let [nx, ny, nz] = level.dims;
    #[cfg(not(target_arch = "wasm32"))]
    if nz == 1 && !level.periodic[0] && level.periodic[1] && ny >= 3 {
        let cells = nx * ny;
        apply_level_periodic_y_row(level, x, out, 0);
        apply_level_general_interior(level, x, out, nx, cells - nx, nx, cells, false);
        apply_level_periodic_y_row(level, x, out, ny - 1);
        return;
    }
    let active = [nx > 1, ny > 1, nz > 1];
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let c = i + nx * (j + ny * k);
                if level.inv_diag[c] == 0.0 {
                    out[c] = 0.0;
                    continue;
                }
                let mut ax = level.diag[c] * x[c];
                let ijk = [i, j, k];
                for a in 0..3 {
                    if !active[a] {
                        continue;
                    }
                    if ijk[a] > 0 || level.periodic[a] {
                        let mut lo = ijk;
                        lo[a] = (ijk[a] + level.dims[a] - 1) % level.dims[a];
                        let m = lo[0] + nx * (lo[1] + ny * lo[2]);
                        let coeff = level.plus[a][m];
                        if coeff != 0.0 {
                            ax += coeff * x[m];
                        }
                    }
                    if ijk[a] + 1 < level.dims[a] || level.periodic[a] {
                        let coeff = level.plus[a][c];
                        if coeff != 0.0 {
                            let mut hi = ijk;
                            hi[a] = (ijk[a] + 1) % level.dims[a];
                            let m = hi[0] + nx * (hi[1] + ny * hi[2]);
                            ax += coeff * x[m];
                        }
                    }
                }
                out[c] = ax;
            }
        }
    }
}

/// Evaluates `out = A x` on a single row `j` of a 2D y-periodic level.
#[cfg(not(target_arch = "wasm32"))]
fn apply_level_periodic_y_row(level: &MgLevel, x: &[f64], out: &mut [f64], j: usize) {
    let [nx, ny, _] = level.dims;
    let p0 = &level.plus[0];
    let p1 = &level.plus[1];
    let row = j * nx;
    let lo_row = if j == 0 { (ny - 1) * nx } else { (j - 1) * nx };
    let hi_row = if j + 1 == ny { 0 } else { (j + 1) * nx };
    for i in 0..nx {
        let c = row + i;
        if level.inv_diag[c] == 0.0 {
            out[c] = 0.0;
            continue;
        }
        let mut ax = level.diag[c] * x[c];
        if i > 0 {
            let coeff = p0[c - 1];
            if coeff != 0.0 {
                ax += coeff * x[c - 1];
            }
        }
        if i + 1 < nx {
            let coeff = p0[c];
            if coeff != 0.0 {
                ax += coeff * x[c + 1];
            }
        }
        let lo_c = lo_row + i;
        let coeff_lo = p1[lo_c];
        if coeff_lo != 0.0 {
            ax += coeff_lo * x[lo_c];
        }
        let coeff_hi = p1[c];
        if coeff_hi != 0.0 {
            ax += coeff_hi * x[hi_row + i];
        }
        out[c] = ax;
    }
}
