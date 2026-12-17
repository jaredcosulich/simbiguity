//! Exact `O(n)` 1D tridiagonal and periodic cyclic-tridiagonal (Sherman–Morrison)
//! linear solvers for alternating-direction implicit (ADI) diffusion sweeps.
//!
//! Both factorisations are strictly diagonally dominant M-matrices for every
//! non-negative diffusion weight, so Thomas elimination requires no pivoting
//! and produces bit-identical results across native and WASM targets.

use alloc::vec;
use alloc::vec::Vec;

/// Pre-factored strictly diagonally dominant tridiagonal matrix `T` of size `n`
/// for zero-flux (Neumann) axial rows on cylinders and tapering tails.
///
/// Row `i` represents `sub[i] * x[i-1] + diag[i] * x[i] + sup[i] * x[i+1] = rhs[i]`,
/// with `sub[0] = 0` and `sup[n - 1] = 0`.
#[derive(Debug, Clone)]
pub(crate) struct TridiagFactor {
    sub: Vec<f64>,
    c_prime: Vec<f64>,
    inv_denom: Vec<f64>,
}

impl TridiagFactor {
    /// Factors the tridiagonal system `(sub, diag, sup)` in `O(n)`.
    pub(crate) fn new(sub: Vec<f64>, diag: &[f64], sup: &[f64]) -> Self {
        let n = diag.len();
        let mut c_prime = vec![0.0; n];
        let mut inv_denom = vec![0.0; n];
        let mut prev_c = 0.0;
        for i in 0..n {
            let a = if i == 0 { 0.0 } else { sub[i] };
            let c = if i + 1 == n { 0.0 } else { sup[i] };
            let denom = diag[i] - a * prev_c;
            let inv_d = 1.0 / denom;
            inv_denom[i] = inv_d;
            prev_c = c * inv_d;
            c_prime[i] = prev_c;
        }
        Self {
            sub,
            c_prime,
            inv_denom,
        }
    }

    /// Solves `T x = rhs` in place (`rhs` is overwritten with `x`) in `O(n)`.
    #[inline]
    pub(crate) fn solve_in_place(&self, rhs: &mut [f64]) {
        let n = self.inv_denom.len();
        if n == 0 {
            return;
        }
        rhs[0] *= self.inv_denom[0];
        for i in 1..n {
            rhs[i] = (rhs[i] - self.sub[i] * rhs[i - 1]) * self.inv_denom[i];
        }
        for i in (0..(n - 1)).rev() {
            rhs[i] -= self.c_prime[i] * rhs[i + 1];
        }
    }
}

/// Pre-factored symmetric periodic tridiagonal operator `I - alpha * L_1d` of
/// size `n >= 2` with uniform off-diagonal coupling `-alpha` (`alpha >= 0`).
///
/// For `n == 2` uses the exact 2×2 closed form; for `n >= 3` applies the
/// Sherman–Morrison rank-1 update `A = T + u vᵀ` with `u = [1, 0, …, 1]ᵀ`,
/// `v = [-alpha, 0, …, -alpha]ᵀ`, keeping `T` strictly diagonally dominant with
/// `1 + vᵀ T⁻¹ u > 0` for all `alpha >= 0`.
#[derive(Debug, Clone)]
pub(crate) struct CyclicTridiagFactor {
    n: usize,
    alpha: f64,
    c_prime: Vec<f64>,
    inv_denom: Vec<f64>,
    z: Vec<f64>,
    inv_sm_denom: f64,
}

impl CyclicTridiagFactor {
    /// Factors `I - alpha * L_1d` for a periodic axis of `n >= 2` cells.
    pub(crate) fn new(n: usize, alpha: f64) -> Self {
        if n <= 2 || alpha == 0.0 {
            return Self {
                n,
                alpha,
                c_prime: Vec::new(),
                inv_denom: Vec::new(),
                z: Vec::new(),
                inv_sm_denom: 0.0,
            };
        }
        let mut c_prime = vec![0.0; n];
        let mut inv_denom = vec![0.0; n];
        let mut prev_c = 0.0;
        for i in 0..n {
            let diag = if i == 0 || i + 1 == n {
                1.0 + 3.0 * alpha
            } else {
                1.0 + 2.0 * alpha
            };
            let a = if i == 0 { 0.0 } else { -alpha };
            let c = if i + 1 == n { 0.0 } else { -alpha };
            let inv_d = 1.0 / (diag - a * prev_c);
            inv_denom[i] = inv_d;
            prev_c = c * inv_d;
            c_prime[i] = prev_c;
        }
        let mut z = vec![0.0; n];
        z[0] = 1.0;
        z[n - 1] = 1.0;
        thomas_const_sub_in_place(&mut z, alpha, &inv_denom, &c_prime);
        let sm_denom = 1.0 - alpha * (z[0] + z[n - 1]);
        Self {
            n,
            alpha,
            c_prime,
            inv_denom,
            z,
            inv_sm_denom: 1.0 / sm_denom,
        }
    }

