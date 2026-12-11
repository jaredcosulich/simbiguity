//! Clustering and quantisation: deterministic k-means++ and multi-level
//! residual vector quantisation (RVQ).

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::mat::DenseMatrix;

use crate::error::LearnError;

/// A fitted k-means clusterer initialised with deterministic k-means++.
#[derive(Debug, Clone, PartialEq)]
pub struct KMeans {
    centroids: DenseMatrix,
    iterations: usize,
}

impl KMeans {
    /// Fits `k` clusters to rows of `x` using deterministic k-means++ seeding
    /// followed by Lloyd's algorithm.
    pub fn fit(x: &DenseMatrix, k: usize, max_iters: usize, seed: u64) -> Result<Self, LearnError> {
        let n = x.rows();
        let d = x.cols();
        if n == 0 || d == 0 {
            return Err(LearnError::EmptyData {
                context: "k-means dataset",
            });
        }
        if k == 0 || k > n {
            return Err(LearnError::InvalidParameter {
                name: "k",
                detail: "must be in 1..=x.rows()",
            });
        }
        if max_iters == 0 {
            return Err(LearnError::InvalidParameter {
                name: "max_iters",
                detail: "must be >= 1",
            });
        }

        let mut rng = Rng::new(seed);
        let mut centroids = kmeans_plus_plus_init(x, k, &mut rng);
        let mut assignments = vec![usize::MAX; n];
        let mut iterations = 0;

        for iter in 0..max_iters {
            iterations = iter + 1;
            let mut changed = false;
            for (i, slot) in assignments.iter_mut().enumerate() {
                let c = nearest_centroid(x.row(i), &centroids);
                if *slot != c {
                    *slot = c;
                    changed = true;
                }
            }
            if !changed && iter > 0 {
                break;
            }

            let mut sums = DenseMatrix::zeros(k, d);
            let mut counts = vec![0usize; k];
            for (i, &c) in assignments.iter().enumerate() {
                counts[c] += 1;
                let row = x.row(i);
                for j in 0..d {
                    sums[(c, j)] += row[j];
                }
            }

            for c in 0..k {
                if counts[c] > 0 {
                    let inv = 1.0 / counts[c] as f64;
                    for j in 0..d {
                        centroids[(c, j)] = sums[(c, j)] * inv;
                    }
                } else {
                    // Empty cluster: deterministically move it to the point
                    // farthest from its currently assigned centroid.
                    let far = farthest_point_index(x, &centroids, &assignments);
                    let row = x.row(far);
                    for j in 0..d {
                        centroids[(c, j)] = row[j];
                    }
                }
            }
        }

        Ok(Self {
            centroids,
            iterations,
        })
    }

    /// Learned centroid matrix of shape `(k, dim)`.
    pub fn centroids(&self) -> &DenseMatrix {
        &self.centroids
    }

    /// Number of Lloyd iterations executed before convergence or `max_iters`.
    pub fn iterations(&self) -> usize {
        self.iterations
    }

    /// Assigns one feature vector to its nearest centroid index.
    pub fn assign_one(&self, x: &[f64]) -> Result<usize, LearnError> {
        if x.len() != self.centroids.cols() {
            return Err(LearnError::ShapeMismatch {
                expected: self.centroids.cols(),
                got: x.len(),
                context: "k-means feature vector",
            });
        }
        Ok(nearest_centroid(x, &self.centroids))
    }

    /// Assigns every row of `x` to its nearest centroid index.
    pub fn assign(&self, x: &DenseMatrix) -> Result<Vec<usize>, LearnError> {
        if x.cols() != self.centroids.cols() {
            return Err(LearnError::ShapeMismatch {
                expected: self.centroids.cols(),
                got: x.cols(),
                context: "k-means feature columns",
            });
        }
        let mut out = Vec::with_capacity(x.rows());
        for i in 0..x.rows() {
            out.push(nearest_centroid(x.row(i), &self.centroids));
        }
        Ok(out)
    }

    /// Replaces each row of `x` with its assigned centroid vector.
    pub fn reconstruct(&self, x: &DenseMatrix) -> Result<DenseMatrix, LearnError> {
        let ids = self.assign(x)?;
        let d = self.centroids.cols();
        let mut data = Vec::with_capacity(ids.len() * d);
        for c in ids {
            data.extend_from_slice(self.centroids.row(c));
        }
        DenseMatrix::from_row_major(x.rows(), d, data).ok_or(LearnError::EmptyData {
            context: "k-means reconstruction",
        })
    }

    /// Sum of squared Euclidean distances from each row of `x` to its nearest centroid.
    pub fn inertia(&self, x: &DenseMatrix) -> Result<f64, LearnError> {
        let ids = self.assign(x)?;
        let mut total = 0.0;
        for (i, &c) in ids.iter().enumerate() {
            total += squared_distance(x.row(i), self.centroids.row(c));
        }
        Ok(total)
    }
}

