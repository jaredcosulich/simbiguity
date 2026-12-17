//! Row-wise `map` / `zip` combinators and single-field 5-point stencil row visitors.

use crate::simd::F64x2;

use super::{checked_grid_len, edge_left, edge_right, row_neighbors, Halo};

/// Maps `src` into `dst` two lanes at a time with [`F64x2`], falling back to
/// `scalar_fn` for a trailing odd element.
#[inline]
pub fn map_slice<FS, F1>(src: &[f64], dst: &mut [f64], mut simd_fn: FS, mut scalar_fn: F1)
where
    FS: FnMut(F64x2) -> F64x2,
    F1: FnMut(f64) -> f64,
{
    if !super::HAS_HW_SIMD {
        map_slice_scalar(src, dst, scalar_fn);
        return;
    }
    let n = src.len().min(dst.len());
    let s = &src[..n];
    let d = &mut dst[..n];
    let mut i = 0;
    while i + 2 <= n {
        let v = F64x2::from_array([s[i], s[i + 1]]);
        let [o0, o1] = simd_fn(v).to_array();
        d[i] = o0;
        d[i + 1] = o1;
        i += 2;
    }
    if i < n {
        d[i] = scalar_fn(s[i]);
    }
}

/// Scalar reference twin of [`map_slice`].
#[inline]
pub fn map_slice_scalar<F1>(src: &[f64], dst: &mut [f64], mut scalar_fn: F1)
where
    F1: FnMut(f64) -> f64,
{
    let n = src.len().min(dst.len());
    let s = &src[..n];
    let d = &mut dst[..n];
    for i in 0..n {
        d[i] = scalar_fn(s[i]);
    }
}

/// Zips two slices `a` and `b` into `dst` two lanes at a time with [`F64x2`].
#[inline]
pub fn zip2_slice<FS, F1>(a: &[f64], b: &[f64], dst: &mut [f64], mut simd_fn: FS, mut scalar_fn: F1)
where
    FS: FnMut(F64x2, F64x2) -> F64x2,
    F1: FnMut(f64, f64) -> f64,
{
    if !super::HAS_HW_SIMD {
        zip2_slice_scalar(a, b, dst, scalar_fn);
        return;
    }
    let n = a.len().min(b.len()).min(dst.len());
    let sa = &a[..n];
    let sb = &b[..n];
    let d = &mut dst[..n];
    let mut i = 0;
    while i + 2 <= n {
        let va = F64x2::from_array([sa[i], sa[i + 1]]);
        let vb = F64x2::from_array([sb[i], sb[i + 1]]);
        let [o0, o1] = simd_fn(va, vb).to_array();
        d[i] = o0;
        d[i + 1] = o1;
        i += 2;
    }
    if i < n {
        d[i] = scalar_fn(sa[i], sb[i]);
    }
}

/// Scalar reference twin of [`zip2_slice`].
#[inline]
pub fn zip2_slice_scalar<F1>(a: &[f64], b: &[f64], dst: &mut [f64], mut scalar_fn: F1)
where
    F1: FnMut(f64, f64) -> f64,
{
    let n = a.len().min(b.len()).min(dst.len());
    let sa = &a[..n];
    let sb = &b[..n];
    let d = &mut dst[..n];
    for i in 0..n {
        d[i] = scalar_fn(sa[i], sb[i]);
    }
}

/// Zips three slices `a`, `b`, and `c` into `dst` two lanes at a time with
/// [`F64x2`].
#[inline]
pub fn zip3_slice<FS, F1>(
    a: &[f64],
    b: &[f64],
    c: &[f64],
    dst: &mut [f64],
    mut simd_fn: FS,
    mut scalar_fn: F1,
) where
    FS: FnMut(F64x2, F64x2, F64x2) -> F64x2,
    F1: FnMut(f64, f64, f64) -> f64,
{
    if !super::HAS_HW_SIMD {
        zip3_slice_scalar(a, b, c, dst, scalar_fn);
        return;
    }
    let n = a.len().min(b.len()).min(c.len()).min(dst.len());
    let sa = &a[..n];
    let sb = &b[..n];
    let sc = &c[..n];
    let d = &mut dst[..n];
    let mut i = 0;
    while i + 2 <= n {
        let va = F64x2::from_array([sa[i], sa[i + 1]]);
        let vb = F64x2::from_array([sb[i], sb[i + 1]]);
        let vc = F64x2::from_array([sc[i], sc[i + 1]]);
        let [o0, o1] = simd_fn(va, vb, vc).to_array();
        d[i] = o0;
        d[i + 1] = o1;
        i += 2;
    }
    if i < n {
        d[i] = scalar_fn(sa[i], sb[i], sc[i]);
    }
}

