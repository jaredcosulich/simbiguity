//! The conjugate gradient method: the iterative solver behind both the
//! pressure solve and implicit diffusion. It needs only "multiply by the
//! matrix", never the matrix itself, which is why it suits a grid.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, F64x2};

/// How a solve went: shown to learners and checked by tests.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SolveStats {
    /// Iterations used.
    pub iterations: u32,
    /// The largest remaining residual (for the pressure solve, the largest
    /// leftover divergence in any cell, in 1/s).
    pub residual: f64,
    /// Whether the residual reached the tolerance.
    pub converged: bool,
}

/// Reusable scratch vectors for conjugate gradient iterations.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CgScratch {
    /// Residual vector.
    pub r: Vec<f64>,
    /// Preconditioned vector.
    pub z: Vec<f64>,
    /// Search direction.
    pub s: Vec<f64>,
    /// Matrix product.
    pub q: Vec<f64>,
}

impl CgScratch {
    /// Allocates scratch buffers for a system of size `n`.
    pub fn new(n: usize) -> Self {
        Self {
            r: vec![0.0; n],
            z: vec![0.0; n],
            s: vec![0.0; n],
            q: vec![0.0; n],
        }
    }

    /// Ensures scratch buffers have at least length `n`.
    pub fn ensure(&mut self, n: usize) {
        if self.r.len() < n {
            self.r.resize(n, 0.0);
            self.z.resize(n, 0.0);
            self.s.resize(n, 0.0);
            self.q.resize(n, 0.0);
        }
    }
}

/// Solves `A x = b` using conjugate gradient with preallocated scratch buffers.
#[allow(clippy::needless_range_loop)]
pub fn conjugate_gradient_with_scratch(
    apply: impl Fn(&[f64], &mut [f64]),
    precondition: impl Fn(&[f64], &mut [f64]),
    b: &[f64],
    x: &mut [f64],
    tolerance: f64,
    max_iterations: u32,
    scratch: &mut CgScratch,
) -> SolveStats {
    let n = b.len();
    scratch.ensure(n);
    let r = &mut scratch.r[..n];
    apply(x, r);
    sub_in_place(r, b);
    let mut residual = max_abs(r);
    if residual <= tolerance {
        return SolveStats {
            iterations: 0,
            residual,
            converged: true,
        };
    }
    let z = &mut scratch.z[..n];
    precondition(r, z);
    scratch.s[..n].copy_from_slice(z);
    let s = &mut scratch.s[..n];
    let mut sigma = dot(z, r);
    let q = &mut scratch.q[..n];
    for it in 1..=max_iterations {
        apply(s, q);
        let sq = dot(s, q);
        if sq.is_nan() || sq <= 0.0 {
            // The direction carries no energy: nothing more to gain.
            return SolveStats {
                iterations: it,
                residual,
                converged: residual <= tolerance,
            };
        }
        let alpha = sigma / sq;
        residual = axpy_pair_and_max_abs(x, s, r, q, alpha);
        if residual <= tolerance {
            return SolveStats {
                iterations: it,
                residual,
                converged: true,
            };
        }
        precondition(r, z);
        let sigma_new = dot(z, r);
        let beta = sigma_new / sigma;
        sigma = sigma_new;
        update_direction(s, z, beta);
    }
    SolveStats {
        iterations: max_iterations,
        residual,
        converged: false,
    }
}

/// Solves `A x = b` for a symmetric positive (semi-)definite `A` given only
/// as a product `apply(x, out)` (out = A·x), with preconditioner
/// `precondition(r, out)` (out ≈ A⁻¹·r). `x` holds the starting guess and
/// receives the answer. Stops when every component of the residual
/// `b − A·x` is within `tolerance`, or after `max_iterations`.
///
/// This is the textbook preconditioned conjugate gradient (Shewchuk, *An
/// Introduction to the Conjugate Gradient Method Without the Agonizing
/// Pain*, 1994, §B3). Each iteration walks along a search direction that is
/// "conjugate" (A-orthogonal) to all previous ones, so in exact arithmetic
/// it never undoes earlier progress.
pub fn conjugate_gradient(
    apply: impl Fn(&[f64], &mut [f64]),
    precondition: impl Fn(&[f64], &mut [f64]),
    b: &[f64],
    x: &mut [f64],
    tolerance: f64,
    max_iterations: u32,
) -> SolveStats {
    let mut scratch = CgScratch::new(b.len());
    conjugate_gradient_with_scratch(
        apply,
        precondition,
        b,
        x,
        tolerance,
        max_iterations,
        &mut scratch,
    )
}