    /// Solves `(I - alpha * L_1d) x = rhs` in place for a single 1D slice.
    #[inline]
    pub(crate) fn solve_in_place(&self, rhs: &mut [f64]) {
        if self.alpha == 0.0 || self.n < 2 {
            return;
        }
        if self.n == 2 {
            let r0 = rhs[0];
            let r1 = rhs[1];
            let mean = 0.5 * (r0 + r1);
            let half_diff = 0.5 * (r0 - r1) / (1.0 + 4.0 * self.alpha);
            rhs[0] = mean + half_diff;
            rhs[1] = mean - half_diff;
            return;
        }
        thomas_const_sub_in_place(rhs, self.alpha, &self.inv_denom, &self.c_prime);
        let factor = (-self.alpha * (rhs[0] + rhs[self.n - 1])) * self.inv_sm_denom;
        for (ri, &zi) in rhs.iter_mut().zip(&self.z) {
            *ri -= factor * zi;
        }
    }

    /// Solves `(I - alpha * L_1d) x = rhs` simultaneously across all `width`
    /// columns of a row-major `width × n` grid using contiguous row-by-row
    /// passes (zero column striding, auto-vectorisable).
    pub(crate) fn solve_columns_row_major(
        &self,
        grid: &mut [f64],
        width: usize,
        col_factors: &mut [f64],
    ) {
        if self.alpha == 0.0 || self.n < 2 || width == 0 {
            return;
        }
        if self.n == 2 {
            let inv_damp = 1.0 / (1.0 + 4.0 * self.alpha);
            let (row0, row1) = grid.split_at_mut(width);
            for (a, b) in row0.iter_mut().zip(row1.iter_mut()) {
                let r0 = *a;
                let r1 = *b;
                let mean = 0.5 * (r0 + r1);
                let half_diff = 0.5 * (r0 - r1) * inv_damp;
                *a = mean + half_diff;
                *b = mean - half_diff;
            }
            return;
        }

        let alpha = self.alpha;
        let inv_d0 = self.inv_denom[0];
        for v in &mut grid[..width] {
            *v *= inv_d0;
        }
        for y in 1..self.n {
            let inv_d = self.inv_denom[y];
            let (head, tail) = grid.split_at_mut(y * width);
            let prev = &head[(y - 1) * width..y * width];
            let curr = &mut tail[..width];
            for (c, &p) in curr.iter_mut().zip(prev) {
                *c = (*c + alpha * p) * inv_d;
            }
        }
        for y in (0..(self.n - 1)).rev() {
            let cp = self.c_prime[y];
            let (head, tail) = grid.split_at_mut((y + 1) * width);
            let curr = &mut head[y * width..(y + 1) * width];
            let next = &tail[..width];
            for (c, &nx) in curr.iter_mut().zip(next) {
                *c -= cp * nx;
            }
        }

        let last_off = (self.n - 1) * width;
        let neg_alpha_inv = -alpha * self.inv_sm_denom;
        for x in 0..width {
            col_factors[x] = (grid[x] + grid[last_off + x]) * neg_alpha_inv;
        }
        for (y, &zy) in self.z.iter().enumerate() {
            let row = &mut grid[y * width..(y + 1) * width];
            for (c, &f) in row.iter_mut().zip(col_factors.iter()) {
                *c -= f * zy;
            }
        }
    }
}