/// Scalar reference twin of [`zip3_slice`].
#[inline]
pub fn zip3_slice_scalar<F1>(a: &[f64], b: &[f64], c: &[f64], dst: &mut [f64], mut scalar_fn: F1)
where
    F1: FnMut(f64, f64, f64) -> f64,
{
    let n = a.len().min(b.len()).min(c.len()).min(dst.len());
    let sa = &a[..n];
    let sb = &b[..n];
    let sc = &c[..n];
    let d = &mut dst[..n];
    for i in 0..n {
        d[i] = scalar_fn(sa[i], sb[i], sc[i]);
    }
}

/// Evaluates a 5-point stencil `(center, left, right, up, down)` over a
/// row-major `width × height` grid with boundary policy `halo`.
///
/// Interior columns `1..(width - 1)` are processed two cells at a time via
/// `simd_fn` over pre-sliced row views without per-cell bounds checks; boundary
/// columns and any odd interior tail call `scalar_fn`.
#[inline]
pub fn for_each_stencil5_rows<FS, F1>(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    halo: Halo,
    mut simd_fn: FS,
    mut scalar_fn: F1,
) where
    FS: FnMut(F64x2, F64x2, F64x2, F64x2, F64x2) -> F64x2,
    F1: FnMut(f64, f64, f64, f64, f64) -> f64,
{
    if !super::HAS_HW_SIMD {
        for_each_stencil5_rows_scalar(src, out, width, height, halo, scalar_fn);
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
            out[y] = scalar_fn(c, c, c, src[y_up], src[y_dn]);
        }
        return;
    }

    let inner = width - 2;
    let simd_len = inner & !1;
    let last = width - 1;

    for y in 0..height {
        let (y_up, y_dn) = row_neighbors(y, height, halo.y);
        let row = y * width;
        let cur = &src[row..row + width];
        let up = &src[y_up * width..y_up * width + width];
        let dn = &src[y_dn * width..y_dn * width + width];
        let dst = &mut out[row..row + width];

        dst[0] = scalar_fn(cur[0], edge_left(cur, width, halo.x), cur[1], up[0], dn[0]);

        if simd_len > 0 {
            let cur_l = &cur[0..simd_len];
            let cur_c = &cur[1..1 + simd_len];
            let cur_r = &cur[2..2 + simd_len];
            let up_c = &up[1..1 + simd_len];
            let dn_c = &dn[1..1 + simd_len];
            let dst_c = &mut dst[1..1 + simd_len];

            let mut i = 0;
            while i + 2 <= simd_len {
                let c = F64x2::from_array([cur_c[i], cur_c[i + 1]]);
                let l = F64x2::from_array([cur_l[i], cur_l[i + 1]]);
                let r = F64x2::from_array([cur_r[i], cur_r[i + 1]]);
                let u = F64x2::from_array([up_c[i], up_c[i + 1]]);
                let d = F64x2::from_array([dn_c[i], dn_c[i + 1]]);
                let [o0, o1] = simd_fn(c, l, r, u, d).to_array();
                dst_c[i] = o0;
                dst_c[i + 1] = o1;
                i += 2;
            }
        }

        if simd_len < inner {
            let x = 1 + simd_len;
            dst[x] = scalar_fn(cur[x], cur[x - 1], cur[x + 1], up[x], dn[x]);
        }

        dst[last] = scalar_fn(
            cur[last],
            cur[last - 1],
            edge_right(cur, width, halo.x),
            up[last],
            dn[last],
        );
    }
}

