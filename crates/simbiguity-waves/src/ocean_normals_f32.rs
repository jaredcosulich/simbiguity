//! Single-precision (`f32`) SIMD SoA surface normal and Jacobian whitecap foam
//! evaluation for [`crate::OceanF32`].

use simbiguity_math::float;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::F32x4;

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn ld4(s: &[f32], i: usize) -> F32x4 {
    F32x4::new(s[i], s[i + 1], s[i + 2], s[i + 3])
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn st4(s: &mut [f32], i: usize, v: F32x4) {
    let [a, b, c, d] = v.to_array();
    s[i] = a;
    s[i + 1] = b;
    s[i + 2] = c;
    s[i + 3] = d;
}

struct NormalFoamParamsF32 {
    inv_2cell: f32,
    foam_threshold: f32,
    inv_thresh: f32,
    has_foam: bool,
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    inv_2cell_v: F32x4,
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    one_v: F32x4,
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    zero_v: F32x4,
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    eps_v: F32x4,
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    thresh_v: F32x4,
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    inv_thresh_v: F32x4,
}

impl NormalFoamParamsF32 {
    fn new(n: usize, patch_size: f32, foam_threshold: f32) -> Self {
        let cell = patch_size / (n as f32);
        let inv_2cell = 1.0_f32 / (2.0_f32 * cell);
        let inv_thresh = if foam_threshold > 0.05_f32 {
            1.0_f32 / foam_threshold
        } else {
            20.0_f32
        };
        Self {
            inv_2cell,
            foam_threshold,
            inv_thresh,
            has_foam: foam_threshold > 0.0_f32,
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            inv_2cell_v: F32x4::splat(inv_2cell),
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            one_v: F32x4::splat(1.0),
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            zero_v: F32x4::splat(0.0),
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            eps_v: F32x4::splat(1e-6),
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            thresh_v: F32x4::splat(foam_threshold),
            #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
            inv_thresh_v: F32x4::splat(inv_thresh),
        }
    }
}

/// Computes upward unit surface normals and horizontal-Jacobian whitecap foam
/// in pure SoA `f32` layout using [`F32x4`] SIMD.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub(crate) fn compute_normals_and_foam_soa_f32(
    n: usize,
    patch_size: f32,
    foam_threshold: f32,
    dx: &[f32],
    h: &[f32],
    dz: &[f32],
    norm_x: &mut [f32],
    norm_y: &mut [f32],
    norm_z: &mut [f32],
    foam: &mut [f32],
) {
    let mask = n - 1;
    let params = NormalFoamParamsF32::new(n, patch_size, foam_threshold);
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    let simd_len = (n.saturating_sub(2)) & !3;

    for iz in 0..n {
        let zm = ((iz + n - 1) & mask) * n;
        let z0 = iz * n;
        let zp = ((iz + 1) & mask) * n;

        let dx_row = &dx[z0..z0 + n];
        let h_row = &h[z0..z0 + n];
        let dz_row = &dz[z0..z0 + n];
        let dx_zm = &dx[zm..zm + n];
        let h_zm = &h[zm..zm + n];
        let dz_zm = &dz[zm..zm + n];
        let dx_zp = &dx[zp..zp + n];
        let h_zp = &h[zp..zp + n];
        let dz_zp = &dz[zp..zp + n];
        let nx_row = &mut norm_x[z0..z0 + n];
        let ny_row = &mut norm_y[z0..z0 + n];
        let nz_row = &mut norm_z[z0..z0 + n];
        let foam_row = &mut foam[z0..z0 + n];

        #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
        let tail_start = 0usize;

        #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
        let tail_start = {
            scalar_normal_foam_f32(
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
                nx_row,
                ny_row,
                nz_row,
                foam_row,
            );

            if simd_len > 0 {
                simd_interior_row_f32(
                    simd_len, &params, dx_row, h_row, dz_row, dx_zm, h_zm, dz_zm, dx_zp, h_zp,
                    dz_zp, nx_row, ny_row, nz_row, foam_row,
                );
            }
            1 + simd_len
        };

        for ix in tail_start..n {
            scalar_normal_foam_f32(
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
                nx_row,
                ny_row,
                nz_row,
                foam_row,
            );
        }
    }
}

