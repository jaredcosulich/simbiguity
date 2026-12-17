//! Fused two-field 5-point stencil row visitors for coupled reaction–diffusion
//! systems.

use crate::simd::F64x2;

use super::{checked_grid_len, edge_left, edge_right, row_neighbors, Halo};

#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn zip2_stencil5_interior_row<FS>(
    a_cur: &[f64],
    a_up: &[f64],
    a_dn: &[f64],
    b_cur: &[f64],
    b_up: &[f64],
    b_dn: &[f64],
    da: &mut [f64],
    db: &mut [f64],
    simd_len: usize,
    simd_fn: &mut FS,
) where
    FS: FnMut([F64x2; 5], [F64x2; 5]) -> (F64x2, F64x2),
{
    let al = &a_cur[0..simd_len];
    let ac = &a_cur[1..1 + simd_len];
    let ar = &a_cur[2..2 + simd_len];
    let au = &a_up[1..1 + simd_len];
    let ad = &a_dn[1..1 + simd_len];

    let bl = &b_cur[0..simd_len];
    let bc = &b_cur[1..1 + simd_len];
    let br = &b_cur[2..2 + simd_len];
    let bu = &b_up[1..1 + simd_len];
    let bd = &b_dn[1..1 + simd_len];

    let dac = &mut da[1..1 + simd_len];
    let dbc = &mut db[1..1 + simd_len];

    let mut i = 0;
    while i + 2 <= simd_len {
        let sa = [
            F64x2::from_array([ac[i], ac[i + 1]]),
            F64x2::from_array([al[i], al[i + 1]]),
            F64x2::from_array([ar[i], ar[i + 1]]),
            F64x2::from_array([au[i], au[i + 1]]),
            F64x2::from_array([ad[i], ad[i + 1]]),
        ];
        let sb = [
            F64x2::from_array([bc[i], bc[i + 1]]),
            F64x2::from_array([bl[i], bl[i + 1]]),
            F64x2::from_array([br[i], br[i + 1]]),
            F64x2::from_array([bu[i], bu[i + 1]]),
            F64x2::from_array([bd[i], bd[i + 1]]),
        ];
        let (va, vb) = simd_fn(sa, sb);
        let [oa0, oa1] = va.to_array();
        let [ob0, ob1] = vb.to_array();
        dac[i] = oa0;
        dac[i + 1] = oa1;
        dbc[i] = ob0;
        dbc[i + 1] = ob1;
        i += 2;
    }
}

/// Fused two-field 5-point stencil visitor over coupled `width × height` grids
/// `(a, b) -> (out_a, out_b)` with boundary policy `halo`.
///
/// Keeps both fields' active three-row windows hot in L1 cache and evaluates
/// interior column pairs with [`F64x2`] in a single pass.
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn for_each_zip2_stencil5_rows<FS, F1>(
    a: &[f64],
    b: &[f64],
    out_a: &mut [f64],
    out_b: &mut [f64],
    width: usize,
    height: usize,
    halo: Halo,
    mut simd_fn: FS,
    mut scalar_fn: F1,
) where
    FS: FnMut([F64x2; 5], [F64x2; 5]) -> (F64x2, F64x2),
    F1: FnMut([f64; 5], [f64; 5]) -> (f64, f64),
{
    if !super::HAS_HW_SIMD {
        for_each_zip2_stencil5_rows_scalar(a, b, out_a, out_b, width, height, halo, scalar_fn);
        return;
    }
    let Some(n) = checked_grid_len(width, height) else {
        return;
    };
    if a.len() < n || b.len() < n || out_a.len() < n || out_b.len() < n {
        return;
    }

    if width == 1 {
        for y in 0..height {
            let (y_up, y_dn) = row_neighbors(y, height, halo.y);
            let ca = a[y];
            let cb = b[y];
            let (oa, ob) = scalar_fn(
                [ca, ca, ca, a[y_up], a[y_dn]],
                [cb, cb, cb, b[y_up], b[y_dn]],
            );
            out_a[y] = oa;
            out_b[y] = ob;
        }
        return;
    }

    let inner = width - 2;
    let simd_len = inner & !1;
    let last = width - 1;

    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let row = y * width;
        let row_up = y_up * width;
        let row_dn = y_dn * width;

        let a_cur = &a[row..row + width];
        let a_up = &a[row_up..row_up + width];
        let a_dn = &a[row_dn..row_dn + width];
        let b_cur = &b[row..row + width];
        let b_up = &b[row_up..row_up + width];
        let b_dn = &b[row_dn..row_dn + width];
        let da = &mut out_a[row..row + width];
        let db = &mut out_b[row..row + width];

        let (oa0, ob0) = scalar_fn(
            [
                a_cur[0],
                edge_left(a_cur, width, halo.x),
                a_cur[1],
                a_up[0],
                a_dn[0],
            ],
            [
                b_cur[0],
                edge_left(b_cur, width, halo.x),
                b_cur[1],
                b_up[0],
                b_dn[0],
            ],
        );
        da[0] = oa0;
        db[0] = ob0;

        if simd_len > 0 {
            zip2_stencil5_interior_row(
                a_cur,
                a_up,
                a_dn,
                b_cur,
                b_up,
                b_dn,
                da,
                db,
                simd_len,
                &mut simd_fn,
            );
        }

        if simd_len < inner {
            let x = 1 + simd_len;
            let (oa, ob) = scalar_fn(
                [a_cur[x], a_cur[x - 1], a_cur[x + 1], a_up[x], a_dn[x]],
                [b_cur[x], b_cur[x - 1], b_cur[x + 1], b_up[x], b_dn[x]],
            );
            da[x] = oa;
            db[x] = ob;
        }

        let (oal, obl) = scalar_fn(
            [
                a_cur[last],
                a_cur[last - 1],
                edge_right(a_cur, width, halo.x),
                a_up[last],
                a_dn[last],
            ],
            [
                b_cur[last],
                b_cur[last - 1],
                edge_right(b_cur, width, halo.x),
                b_up[last],
                b_dn[last],
            ],
        );
        da[last] = oal;
        db[last] = obl;
    }
}

