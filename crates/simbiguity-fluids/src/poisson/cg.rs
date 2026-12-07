//! The conjugate gradient method: the iterative solver behind both the
//! pressure solve and implicit diffusion. It needs only "multiply by the
//! matrix", never the matrix itself, which is why it suits a grid.

use alloc::vec;
use simbiguity_math::float;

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
    let n = b.len();
    let mut r = vec![0.0; n];
    apply(x, &mut r);
    for (ri, bi) in r.iter_mut().zip(b) {
        *ri = bi - *ri;
    }
    let mut residual = max_abs(&r);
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
    let mut sigma = dot(&z, &r);
    let mut q = vec![0.0; n];
    for it in 1..=max_iterations {
        apply(&s, &mut q);
        let sq = dot(&s, &q);
        if sq.is_nan() || sq <= 0.0 {
            // The direction carries no energy: nothing more to gain.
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
        residual = max_abs(&r);
        if residual <= tolerance {
            return SolveStats {
                iterations: it,
                residual,
                converged: true,
            };
        }
        precondition(&r, &mut z);
        let sigma_new = dot(&z, &r);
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

/// The dot product `a·b`, summed in a fixed order (so it is deterministic).
pub(crate) fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// The largest absolute entry.
pub(crate) fn max_abs(a: &[f64]) -> f64 {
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
}
