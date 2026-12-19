//! Sparse LU factorisation and allocation-free reusable scratch buffers.

use alloc::vec;
use alloc::vec::Vec;

use crate::linsolve::SolveError;

use super::{CscMatrix, SparseMatrix, SymbolicLu};

/// Reusable scratch storage for allocation-free [`SparseLu`] factorisation and solves.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SparseLuScratch {
    pub(super) csc: CscMatrix,
    pub(super) triplets: Vec<(usize, usize, f64)>,
    pub(super) x: Vec<f64>,
    pub(super) nonzeros: Vec<usize>,
    pub(super) z: Vec<f64>,
    pub(super) b_copy: Vec<f64>,
    pub(super) y: Vec<f64>,
}

impl SparseLuScratch {
    /// Pre-allocates scratch buffers sized for an `n × n` linear system.
    pub fn new(n: usize) -> Self {
        Self {
            csc: CscMatrix {
                n,
                col_ptr: vec![0; n + 1],
                row_idx: Vec::new(),
                values: Vec::new(),
            },
            triplets: Vec::new(),
            x: vec![0.0; n],
            nonzeros: Vec::with_capacity(n),
            z: vec![0.0; n],
            b_copy: vec![0.0; n],
            y: vec![0.0; n],
        }
    }
}

/// Sparse LU factorisation with partial row pivoting (`P A Q = L U`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SparseLu {
    /// Matrix dimension `n`.
    pub n: usize,
    /// Column pointers of unit lower-triangular factor `L`.
    pub l_col_ptr: Vec<usize>,
    /// Row indices of off-diagonal entries of `L`.
    pub l_row_idx: Vec<usize>,
    /// Numerical values of off-diagonal entries of `L`.
    pub l_values: Vec<f64>,
    /// Column pointers of upper-triangular factor `U`.
    pub u_col_ptr: Vec<usize>,
    /// Row indices of entries of `U`.
    pub u_row_idx: Vec<usize>,
    /// Numerical values of entries of `U`.
    pub u_values: Vec<f64>,
    /// Row pivot order `p[k]`.
    pub p: Vec<usize>,
    /// Column permutation `q[k]`.
    pub q: Vec<usize>,
    /// Inverse row pivot map `pinv[row]`.
    pub pinv: Vec<usize>,
    /// Inverse column permutation `qinv[col]`.
    pub qinv: Vec<usize>,
}

impl SparseLu {
    /// Creates an unfactored [`SparseLu`] with buffers pre-sized for `n × n`.
    pub fn empty(n: usize) -> Self {
        Self::with_capacity(n, 0)
    }

    /// Creates an unfactored [`SparseLu`] for `n × n`, pre-reserving
    /// `factor_nnz` entries in each of the `L` and `U` factor vectors so
    /// warmed-up [`Self::factor_into`] calls never reallocate when pivot fill-in
    /// varies across steps.
    pub fn with_capacity(n: usize, factor_nnz: usize) -> Self {
        Self {
            n,
            l_col_ptr: vec![0; n + 1],
            l_row_idx: Vec::with_capacity(factor_nnz),
            l_values: Vec::with_capacity(factor_nnz),
            u_col_ptr: vec![0; n + 1],
            u_row_idx: Vec::with_capacity(factor_nnz),
            u_values: Vec::with_capacity(factor_nnz),
            p: vec![usize::MAX; n],
            q: Vec::with_capacity(n),
            pinv: vec![usize::MAX; n],
            qinv: Vec::with_capacity(n),
        }
    }

    /// Computes a new LU factorisation of `a` under column ordering `sym`.
    pub fn factor(sym: &SymbolicLu, a: &SparseMatrix) -> Result<SparseLu, SolveError> {
        let mut lu = Self::empty(a.cols);
        let mut scratch = SparseLuScratch::new(a.cols);
        lu.factor_into(sym, a, &mut scratch)?;
        Ok(lu)
    }

