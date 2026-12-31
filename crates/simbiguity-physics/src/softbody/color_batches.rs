//! Graph-colour SoA batch storage and sweep orchestration for 2-wide `F64x2`
//! tetrahedral XPBD projection.

#[cfg(not(target_arch = "wasm32"))]
use alloc::vec;
use alloc::vec::Vec;
#[cfg(not(target_arch = "wasm32"))]
use core::fmt;

#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::vec::Vec3;
#[cfg(not(target_arch = "wasm32"))]
use simbiguity_math::F64x2;

use super::kernel::graph_color_tets;
#[cfg(not(target_arch = "wasm32"))]
use super::kernel::project_neo_hookean_tet;
#[cfg(not(target_arch = "wasm32"))]
use super::kernel_x2::project_neo_hookean_pair;
use super::mat3::Mat3;
use super::TetSolveData;

/// Graph-colours `tets` and packs per-tetrahedron solver invariants into one
/// contiguous slice ordered by colour batch.
pub(crate) fn build_tet_cache(
    n_verts: usize,
    tets: &[[u32; 4]],
    rest_volumes: &[f64],
    inv_rest: &[Mat3],
) -> (Vec<TetSolveData>, Vec<usize>) {
    let (color_order, color_offsets) = graph_color_tets(n_verts, tets);
    let mut tet_cache = Vec::with_capacity(tets.len());
    for &ti in &color_order {
        tet_cache.push(TetSolveData {
            t: tets[ti],
            orig_idx: ti as u32,
            q: inv_rest[ti],
            vol: rest_volumes[ti],
            alpha_d: 0.0,
            alpha_h: 0.0,
            lambda_d: 0.0,
            lambda_h: 0.0,
        });
    }
    (tet_cache, color_offsets)
}

/// Packs two column-major 3×3 matrices into 9 `F64x2` lanes.
#[cfg(not(target_arch = "wasm32"))]
#[inline]
pub(crate) fn pack_mat3(a: &Mat3, b: &Mat3) -> [F64x2; 9] {
    [
        F64x2::new(a.c0.x, b.c0.x),
        F64x2::new(a.c0.y, b.c0.y),
        F64x2::new(a.c0.z, b.c0.z),
        F64x2::new(a.c1.x, b.c1.x),
        F64x2::new(a.c1.y, b.c1.y),
        F64x2::new(a.c1.z, b.c1.z),
        F64x2::new(a.c2.x, b.c2.x),
        F64x2::new(a.c2.y, b.c2.y),
        F64x2::new(a.c2.z, b.c2.z),
    ]
}

/// Unpacks lane `0` or `1` from a packed 3×3 matrix.
#[cfg(not(target_arch = "wasm32"))]
#[inline]
pub(crate) fn unpack_mat3(q: &[F64x2; 9], lane: usize) -> Mat3 {
    Mat3::from_cols(
        Vec3::new(q[0].lane(lane), q[1].lane(lane), q[2].lane(lane)),
        Vec3::new(q[3].lane(lane), q[4].lane(lane), q[5].lane(lane)),
        Vec3::new(q[6].lane(lane), q[7].lane(lane), q[8].lane(lane)),
    )
}

/// Two vertex-disjoint tetrahedra from one colour batch packed in SoA `F64x2`
/// layout for 2-wide SIMD projection.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy)]
pub(crate) struct TetPair {
    pub(crate) t0: [u32; 4],
    pub(crate) t1: [u32; 4],
    pub(crate) cache_idx: [u32; 2],
    pub(crate) q: [F64x2; 9],
    pub(crate) alpha_d: F64x2,
    pub(crate) alpha_h: F64x2,
}

#[cfg(not(target_arch = "wasm32"))]
impl TetPair {
    /// Packs two vertex-disjoint [`TetSolveData`] entries into one SIMD pair.
    pub(crate) fn from_tets(a: &TetSolveData, b: &TetSolveData, idx_a: u32, idx_b: u32) -> Self {
        Self {
            t0: a.t,
            t1: b.t,
            cache_idx: [idx_a, idx_b],
            q: pack_mat3(&a.q, &b.q),
            alpha_d: F64x2::new(a.alpha_d, b.alpha_d),
            alpha_h: F64x2::new(a.alpha_h, b.alpha_h),
        }
    }
}

/// Pair range and optional scalar tail index for a single graph-colour batch.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy)]
struct ColorBatchSpan {
    pair_start: u32,
    pair_end: u32,
    tail_cache_idx: u32,
}

#[cfg(not(target_arch = "wasm32"))]
const NO_TAIL: u32 = u32::MAX;

/// Pre-packed SoA colour batches preserving exact graph-colour boundaries.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(crate) struct TetColorBatches {
    pairs: Vec<TetPair>,
    lambda_d: Vec<F64x2>,
    lambda_h: Vec<F64x2>,
    spans: Vec<ColorBatchSpan>,
}