/// Scalar reference twin of [`conjugate_gradient`], used by bit-identity tests
/// and SIMD-vs-scalar benchmarks.
pub(crate) fn conjugate_gradient_scalar(
    apply: impl Fn(&[f64], &mut [f64]),
    precondition: impl Fn(&[f64], &mut [f64]),
    b: &[f64],
    x: &mut [f64],
    tolerance: f64,
    max_iterations: u32,
) -> SolveStats {
    let n = b.len();
    let mut r = vec![0.0; n];
    apply(x, &mut r);
    for (ri, bi) in r.iter_mut().zip(b) {
        *ri = bi - *ri;
    }
    let mut residual = max_abs_scalar(&r);
    if residual <= tolerance {
        return SolveStats {
            iterations: 0,
            residual,
            converged: true,
        };
    }
    let mut z = vec![0.0; n];
    precondition(&r, &mut z);
    let mut s = z.clone();
    let mut sigma = dot_scalar(&z, &r);
    let mut q = vec![0.0; n];
    for it in 1..=max_iterations {
        apply(&s, &mut q);
        let sq = dot_scalar(&s, &q);
        if sq.is_nan() || sq <= 0.0 {
            return SolveStats {
                iterations: it,
                residual,
                converged: residual <= tolerance,
            };
        }
        let alpha = sigma / sq;
        for i in 0..n {
            x[i] += alpha * s[i];
            r[i] -= alpha * q[i];
        }
        residual = max_abs_scalar(&r);
        if residual <= tolerance {
            return SolveStats {
                iterations: it,
                residual,
                converged: true,
            };
        }
        precondition(&r, &mut z);
        let sigma_new = dot_scalar(&z, &r);
        let beta = sigma_new / sigma;
        sigma = sigma_new;
        for i in 0..n {
            s[i] = z[i] + beta * s[i];
        }
    }
    SolveStats {
        iterations: max_iterations,
        residual,
        converged: false,
    }
}

/// `r[i] = b[i] - r[i]`, two lanes at a time.
#[inline]
fn sub_in_place(r: &mut [f64], b: &[f64]) {
    let n = r.len().min(b.len());
    let mut rc = r[..n].chunks_exact_mut(2);
    let mut bc = b[..n].chunks_exact(2);
    for (r_pair, b_pair) in (&mut rc).zip(&mut bc) {
        let out =
            F64x2::from_array([b_pair[0], b_pair[1]]) - F64x2::from_array([r_pair[0], r_pair[1]]);
        let [o0, o1] = out.to_array();
        r_pair[0] = o0;
        r_pair[1] = o1;
    }
    for (ri, &bi) in rc.into_remainder().iter_mut().zip(bc.remainder()) {
        *ri = bi - *ri;
    }
}

/// `x += alpha * s`, `r -= alpha * q`, returning `max_abs(r)` in one pass.
#[inline]
fn axpy_pair_and_max_abs(x: &mut [f64], s: &[f64], r: &mut [f64], q: &[f64], alpha: f64) -> f64 {
    let n = x.len().min(s.len()).min(r.len()).min(q.len());
    let av = F64x2::splat(alpha);
    let mut max_v = F64x2::splat(0.0);
    let mut xc = x[..n].chunks_exact_mut(2);
    let mut sc = s[..n].chunks_exact(2);
    let mut rc = r[..n].chunks_exact_mut(2);
    let mut qc = q[..n].chunks_exact(2);
    for (((xp, sp), rp), qp) in (&mut xc).zip(&mut sc).zip(&mut rc).zip(&mut qc) {
        let xv = F64x2::from_array([xp[0], xp[1]]) + av * F64x2::from_array([sp[0], sp[1]]);
        let [x0, x1] = xv.to_array();
        xp[0] = x0;
        xp[1] = x1;
        let rv = F64x2::from_array([rp[0], rp[1]]) - av * F64x2::from_array([qp[0], qp[1]]);
        let [r0, r1] = rv.to_array();
        rp[0] = r0;
        rp[1] = r1;
        let ar = rv.abs();
        max_v = F64x2::select(ar.gt(max_v), ar, max_v);
    }
    let [m0, m1] = max_v.to_array();
    let mut residual = m0.max(m1);
    for (((xi, &si), ri), &qi) in xc
        .into_remainder()
        .iter_mut()
        .zip(sc.remainder())
        .zip(rc.into_remainder())
        .zip(qc.remainder())
    {
        *xi += alpha * si;
        *ri -= alpha * qi;
        residual = residual.max(float::abs(*ri));
    }
    residual
}