/// Forward sweep and back substitution for a tridiagonal system with constant
/// subdiagonal `-alpha`.
#[inline]
fn thomas_const_sub_in_place(rhs: &mut [f64], alpha: f64, inv_denom: &[f64], c_prime: &[f64]) {
    let n = inv_denom.len();
    rhs[0] *= inv_denom[0];
    for i in 1..n {
        rhs[i] = (rhs[i] + alpha * rhs[i - 1]) * inv_denom[i];
    }
    for i in (0..(n - 1)).rev() {
        rhs[i] -= c_prime[i] * rhs[i + 1];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `TridiagFactor` solves both symmetric and asymmetric
    /// diagonally-dominant systems (matching tapered-cylinder axial fluxes)
    /// to machine precision, and leaves zero inputs bit-exact zero.
    #[test]
    fn tridiag_factor_solves_asymmetric_system_and_zero_rhs() {
        let sub = vec![0.0, -0.4, -0.7, -1.1, -0.3];
        let sup = vec![-0.6, -0.9, -0.5, -0.8, 0.0];
        let diag: Vec<f64> = (0..5).map(|i| 1.0 - sub[i] - sup[i]).collect();
        let factor = TridiagFactor::new(sub.clone(), &diag, &sup);

        let truth = [1.2, -0.5, 2.3, 0.7, -1.4];
        let mut rhs = vec![0.0; 5];
        for i in 0..5 {
            rhs[i] = diag[i] * truth[i];
            if i > 0 {
                rhs[i] += sub[i] * truth[i - 1];
            }
            if i + 1 < 5 {
                rhs[i] += sup[i] * truth[i + 1];
            }
        }
        factor.solve_in_place(&mut rhs);
        for (got, want) in rhs.iter().zip(&truth) {
            assert!((got - want).abs() < 1e-13, "got {got}, want {want}");
        }

        let mut zeros = vec![0.0; 5];
        factor.solve_in_place(&mut zeros);
        assert_eq!(zeros, vec![0.0; 5]);
    }

    /// Verifies `CyclicTridiagFactor` matches the exact periodic operator
    /// `I - alpha * L_1d` across n = 2, 3, 4, and 17 cells for small and stiff
    /// diffusion weights, including alpha = 0 and bit-exact zero RHS.
    #[test]
    fn cyclic_tridiag_solves_periodic_operator_for_all_sizes() {
        for n in [2usize, 3, 4, 17] {
            for alpha in [0.0, 0.25, 40.0] {
                let factor = CyclicTridiagFactor::new(n, alpha);
                let truth: Vec<f64> = (0..n)
                    .map(|i| ((i as f64) * 1.13 + 0.2).sin() + 0.5)
                    .collect();
                let mut rhs = vec![0.0; n];
                for i in 0..n {
                    let prev = if i == 0 { n - 1 } else { i - 1 };
                    let next = if i + 1 == n { 0 } else { i + 1 };
                    rhs[i] = truth[i] - alpha * (truth[prev] + truth[next] - 2.0 * truth[i]);
                }
                factor.solve_in_place(&mut rhs);
                for (got, want) in rhs.iter().zip(&truth) {
                    assert!(
                        (got - want).abs() < 1e-11,
                        "n={n}, alpha={alpha}: got {got}, want {want}"
                    );
                }
                let mut zeros = vec![0.0; n];
                factor.solve_in_place(&mut zeros);
                assert_eq!(zeros, vec![0.0; n]);
            }
        }
    }

    /// Verifies the row-major multi-column periodic sweep produces the exact
    /// same result as solving each column individually with `solve_in_place`.
    #[test]
    fn cyclic_tridiag_row_major_columns_match_single_column_solve() {
        for (width, height) in [(5usize, 2usize), (7, 3), (11, 9)] {
            let factor = CyclicTridiagFactor::new(height, 3.5);
            let mut grid: Vec<f64> = (0..(width * height))
                .map(|i| ((i as f64) * 0.61).cos())
                .collect();
            let orig = grid.clone();
            let mut scratch = vec![0.0; width];
            factor.solve_columns_row_major(&mut grid, width, &mut scratch);

            let mut col = vec![0.0; height];
            for x in 0..width {
                for y in 0..height {
                    col[y] = orig[y * width + x];
                }
                factor.solve_in_place(&mut col);
                for y in 0..height {
                    assert!(
                        (grid[y * width + x] - col[y]).abs() < 1e-13,
                        "w={width}, h={height}, ({x},{y})"
                    );
                }
            }
        }
    }
}