#[cfg(not(target_arch = "wasm32"))]
impl fmt::Debug for TetColorBatches {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TetColorBatches")
            .field("pairs", &self.pairs.len())
            .field("spans", &self.spans.len())
            .finish()
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl TetColorBatches {
    /// Packs `tet_cache` colour by colour into 2-wide [`TetPair`]s plus at most
    /// one scalar tail index per colour batch.
    pub(crate) fn from_tet_cache(tet_cache: &[TetSolveData], color_offsets: &[usize]) -> Self {
        let num_colors = color_offsets.len().saturating_sub(1);
        let mut pairs = Vec::with_capacity(tet_cache.len() / 2);
        let mut spans = Vec::with_capacity(num_colors);

        for c in 0..num_colors {
            let start = color_offsets[c];
            let end = color_offsets[c + 1];
            let pair_start = pairs.len() as u32;
            let mut k = start;
            while k + 2 <= end {
                pairs.push(TetPair::from_tets(
                    &tet_cache[k],
                    &tet_cache[k + 1],
                    k as u32,
                    (k + 1) as u32,
                ));
                k += 2;
            }
            let tail_cache_idx = if k < end { k as u32 } else { NO_TAIL };
            spans.push(ColorBatchSpan {
                pair_start,
                pair_end: pairs.len() as u32,
                tail_cache_idx,
            });
        }

        let zero = F64x2::splat(0.0);
        let n_pairs = pairs.len();
        Self {
            pairs,
            lambda_d: vec![zero; n_pairs],
            lambda_h: vec![zero; n_pairs],
            spans,
        }
    }

    /// Copies refreshed `alpha_d` / `alpha_h` compliances from `tet_cache`.
    pub(crate) fn sync_compliances(&mut self, tet_cache: &[TetSolveData]) {
        for pair in &mut self.pairs {
            let a = &tet_cache[pair.cache_idx[0] as usize];
            let b = &tet_cache[pair.cache_idx[1] as usize];
            pair.alpha_d = F64x2::new(a.alpha_d, b.alpha_d);
            pair.alpha_h = F64x2::new(a.alpha_h, b.alpha_h);
        }
    }

    /// Copies updated inverse rest-shape matrices `Q` from `tet_cache` after
    /// plastic yield or [`super::SoftBody::reset_plasticity`].
    pub(crate) fn sync_q(&mut self, tet_cache: &[TetSolveData]) {
        for pair in &mut self.pairs {
            let a = &tet_cache[pair.cache_idx[0] as usize];
            let b = &tet_cache[pair.cache_idx[1] as usize];
            pair.q = pack_mat3(&a.q, &b.q);
        }
    }

    /// Resets accumulated Lagrange multipliers for multi-iteration substeps.
    #[inline]
    pub(crate) fn reset_lambdas(&mut self, tet_cache: &mut [TetSolveData]) {
        let zero = F64x2::splat(0.0);
        self.lambda_d.fill(zero);
        self.lambda_h.fill(zero);
        for span in &self.spans {
            if span.tail_cache_idx != NO_TAIL {
                let tet = &mut tet_cache[span.tail_cache_idx as usize];
                tet.lambda_d = 0.0;
                tet.lambda_h = 0.0;
            }
        }
    }

    /// Sweeps all colour batches in exact deterministic order.
    ///
    /// When `USE_LAMBDA` is `false` (`iterations == 1`), skips all Lagrange
    /// multiplier loads, stores, and `alpha * 0.0` subtractions while staying
    /// bit-identical to `lambda == 0.0`.
    #[inline]
    pub(crate) fn solve_pass<const USE_LAMBDA: bool>(
        &mut self,
        tet_cache: &mut [TetSolveData],
        has_hyd: bool,
        positions: &mut [Vec3],
        inv_mass: &[f64],
    ) {
        let mut dummy_d = F64x2::splat(0.0);
        let mut dummy_h = F64x2::splat(0.0);
        for span in &self.spans {
            let ps = span.pair_start as usize;
            let pe = span.pair_end as usize;
            if USE_LAMBDA {
                for ((pair, ld), lh) in self.pairs[ps..pe]
                    .iter()
                    .zip(&mut self.lambda_d[ps..pe])
                    .zip(&mut self.lambda_h[ps..pe])
                {
                    project_neo_hookean_pair::<true>(pair, has_hyd, positions, inv_mass, ld, lh);
                }
            } else {
                for pair in &self.pairs[ps..pe] {
                    project_neo_hookean_pair::<false>(
                        pair,
                        has_hyd,
                        positions,
                        inv_mass,
                        &mut dummy_d,
                        &mut dummy_h,
                    );
                }
            }
            if span.tail_cache_idx != NO_TAIL {
                let tet = &mut tet_cache[span.tail_cache_idx as usize];
                if USE_LAMBDA {
                    project_neo_hookean_tet(
                        tet.t,
                        &tet.q,
                        tet.alpha_d,
                        tet.alpha_h,
                        has_hyd,
                        positions,
                        inv_mass,
                        &mut tet.lambda_d,
                        &mut tet.lambda_h,
                    );
                } else {
                    let mut ld = 0.0;
                    let mut lh = 0.0;
                    project_neo_hookean_tet(
                        tet.t,
                        &tet.q,
                        tet.alpha_d,
                        tet.alpha_h,
                        has_hyd,
                        positions,
                        inv_mass,
                        &mut ld,
                        &mut lh,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{build_tet_cache, pack_mat3, unpack_mat3, TetColorBatches, NO_TAIL};
    use crate::softbody::mat3::Mat3;
    use alloc::vec;
    use simbiguity_geometry::TetMesh;
    use simbiguity_math::vec::Vec3;
    use simbiguity_math::F64x2;

    /// Verifies `pack_mat3` and `unpack_mat3` round-trip two arbitrary matrices
    /// bit-for-bit across both SIMD lanes.
    #[test]
    fn pack_unpack_mat3_roundtrips_both_lanes() {
        let a = Mat3::from_cols(
            Vec3::new(1.0, -2.5, 3.25),
            Vec3::new(4.125, 0.0, -6.5),
            Vec3::new(-7.0, 8.75, 9.5),
        );
        let b = Mat3::from_cols(
            Vec3::new(-0.5, 1.25, -2.75),
            Vec3::new(3.5, -4.0, 5.125),
            Vec3::new(6.25, -7.5, 8.0),
        );
        let packed = pack_mat3(&a, &b);
        assert_eq!(unpack_mat3(&packed, 0), a);
        assert_eq!(unpack_mat3(&packed, 1), b);
    }

    /// Verifies `TetColorBatches` covers every tetrahedron exactly once, keeps
    /// pairs vertex-disjoint, syncs compliances and `Q`, and resets lambdas.
    #[test]
    fn color_batches_pack_sync_and_reset_invariants() {
        let mesh = TetMesh::box_grid(Vec3::new(0.1, 0.1, 0.1), 2, 2, 2).unwrap();
        let inv_rest: alloc::vec::Vec<Mat3> = mesh
            .tets
            .iter()
            .map(|t| {
                let p0 = mesh.vertices[t[0] as usize];
                Mat3::from_cols(
                    mesh.vertices[t[1] as usize] - p0,
                    mesh.vertices[t[2] as usize] - p0,
                    mesh.vertices[t[3] as usize] - p0,
                )
                .inverse()
                .unwrap()
            })
            .collect();
        let (mut cache, offsets) = build_tet_cache(
            mesh.vertices.len(),
            &mesh.tets,
            &mesh.rest_volumes,
            &inv_rest,
        );
        let mut batches = TetColorBatches::from_tet_cache(&cache, &offsets);

        let mut covered = vec![false; cache.len()];
        for span in &batches.spans {
            for pair in &batches.pairs[span.pair_start as usize..span.pair_end as usize] {
                let ia = pair.cache_idx[0] as usize;
                let ib = pair.cache_idx[1] as usize;
                assert!(!covered[ia] && !covered[ib]);
                covered[ia] = true;
                covered[ib] = true;
                for &va in &pair.t0 {
                    assert!(
                        !pair.t1.contains(&va),
                        "paired tets must not share vertices"
                    );
                }
            }
            if span.tail_cache_idx != NO_TAIL {
                let it = span.tail_cache_idx as usize;
                assert!(!covered[it]);
                covered[it] = true;
            }
        }
        assert!(covered.into_iter().all(|c| c));

        for (i, tet) in cache.iter_mut().enumerate() {
            tet.alpha_d = (i + 1) as f64 * 1e-4;
            tet.alpha_h = (i + 1) as f64 * 2e-4;
            tet.q = Mat3::from_cols(
                Vec3::new((i + 1) as f64, 0.0, 0.0),
                Vec3::new(0.0, 2.0, 0.0),
                Vec3::new(0.0, 0.0, 3.0),
            );
            tet.lambda_d = 1.5;
            tet.lambda_h = -2.5;
        }
        batches.sync_compliances(&cache);
        batches.sync_q(&cache);
        let p0 = &batches.pairs[0];
        let ia = p0.cache_idx[0] as usize;
        let ib = p0.cache_idx[1] as usize;
        assert_eq!(
            p0.alpha_d.to_array(),
            [cache[ia].alpha_d, cache[ib].alpha_d]
        );
        assert_eq!(
            p0.alpha_h.to_array(),
            [cache[ia].alpha_h, cache[ib].alpha_h]
        );
        assert_eq!(unpack_mat3(&p0.q, 0), cache[ia].q);
        assert_eq!(unpack_mat3(&p0.q, 1), cache[ib].q);

        batches.lambda_d.fill(F64x2::splat(3.0));
        batches.lambda_h.fill(F64x2::splat(-4.0));
        batches.reset_lambdas(&mut cache);
        assert!(batches.lambda_d.iter().all(|v| v.to_array() == [0.0, 0.0]));
        assert!(batches.lambda_h.iter().all(|v| v.to_array() == [0.0, 0.0]));
        for span in &batches.spans {
            if span.tail_cache_idx != NO_TAIL {
                let t = &cache[span.tail_cache_idx as usize];
                assert_eq!(t.lambda_d, 0.0);
                assert_eq!(t.lambda_h, 0.0);
            }
        }
    }
}