    /// Computes the LU factorisation of `a` into `self`, reusing `self` and
    /// `scratch` buffers so warmed-up calls allocate no heap memory.
    pub fn factor_into(
        &mut self,
        sym: &SymbolicLu,
        a: &SparseMatrix,
        scratch: &mut SparseLuScratch,
    ) -> Result<(), SolveError> {
        let n = a.cols;
        a.to_csc_into(&mut scratch.csc, &mut scratch.triplets);
        let csc = &scratch.csc;

        self.n = n;
        self.l_col_ptr.resize(n + 1, 0);
        self.l_col_ptr.fill(0);
        self.l_row_idx.clear();
        self.l_values.clear();
        self.u_col_ptr.resize(n + 1, 0);
        self.u_col_ptr.fill(0);
        self.u_row_idx.clear();
        self.u_values.clear();
        self.p.resize(n, usize::MAX);
        self.p.fill(usize::MAX);
        self.pinv.resize(n, usize::MAX);
        self.pinv.fill(usize::MAX);
        self.q.clear();
        self.q.extend_from_slice(&sym.p);
        self.qinv.clear();
        self.qinv.extend_from_slice(&sym.pinv);

        scratch.x.resize(n, 0.0);
        scratch.x.fill(0.0);

        let mut max_abs_a = 0.0;
        for &v in &csc.values {
            if v.abs() > max_abs_a {
                max_abs_a = v.abs();
            }
        }
        let tolerance = max_abs_a * n as f64 * f64::EPSILON;

        for k in 0..n {
            let col_orig = self.q[k];
            for p_idx in csc.col_ptr[col_orig]..csc.col_ptr[col_orig + 1] {
                let r = csc.row_idx[p_idx];
                scratch.x[r] = csc.values[p_idx];
            }

            for j in 0..k {
                let pivot_row = self.p[j];
                if scratch.x[pivot_row] != 0.0 {
                    let y_j = scratch.x[pivot_row];
                    for idx in self.l_col_ptr[j]..self.l_col_ptr[j + 1] {
                        let r = self.l_row_idx[idx];
                        scratch.x[r] -= y_j * self.l_values[idx];
                    }
                }
            }

            let mut pivot = usize::MAX;
            let mut max_val = 0.0;
            scratch.nonzeros.clear();
            for r in 0..n {
                if scratch.x[r] != 0.0 {
                    scratch.nonzeros.push(r);
                    if self.pinv[r] == usize::MAX && scratch.x[r].abs() > max_val {
                        max_val = scratch.x[r].abs();
                        pivot = r;
                    }
                }
            }
            if max_val <= tolerance || max_abs_a == 0.0 {
                scratch.x.fill(0.0);
                return Err(SolveError::Singular { pivot_row: k });
            }

            self.p[k] = pivot;
            self.pinv[pivot] = k;
            let pivot_val = scratch.x[pivot];
            self.u_col_ptr[k] = self.u_row_idx.len();
            self.l_col_ptr[k] = self.l_row_idx.len();

            for &r in &scratch.nonzeros {
                let v = scratch.x[r];
                scratch.x[r] = 0.0;
                if v != 0.0 {
                    if self.pinv[r] <= k {
                        self.u_row_idx.push(r);
                        self.u_values.push(v);
                    } else {
                        self.l_row_idx.push(r);
                        self.l_values.push(v / pivot_val);
                    }
                }
            }
            self.u_col_ptr[k + 1] = self.u_row_idx.len();
            self.l_col_ptr[k + 1] = self.l_row_idx.len();
        }

        Ok(())
    }

