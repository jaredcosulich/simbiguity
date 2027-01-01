//! Double-precision (`f64`) SIMD SoA surface normal and Jacobian whitecap foam
//! evaluation for [`crate::Ocean`].

use simbiguity_math::{float, F64x2, Vec3};

struct NormalFoamParamsF64 {
    inv_2cell: f64,
    foam_threshold: f64,
    inv_thresh: f64,
    has_foam: bool,
    inv_2cell_v: F64x2,
    one_v: F64x2,
    zero_v: F64x2,
    eps_v: F64x2,
    thresh_v: F64x2,
    inv_thresh_v: F64x2,
}

impl NormalFoamParamsF64 {
    fn new(n: usize, patch_size: f64, foam_threshold: f64) -> Self {
        let cell = patch_size / (n as f64);
        let inv_2cell = 1.0 / (2.0 * cell);
        let inv_thresh = if foam_threshold > 0.05 {
            1.0 / foam_threshold
        } else {
            20.0
        };
        Self {
            inv_2cell,
            foam_threshold,
            inv_thresh,
            has_foam: foam_threshold > 0.0,
            inv_2cell_v: F64x2::splat(inv_2cell),
            one_v: F64x2::splat(1.0),
            zero_v: F64x2::splat(0.0),
            eps_v: F64x2::splat(1e-12),
            thresh_v: F64x2::splat(foam_threshold),
            inv_thresh_v: F64x2::splat(inv_thresh),
        }
    }
}

/// Computes upward unit surface normals, horizontal-Jacobian whitecap foam,
/// and interleaved `Vec3(Dx, h, Dz)` displacements directly from SoA grids
/// `(dx, h, dz)` using [`F64x2`] SIMD.
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_normals_and_foam_soa_f64(
    n: usize,
    patch_size: f64,
    foam_threshold: f64,
    dx: &[f64],
    h: &[f64],
    dz: &[f64],
    disp: &mut [Vec3],
    normals: &mut [Vec3],
    foam: &mut [f64],
) {
    compute_normals_and_foam_soa_f64_rows(
        n,
        patch_size,
        foam_threshold,
        0,
        n,
        dx,
        h,
        dz,
        disp,
        normals,
        foam,
    );
}