#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
#[allow(clippy::too_many_arguments)]
fn simd_interior_row_f32(
    simd_len: usize,
    p: &NormalFoamParamsF32,
    dx_row: &[f32],
    h_row: &[f32],
    dz_row: &[f32],
    dx_zm: &[f32],
    h_zm: &[f32],
    dz_zm: &[f32],
    dx_zp: &[f32],
    h_zp: &[f32],
    dz_zp: &[f32],
    nx_row: &mut [f32],
    ny_row: &mut [f32],
    nz_row: &mut [f32],
    foam_row: &mut [f32],
) {
    let end = 1 + simd_len;
    let dx_m_row = &dx_row[..simd_len];
    let dx_p_row = &dx_row[2..end + 1];
    let h_m_row = &h_row[..simd_len];
    let h_p_row = &h_row[2..end + 1];
    let dz_m_row = &dz_row[..simd_len];
    let dz_p_row = &dz_row[2..end + 1];

    let dx_zmi = &dx_zm[1..end];
    let dx_zpi = &dx_zp[1..end];
    let h_zmi = &h_zm[1..end];
    let h_zpi = &h_zp[1..end];
    let dz_zmi = &dz_zm[1..end];
    let dz_zpi = &dz_zp[1..end];

    let nx_in = &mut nx_row[1..end];
    let ny_in = &mut ny_row[1..end];
    let nz_in = &mut nz_row[1..end];
    let foam_in = &mut foam_row[1..end];

    let quads = simd_len / 4;
    for k in 0..quads {
        let i = k * 4;
        let ddx_dx = (ld4(dx_p_row, i) - ld4(dx_m_row, i)) * p.inv_2cell_v;
        let dh_dx = (ld4(h_p_row, i) - ld4(h_m_row, i)) * p.inv_2cell_v;
        let ddz_dx = (ld4(dz_p_row, i) - ld4(dz_m_row, i)) * p.inv_2cell_v;

        let ddx_dz = (ld4(dx_zpi, i) - ld4(dx_zmi, i)) * p.inv_2cell_v;
        let dh_dz = (ld4(h_zpi, i) - ld4(h_zmi, i)) * p.inv_2cell_v;
        let ddz_dz = (ld4(dz_zpi, i) - ld4(dz_zmi, i)) * p.inv_2cell_v;

        let one_p_ddx = p.one_v + ddx_dx;
        let one_p_ddz = p.one_v + ddz_dz;
        let raw_nx = dh_dz * ddz_dx - one_p_ddz * dh_dx;
        let raw_ny = one_p_ddz * one_p_ddx - ddx_dz * ddz_dx;
        let raw_nz = ddx_dz * dh_dx - dh_dz * one_p_ddx;

        let len = (raw_nx * raw_nx + raw_ny * raw_ny + raw_nz * raw_nz).sqrt();
        let valid = len.gt(p.eps_v);
        let inv_len = p.one_v / F32x4::select(valid, len, p.one_v);
        let nx = F32x4::select(valid, raw_nx * inv_len, p.zero_v);
        let ny = F32x4::select(valid, raw_ny.abs() * inv_len, p.one_v);
        let nz = F32x4::select(valid, raw_nz * inv_len, p.zero_v);

        let fm = if p.has_foam {
            let raw_f = ((p.thresh_v - raw_ny) * p.inv_thresh_v).clamp(p.zero_v, p.one_v);
            F32x4::select(raw_ny.lt(p.thresh_v), raw_f, p.zero_v)
        } else {
            p.zero_v
        };

        st4(nx_in, i, nx);
        st4(ny_in, i, ny);
        st4(nz_in, i, nz);
        st4(foam_in, i, fm);
    }
}