/// Scalar reference twin of [`for_each_zip2_stencil5_rows`].
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn for_each_zip2_stencil5_rows_scalar<F1>(
    a: &[f64],
    b: &[f64],
    out_a: &mut [f64],
    out_b: &mut [f64],
    width: usize,
    height: usize,
    halo: Halo,
    mut scalar_fn: F1,
) where
    F1: FnMut([f64; 5], [f64; 5]) -> (f64, f64),
{
    let Some(n) = checked_grid_len(width, height) else {
        return;
    };
    if a.len() < n || b.len() < n || out_a.len() < n || out_b.len() < n {
        return;
    }

    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let row = y * width;
        let row_up = y_up * width;
        let row_dn = y_dn * width;
        let a_cur = &a[row..row + width];
        let a_up = &a[row_up..row_up + width];
        let a_dn = &a[row_dn..row_dn + width];
        let b_cur = &b[row..row + width];
        let b_up = &b[row_up..row_up + width];
        let b_dn = &b[row_dn..row_dn + width];
        let da = &mut out_a[row..row + width];
        let db = &mut out_b[row..row + width];

        for x in 0..width {
            let al = if x > 0 {
                a_cur[x - 1]
            } else {
                edge_left(a_cur, width, halo.x)
            };
            let ar = if x + 1 < width {
                a_cur[x + 1]
            } else {
                edge_right(a_cur, width, halo.x)
            };
            let bl = if x > 0 {
                b_cur[x - 1]
            } else {
                edge_left(b_cur, width, halo.x)
            };
            let br = if x + 1 < width {
                b_cur[x + 1]
            } else {
                edge_right(b_cur, width, halo.x)
            };
            let (oa, ob) = scalar_fn(
                [a_cur[x], al, ar, a_up[x], a_dn[x]],
                [b_cur[x], bl, br, b_up[x], b_dn[x]],
            );
            da[x] = oa;
            db[x] = ob;
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::stencil::EdgeMode;

    /// Verifies `for_each_zip2_stencil5_rows` matches its scalar twin bit-for-bit
    /// across degenerate (`width=1`), odd, even, and mixed-halo coupled grids.
    #[test]
    fn zip2_stencil5_matches_scalar_bit_for_bit() {
        let halos = [
            Halo::CLAMP,
            Halo::PERIODIC,
            Halo::new(EdgeMode::Clamp, EdgeMode::Periodic),
        ];
        for halo in halos {
            for (w, h) in [(0, 2), (1, 3), (2, 2), (3, 4), (7, 5), (8, 4)] {
                let n = w * h;
                let a: alloc::vec::Vec<f64> = (0..n).map(|i| (i as f64) * 0.09 + 0.1).collect();
                let b: alloc::vec::Vec<f64> = (0..n).map(|i| (i as f64) * -0.07 + 1.2).collect();
                let mut oa_s = vec![0.0; n];
                let mut ob_s = vec![0.0; n];
                let mut oa_r = vec![0.0; n];
                let mut ob_r = vec![0.0; n];

                for_each_zip2_stencil5_rows(
                    &a,
                    &b,
                    &mut oa_s,
                    &mut ob_s,
                    w,
                    h,
                    halo,
                    |[ac, al, ar, au, ad], [bc, bl, br, bu, bd]| {
                        let la = (al - ac) + (ar - ac) + (au - ac) + (ad - ac);
                        let lb = (bl - bc) + (br - bc) + (bu - bc) + (bd - bc);
                        (
                            ac + F64x2::splat(0.1) * la - ac * bc * bc,
                            bc + F64x2::splat(0.05) * lb + ac * bc * bc,
                        )
                    },
                    |[ac, al, ar, au, ad], [bc, bl, br, bu, bd]| {
                        let la = (al - ac) + (ar - ac) + (au - ac) + (ad - ac);
                        let lb = (bl - bc) + (br - bc) + (bu - bc) + (bd - bc);
                        (ac + 0.1 * la - ac * bc * bc, bc + 0.05 * lb + ac * bc * bc)
                    },
                );
                for_each_zip2_stencil5_rows_scalar(
                    &a,
                    &b,
                    &mut oa_r,
                    &mut ob_r,
                    w,
                    h,
                    halo,
                    |[ac, al, ar, au, ad], [bc, bl, br, bu, bd]| {
                        let la = (al - ac) + (ar - ac) + (au - ac) + (ad - ac);
                        let lb = (bl - bc) + (br - bc) + (bu - bc) + (bd - bc);
                        (ac + 0.1 * la - ac * bc * bc, bc + 0.05 * lb + ac * bc * bc)
                    },
                );
                for (x, y) in oa_s.iter().zip(&oa_r).chain(ob_s.iter().zip(&ob_r)) {
                    assert_eq!(x.to_bits(), y.to_bits());
                }
            }
        }
    }
}