/// Computes clustering purity in `[0, 1]`: for each cluster, counts the most
/// frequent ground-truth label inside it, sums those counts, and divides by `n`.
pub fn cluster_purity(assignments: &[usize], labels: &[usize]) -> Result<f64, LearnError> {
    if assignments.is_empty() {
        return Err(LearnError::EmptyData {
            context: "cluster purity assignments",
        });
    }
    if assignments.len() != labels.len() {
        return Err(LearnError::ShapeMismatch {
            expected: assignments.len(),
            got: labels.len(),
            context: "cluster purity labels",
        });
    }
    let max_c = assignments.iter().copied().max().unwrap_or(0) + 1;
    let max_l = labels.iter().copied().max().unwrap_or(0) + 1;
    let mut table = vec![0usize; max_c * max_l];
    for i in 0..assignments.len() {
        table[assignments[i] * max_l + labels[i]] += 1;
    }
    let mut matched = 0usize;
    for c in 0..max_c {
        let row = &table[c * max_l..(c + 1) * max_l];
        let best = row.iter().copied().max().unwrap_or(0);
        matched += best;
    }
    Ok(matched as f64 / assignments.len() as f64)
}

/// Multi-level residual vector quantiser (RVQ), as used in SoundStream and
/// the Universal Brain Model's neural tokeniser.
///
/// Level 0 quantises the input vector with k-means; each subsequent level
/// quantises the residual left over by all previous levels.
#[derive(Debug, Clone, PartialEq)]
pub struct ResidualVectorQuantizer {
    codebooks: Vec<KMeans>,
    dim: usize,
}

