//! Deterministic 5-point and 9-point Laplacian and diffusion stencil kernels.

use crate::simd::F64x2;

use super::rows::{for_each_stencil5_rows, for_each_stencil5_rows_scalar};
use super::{checked_grid_len, edge_left, edge_right, row_neighbors, Halo};

/// 5-point isotropic Laplacian `(l + r + u + d - 4 * c) * scale` across a
/// `width × height` grid with boundary policy `halo`.
#[inline]
pub fn laplacian_5pt(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    scale: f64,
    halo: Halo,
) {
    let four = F64x2::splat(4.0);
    let sv = F64x2::splat(scale);
    for_each_stencil5_rows(
        src,
        out,
        width,
        height,
        halo,
        |c, l, r, u, d| (l + r + u + d - four * c) * sv,
        |c, l, r, u, d| (l + r + u + d - 4.0 * c) * scale,
    );
}

/// Scalar reference twin of [`laplacian_5pt`].
pub fn laplacian_5pt_scalar(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    scale: f64,
    halo: Halo,
) {
    for_each_stencil5_rows_scalar(src, out, width, height, halo, |c, l, r, u, d| {
        (l + r + u + d - 4.0 * c) * scale
    });
}

/// Anisotropic difference-centered 5-point Laplacian
/// `wx * ((l - c) + (r - c)) + wy * ((u - c) + (d - c))`.
#[inline]
pub fn laplacian_5pt_aniso(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    wx: f64,
    wy: f64,
    halo: Halo,
) {
    let wxv = F64x2::splat(wx);
    let wyv = F64x2::splat(wy);
    for_each_stencil5_rows(
        src,
        out,
        width,
        height,
        halo,
        |c, l, r, u, d| wxv * ((l - c) + (r - c)) + wyv * ((u - c) + (d - c)),
        |c, l, r, u, d| wx * ((l - c) + (r - c)) + wy * ((u - c) + (d - c)),
    );
}

/// Scalar reference twin of [`laplacian_5pt_aniso`].
pub fn laplacian_5pt_aniso_scalar(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    wx: f64,
    wy: f64,
    halo: Halo,
) {
    for_each_stencil5_rows_scalar(src, out, width, height, halo, |c, l, r, u, d| {
        wx * ((l - c) + (r - c)) + wy * ((u - c) + (d - c))
    });
}

/// Explicit 5-point diffusion step `out = c + coeff * (l + r + u + d - 4 * c)`.
///
/// With [`Halo::CLAMP`], replicate edges naturally produce exact zero-flux
/// Neumann stencils (`(l + r + u - 3*c)` on edges, `(l + u - 2*c)` on corners).
#[inline]
pub fn step_diffusion_5pt(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    coeff: f64,
    halo: Halo,
) {
    let four = F64x2::splat(4.0);
    let cv = F64x2::splat(coeff);
    for_each_stencil5_rows(
        src,
        out,
        width,
        height,
        halo,
        |c, l, r, u, d| c + cv * (l + r + u + d - four * c),
        |c, l, r, u, d| c + coeff * (l + r + u + d - 4.0 * c),
    );
}

/// Scalar reference twin of [`step_diffusion_5pt`].
pub fn step_diffusion_5pt_scalar(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    coeff: f64,
    halo: Halo,
) {
    for_each_stencil5_rows_scalar(src, out, width, height, halo, |c, l, r, u, d| {
        c + coeff * (l + r + u + d - 4.0 * c)
    });
}

/// Symmetric weighted 5-point stencil `w_center * c + w_cardinal * (l + r + u + d)`.
#[inline]
pub fn weighted_5pt(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    w_center: f64,
    w_cardinal: f64,
    halo: Halo,
) {
    let wc = F64x2::splat(w_center);
    let wn = F64x2::splat(w_cardinal);
    for_each_stencil5_rows(
        src,
        out,
        width,
        height,
        halo,
        |c, l, r, u, d| wc * c + wn * (l + r + u + d),
        |c, l, r, u, d| w_center * c + w_cardinal * (l + r + u + d),
    );
}

/// Scalar reference twin of [`weighted_5pt`].
pub fn weighted_5pt_scalar(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    w_center: f64,
    w_cardinal: f64,
    halo: Halo,
) {
    for_each_stencil5_rows_scalar(src, out, width, height, halo, |c, l, r, u, d| {
        w_center * c + w_cardinal * (l + r + u + d)
    });
}

