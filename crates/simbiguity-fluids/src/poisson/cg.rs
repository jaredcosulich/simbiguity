//! Re-exports the shared conjugate gradient solver from [`simbiguity_math::cg`].

#[cfg(test)]
pub(crate) use simbiguity_math::cg::dot;
pub use simbiguity_math::cg::{
    conjugate_gradient, conjugate_gradient_scalar, conjugate_gradient_with_scratch, CgScratch,
    SolveStats,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that the re-exported conjugate gradient solver and scratch-reusing
    /// entry point solve a symmetric positive-definite tridiagonal system to
    /// machine precision with identical results.
    #[test]
    fn reexported_cg_solves_spd_system_with_and_without_scratch() {
        let apply = |x: &[f64], out: &mut [f64]| {
            out[0] = 2.0 * x[0] - x[1];
            out[1] = -x[0] + 2.0 * x[1] - x[2];
            out[2] = -x[1] + 2.0 * x[2];
        };
        let precond = |r: &[f64], z: &mut [f64]| {
            for (zi, &ri) in z.iter_mut().zip(r.iter()) {
                *zi = 0.5 * ri;
            }
        };
        let rhs = [1.0, 0.0, 1.0];
        let mut x1 = [0.0; 3];
        let s1 = conjugate_gradient(apply, precond, &rhs, &mut x1, 1e-12, 20);
        assert!(s1.converged);

        let mut x2 = [0.0; 3];
        let mut scratch = CgScratch::new(3);
        let s2 =
            conjugate_gradient_with_scratch(apply, precond, &rhs, &mut x2, 1e-12, 20, &mut scratch);
        assert!(s2.converged);
        assert_eq!(x1, x2);
        assert!((dot(&x1, &[1.0, 1.0, 1.0]) - 3.0).abs() < 1e-11);
    }
}
