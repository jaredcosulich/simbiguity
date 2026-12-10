//! Lead-field matrix, EEG reference choices, minimum-norm inverse solvers, and
//! Helmholtz non-uniqueness (explicit null-space silent sources).
//!
//! ## The forward operator (lead field)
//! For `m` sensors and `k` candidate dipole sites (each with 3 orthogonal dipole
//! components `p_x, p_y, p_z`, giving `n = 3k` source unknowns), the **lead
//! field** is the `m × n` matrix `L` mapping any source distribution `q ∈ ℝⁿ`
//! to sensor readings `v = L · q ∈ ℝᵐ`.
//!
//! ## Reference choice
//! An EEG voltage is always a potential *difference*. Applying a [`Reference`]
//! (`Single`, `LinkedEars`, or `Average`) transforms both the measurements and
//! every column of `L` consistently.
//!
//! ## The inverse problem and Helmholtz (1853)
//! Whenever `n > m` (always true in a real brain, where millions of neurons
//! project onto dozens of electrodes), `L` has a non-trivial null space: there
//! exist non-zero source distributions `q_silent` with `L · q_silent = 0`.
//! Adding any multiple of `q_silent` to a true source `q` produces **identical**
//! readings at every sensor — Helmholtz's 1853 theorem. Regularized inverse
//! solvers (minimum norm and depth-weighted minimum norm) pick one specific
//! solution from the infinite family of exact fits.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, lu_solve, DenseMatrix, Vec3};

use crate::dipole::CurrentDipole;
use crate::error::BioelectricError;
use crate::meg::sarvas_radial_field;
use crate::sphere::VolumeConductor;

/// Reference convention applied to EEG scalp potentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reference {
    /// Raw potentials relative to infinity (no subtraction; appropriate for
    /// MEG or unreferenced forward comparison).
    Infinity,
    /// Subtract the potential of one reference electrode (e.g., Cz).
    Single(usize),
    /// Subtract the average of two ear/mastoid reference electrodes (A1, A2).
    LinkedEars(usize, usize),
    /// Subtract the mean potential across all electrodes (common average
    /// reference).
    Average,
}

/// Applies `reference` to a slice of raw sensor `potentials` (in volts).
pub fn apply_reference(
    potentials: &[f64],
    reference: Reference,
) -> Result<Vec<f64>, BioelectricError> {
    let m = potentials.len();
    match reference {
        Reference::Infinity => Ok(potentials.to_vec()),
        Reference::Single(idx) => {
            if idx >= m {
                return Err(BioelectricError::InvalidReference {
                    index: idx,
                    sensor_count: m,
                });
            }
            let r = potentials[idx];
            Ok(potentials.iter().map(|&v| v - r).collect())
        }
        Reference::LinkedEars(a, b) => {
            if a >= m {
                return Err(BioelectricError::InvalidReference {
                    index: a,
                    sensor_count: m,
                });
            }
            if b >= m {
                return Err(BioelectricError::InvalidReference {
                    index: b,
                    sensor_count: m,
                });
            }
            let r = 0.5 * (potentials[a] + potentials[b]);
            Ok(potentials.iter().map(|&v| v - r).collect())
        }
        Reference::Average => {
            if m == 0 {
                return Ok(Vec::new());
            }
            let mean: f64 = potentials.iter().sum::<f64>() / m as f64;
            Ok(potentials.iter().map(|&v| v - mean).collect())
        }
    }
}

/// Linear lead-field operator `L` (`m` sensors × `3k` source components)
/// supporting forward evaluation, minimum-norm inversion, and explicit
/// null-space ("silent source") construction.
#[derive(Debug, Clone, PartialEq)]
pub struct LeadField {
    matrix: DenseMatrix,
    source_positions: Vec<Vec3>,
    reference: Reference,
}

impl LeadField {
    /// Builds an EEG lead-field matrix for `sensors` and `source_positions`
    /// under `conductor`, with `reference` baked into every column.
    pub fn build_eeg(
        conductor: &VolumeConductor,
        sensors: &[Vec3],
        source_positions: &[Vec3],
        reference: Reference,
    ) -> Result<Self, BioelectricError> {
        let m = sensors.len();
        let k = source_positions.len();
        let n = 3 * k;
        let mut matrix = DenseMatrix::zeros(m, n);
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];