#[allow(clippy::too_many_arguments)]
fn scalar_normal_foam_f32(
    ix: usize,
    xm: usize,
    xp: usize,
    params: &NormalFoamParamsF32,
    dx_row: &[f32],
    h_row: &[f32],
    dz_row: &[f32],
    dx_zm: &[f32],
    h_zm: &[f32],
    dz_zm: &[f32],
    dx_zp: &[f32],
    h_zp: &[f32],
    dz_zp: &[f32],
    nx_row: &mut [f32],
    ny_row: &mut [f32],
    nz_row: &mut [f32],
    foam_row: &mut [f32],
) {
    let inv_2cell = params.inv_2cell;
    let ddx_dx = (dx_row[xp] - dx_row[xm]) * inv_2cell;
    let dh_dx = (h_row[xp] - h_row[xm]) * inv_2cell;
    let ddz_dx = (dz_row[xp] - dz_row[xm]) * inv_2cell;

    let ddx_dz = (dx_zp[ix] - dx_zm[ix]) * inv_2cell;
    let dh_dz = (h_zp[ix] - h_zm[ix]) * inv_2cell;
    let ddz_dz = (dz_zp[ix] - dz_zm[ix]) * inv_2cell;

    let one_p_ddx = 1.0_f32 + ddx_dx;
    let one_p_ddz = 1.0_f32 + ddz_dz;
    let raw_nx = dh_dz * ddz_dx - one_p_ddz * dh_dx;
    let raw_ny = one_p_ddz * one_p_ddx - ddx_dz * ddz_dx;
    let raw_nz = ddx_dz * dh_dx - dh_dz * one_p_ddx;

    let len_sq = raw_nx * raw_nx + raw_ny * raw_ny + raw_nz * raw_nz;
    let len = float::sqrt(f64::from(len_sq)) as f32;
    if len > 1e-6_f32 {
        let inv_len = 1.0_f32 / len;
        nx_row[ix] = raw_nx * inv_len;
        ny_row[ix] = f32::from_bits(raw_ny.to_bits() & !(1u32 << 31)) * inv_len;
        nz_row[ix] = raw_nz * inv_len;
    } else {
        nx_row[ix] = 0.0;
        ny_row[ix] = 1.0;
        nz_row[ix] = 0.0;
    }
    foam_row[ix] = if params.has_foam && raw_ny < params.foam_threshold {
        simbiguity_math::clamp_f32(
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
    use crate::ocean_normals_f64::compute_normals_and_foam_soa_f64;
    use alloc::vec;
    use simbiguity_math::{float, Vec3};

    /// Verifies `compute_normals_and_foam_soa_f32` matches `f64` SIMD SoA
    /// normals and foam across interior SIMD quads and wrapped boundaries.
    #[test]
    fn soa_f32_normals_and_foam_match_f64_reference() {
        let n = 16usize;
        let total = n * n;
        let dx64: alloc::vec::Vec<f64> = (0..total).map(|i| 0.4 * float::sin(i as f64)).collect();
        let h64: alloc::vec::Vec<f64> = (0..total)
            .map(|i| 0.5 * float::cos((i as f64) * 0.7))
            .collect();
        let dz64: alloc::vec::Vec<f64> = (0..total)
            .map(|i| 0.3 * float::sin((i as f64) * 1.3))
            .collect();
        let dx32: alloc::vec::Vec<f32> = dx64.iter().map(|&v| v as f32).collect();
        let h32: alloc::vec::Vec<f32> = h64.iter().map(|&v| v as f32).collect();
        let dz32: alloc::vec::Vec<f32> = dz64.iter().map(|&v| v as f32).collect();

        let mut disp64 = vec![Vec3::ZERO; total];
        let mut norm64 = vec![Vec3::Y; total];
        let mut foam64 = vec![0.0_f64; total];
        compute_normals_and_foam_soa_f64(
            n,
            12.0,
            0.7,
            &dx64,
            &h64,
            &dz64,
            &mut disp64,
            &mut norm64,
            &mut foam64,
        );

        let mut nx32 = vec![0.0_f32; total];
        let mut ny32 = vec![0.0_f32; total];
        let mut nz32 = vec![0.0_f32; total];
        let mut foam32 = vec![0.0_f32; total];
        compute_normals_and_foam_soa_f32(
            n,
            12.0,
            0.7,
            &dx32,
            &h32,
            &dz32,
            &mut nx32,
            &mut ny32,
            &mut nz32,
            &mut foam32,
        );

        for i in 0..total {
            assert!((f64::from(nx32[i]) - norm64[i].x).abs() <= 1e-4);
            assert!((f64::from(ny32[i]) - norm64[i].y).abs() <= 1e-4);
            assert!((f64::from(nz32[i]) - norm64[i].z).abs() <= 1e-4);
            assert!((f64::from(foam32[i]) - foam64[i]).abs() <= 1e-4);
        }
    }
}