    /// Re-factors `a` numerically using the existing pivot order and sparsity
    /// structure, reusing `scratch` without allocating.
    pub fn refactor_with_scratch(
        &mut self,
        a: &SparseMatrix,
        scratch: &mut SparseLuScratch,
    ) -> Result<(), SolveError> {
        let n = self.n;
        a.to_csc_into(&mut scratch.csc, &mut scratch.triplets);
        let csc = &scratch.csc;
        scratch.x.resize(n, 0.0);
        scratch.x.fill(0.0);

        let mut max_abs_a = 0.0;
        for &v in &csc.values {
            if v.abs() > max_abs_a {
                max_abs_a = v.abs();
            }
        }
        let tolerance = max_abs_a * n as f64 * f64::EPSILON;

        self.l_values.clear();
        self.u_values.clear();

        for k in 0..n {
            let col_orig = self.q[k];
            for p_idx in csc.col_ptr[col_orig]..csc.col_ptr[col_orig + 1] {
                let r = csc.row_idx[p_idx];
                scratch.x[r] = csc.values[p_idx];
            }
            for j in 0..k {
                let pivot_row = self.p[j];
                if scratch.x[pivot_row] != 0.0 {
                    let y_j = scratch.x[pivot_row];
                    for idx in self.l_col_ptr[j]..self.l_col_ptr[j + 1] {
                        let r = self.l_row_idx[idx];
                        scratch.x[r] -= y_j * self.l_values[idx];
                    }
                }
            }

            let pivot = self.p[k];
            let pivot_val = scratch.x[pivot];
            if pivot_val.abs() <= tolerance || max_abs_a == 0.0 {
                scratch.x.fill(0.0);
                return Err(SolveError::Singular { pivot_row: k });
            }

            for idx in self.u_col_ptr[k]..self.u_col_ptr[k + 1] {
                let r = self.u_row_idx[idx];
                self.u_values.push(scratch.x[r]);
                scratch.x[r] = 0.0;
            }
            for idx in self.l_col_ptr[k]..self.l_col_ptr[k + 1] {
                let r = self.l_row_idx[idx];
                self.l_values.push(scratch.x[r] / pivot_val);
                scratch.x[r] = 0.0;
            }

            scratch.x.fill(0.0);
        }
        Ok(())
    }

    /// Re-factors `a` numerically using the existing pivot order and sparsity structure.
    pub fn refactor(&mut self, a: &SparseMatrix) -> Result<(), SolveError> {
        let mut scratch = SparseLuScratch::new(self.n);
        self.refactor_with_scratch(a, &mut scratch)
    }

    /// Solves `A x = b` into `out` using `scratch` without allocating heap memory.
    pub fn solve_into(
        &self,
        b: &[f64],
        out: &mut [f64],
        scratch: &mut SparseLuScratch,
    ) -> Result<(), SolveError> {
        if b.len() != self.n {
            return Err(SolveError::DimensionMismatch {
                expected: self.n,
                got: b.len(),
            });
        }
        if out.len() != self.n {
            return Err(SolveError::DimensionMismatch {
                expected: self.n,
                got: out.len(),
            });
        }

        scratch.z.resize(self.n, 0.0);
        scratch.z.fill(0.0);
        scratch.b_copy.clear();
        scratch.b_copy.extend_from_slice(b);

        for k in 0..self.n {
            let zk = scratch.b_copy[self.p[k]];
            scratch.z[k] = zk;
            for idx in self.l_col_ptr[k]..self.l_col_ptr[k + 1] {
                let r = self.l_row_idx[idx];
                scratch.b_copy[r] -= zk * self.l_values[idx];
            }
        }

        scratch.y.resize(self.n, 0.0);
        scratch.y.fill(0.0);
        for k in (0..self.n).rev() {
            let mut piv = 0.0;
            for idx in self.u_col_ptr[k]..self.u_col_ptr[k + 1] {
                let r = self.u_row_idx[idx];
                if r == self.p[k] {
                    piv = self.u_values[idx];
                    break;
                }
            }
            let y_val = scratch.z[k] / piv;
            scratch.y[k] = y_val;
            for idx in self.u_col_ptr[k]..self.u_col_ptr[k + 1] {
                let r = self.u_row_idx[idx];
                if r != self.p[k] {
                    let i = self.pinv[r];
                    scratch.z[i] -= y_val * self.u_values[idx];
                }
            }
        }

        for k in 0..self.n {
            out[self.q[k]] = scratch.y[k];
        }
        Ok(())
    }