impl ResidualVectorQuantizer {
    /// Fits `levels` sequential k-means codebooks of size `codebook_size`.
    pub fn fit(
        x: &DenseMatrix,
        levels: usize,
        codebook_size: usize,
        max_iters: usize,
        seed: u64,
    ) -> Result<Self, LearnError> {
        if levels == 0 {
            return Err(LearnError::InvalidParameter {
                name: "levels",
                detail: "RVQ requires at least 1 level",
            });
        }
        let n = x.rows();
        let d = x.cols();
        if n == 0 || d == 0 {
            return Err(LearnError::EmptyData {
                context: "RVQ dataset",
            });
        }
        let mut residual = x.clone();
        let mut codebooks = Vec::with_capacity(levels);

        for level in 0..levels {
            let level_seed =
                seed.wrapping_add((level as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let km = KMeans::fit(&residual, codebook_size, max_iters, level_seed)?;
            let approx = km.reconstruct(&residual)?;
            let mut next_data = Vec::with_capacity(n * d);
            for i in 0..n {
                let r_row = residual.row(i);
                let a_row = approx.row(i);
                for j in 0..d {
                    next_data.push(r_row[j] - a_row[j]);
                }
            }
            residual =
                DenseMatrix::from_row_major(n, d, next_data).ok_or(LearnError::EmptyData {
                    context: "RVQ residual",
                })?;
            codebooks.push(km);
        }

        Ok(Self { codebooks, dim: d })
    }

    /// Number of quantisation levels.
    pub fn levels(&self) -> usize {
        self.codebooks.len()
    }

    /// The learned k-means codebooks, one per level.
    pub fn codebooks(&self) -> &[KMeans] {
        &self.codebooks
    }

    /// Encodes each row of `x` into a vector of `levels` codebook indices.
    pub fn encode(&self, x: &DenseMatrix) -> Result<Vec<Vec<usize>>, LearnError> {
        if x.cols() != self.dim {
            return Err(LearnError::ShapeMismatch {
                expected: self.dim,
                got: x.cols(),
                context: "RVQ input dimension",
            });
        }
        let n = x.rows();
        let mut codes = vec![Vec::with_capacity(self.codebooks.len()); n];
        let mut residual = x.clone();

        for km in &self.codebooks {
            let ids = km.assign(&residual)?;
            let mut next_data = Vec::with_capacity(n * self.dim);
            for i in 0..n {
                let c = ids[i];
                codes[i].push(c);
                let r_row = residual.row(i);
                let c_row = km.centroids().row(c);
                for j in 0..self.dim {
                    next_data.push(r_row[j] - c_row[j]);
                }
            }
            residual = DenseMatrix::from_row_major(n, self.dim, next_data).ok_or(
                LearnError::EmptyData {
                    context: "RVQ encode residual",
                },
            )?;
        }
        Ok(codes)
    }

    /// Decodes codebook indices using the first `up_to_levels` levels (clamped
    /// to `1..=self.levels()`).
    pub fn decode(
        &self,
        codes: &[Vec<usize>],
        up_to_levels: usize,
    ) -> Result<DenseMatrix, LearnError> {
        if up_to_levels == 0 || up_to_levels > self.codebooks.len() {
            return Err(LearnError::InvalidParameter {
                name: "up_to_levels",
                detail: "must be in 1..=levels",
            });
        }
        let n = codes.len();
        if n == 0 {
            return Err(LearnError::EmptyData {
                context: "RVQ codes",
            });
        }
        let mut data = vec![0.0; n * self.dim];
        for (i, row_codes) in codes.iter().enumerate() {
            if row_codes.len() < up_to_levels {
                return Err(LearnError::ShapeMismatch {
                    expected: up_to_levels,
                    got: row_codes.len(),
                    context: "RVQ code length",
                });
            }
            for (level, &idx) in row_codes.iter().enumerate().take(up_to_levels) {
                let km = &self.codebooks[level];
                if idx >= km.centroids().rows() {
                    return Err(LearnError::InvalidParameter {
                        name: "code",
                        detail: "codebook index out of range",
                    });
                }
                let c_row = km.centroids().row(idx);
                for j in 0..self.dim {
                    data[i * self.dim + j] += c_row[j];
                }
            }
        }
        DenseMatrix::from_row_major(n, self.dim, data).ok_or(LearnError::EmptyData {
            context: "RVQ decoded matrix",
        })
    }

    /// Encodes and decodes `x` using the first `up_to_levels` levels.
    pub fn reconstruct(
        &self,
        x: &DenseMatrix,
        up_to_levels: usize,
    ) -> Result<DenseMatrix, LearnError> {
        let codes = self.encode(x)?;
        self.decode(&codes, up_to_levels)
    }

    /// Returns the mean squared reconstruction error on `x` after 1, 2, …,
    /// `levels` codebooks.
    pub fn level_mse(&self, x: &DenseMatrix) -> Result<Vec<f64>, LearnError> {
        let codes = self.encode(x)?;
        let n = x.rows();
        let denom = (n * self.dim) as f64;
        let mut errors = Vec::with_capacity(self.codebooks.len());
        for lvl in 1..=self.codebooks.len() {
            let rec = self.decode(&codes, lvl)?;
            let mut sum = 0.0;
            for i in 0..n {
                sum += squared_distance(x.row(i), rec.row(i));
            }
            errors.push(sum / denom);
        }
        Ok(errors)
    }
}

fn kmeans_plus_plus_init(x: &DenseMatrix, k: usize, rng: &mut Rng) -> DenseMatrix {
    let n = x.rows();
    let d = x.cols();
    let mut chosen = Vec::with_capacity(k);
    let first = rng.range_u32(0, n as u32) as usize;
    chosen.push(first);

    let mut min_dist_sq = vec![f64::INFINITY; n];
    for c_idx in 1..k {
        let last_row = x.row(chosen[c_idx - 1]);
        let mut total = 0.0;
        for (i, d_slot) in min_dist_sq.iter_mut().enumerate() {
            let dist_sq = squared_distance(x.row(i), last_row);
            if dist_sq < *d_slot {
                *d_slot = dist_sq;
            }
            total += *d_slot;
        }
        let next = if total <= 0.0 {
            // All remaining points coincide with existing centroids.
            (0..n).find(|idx| !chosen.contains(idx)).unwrap_or(0)
        } else {
            let target = rng.next_f64() * total;
            let mut accum = 0.0;
            let mut picked = n - 1;
            for (i, &d_sq) in min_dist_sq.iter().enumerate() {
                accum += d_sq;
                if accum >= target {
                    picked = i;
                    break;
                }
            }
            picked
        };
        chosen.push(next);
    }

    let mut data = Vec::with_capacity(k * d);
    for idx in chosen {
        data.extend_from_slice(x.row(idx));
    }
    DenseMatrix::from_row_major(k, d, data).unwrap_or_else(|| DenseMatrix::zeros(k, d))
}

fn nearest_centroid(point: &[f64], centroids: &DenseMatrix) -> usize {
    let mut best_c = 0;
    let mut best_d = f64::INFINITY;
    for c in 0..centroids.rows() {
        let dist = squared_distance(point, centroids.row(c));
        if dist < best_d {
            best_d = dist;
            best_c = c;
        }
    }
    best_c
}

fn farthest_point_index(x: &DenseMatrix, centroids: &DenseMatrix, assignments: &[usize]) -> usize {
    let mut best_i = 0;
    let mut best_d = -1.0;
    for (i, &c) in assignments.iter().enumerate().take(x.rows()) {
        let d = squared_distance(x.row(i), centroids.row(c));
        if d > best_d {
            best_d = d;
            best_i = i;
        }
    }
    best_i
}

fn squared_distance(a: &[f64], b: &[f64]) -> f64 {
    let mut sum = 0.0;
    for i in 0..a.len() {
        let diff = a[i] - b[i];
        sum += diff * diff;
    }
    sum
}

#[cfg(test)]
#[path = "cluster_tests.rs"]
mod tests;