/// `s[i] = z[i] + beta * s[i]`, two lanes at a time.
#[inline]
fn update_direction(s: &mut [f64], z: &[f64], beta: f64) {
    let n = s.len().min(z.len());
    let bv = F64x2::splat(beta);
    let mut sc = s[..n].chunks_exact_mut(2);
    let mut zc = z[..n].chunks_exact(2);
    for (sp, zp) in (&mut sc).zip(&mut zc) {
        let sv = F64x2::from_array([zp[0], zp[1]]) + bv * F64x2::from_array([sp[0], sp[1]]);
        let [s0, s1] = sv.to_array();
        sp[0] = s0;
        sp[1] = s1;
    }
    for (si, &zi) in sc.into_remainder().iter_mut().zip(zc.remainder()) {
        *si = zi + beta * *si;
    }
}

/// The dot product `a·b`, products vectorised with `F64x2` and summed in exact
/// left-to-right order so it is bit-identical to [`dot_scalar`].
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    let n = a.len().min(b.len());
    // Rust's `Sum for f64` starts at `-0.0` (the IEEE-754 additive identity).
    let mut sum = -0.0;
    let mut ac = a[..n].chunks_exact(4);
    let mut bc = b[..n].chunks_exact(4);
    for (ap, bp) in (&mut ac).zip(&mut bc) {
        let p01 = F64x2::from_array([ap[0], ap[1]]) * F64x2::from_array([bp[0], bp[1]]);
        let p23 = F64x2::from_array([ap[2], ap[3]]) * F64x2::from_array([bp[2], bp[3]]);
        let [p0, p1] = p01.to_array();
        let [p2, p3] = p23.to_array();
        sum = (((sum + p0) + p1) + p2) + p3;
    }
    for (&x, &y) in ac.remainder().iter().zip(bc.remainder()) {
        sum += x * y;
    }
    sum
}