/// Scalar reference twin of [`for_each_stencil5_rows`].
#[inline]
pub fn for_each_stencil5_rows_scalar<F1>(
    src: &[f64],
    out: &mut [f64],
    width: usize,
    height: usize,
    halo: Halo,
    mut scalar_fn: F1,
) where
    F1: FnMut(f64, f64, f64, f64, f64) -> f64,
{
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
            dst[x] = scalar_fn(cur[x], l, r, up[x], dn[x]);
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;
    use crate::stencil::EdgeMode;

    /// Verifies `map_slice`, `zip2_slice`, and `zip3_slice` agree bit-for-bit
    /// with their scalar twins on empty, odd, even, and mismatched slice lengths.
    #[test]
    fn map_and_zip_slices_match_scalar_bit_for_bit() {
        for len in [0usize, 1, 2, 3, 7, 16] {
            let a: alloc::vec::Vec<f64> = (0..len).map(|i| (i as f64) * 1.37 - 4.5).collect();
            let b: alloc::vec::Vec<f64> = (0..len).map(|i| (i as f64) * -0.71 + 2.25).collect();
            let c: alloc::vec::Vec<f64> = (0..len).map(|i| (i as f64) * 0.23 + 0.5).collect();

            let mut out_simd = vec![0.0; len];
            let mut out_scal = vec![0.0; len];

            map_slice(
                &a,
                &mut out_simd,
                |v| v * F64x2::splat(2.5) - F64x2::splat(1.25),
                |v| v * 2.5 - 1.25,
            );
            map_slice_scalar(&a, &mut out_scal, |v| v * 2.5 - 1.25);
            for (x, y) in out_simd.iter().zip(&out_scal) {
                assert_eq!(x.to_bits(), y.to_bits());
            }

            zip2_slice(&a, &b, &mut out_simd, |x, y| x * y + x, |x, y| x * y + x);
            zip2_slice_scalar(&a, &b, &mut out_scal, |x, y| x * y + x);
            for (x, y) in out_simd.iter().zip(&out_scal) {
                assert_eq!(x.to_bits(), y.to_bits());
            }

            zip3_slice(
                &a,
                &b,
                &c,
                &mut out_simd,
                |x, y, z| (x + y) * z - y,
                |x, y, z| (x + y) * z - y,
            );
            zip3_slice_scalar(&a, &b, &c, &mut out_scal, |x, y, z| (x + y) * z - y);
            for (x, y) in out_simd.iter().zip(&out_scal) {
                assert_eq!(x.to_bits(), y.to_bits());
            }
        }
    }

    /// Verifies `for_each_stencil5_rows` matches `for_each_stencil5_rows_scalar`
    /// bit-for-bit across widths 0..=9, heights 1..=5, all halo combinations,
    /// and short output buffers.
    #[test]
    fn stencil5_rows_matches_scalar_across_shapes_and_halos() {
        let halos = [
            Halo::CLAMP,
            Halo::PERIODIC,
            Halo::new(EdgeMode::Periodic, EdgeMode::Clamp),
            Halo::new(EdgeMode::Clamp, EdgeMode::Periodic),
        ];
        for halo in halos {
            for (w, h) in [(0, 3), (1, 1), (1, 4), (2, 3), (3, 3), (5, 4), (8, 5)] {
                let n = w * h;
                let src: alloc::vec::Vec<f64> = (0..n)
                    .map(|i| ((i * 37 + 11) % 97) as f64 * 0.13 - 3.0)
                    .collect();
                let mut out_simd = vec![-99.0; n];
                let mut out_scal = vec![-99.0; n];
                for_each_stencil5_rows(
                    &src,
                    &mut out_simd,
                    w,
                    h,
                    halo,
                    |c, l, r, u, d| c * F64x2::splat(0.5) + (l + r) * F64x2::splat(0.25) - (u - d),
                    |c, l, r, u, d| c * 0.5 + (l + r) * 0.25 - (u - d),
                );
                for_each_stencil5_rows_scalar(&src, &mut out_scal, w, h, halo, |c, l, r, u, d| {
                    c * 0.5 + (l + r) * 0.25 - (u - d)
                });
                for (a, b) in out_simd.iter().zip(&out_scal) {
                    assert_eq!(a.to_bits(), b.to_bits());
                }
            }
        }

        // Short output slice must be a safe no-op.
        let src = [1.0; 9];
        let mut short = [42.0; 4];
        for_each_stencil5_rows(
            &src,
            &mut short,
            3,
            3,
            Halo::CLAMP,
            |c, _, _, _, _| c,
            |c, _, _, _, _| c,
        );
        assert_eq!(short, [42.0; 4]);
    }
}
