#![allow(missing_docs)]
mod lu;

use alloc::vec;
use alloc::vec::Vec;

pub use lu::{SparseLu, SparseLuScratch};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CscMatrix {
    pub n: usize,
    pub col_ptr: Vec<usize>,
    pub row_idx: Vec<usize>,
    pub values: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SparseMatrix {
    pub rows: usize,
    pub cols: usize,
    pub triplets: Vec<(usize, usize, f64)>,
}

impl SparseMatrix {
    pub fn new(rows: usize, cols: usize) -> Self {
        Self {
            rows,
            cols,
            triplets: Vec::new(),
        }
    }

    pub fn add(&mut self, row: usize, col: usize, val: f64) {
        if val != 0.0 {
            self.triplets.push((row, col, val));
        }
    }

    /// Removes all stored triplets while retaining the underlying capacity for reuse.
    pub fn clear(&mut self) {
        self.triplets.clear();
    }

    /// Resizes dimensions and clears all stored triplets while retaining capacity.
    pub fn reset(&mut self, rows: usize, cols: usize) {
        self.rows = rows;
        self.cols = cols;
        self.triplets.clear();
    }

    /// Converts triplets into compressed sparse column format inside `csc`,
    /// reusing `csc` and `triplets_scratch` to avoid heap allocations.
    pub fn to_csc_into(
        &self,
        csc: &mut CscMatrix,
        triplets_scratch: &mut Vec<(usize, usize, f64)>,
    ) {
        let n = self.cols;
        triplets_scratch.clear();
        triplets_scratch.extend_from_slice(&self.triplets);
        triplets_scratch.sort_unstable_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
        csc.n = n;
        csc.col_ptr.resize(n + 1, 0);
        csc.col_ptr.fill(0);
        csc.row_idx.clear();
        csc.values.clear();
        let mut nnz = 0;
        let mut last_c = usize::MAX;
        let mut last_r = usize::MAX;

        for &(r, c, v) in triplets_scratch.iter() {
            if c != last_c {
                for ptr in csc
                    .col_ptr
                    .iter_mut()
                    .take(c + 1)
                    .skip(last_c.wrapping_add(1))
                {
                    *ptr = nnz;
                }
                last_c = c;
                last_r = r;
                csc.row_idx.push(r);
                csc.values.push(v);
                nnz += 1;
            } else if r != last_r {
                last_r = r;
                csc.row_idx.push(r);
                csc.values.push(v);
                nnz += 1;
            } else {
                let last_idx = nnz - 1;
                csc.values[last_idx] += v;
            }
        }
        for ptr in csc
            .col_ptr
            .iter_mut()
            .take(n + 1)
            .skip(last_c.wrapping_add(1))
        {
            *ptr = nnz;
        }
    }

    pub fn to_csc(&self) -> CscMatrix {
        let mut csc = CscMatrix::default();
        let mut triplets_scratch = Vec::new();
        self.to_csc_into(&mut csc, &mut triplets_scratch);
        csc
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SymbolicLu {
    pub n: usize,
    pub pinv: Vec<usize>,
    pub p: Vec<usize>,
}

impl SymbolicLu {
    pub fn new(a: &SparseMatrix) -> Self {
        let csc = a.to_csc();
        let n = a.cols;
        let mut deg = vec![0; n];
        let mut edges = vec![Vec::new(); n];

        for c in 0..n {
            for p in csc.col_ptr[c]..csc.col_ptr[c + 1] {
                let r = csc.row_idx[p];
                if r != c {
                    edges[r].push(c);
                    edges[c].push(r);
                }
            }
        }
        for i in 0..n {
            edges[i].sort_unstable();
            edges[i].dedup();
            deg[i] = edges[i].len();
        }

        let mut active = vec![true; n];
        let mut p = Vec::with_capacity(n);
        for _ in 0..n {
            let mut min_deg = usize::MAX;
            let mut best = 0;
            for i in 0..n {
                if active[i] && deg[i] < min_deg {
                    min_deg = deg[i];
                    best = i;
                }
            }
            p.push(best);
            active[best] = false;
            let neighbors: Vec<usize> =
                edges[best].iter().copied().filter(|&x| active[x]).collect();
            for &u in &neighbors {
                for &v in &neighbors {
                    if u != v && !edges[u].contains(&v) {
                        edges[u].push(v);
                    }
                }
            }
            for &u in &neighbors {
                deg[u] = edges[u].iter().filter(|&&x| active[x]).count();
            }
        }

        let mut pinv = vec![0; n];
        for (i, &v) in p.iter().enumerate() {
            pinv[v] = i;
        }
        Self { n, p, pinv }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `SparseMatrix::clear`, `reset`, and `to_csc_into` sum duplicate
    /// triplets identically to `to_csc` while retaining buffer capacity across calls.
    #[test]
    fn sparse_matrix_clear_reset_and_to_csc_into_reuse_buffers() {
        let mut m = SparseMatrix::new(3, 3);
        m.add(0, 0, 2.0);
        m.add(0, 0, 1.5);
        m.add(2, 1, -4.0);
        m.add(1, 2, 0.0); // zero ignored
        let expected = m.to_csc();
        let mut csc = CscMatrix::default();
        let mut scratch = Vec::new();
        m.to_csc_into(&mut csc, &mut scratch);
        assert_eq!(csc, expected);
        assert_eq!(csc.values, [3.5, -4.0]);

        let cap = m.triplets.capacity();
        m.clear();
        assert!(m.triplets.is_empty());
        assert_eq!(m.triplets.capacity(), cap);

        m.reset(2, 2);
        assert_eq!((m.rows, m.cols), (2, 2));
        m.add(0, 0, 1.0);
        m.add(1, 1, 2.0);
        m.to_csc_into(&mut csc, &mut scratch);
        assert_eq!(csc.n, 2);
        assert_eq!(csc.col_ptr, [0, 1, 2]);
        assert_eq!(csc.row_idx, [0, 1]);
        assert_eq!(csc.values, [1.0, 2.0]);
    }
}