/// Scalar twin of [`dot`].
pub(crate) fn dot_scalar(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The largest absolute entry, vectorised with `F64x2` and bit-identical to
/// [`max_abs_scalar`].
pub(crate) fn max_abs(a: &[f64]) -> f64 {
    let n = a.len();
    let mut max_v = F64x2::splat(0.0);
    let mut i = 0;
    while i + 2 <= n {
        let av = F64x2::load(&a[i..]).abs();
        max_v = F64x2::select(av.gt(max_v), av, max_v);
        i += 2;
    }
    let [m0, m1] = max_v.to_array();
    let mut m = m0.max(m1);
    while i < n {
        m = m.max(float::abs(a[i]));
        i += 1;
    }
    m
}

/// Scalar twin of [`max_abs`].
pub(crate) fn max_abs_scalar(a: &[f64]) -> f64 {
    a.iter().fold(0.0, |m, v| m.max(float::abs(*v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The textbook 3 × 3 system with tridiagonal (−1, 2, −1) matrix and
    /// right-hand side (1, 0, 1): every x = 1 satisfies it (2 − 1 = 1,
    /// −1 + 2 − 1 = 0). Conjugate gradient on n unknowns finishes in at
    /// most n steps, here within 3.
    #[test]
    fn conjugate_gradient_solves_a_small_system_in_n_steps() {
        let apply = |x: &[f64], out: &mut [f64]| {
            out[0] = 2.0 * x[0] - x[1];
            out[1] = -x[0] + 2.0 * x[1] - x[2];
            out[2] = -x[1] + 2.0 * x[2];
        };
        let identity = |r: &[f64], out: &mut [f64]| out.copy_from_slice(r);
        let mut x = [0.0; 3];
        let stats = conjugate_gradient(apply, identity, &[1.0, 0.0, 1.0], &mut x, 1e-12, 50);
        assert!(stats.converged);
        assert!(stats.iterations <= 3);
        for v in x {
            assert!((v - 1.0).abs() < 1e-12);
        }
    }

    /// Starting from the exact answer, there is nothing to do: zero
    /// iterations, which is why warm-starting from last step's pressure pays.
    #[test]
    fn conjugate_gradient_stops_at_once_on_the_answer() {
        let apply = |x: &[f64], out: &mut [f64]| out.copy_from_slice(x);
        let identity = |r: &[f64], out: &mut [f64]| out.copy_from_slice(r);
        let mut x = [4.0, 5.0];
        let stats = conjugate_gradient(apply, identity, &[4.0, 5.0], &mut x, 1e-12, 50);
        assert_eq!(stats.iterations, 0);
        assert!(stats.converged);
    }

    /// Given too few iterations, the solver says it did not converge
    /// rather than pretending.
    #[test]
    fn conjugate_gradient_reports_running_out_of_iterations() {
        let apply = |x: &[f64], out: &mut [f64]| {
            for i in 0..x.len() {
                let l = if i > 0 { x[i - 1] } else { 0.0 };
                let r = if i + 1 < x.len() { x[i + 1] } else { 0.0 };
                out[i] = 2.0 * x[i] - l - r;
            }
        };
        let identity = |r: &[f64], out: &mut [f64]| out.copy_from_slice(r);
        let mut x = [0.0; 10];
        let stats = conjugate_gradient(apply, identity, &[1.0; 10], &mut x, 1e-14, 2);
        assert!(!stats.converged);
        assert_eq!(stats.iterations, 2);
    }

    /// The dot product of (1, 2, 3) and (4, 5, 6) is 4 + 10 + 18 = 32, and
    /// the largest absolute entry of (1, −7, 3) is 7: the two measures the
    /// solver uses to decide each step and when to stop.
    #[test]
    fn dot_and_max_abs_on_small_vectors() {
        assert_eq!(dot(&[1.0, 2.0, 3.0], &[4.0, 5.0, 6.0]), 32.0);
        assert_eq!(max_abs(&[1.0, -7.0, 3.0]), 7.0);
        assert_eq!(max_abs(&[]), 0.0);
    }

    /// Vectorised CG helpers (`dot`, `max_abs`, `sub_in_place`,
    /// `axpy_pair_and_max_abs`, `update_direction`) and `conjugate_gradient`
    /// must match their scalar twins bit for bit across even, odd and small
    /// vector lengths.
    #[test]
    fn simd_cg_and_vector_helpers_match_scalar_bit_for_bit() {
        for n in [0usize, 1, 2, 3, 5, 17] {
            let a: alloc::vec::Vec<f64> = (0..n).map(|i| ((i as f64) * 0.71).sin()).collect();
            let b: alloc::vec::Vec<f64> = (0..n).map(|i| ((i as f64) * 0.43).cos()).collect();
            assert_eq!(dot(&a, &b).to_bits(), dot_scalar(&a, &b).to_bits());
            assert_eq!(max_abs(&a).to_bits(), max_abs_scalar(&a).to_bits());
        }
        let apply = |x: &[f64], out: &mut [f64]| {
            for i in 0..x.len() {
                let l = if i > 0 { x[i - 1] } else { 0.0 };
                let r = if i + 1 < x.len() { x[i + 1] } else { 0.0 };
                out[i] = 3.0 * x[i] - l - r;
            }
        };
        let identity = |r: &[f64], out: &mut [f64]| out.copy_from_slice(r);
        let rhs: alloc::vec::Vec<f64> = (0..13).map(|i| ((i as f64) * 0.37).sin()).collect();
        let mut x_simd = vec![0.0; 13];
        let mut x_scal = vec![0.0; 13];
        let mut x_scratch = vec![0.0; 13];
        let mut scratch = CgScratch::new(13);
        let s_simd = conjugate_gradient(apply, identity, &rhs, &mut x_simd, 1e-12, 50);
        let s_scal = conjugate_gradient_scalar(apply, identity, &rhs, &mut x_scal, 1e-12, 50);
        let s_scratch = conjugate_gradient_with_scratch(
            apply,
            identity,
            &rhs,
            &mut x_scratch,
            1e-12,
            50,
            &mut scratch,
        );
        assert_eq!(s_simd.iterations, s_scal.iterations);
        assert_eq!(s_simd.converged, s_scal.converged);
        assert_eq!(s_simd.residual.to_bits(), s_scal.residual.to_bits());
        assert_eq!(s_scratch.iterations, s_simd.iterations);
        assert_eq!(s_scratch.residual.to_bits(), s_simd.residual.to_bits());
        for ((a, b), c) in x_simd.iter().zip(&x_scal).zip(&x_scratch) {
            assert_eq!(a.to_bits(), b.to_bits());
            assert_eq!(a.to_bits(), c.to_bits());
        }
    }
}