    /// Solves `A x = b`, returning a newly allocated solution vector.
    pub fn solve(&self, b: &[f64]) -> Result<Vec<f64>, SolveError> {
        let mut out = vec![0.0; self.n];
        let mut scratch = SparseLuScratch::new(self.n);
        self.solve_into(b, &mut out, &mut scratch)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Verifies `SparseLu::factor_into` and `solve_into` produce bit-identical
    /// results to `SparseLu::factor` and `solve` across repeated re-factorisations
    /// on the same scratch buffers, including after clearing a `SparseMatrix`.
    #[test]
    fn factor_into_and_solve_into_match_allocating_path_bit_for_bit() {
        let mut a = SparseMatrix::new(3, 3);
        a.add(0, 0, 4.0);
        a.add(0, 1, -1.0);
        a.add(1, 0, -1.0);
        a.add(1, 1, 4.0);
        a.add(1, 2, -1.0);
        a.add(2, 1, -1.0);
        a.add(2, 2, 3.0);

        let sym = SymbolicLu::new(&a);
        let ref_lu = SparseLu::factor(&sym, &a).expect("factor reference");
        let b = [3.0, 2.0, 5.0];
        let ref_x = ref_lu.solve(&b).expect("solve reference");

        let mut lu = SparseLu::empty(3);
        let mut scratch = SparseLuScratch::new(3);
        lu.factor_into(&sym, &a, &mut scratch).expect("factor_into");
        let mut out = vec![0.0; 3];
        lu.solve_into(&b, &mut out, &mut scratch)
            .expect("solve_into");
        assert_eq!(lu, ref_lu);
        for (got, exp) in out.iter().zip(&ref_x) {
            assert_eq!(got.to_bits(), exp.to_bits());
        }

        // Reuse cleared matrix with updated values and refactor_with_scratch.
        a.clear();
        a.add(0, 0, 5.0);
        a.add(0, 1, -1.0);
        a.add(1, 0, -1.0);
        a.add(1, 1, 5.0);
        a.add(1, 2, -1.0);
        a.add(2, 1, -1.0);
        a.add(2, 2, 4.0);
        let ref_lu2 = SparseLu::factor(&sym, &a).expect("factor reference 2");
        let ref_x2 = ref_lu2.solve(&b).expect("solve reference 2");

        lu.refactor_with_scratch(&a, &mut scratch)
            .expect("refactor_with_scratch");
        lu.solve_into(&b, &mut out, &mut scratch)
            .expect("solve_into 2");
        for (got, exp) in out.iter().zip(&ref_x2) {
            assert_eq!(got.to_bits(), exp.to_bits());
        }
    }

    /// Verifies `factor_into`, `refactor_with_scratch`, and `solve_into` clean up
    /// scratch state on singular matrices and reject mismatched vector dimensions.
    #[test]
    fn factor_into_and_solve_into_handle_errors_and_leave_scratch_clean() {
        let mut good = SparseMatrix::new(2, 2);
        good.add(0, 0, 2.0);
        good.add(1, 1, 3.0);
        let sym = SymbolicLu::new(&good);

        let mut singular = SparseMatrix::new(2, 2);
        singular.add(0, 0, 1.0);
        singular.add(1, 0, 2.0);

        let mut lu = SparseLu::with_capacity(2, 4);
        assert!(lu.l_values.capacity() >= 4 && lu.u_values.capacity() >= 4);
        let mut scratch = SparseLuScratch::new(2);
        assert!(matches!(
            lu.factor_into(&sym, &singular, &mut scratch),
            Err(SolveError::Singular { .. })
        ));
        // Scratch must remain clean so a subsequent valid factor succeeds accurately.
        lu.factor_into(&sym, &good, &mut scratch)
            .expect("valid factor after singular failure");
        let mut out = [0.0; 2];
        lu.solve_into(&[4.0, 9.0], &mut out, &mut scratch)
            .expect("solve after recovery");
        assert!((out[0] - 2.0).abs() < 1e-12);
        assert!((out[1] - 3.0).abs() < 1e-12);

        // Dimension mismatch checks on both rhs and output slice.
        assert!(matches!(
            lu.solve_into(&[1.0], &mut out, &mut scratch),
            Err(SolveError::DimensionMismatch {
                expected: 2,
                got: 1
            })
        ));
        let mut bad_out = [0.0; 3];
        assert!(matches!(
            lu.solve_into(&[1.0, 2.0], &mut bad_out, &mut scratch),
            Err(SolveError::DimensionMismatch {
                expected: 2,
                got: 3
            })
        ));

        // Singular refactor_with_scratch leaves scratch zeroed.
        assert!(matches!(
            lu.refactor_with_scratch(&singular, &mut scratch),
            Err(SolveError::Singular { .. })
        ));
        assert!(scratch.x.iter().all(|&v| v == 0.0));
    }
}