        for (c, &pos) in source_positions.iter().enumerate() {
            for (axis_idx, &axis) in axes.iter().enumerate() {
                let dipole = CurrentDipole::new(pos, axis);
                let raw = conductor.potentials(&dipole, sensors)?;
                let referenced = apply_reference(&raw, reference)?;
                let col = 3 * c + axis_idx;
                for (row, &val) in referenced.iter().enumerate() {
                    matrix[(row, col)] = val;
                }
            }
        }

        Ok(Self {
            matrix,
            source_positions: source_positions.to_vec(),
            reference,
        })
    }

    /// Builds a radial-magnetometer MEG lead-field matrix using Sarvas (1987).
    pub fn build_meg_radial(
        conductor_radius: f64,
        sensors: &[Vec3],
        source_positions: &[Vec3],
    ) -> Result<Self, BioelectricError> {
        let m = sensors.len();
        let k = source_positions.len();
        let n = 3 * k;
        let mut matrix = DenseMatrix::zeros(m, n);
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];

        for (c, &pos) in source_positions.iter().enumerate() {
            for (axis_idx, &axis) in axes.iter().enumerate() {
                let dipole = CurrentDipole::new(pos, axis);
                let col = 3 * c + axis_idx;
                for (row, &sensor) in sensors.iter().enumerate() {
                    matrix[(row, col)] = sarvas_radial_field(&dipole, sensor, conductor_radius)?;
                }
            }
        }

        Ok(Self {
            matrix,
            source_positions: source_positions.to_vec(),
            reference: Reference::Infinity,
        })
    }

    /// Wraps an existing `m × 3k` matrix as a [`LeadField`].
    pub fn from_matrix(
        matrix: DenseMatrix,
        source_positions: Vec<Vec3>,
        reference: Reference,
    ) -> Result<Self, BioelectricError> {
        if matrix.cols() != 3 * source_positions.len() {
            return Err(BioelectricError::DimensionMismatch {
                expected: 3 * source_positions.len(),
                got: matrix.cols(),
            });
        }
        Ok(Self {
            matrix,
            source_positions,
            reference,
        })
    }

    /// Underlying `m × 3k` lead-field matrix.
    pub fn matrix(&self) -> &DenseMatrix {
        &self.matrix
    }

    /// Number of sensors `m`.
    pub fn sensor_count(&self) -> usize {
        self.matrix.rows()
    }

    /// Number of candidate dipole locations `k` (`cols = 3k`).
    pub fn source_count(&self) -> usize {
        self.source_positions.len()
    }

    /// Candidate dipole positions in metres.
    pub fn source_positions(&self) -> &[Vec3] {
        &self.source_positions
    }

    /// Reference convention baked into this lead field.
    pub fn reference(&self) -> Reference {
        self.reference
    }

    /// Evaluates the forward model `v = L · q` for a length-`3k` source vector.
    pub fn forward(&self, source_moments: &[f64]) -> Result<Vec<f64>, BioelectricError> {
        self.matrix
            .mul_vec(source_moments)
            .ok_or(BioelectricError::DimensionMismatch {
                expected: self.matrix.cols(),
                got: source_moments.len(),
            })
    }

    /// Standard Tikhonov minimum-norm estimate (MNE):
    /// `q̂ = Lᵀ (L Lᵀ + λ I)⁻¹ v`.
    ///
    /// `lambda` is a dimensionless fraction of the mean diagonal of `L Lᵀ`
    /// when scaled, or pass raw `lambda > 0` in the units of `L Lᵀ`. Here
    /// `lambda` is the direct ridge parameter added to the diagonal of `L Lᵀ`.
    pub fn minimum_norm(
        &self,
        readings: &[f64],
        lambda: f64,
    ) -> Result<Vec<f64>, BioelectricError> {
        self.weighted_minimum_norm(readings, lambda, 0.0)
    }

    /// Depth-weighted minimum-norm estimate (wMNE):
    /// `q̂ = W Lᵀ (L W Lᵀ + λ I)⁻¹ v`, where each source site `c` receives
    /// weight `w_c = ‖L_c‖_F^{-2·depth_exponent}` (compensating for the
    /// inverse-square bias toward superficial sources; `depth_exponent = 0`
    /// reduces to unweighted MNE, and `depth_exponent ∈ [0.5, 0.8]` is typical).
    pub fn weighted_minimum_norm(
        &self,
        readings: &[f64],
        lambda: f64,
        depth_exponent: f64,
    ) -> Result<Vec<f64>, BioelectricError> {
        let m = self.matrix.rows();
        let n = self.matrix.cols();
        if readings.len() != m {
            return Err(BioelectricError::DimensionMismatch {
                expected: m,
                got: readings.len(),
            });
        }
        if !lambda.is_finite() || lambda <= 0.0 {
            return Err(BioelectricError::InvalidParameter { value: lambda });
        }
        if !depth_exponent.is_finite() || depth_exponent < 0.0 {
            return Err(BioelectricError::InvalidParameter {
                value: depth_exponent,
            });
        }
        if m == 0 || n == 0 {
            return Ok(vec![0.0; n]);
        }

        // Compute per-column source prior weights W_jj.
        let weights = self.column_weights(depth_exponent);

        // Build m × m regularized Gram matrix G = L W Lᵀ + λ I.
        let mut gram = DenseMatrix::zeros(m, m);
        for i in 0..m {
            let row_i = self.matrix.row(i);
            for j in i..m {
                let row_j = self.matrix.row(j);
                let mut sum = 0.0;
                for col in 0..n {
                    sum += row_i[col] * weights[col] * row_j[col];
                }
                gram[(i, j)] = sum;
                gram[(j, i)] = sum;
            }
            gram[(i, i)] += lambda;
        }

        let y = lu_solve(&gram, readings).map_err(|_| BioelectricError::SingularSystem)?;

        // Back-project q̂ = W Lᵀ y.
        let mut q = vec![0.0; n];
        for (i, &yi) in y.iter().enumerate() {
            let row_i = self.matrix.row(i);
            for col in 0..n {
                q[col] += row_i[col] * yi;
            }
        }
        for col in 0..n {
            q[col] *= weights[col];
        }
        Ok(q)
    }

    /// Computes normalized source weights `W_jj` from per-dipole Frobenius norms.
    fn column_weights(&self, depth_exponent: f64) -> Vec<f64> {
        let m = self.matrix.rows();
        let n = self.matrix.cols();
        if depth_exponent == 0.0 {
            return vec![1.0; n];
        }
        let k = self.source_positions.len();
        let mut site_norms = vec![0.0; k];
        let mut max_norm = 0.0_f64;
        for c in 0..k {
            let mut sum_sq = 0.0;
            for r in 0..m {
                let row = self.matrix.row(r);
                for a in 0..3 {
                    let v = row[3 * c + a];
                    sum_sq += v * v;
                }
            }
            let norm = float::sqrt(sum_sq);
            site_norms[c] = norm;
            if norm > max_norm {
                max_norm = norm;
            }
        }
        let floor = (max_norm * 1e-6).max(1e-30);
        let mut weights = vec![1.0; n];
        for c in 0..k {
            let ratio = max_norm / site_norms[c].max(floor);
            // Weight in W = diag(w_j^2) where w_j = ratio^depth_exponent.
            let w = float::powf(ratio, 2.0 * depth_exponent);
            weights[3 * c] = w;
            weights[3 * c + 1] = w;
            weights[3 * c + 2] = w;
        }
        weights
    }

    /// Returns the position of the candidate dipole with the largest estimated
    /// moment magnitude `|(q_{3c}, q_{3c+1}, q_{3c+2})|`.
    pub fn peak_source_position(&self, source_moments: &[f64]) -> Result<Vec3, BioelectricError> {
        let n = self.matrix.cols();
        if source_moments.len() != n {
            return Err(BioelectricError::DimensionMismatch {
                expected: n,
                got: source_moments.len(),
            });
        }
        if self.source_positions.is_empty() {
            return Err(BioelectricError::DimensionMismatch {
                expected: 1,
                got: 0,
            });
        }
        let mut best_idx = 0usize;
        let mut best_sq = -1.0_f64;
        for (c, _) in self.source_positions.iter().enumerate() {
            let mx = source_moments[3 * c];
            let my = source_moments[3 * c + 1];
            let mz = source_moments[3 * c + 2];
            let sq = mx * mx + my * my + mz * mz;
            if sq > best_sq {
                best_sq = sq;
                best_idx = c;
            }
        }
        Ok(self.source_positions[best_idx])
    }

    /// Computes a deterministic, unit-norm **silent source** `q_null ∈ ℝⁿ`
    /// (`‖q_null‖₂ = 1`) in the null space of `L` (`L · q_null ≈ 0`).
    ///
    /// Uses two-pass Modified Gram–Schmidt orthonormalization of the rows of `L`
    /// so that `‖L · q_null‖` stays near floating-point machine precision
    /// (well below `10⁻⁹`), even when `L` is rank-deficient (e.g., under an
    /// average reference).
    ///
    /// If `seed` is `Some(v)`, projects `v` into `ker(L)`; otherwise picks the
    /// canonical basis vector with the largest component in `ker(L)`.
    pub fn null_space_source(&self, seed: Option<&[f64]>) -> Result<Vec<f64>, BioelectricError> {
        let m = self.matrix.rows();
        let n = self.matrix.cols();
        if n == 0 {
            return Err(BioelectricError::NoNullSpace);
        }
        if let Some(s) = seed {
            if s.len() != n {
                return Err(BioelectricError::DimensionMismatch {
                    expected: n,
                    got: s.len(),
                });
            }
        }

        let basis = orthonormal_row_basis(&self.matrix);
        if basis.len() >= n {
            return Err(BioelectricError::NoNullSpace);
        }

        // Project either the supplied seed or the best canonical basis vector.
        if let Some(s) = seed {
            let proj = project_orthogonal(s, &basis);
            let norm = vec_norm(&proj);
            if norm > 1e-12 {
                return Ok(proj.into_iter().map(|x| x / norm).collect());
            }
            return Err(BioelectricError::NoNullSpace);
        }

        let mut best_vec: Option<Vec<f64>> = None;
        let mut best_norm = 0.0_f64;
        // Try a deterministic spread of basis vectors so we pick one with strong
        // projection into ker(L) (avoiding numerical cancellation).
        let mut candidate = vec![0.0; n];
        for j in 0..n {
            // Check how much of e_j lies in row(L): sum_i u_i[j]^2.
            let row_energy: f64 = basis.iter().map(|u| u[j] * u[j]).sum();
            let null_energy = (1.0 - row_energy).max(0.0);
            if null_energy <= best_norm * best_norm {
                continue;
            }
            candidate[j] = 1.0;
            let proj = project_orthogonal(&candidate, &basis);
            candidate[j] = 0.0;
            let norm = vec_norm(&proj);
            if norm > best_norm {
                best_norm = norm;
                best_vec = Some(proj);
            }
        }

        let _ = m; // m used implicitly via matrix rows
        match best_vec {
            Some(v) if best_norm > 1e-12 => Ok(v.into_iter().map(|x| x / best_norm).collect()),
            _ => Err(BioelectricError::NoNullSpace),
        }
    }
}

