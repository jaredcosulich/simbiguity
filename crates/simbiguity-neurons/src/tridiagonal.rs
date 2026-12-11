//! Passive cable length constant and `O(N)` tridiagonal Thomas solver.

use crate::error::{check_positive, NeuronError};
use alloc::vec;
use simbiguity_math::float;

/// Computes the steady-state passive cable length constant `lambda` in mm:
///
/// ```text
///   lambda = sqrt((d * R_m) / (4 * R_i))
/// ```
///
/// with `diameter_um` in µm, specific membrane resistance `r_m_ohm_cm2` in
/// Ω·cm², and axial resistivity `r_i_ohm_cm` in Ω·cm.
///
/// For example, `d = 1 µm`, `R_m = 20 000 Ω·cm²`, `R_i = 100 Ω·cm` gives
/// `lambda = 0.7071 mm`.
pub fn length_constant_mm(
    diameter_um: f64,
    r_m_ohm_cm2: f64,
    r_i_ohm_cm: f64,
) -> Result<f64, NeuronError> {
    check_positive("diameter_um", diameter_um)?;
    check_positive("r_m_ohm_cm2", r_m_ohm_cm2)?;
    check_positive("r_i_ohm_cm", r_i_ohm_cm)?;
    let d_cm = diameter_um * 1e-4;
    let lambda_cm = float::sqrt((d_cm * r_m_ohm_cm2) / (4.0 * r_i_ohm_cm));
    Ok(lambda_cm * 10.0)
}

/// Solves a tridiagonal linear system `A x = rhs` in `O(n)` via the Thomas
/// algorithm, writing the solution into `out`.
///
/// `lower[0]` and `upper[n - 1]` are unused. Returns [`NeuronError::SingularSystem`]
/// if vector lengths do not match or a pivot vanishes.
pub fn solve_tridiagonal(
    lower: &[f64],
    diag: &[f64],
    upper: &[f64],
    rhs: &[f64],
    out: &mut [f64],
) -> Result<(), NeuronError> {
    let n = diag.len();
    if n == 0 || lower.len() != n || upper.len() != n || rhs.len() != n || out.len() != n {
        return Err(NeuronError::SingularSystem);
    }
    let mut c_prime = vec![0.0; n];
    let mut d_prime = vec![0.0; n];
    solve_tridiagonal_with_scratch(lower, diag, upper, rhs, out, &mut c_prime, &mut d_prime)
}

/// Allocation-free Thomas solve using caller-owned scratch slices.
pub(crate) fn solve_tridiagonal_with_scratch(
    lower: &[f64],
    diag: &[f64],
    upper: &[f64],
    rhs: &[f64],
    out: &mut [f64],
    c_prime: &mut [f64],
    d_prime: &mut [f64],
) -> Result<(), NeuronError> {
    let n = diag.len();
    if n == 0
        || lower.len() != n
        || upper.len() != n
        || rhs.len() != n
        || out.len() != n
        || c_prime.len() != n
        || d_prime.len() != n
    {
        return Err(NeuronError::SingularSystem);
    }
    let b0 = diag[0];
    if !b0.is_finite() || float::abs(b0) < 1e-30 {
        return Err(NeuronError::SingularSystem);
    }
    c_prime[0] = upper[0] / b0;
    d_prime[0] = rhs[0] / b0;

    for i in 1..n {
        let denom = diag[i] - lower[i] * c_prime[i - 1];
        if !denom.is_finite() || float::abs(denom) < 1e-30 {
            return Err(NeuronError::SingularSystem);
        }
        c_prime[i] = if i + 1 < n { upper[i] / denom } else { 0.0 };
        d_prime[i] = (rhs[i] - lower[i] * d_prime[i - 1]) / denom;
    }

    out[n - 1] = d_prime[n - 1];
    for i in (0..n - 1).rev() {
        out[i] = d_prime[i] - c_prime[i] * out[i + 1];
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tridiagonal solver accurately solves a 3x3 diagonally dominant system and rejects singular pivots.
    #[test]
    fn solve_tridiagonal_exact_and_singular_rejection() {
        let lower = [0.0, -1.0, -1.0];
        let diag = [4.0, 4.0, 4.0];
        let upper = [-1.0, -1.0, 0.0];
        let rhs = [3.0, 2.0, 3.0];
        let mut out = [0.0; 3];
        solve_tridiagonal(&lower, &diag, &upper, &rhs, &mut out).expect("nonsingular");
        for v in out {
            assert!(float::abs(v - 1.0) < 1e-12, "expected 1.0, got {v}");
        }

        let err = solve_tridiagonal(&[0.0], &[0.0], &[0.0], &[1.0], &mut [0.0]);
        assert!(matches!(err, Err(NeuronError::SingularSystem)));
    }
}
