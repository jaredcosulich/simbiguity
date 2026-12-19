//! Reusable scratch storage for allocation-free [`super::Aquifer`] solves.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::sparse::{SparseLu, SparseLuScratch, SparseMatrix};

use super::SPARSE_LU_MAX_CELLS;

/// Reusable scratch buffers for steady-state and transient 2D Darcy aquifer
/// solves so warmed-up steps perform zero heap allocations.
#[derive(Debug, Clone)]
pub(super) struct AquiferScratch {
    pub(super) prev_head: Vec<f64>,
    pub(super) next_head: Vec<f64>,
    pub(super) well_rhs: Vec<f64>,
    pub(super) cx: Vec<f64>,
    pub(super) cy: Vec<f64>,
    pub(super) fixed: Vec<bool>,
    pub(super) rhs: Vec<f64>,
    pub(super) sparse_mat: SparseMatrix,
    pub(super) work_lu: SparseLu,
    pub(super) lu_scratch: SparseLuScratch,
}

impl AquiferScratch {
    pub(super) fn new(nx: usize, ny: usize) -> Self {
        let n = nx * ny;
        let cx_len = nx.saturating_sub(1) * ny;
        let cy_len = nx * ny.saturating_sub(1);
        let factor_cap = if n <= SPARSE_LU_MAX_CELLS || ny == 1 {
            (n.saturating_mul(n) / 2).min(n.saturating_mul(64))
        } else {
            0
        };
        Self {
            prev_head: vec![0.0; n],
            next_head: vec![0.0; n],
            well_rhs: vec![0.0; n],
            cx: vec![0.0; cx_len],
            cy: vec![0.0; cy_len],
            fixed: vec![false; n],
            rhs: vec![0.0; n],
            sparse_mat: SparseMatrix::new(n, n),
            work_lu: SparseLu::with_capacity(n, factor_cap),
            lu_scratch: SparseLuScratch::new(n),
        }
    }

    pub(super) fn resize(&mut self, nx: usize, ny: usize) {
        let n = nx * ny;
        let cx_len = nx.saturating_sub(1) * ny;
        let cy_len = nx * ny.saturating_sub(1);
        self.prev_head.resize(n, 0.0);
        self.next_head.resize(n, 0.0);
        self.well_rhs.resize(n, 0.0);
        self.cx.resize(cx_len, 0.0);
        self.cy.resize(cy_len, 0.0);
        self.fixed.resize(n, false);
        self.rhs.resize(n, 0.0);
        self.sparse_mat.reset(n, n);
        self.lu_scratch = SparseLuScratch::new(n);
    }
}