/// Orthonormalizes the rows of `matrix` with two-pass Modified Gram–Schmidt.
fn orthonormal_row_basis(matrix: &DenseMatrix) -> Vec<Vec<f64>> {
    let m = matrix.rows();
    let n = matrix.cols();
    let mut max_row_norm = 0.0_f64;
    for r in 0..m {
        let nr = vec_norm(matrix.row(r));
        if nr > max_row_norm {
            max_row_norm = nr;
        }
    }
    let tol = max_row_norm * 1e-12;
    let mut basis: Vec<Vec<f64>> = Vec::with_capacity(m.min(n));

    for r in 0..m {
        let mut v = matrix.row(r).to_vec();
        // Two passes of Modified Gram-Schmidt for full orthogonality.
        for _ in 0..2 {
            for u in &basis {
                let d = dot(&v, u);
                for (vi, &ui) in v.iter_mut().zip(u.iter()) {
                    *vi -= d * ui;
                }
            }
        }
        let norm = vec_norm(&v);
        if norm > tol {
            for vi in &mut v {
                *vi /= norm;
            }
            basis.push(v);
            if basis.len() == n {
                break;
            }
        }
    }
    basis
}

/// Projects `v` orthogonal to an orthonormal `basis` (two-pass MGS).
fn project_orthogonal(v: &[f64], basis: &[Vec<f64>]) -> Vec<f64> {
    let mut w = v.to_vec();
    for _ in 0..2 {
        for u in basis {
            let d = dot(&w, u);
            for (wi, &ui) in w.iter_mut().zip(u.iter()) {
                *wi -= d * ui;
            }
        }
    }
    w
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b.iter()).map(|(x, y)| x * y).sum()
}

fn vec_norm(v: &[f64]) -> f64 {
    float::sqrt(dot(v, v))
}