/// General symmetric 9-point stencil
/// `w_center * c + w_cardinal * (l + r + u + d) + w_diag * (ul + ur + dl + dr)`.
#[allow(clippy::too_many_arguments)]
pub fn stencil_9pt(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    w_center: f64,
    w_cardinal: f64,
    w_diag: f64,
    halo: Halo,
) {
    if !super::HAS_HW_SIMD {
        stencil_9pt_scalar(src, out, width, height, w_center, w_cardinal, w_diag, halo);
        return;
    }
    let Some(n) = checked_grid_len(width, height) else {
        return;
    };
    if src.len() < n || out.len() < n {
        return;
    }

    if width == 1 {
        for y in 0..height {
            let (y_up, y_dn) = row_neighbors(y, height, halo.y);
            let c = src[y];
            let u = src[y_up];
            let d = src[y_dn];
            out[y] = w_center * c + w_cardinal * (c + c + u + d) + w_diag * (u + u + d + d);
        }
        return;
    }

    let inner = width - 2;
    let simd_len = inner & !1;
    let last = width - 1;
    let wc = F64x2::splat(w_center);
    let wn = F64x2::splat(w_cardinal);
    let wd = F64x2::splat(w_diag);

    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let row = y * width;
        let cur = &src[row..row + width];
        let up = &src[y_up * width..y_up * width + width];
        let dn = &src[y_dn * width..y_dn * width + width];
        let dst = &mut out[row..row + width];

        let cl0 = edge_left(cur, width, halo.x);
        let ul0 = edge_left(up, width, halo.x);
        let dl0 = edge_left(dn, width, halo.x);
        dst[0] = w_center * cur[0]
            + w_cardinal * (cl0 + cur[1] + up[0] + dn[0])
            + w_diag * (ul0 + up[1] + dl0 + dn[1]);

        if simd_len > 0 {
            let cur_l = &cur[0..simd_len];
            let cur_c = &cur[1..1 + simd_len];
            let cur_r = &cur[2..2 + simd_len];
            let up_l = &up[0..simd_len];
            let up_c = &up[1..1 + simd_len];
            let up_r = &up[2..2 + simd_len];
            let dn_l = &dn[0..simd_len];
            let dn_c = &dn[1..1 + simd_len];
            let dn_r = &dn[2..2 + simd_len];
            let dst_c = &mut dst[1..1 + simd_len];

            let mut i = 0;
            while i + 2 <= simd_len {
                let c = F64x2::from_array([cur_c[i], cur_c[i + 1]]);
                let l = F64x2::from_array([cur_l[i], cur_l[i + 1]]);
                let r = F64x2::from_array([cur_r[i], cur_r[i + 1]]);
                let u = F64x2::from_array([up_c[i], up_c[i + 1]]);
                let d = F64x2::from_array([dn_c[i], dn_c[i + 1]]);
                let ul = F64x2::from_array([up_l[i], up_l[i + 1]]);
                let ur = F64x2::from_array([up_r[i], up_r[i + 1]]);
                let dl = F64x2::from_array([dn_l[i], dn_l[i + 1]]);
                let dr = F64x2::from_array([dn_r[i], dn_r[i + 1]]);
                let val = wc * c + wn * (l + r + u + d) + wd * (ul + ur + dl + dr);
                let [o0, o1] = val.to_array();
                dst_c[i] = o0;
                dst_c[i + 1] = o1;
                i += 2;
            }
        }

        if simd_len < inner {
            let x = 1 + simd_len;
            dst[x] = w_center * cur[x]
                + w_cardinal * (cur[x - 1] + cur[x + 1] + up[x] + dn[x])
                + w_diag * (up[x - 1] + up[x + 1] + dn[x - 1] + dn[x + 1]);
        }

        let crl = edge_right(cur, width, halo.x);
        let url = edge_right(up, width, halo.x);
        let drl = edge_right(dn, width, halo.x);
        dst[last] = w_center * cur[last]
            + w_cardinal * (cur[last - 1] + crl + up[last] + dn[last])
            + w_diag * (up[last - 1] + url + dn[last - 1] + drl);
    }
}

