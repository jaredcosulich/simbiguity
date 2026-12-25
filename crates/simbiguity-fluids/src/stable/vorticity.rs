//! Vorticity confinement helpers split into four sequential stages to keep
//! `Fluid::confine_vorticity` under the entity-size budget while preserving
//! bit-exact floating-point evaluation order.

use core::ops::Range;
use simbiguity_core::parallel::Executor;
#[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
use simbiguity_core::parallel::{parallel_for_chunks_mut, parallel_for_chunks_pair_mut, Chunks};
use simbiguity_math::float;

use crate::grid::Grid;

/// Stage 1: interpolates staggered face velocities onto cell centres without
/// integer-division coordinate decoding.
pub(super) fn cell_centered_velocity(
    exec: &dyn Executor,
    dims: [usize; 3],
    u: &[alloc::vec::Vec<f64>; 3],
    uc: &mut [[f64; 3]],
) {
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    {
        let _ = exec;
        cell_centered_velocity_range(dims, u, 0..dims[2], uc);
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
    {
        let [nx, ny, nz] = dims;
        let s2 = nx * ny;
        if exec.threads() <= 1 || nz <= 1 {
            cell_centered_velocity_range(dims, u, 0..nz, uc);
            return;
        }
        let chunks = Chunks::for_len(nz, 4);
        parallel_for_chunks_mut(exec, uc, &chunks, s2, nx * ny * nz, |_, kr, dst| {
            cell_centered_velocity_range(dims, u, kr, dst);
        });
    }
}

fn cell_centered_velocity_range(
    dims: [usize; 3],
    u: &[alloc::vec::Vec<f64>; 3],
    k_range: Range<usize>,
    uc_slab: &mut [[f64; 3]],
) {
    let [nx, ny, _nz] = dims;
    let s1 = nx;
    let s2 = nx * ny;
    let fx_nx = nx + 1;
    let fy_ny = ny + 1;
    let u0 = &u[0];
    let u1 = &u[1];
    let u2 = &u[2];
    let base_cell = k_range.start * s2;
    for k in k_range {
        let k_c = k * s2 - base_cell;
        let k_fx = k * ny * fx_nx;
        let k_fy = k * fy_ny * nx;
        let k_fz0 = k * s2;
        let k_fz1 = (k + 1) * s2;
        for j in 0..ny {
            let row_c = k_c + j * s1;
            let row_fx = k_fx + j * fx_nx;
            let row_fy0 = k_fy + j * nx;
            let row_fy1 = row_fy0 + nx;
            let row_fz0 = k_fz0 + j * nx;
            let row_fz1 = k_fz1 + j * nx;
            for i in 0..nx {
                let c = row_c + i;
                let fx = row_fx + i;
                uc_slab[c] = [
                    0.5 * (u0[fx] + u0[fx + 1]),
                    0.5 * (u1[row_fy0 + i] + u1[row_fy1 + i]),
                    0.5 * (u2[row_fz0 + i] + u2[row_fz1 + i]),
                ];
            }
        }
    }
}

/// Stage 2: computes cell-centred vorticity `ω = ∇ × u` and its magnitude `|ω|`.
pub(super) fn compute_vorticity_and_mag(
    exec: &dyn Executor,
    dims: [usize; 3],
    h: f64,
    ucr: &[[f64; 3]],
    omega: &mut [[f64; 3]],
    mag: &mut [f64],
) {
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    {
        let _ = exec;
        compute_vorticity_and_mag_range(dims, h, ucr, 0..dims[2], omega, mag);
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
    {
        let [nx, ny, nz] = dims;
        let s2 = nx * ny;
        if exec.threads() <= 1 || nz <= 1 {
            compute_vorticity_and_mag_range(dims, h, ucr, 0..nz, omega, mag);
            return;
        }
        let chunks = Chunks::for_len(nz, 4);
        parallel_for_chunks_pair_mut(
            exec,
            omega,
            mag,
            &chunks,
            s2,
            nx * ny * nz,
            |_, kr, om_slab, mag_slab| {
                compute_vorticity_and_mag_range(dims, h, ucr, kr, om_slab, mag_slab);
            },
        );
    }
}

fn compute_vorticity_and_mag_range(
    dims: [usize; 3],
    h: f64,
    ucr: &[[f64; 3]],
    k_range: Range<usize>,
    omega_slab: &mut [[f64; 3]],
    mag_slab: &mut [f64],
) {
    let [nx, ny, nz] = dims;
    let act0 = nx > 1;
    let act1 = ny > 1;
    let act2 = nz > 1;
    let s1 = nx;
    let s2 = nx * ny;
    let base_cell = k_range.start * s2;
    for k in k_range {
        let km = k.saturating_sub(1);
        let kp = (k + 1).min(nz - 1);
        let span_z = (kp - km) as f64 * h;
        let k_c = k * s2;
        let km_c = km * s2;
        let kp_c = kp * s2;
        for j in 0..ny {
            let jm = j.saturating_sub(1);
            let jp = (j + 1).min(ny - 1);
            let span_y = (jp - jm) as f64 * h;
            let row_c = k_c + j * s1;
            let local_row = row_c - base_cell;
            let row_jm = k_c + jm * s1;
            let row_jp = k_c + jp * s1;
            let row_km = km_c + j * s1;
            let row_kp = kp_c + j * s1;
            for i in 0..nx {
                let im = i.saturating_sub(1);
                let ip = (i + 1).min(nx - 1);
                let span_x = (ip - im) as f64 * h;
                let lc = local_row + i;
                let du2_dy = if act1 && span_y != 0.0 {
                    (ucr[row_jp + i][2] - ucr[row_jm + i][2]) / span_y
                } else {
                    0.0
                };
                let du1_dz = if act2 && span_z != 0.0 {
                    (ucr[row_kp + i][1] - ucr[row_km + i][1]) / span_z
                } else {
                    0.0
                };
                let du0_dz = if act2 && span_z != 0.0 {
                    (ucr[row_kp + i][0] - ucr[row_km + i][0]) / span_z
                } else {
                    0.0
                };
                let du2_dx = if act0 && span_x != 0.0 {
                    (ucr[row_c + ip][2] - ucr[row_c + im][2]) / span_x
                } else {
                    0.0
                };
                let du1_dx = if act0 && span_x != 0.0 {
                    (ucr[row_c + ip][1] - ucr[row_c + im][1]) / span_x
                } else {
                    0.0
                };
                let du0_dy = if act1 && span_y != 0.0 {
                    (ucr[row_jp + i][0] - ucr[row_jm + i][0]) / span_y
                } else {
                    0.0
                };
                let wx = du2_dy - du1_dz;
                let wy = du0_dz - du2_dx;
                let wz = du1_dx - du0_dy;
                omega_slab[lc] = [wx, wy, wz];
                mag_slab[lc] = float::sqrt(wx * wx + wy * wy + wz * wz);
            }
        }
    }
}

/// Stage 3: computes the vorticity confinement force `ε · h · (N × ω)`.
pub(super) fn compute_confinement_force(
    exec: &dyn Executor,
    grid: &Grid,
    eps: f64,
    mag_r: &[f64],
    omega_r: &[[f64; 3]],
    force: &mut [[f64; 3]],
) {
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    {
        let _ = exec;
        compute_confinement_force_range(grid, eps, mag_r, omega_r, 0..grid.dims()[2], force);
    }
    #[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
    {
        let [nx, ny, nz] = grid.dims();
        let s2 = nx * ny;
        if exec.threads() <= 1 || nz <= 1 {
            compute_confinement_force_range(grid, eps, mag_r, omega_r, 0..nz, force);
            return;
        }
        let chunks = Chunks::for_len(nz, 4);
        parallel_for_chunks_mut(exec, force, &chunks, s2, nx * ny * nz, |_, kr, dst| {
            compute_confinement_force_range(grid, eps, mag_r, omega_r, kr, dst);
        });
    }
}

fn compute_confinement_force_range(
    grid: &Grid,
    eps: f64,
    mag_r: &[f64],
    omega_r: &[[f64; 3]],
    k_range: Range<usize>,
    force_slab: &mut [[f64; 3]],
) {
    let [nx, ny, nz] = grid.dims();
    let h = grid.spacing();
    let act0 = nx > 1;
    let act1 = ny > 1;
    let act2 = nz > 1;
    let s1 = nx;
    let s2 = nx * ny;
    let solids = grid.solids();
    let base_cell = k_range.start * s2;
    for k in k_range {
        let km = k.saturating_sub(1);
        let kp = (k + 1).min(nz - 1);
        let span_z = (kp - km) as f64 * h;
        let k_c = k * s2;
        let km_c = km * s2;
        let kp_c = kp * s2;
        for j in 0..ny {
            let jm = j.saturating_sub(1);
            let jp = (j + 1).min(ny - 1);
            let span_y = (jp - jm) as f64 * h;
            let row_c = k_c + j * s1;
            let local_row = row_c - base_cell;
            let row_jm = k_c + jm * s1;
            let row_jp = k_c + jp * s1;
            let row_km = km_c + j * s1;
            let row_kp = kp_c + j * s1;
            for i in 0..nx {
                let c = row_c + i;
                let lc = local_row + i;
                if solids[c] {
                    force_slab[lc] = [0.0; 3];
                    continue;
                }
                let im = i.saturating_sub(1);
                let ip = (i + 1).min(nx - 1);
                let span_x = (ip - im) as f64 * h;
                let gx = if act0 && span_x != 0.0 {
                    (mag_r[row_c + ip] - mag_r[row_c + im]) / span_x
                } else {
                    0.0
                };
                let gy = if act1 && span_y != 0.0 {
                    (mag_r[row_jp + i] - mag_r[row_jm + i]) / span_y
                } else {
                    0.0
                };
                let gz = if act2 && span_z != 0.0 {
                    (mag_r[row_kp + i] - mag_r[row_km + i]) / span_z
                } else {
                    0.0
                };
                let len = float::sqrt(gx * gx + gy * gy + gz * gz);
                if len < 1e-12 {
                    force_slab[lc] = [0.0; 3];
                    continue;
                }
                let nv = [gx / len, gy / len, gz / len];
                let w = omega_r[c];
                force_slab[lc] = [
                    eps * h * (nv[1] * w[2] - nv[2] * w[1]),
                    eps * h * (nv[2] * w[0] - nv[0] * w[2]),
                    eps * h * (nv[0] * w[1] - nv[1] * w[0]),
                ];
            }
        }
    }
}

/// Stage 4: spreads each cell's confinement force onto its adjacent staggered faces.
pub(super) fn spread_force_to_faces(
    exec: &dyn Executor,
    dims: [usize; 3],
    dt: f64,
    force_r: &[[f64; 3]],
    u: &mut [alloc::vec::Vec<f64>; 3],
) {
    let [nx, ny, nz] = dims;
    let act0 = nx > 1;
    let act1 = ny > 1;
    let act2 = nz > 1;
    let s1 = nx;
    let s2 = nx * ny;
    let fx_nx = nx + 1;
    let fy_ny = ny + 1;
    #[cfg(not(all(target_arch = "wasm32", not(target_os = "wasi"))))]
    if exec.threads() > 1 && nz > 1 {
        let [u0, u1, u2] = u;
        let chunks = Chunks::for_len(nz, 4);
        let work = nx * ny * nz;
        if act0 {
            let plane = ny * fx_nx;
            parallel_for_chunks_mut(exec, u0, &chunks, plane, work, |_, kr, dst| {
                let base_k = kr.start;
                for k in kr {
                    let k_c = k * s2;
                    let local_k = (k - base_k) * plane;
                    for j in 0..ny {
                        let row_c = k_c + j * s1;
                        let row_fx = local_k + j * fx_nx;
                        for i in 0..nx {
                            let df = 0.5 * force_r[row_c + i][0] * dt;
                            dst[row_fx + i] += df;
                            dst[row_fx + i + 1] += df;
                        }
                    }
                }
            });
        }
        if act1 {
            let plane = fy_ny * nx;
            parallel_for_chunks_mut(exec, u1, &chunks, plane, work, |_, kr, dst| {
                let base_k = kr.start;
                for k in kr {
                    let k_c = k * s2;
                    let local_k = (k - base_k) * plane;
                    for j in 0..ny {
                        let row_c = k_c + j * s1;
                        let row_fy0 = local_k + j * nx;
                        let row_fy1 = row_fy0 + nx;
                        for i in 0..nx {
                            let df = 0.5 * force_r[row_c + i][1] * dt;
                            dst[row_fy0 + i] += df;
                            dst[row_fy1 + i] += df;
                        }
                    }
                }
            });
        }
        if act2 {
            let fz_chunks = Chunks::for_len(nz + 1, 4);
            parallel_for_chunks_mut(exec, u2, &fz_chunks, s2, work, |_, kr, dst| {
                let base_k = kr.start;
                for kf in kr {
                    let local_plane = (kf - base_k) * s2;
                    if kf > 0 {
                        let c_lo = (kf - 1) * s2;
                        for c in 0..s2 {
                            dst[local_plane + c] += 0.5 * force_r[c_lo + c][2] * dt;
                        }
                    }
                    if kf < nz {
                        let c_hi = kf * s2;
                        for c in 0..s2 {
                            dst[local_plane + c] += 0.5 * force_r[c_hi + c][2] * dt;
                        }
                    }
                }
            });
        }
        return;
    }
    #[cfg(all(target_arch = "wasm32", not(target_os = "wasi")))]
    let _ = exec;
    let [u0, u1, u2] = u;
    for k in 0..nz {
        let k_c = k * s2;
        let k_fx = k * ny * fx_nx;
        let k_fy = k * fy_ny * nx;
        let k_fz0 = k * s2;
        let k_fz1 = (k + 1) * s2;
        for j in 0..ny {
            let row_c = k_c + j * s1;
            let row_fx = k_fx + j * fx_nx;
            let row_fy0 = k_fy + j * nx;
            let row_fy1 = row_fy0 + nx;
            let row_fz0 = k_fz0 + j * nx;
            let row_fz1 = k_fz1 + j * nx;
            for i in 0..nx {
                let fc = force_r[row_c + i];
                if act0 {
                    let df = 0.5 * fc[0] * dt;
                    u0[row_fx + i] += df;
                    u0[row_fx + i + 1] += df;
                }
                if act1 {
                    let df = 0.5 * fc[1] * dt;
                    u1[row_fy0 + i] += df;
                    u1[row_fy1 + i] += df;
                }
                if act2 {
                    let df = 0.5 * fc[2] * dt;
                    u2[row_fz0 + i] += df;
                    u2[row_fz1 + i] += df;
                }
            }
        }
    }
}