/// Computes upward unit surface normals, horizontal-Jacobian whitecap foam,
/// and interleaved `Vec3(Dx, h, Dz)` displacements for row band `z_start..z_end`
/// into output slices covering that exact band (`(z_end - z_start) * n`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_normals_and_foam_soa_f64_rows(
    n: usize,
    patch_size: f64,
    foam_threshold: f64,
    z_start: usize,
    z_end: usize,
    dx: &[f64],
    h: &[f64],
    dz: &[f64],
    disp_band: &mut [Vec3],
    normals_band: &mut [Vec3],
    foam_band: &mut [f64],
) {
    let mask = n - 1;
    let params = NormalFoamParamsF64::new(n, patch_size, foam_threshold);
    let simd_len = (n.saturating_sub(2)) & !1;

    for iz in z_start..z_end {
        let zm = ((iz + n - 1) & mask) * n;
        let z0 = iz * n;
        let zp = ((iz + 1) & mask) * n;
        let out_off = (iz - z_start) * n;

        let dx_row = &dx[z0..z0 + n];
        let h_row = &h[z0..z0 + n];
        let dz_row = &dz[z0..z0 + n];
        let dx_zm = &dx[zm..zm + n];
        let h_zm = &h[zm..zm + n];
        let dz_zm = &dz[zm..zm + n];
        let dx_zp = &dx[zp..zp + n];
        let h_zp = &h[zp..zp + n];
        let dz_zp = &dz[zp..zp + n];
        let disp_row = &mut disp_band[out_off..out_off + n];
        let norm_row = &mut normals_band[out_off..out_off + n];
        let foam_row = &mut foam_band[out_off..out_off + n];

        scalar_normal_foam_f64(
            0,
            n - 1,
            1,
            &params,
            dx_row,
            h_row,
            dz_row,
            dx_zm,
            h_zm,
            dz_zm,
            dx_zp,
            h_zp,
            dz_zp,
            disp_row,
            norm_row,
            foam_row,
        );

        if simd_len > 0 {
            simd_interior_row_f64(
                simd_len, &params, dx_row, h_row, dz_row, dx_zm, h_zm, dz_zm, dx_zp, h_zp, dz_zp,
                disp_row, norm_row, foam_row,
            );
        }

        for ix in (1 + simd_len)..n {
            scalar_normal_foam_f64(
                ix,
                (ix + n - 1) & mask,
                (ix + 1) & mask,
                &params,
                dx_row,
                h_row,
                dz_row,
                dx_zm,
                h_zm,
                dz_zm,
                dx_zp,
                h_zp,
                dz_zp,
                disp_row,
                norm_row,
                foam_row,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn simd_interior_row_f64(
    simd_len: usize,
    p: &NormalFoamParamsF64,
    dx_row: &[f64],
    h_row: &[f64],
    dz_row: &[f64],
    dx_zm: &[f64],
    h_zm: &[f64],
    dz_zm: &[f64],
    dx_zp: &[f64],
    h_zp: &[f64],
    dz_zp: &[f64],
    disp_row: &mut [Vec3],
    norm_row: &mut [Vec3],
    foam_row: &mut [f64],
) {
    let end = 1 + simd_len;
    let dx_m_row = &dx_row[..simd_len];
    let dx_c_row = &dx_row[1..end];
    let dx_p_row = &dx_row[2..end + 1];
    let h_m_row = &h_row[..simd_len];
    let h_c_row = &h_row[1..end];
    let h_p_row = &h_row[2..end + 1];
    let dz_m_row = &dz_row[..simd_len];
    let dz_c_row = &dz_row[1..end];
    let dz_p_row = &dz_row[2..end + 1];

    let dx_zmi = &dx_zm[1..end];
    let dx_zpi = &dx_zp[1..end];
    let h_zmi = &h_zm[1..end];
    let h_zpi = &h_zp[1..end];
    let dz_zmi = &dz_zm[1..end];
    let dz_zpi = &dz_zp[1..end];

    let disp_in = &mut disp_row[1..end];
    let norm_in = &mut norm_row[1..end];
    let foam_in = &mut foam_row[1..end];

    let pairs = simd_len / 2;
    for k in 0..pairs {
        let i = k * 2;
        let i1 = i + 1;
        disp_in[i] = Vec3 {
            x: dx_c_row[i],
            y: h_c_row[i],
            z: dz_c_row[i],
        };
        disp_in[i1] = Vec3 {
            x: dx_c_row[i1],
            y: h_c_row[i1],
            z: dz_c_row[i1],
        };

        let ddx_dx = (F64x2::new(dx_p_row[i], dx_p_row[i1])
            - F64x2::new(dx_m_row[i], dx_m_row[i1]))
            * p.inv_2cell_v;
        let dh_dx = (F64x2::new(h_p_row[i], h_p_row[i1]) - F64x2::new(h_m_row[i], h_m_row[i1]))
            * p.inv_2cell_v;
        let ddz_dx = (F64x2::new(dz_p_row[i], dz_p_row[i1])
            - F64x2::new(dz_m_row[i], dz_m_row[i1]))
            * p.inv_2cell_v;

        let ddx_dz =
            (F64x2::new(dx_zpi[i], dx_zpi[i1]) - F64x2::new(dx_zmi[i], dx_zmi[i1])) * p.inv_2cell_v;
        let dh_dz =
            (F64x2::new(h_zpi[i], h_zpi[i1]) - F64x2::new(h_zmi[i], h_zmi[i1])) * p.inv_2cell_v;
        let ddz_dz =
            (F64x2::new(dz_zpi[i], dz_zpi[i1]) - F64x2::new(dz_zmi[i], dz_zmi[i1])) * p.inv_2cell_v;

        let one_p_ddx = p.one_v + ddx_dx;
        let one_p_ddz = p.one_v + ddz_dz;
        let raw_nx = dh_dz * ddz_dx - one_p_ddz * dh_dx;
        let raw_ny = one_p_ddz * one_p_ddx - ddx_dz * ddz_dx;
        let raw_nz = ddx_dz * dh_dx - dh_dz * one_p_ddx;

        let len = (raw_nx * raw_nx + raw_ny * raw_ny + raw_nz * raw_nz).sqrt();
        let valid = len.gt(p.eps_v);
        let inv_len = p.one_v / F64x2::select(valid, len, p.one_v);
        let nx = F64x2::select(valid, raw_nx * inv_len, p.zero_v);
        let ny = F64x2::select(valid, raw_ny.abs() * inv_len, p.one_v);
        let nz = F64x2::select(valid, raw_nz * inv_len, p.zero_v);

        let fm = if p.has_foam {
            let raw_f = ((p.thresh_v - raw_ny) * p.inv_thresh_v).clamp(p.zero_v, p.one_v);
            F64x2::select(raw_ny.lt(p.thresh_v), raw_f, p.zero_v)
        } else {
            p.zero_v
        };

        let (nx_a, ny_a, nz_a, fm_a) = (nx.to_array(), ny.to_array(), nz.to_array(), fm.to_array());
        norm_in[i] = Vec3 {
            x: nx_a[0],
            y: ny_a[0],
            z: nz_a[0],
        };
        norm_in[i1] = Vec3 {
            x: nx_a[1],
            y: ny_a[1],
            z: nz_a[1],
        };
        foam_in[i] = fm_a[0];
        foam_in[i1] = fm_a[1];
    }
}

#[allow(clippy::too_many_arguments)]
fn scalar_normal_foam_f64(
    ix: usize,
    xm: usize,
    xp: usize,
    params: &NormalFoamParamsF64,
    dx_row: &[f64],
    h_row: &[f64],
    dz_row: &[f64],
    dx_zm: &[f64],
    h_zm: &[f64],
    dz_zm: &[f64],
    dx_zp: &[f64],
    h_zp: &[f64],
    dz_zp: &[f64],
    disp_row: &mut [Vec3],
    norm_row: &mut [Vec3],
    foam_row: &mut [f64],
) {
    let inv_2cell = params.inv_2cell;
    disp_row[ix] = Vec3 {
        x: dx_row[ix],
        y: h_row[ix],
        z: dz_row[ix],
    };
    let ddx_dx = (dx_row[xp] - dx_row[xm]) * inv_2cell;
    let dh_dx = (h_row[xp] - h_row[xm]) * inv_2cell;
    let ddz_dx = (dz_row[xp] - dz_row[xm]) * inv_2cell;

    let ddx_dz = (dx_zp[ix] - dx_zm[ix]) * inv_2cell;
    let dh_dz = (h_zp[ix] - h_zm[ix]) * inv_2cell;
    let ddz_dz = (dz_zp[ix] - dz_zm[ix]) * inv_2cell;

    let one_p_ddx = 1.0 + ddx_dx;
    let one_p_ddz = 1.0 + ddz_dz;
    let raw_nx = dh_dz * ddz_dx - one_p_ddz * dh_dx;
    let raw_ny = one_p_ddz * one_p_ddx - ddx_dz * ddz_dx;
    let raw_nz = ddx_dz * dh_dx - dh_dz * one_p_ddx;

    let len = float::sqrt(raw_nx * raw_nx + raw_ny * raw_ny + raw_nz * raw_nz);
    norm_row[ix] = if len > 1e-12 {
        let inv_len = 1.0 / len;
        Vec3 {
            x: raw_nx * inv_len,
            y: float::abs(raw_ny) * inv_len,
            z: raw_nz * inv_len,
        }
    } else {
        Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        }
    };
    foam_row[ix] = if params.has_foam && raw_ny < params.foam_threshold {
        simbiguity_math::clamp_f64(
            (params.foam_threshold - raw_ny) * params.inv_thresh,
            0.0,
            1.0,
        )
    } else {
        0.0
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Verifies a flat zero-displacement SoA `f64` grid yields upward unit
    /// normals and zero Jacobian whitecap foam everywhere.
    #[test]
    fn flat_soa_f64_grid_has_vertical_normals_and_zero_foam() {
        let n = 8usize;
        let zeros = vec![0.0_f64; n * n];
        let mut disp = vec![Vec3::ZERO; n * n];
        let mut normals = vec![Vec3::ZERO; n * n];
        let mut foam = vec![1.0_f64; n * n];
        compute_normals_and_foam_soa_f64(
            n,
            16.0,
            0.6,
            &zeros,
            &zeros,
            &zeros,
            &mut disp,
            &mut normals,
            &mut foam,
        );
        for (nm, &fm) in normals.iter().zip(foam.iter()) {
            assert!((nm.x).abs() < 1e-12 && (nm.y - 1.0).abs() < 1e-12 && (nm.z).abs() < 1e-12);
            assert_eq!(fm, 0.0);
        }
    }

    /// Verifies strongly converging horizontal displacement lowers the Jacobian
    /// below `foam_threshold` and emits breaking whitecap foam in `f64` SIMD SoA.
    #[test]
    fn folded_soa_f64_displacement_triggers_jacobian_foam() {
        let n = 8usize;
        let mut dx = vec![0.0_f64; n * n];
        let h = vec![0.0_f64; n * n];
        let dz = vec![0.0_f64; n * n];
        for iz in 0..n {
            dx[iz * n + 2] = 1.5;
            dx[iz * n + 4] = -1.5;
        }
        let mut disp = vec![Vec3::ZERO; n * n];
        let mut normals = vec![Vec3::Y; n * n];
        let mut foam = vec![0.0_f64; n * n];
        compute_normals_and_foam_soa_f64(
            n,
            8.0,
            0.6,
            &dx,
            &h,
            &dz,
            &mut disp,
            &mut normals,
            &mut foam,
        );
        assert!(
            foam[3] > 0.5,
            "converging crest should fold and emit foam, got {}",
            foam[3]
        );
    }
}