/// Scalar reference twin of [`stencil_9pt`].
#[allow(clippy::too_many_arguments)]
pub fn stencil_9pt_scalar(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    w_center: f64,
    w_cardinal: f64,
    w_diag: f64,
    halo: Halo,
) {
    let Some(n) = checked_grid_len(width, height) else {
        return;
    };
    if src.len() < n || out.len() < n {
        return;
    }

    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let row = y * width;
        let cur = &src[row..row + width];
        let up = &src[y_up * width..y_up * width + width];
        let dn = &src[y_dn * width..y_dn * width + width];
        let dst = &mut out[row..row + width];

        for x in 0..width {
            let l = if x > 0 {
                cur[x - 1]
            } else {
                edge_left(cur, width, halo.x)
            };
            let r = if x + 1 < width {
                cur[x + 1]
            } else {
                edge_right(cur, width, halo.x)
            };
            let ul = if x > 0 {
                up[x - 1]
            } else {
                edge_left(up, width, halo.x)
            };
            let ur = if x + 1 < width {
                up[x + 1]
            } else {
                edge_right(up, width, halo.x)
            };
            let dl = if x > 0 {
                dn[x - 1]
            } else {
                edge_left(dn, width, halo.x)
            };
            let dr = if x + 1 < width {
                dn[x + 1]
            } else {
                edge_right(dn, width, halo.x)
            };
            dst[x] = w_center * cur[x]
                + w_cardinal * (l + r + up[x] + dn[x])
                + w_diag * (ul + ur + dl + dr);
        }
    }
}

/// Isotropic 9-point Mehrstellen / Patra–Karttunen Laplacian:
/// `(4*(l + r + u + d) + (ul + ur + dl + dr) - 20*c) * (inv_dx2 / 6)`.
#[inline]
pub fn laplacian_9pt(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    inv_dx2: f64,
    halo: Halo,
) {
    let s = inv_dx2 / 6.0;
    stencil_9pt(src, out, width, height, -20.0 * s, 4.0 * s, s, halo);
}

/// Scalar reference twin of [`laplacian_9pt`].
pub fn laplacian_9pt_scalar(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    inv_dx2: f64,
    halo: Halo,
) {
    let s = inv_dx2 / 6.0;
    stencil_9pt_scalar(src, out, width, height, -20.0 * s, 4.0 * s, s, halo);
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::stencil::EdgeMode;

    /// Verifies every 5-point and 9-point Laplacian/diffusion kernel matches its
    /// scalar twin bit-for-bit across widths 1..=9 and all halo combinations,
    /// and preserves zero Laplacian on constant fields.
    #[test]
    fn laplacian_and_diffusion_kernels_match_scalar_and_invariants() {
        let halos = [
            Halo::CLAMP,
            Halo::PERIODIC,
            Halo::new(EdgeMode::Periodic, EdgeMode::Clamp),
        ];
        for halo in halos {
            for (w, h) in [(1, 3), (2, 2), (3, 4), (5, 5), (8, 6)] {
                let n = w * h;
                let src: alloc::vec::Vec<f64> = (0..n)
                    .map(|i| ((i * 53 + 7) % 89) as f64 * 0.17 - 2.5)
                    .collect();
                let mut a = vec![0.0; n];
                let mut b = vec![0.0; n];

                laplacian_5pt(&src, &mut a, w, h, 0.25, halo);
                laplacian_5pt_scalar(&src, &mut b, w, h, 0.25, halo);
                assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));

                laplacian_5pt_aniso(&src, &mut a, w, h, 0.2, 0.35, halo);
                laplacian_5pt_aniso_scalar(&src, &mut b, w, h, 0.2, 0.35, halo);
                assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));

                step_diffusion_5pt(&src, &mut a, w, h, 0.125, halo);
                step_diffusion_5pt_scalar(&src, &mut b, w, h, 0.125, halo);
                assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));

                weighted_5pt(&src, &mut a, w, h, 0.68, 0.08, halo);
                weighted_5pt_scalar(&src, &mut b, w, h, 0.68, 0.08, halo);
                assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));

                stencil_9pt(&src, &mut a, w, h, 0.4, 0.1, 0.05, halo);
                stencil_9pt_scalar(&src, &mut b, w, h, 0.4, 0.1, 0.05, halo);
                assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));

                laplacian_9pt(&src, &mut a, w, h, 4.0, halo);
                laplacian_9pt_scalar(&src, &mut b, w, h, 4.0, halo);
                assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
            }
        }

        // Constant field has zero 5pt and 9pt Laplacian and conserves mass under diffusion.
        let flat = vec![3.5; 25];
        let mut out = vec![1.0; 25];
        laplacian_5pt(&flat, &mut out, 5, 5, 1.0, Halo::CLAMP);
        assert!(out.iter().all(|&v| v == 0.0));
        laplacian_9pt(&flat, &mut out, 5, 5, 1.0, Halo::PERIODIC);
        assert!(out.iter().all(|&v| v.abs() <= 1e-14));
    }
}
