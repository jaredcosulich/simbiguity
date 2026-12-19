//! Fundamental error quadric matrix, edge-collapse candidates, and local
//! topology predicates for [`super::simplify_mesh`].

use alloc::vec::Vec;
use core::cmp::Ordering;

use simbiguity_math::Vec3;

/// Sentinel index for the intrusive linked list of original vertices merged into a cluster.
pub(super) const NONE_IDX: u32 = u32::MAX;

/// Symmetric 4×4 fundamental error quadric matrix stored as 10 unique entries:
/// `[a00, a01, a02, a03, a11, a12, a13, a22, a23, a33]`.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Quadric([f64; 10]);

impl Quadric {
    /// Quadric `p · pᵀ` for plane `a x + b y + c z + d = 0` with unit `(a, b, c)`.
    pub(super) fn from_plane(n: Vec3, d: f64, weight: f64) -> Quadric {
        let (a, b, c) = (n.x, n.y, n.z);
        Quadric([
            a * a * weight,
            a * b * weight,
            a * c * weight,
            a * d * weight,
            b * b * weight,
            b * c * weight,
            b * d * weight,
            c * c * weight,
            c * d * weight,
            d * d * weight,
        ])
    }

    pub(super) fn add(&self, other: &Quadric) -> Quadric {
        let mut out = [0.0; 10];
        for (i, slot) in out.iter_mut().enumerate() {
            *slot = self.0[i] + other.0[i];
        }
        Quadric(out)
    }

    /// Evaluates `vᵀ Q v` for homogeneous point `(v.x, v.y, v.z, 1)`.
    pub(super) fn evaluate(&self, v: Vec3) -> f64 {
        let q = &self.0;
        let (x, y, z) = (v.x, v.y, v.z);
        let err = q[0] * x * x
            + 2.0 * q[1] * x * y
            + 2.0 * q[2] * x * z
            + 2.0 * q[3] * x
            + q[4] * y * y
            + 2.0 * q[5] * y * z
            + 2.0 * q[6] * y
            + q[7] * z * z
            + 2.0 * q[8] * z
            + q[9];
        if err > 0.0 {
            err
        } else {
            0.0
        }
    }

    /// Solves the 3×3 linear system for the optimal contraction point, or
    /// returns `None` when the upper-left 3×3 block is nearly singular.
    pub(super) fn optimal_point(&self) -> Option<Vec3> {
        let q = &self.0;
        let (a00, a01, a02, b0) = (q[0], q[1], q[2], -q[3]);
        let (a11, a12, b1) = (q[4], q[5], -q[6]);
        let (a22, b2) = (q[7], -q[8]);

        let c00 = a11 * a22 - a12 * a12;
        let c01 = a02 * a12 - a01 * a22;
        let c02 = a01 * a12 - a02 * a11;
        let det = a00 * c00 + a01 * c01 + a02 * c02;
        let scale = (a00.abs() + a11.abs() + a22.abs()).max(1e-12);
        if det.abs() < 1e-10 * scale * scale * scale {
            return None;
        }
        let inv = 1.0 / det;
        let c11 = a00 * a22 - a02 * a02;
        let c12 = a01 * a02 - a00 * a12;
        let c22 = a00 * a11 - a01 * a01;
        let x = (c00 * b0 + c01 * b1 + c02 * b2) * inv;
        let y = (c01 * b0 + c11 * b1 + c12 * b2) * inv;
        let z = (c02 * b0 + c12 * b1 + c22 * b2) * inv;
        if x.is_finite() && y.is_finite() && z.is_finite() {
            Some(Vec3::new(x, y, z))
        } else {
            None
        }
    }
}

/// Min-heap entry for candidate edge collapses with deterministic tie-breaking.
#[derive(Debug, Clone, Copy)]
pub(super) struct EdgeCandidate {
    pub(super) cost: f64,
    pub(super) v0: u32,
    pub(super) v1: u32,
    pub(super) gen0: u32,
    pub(super) gen1: u32,
    pub(super) pos: Vec3,
    pub(super) t: f64,
}

impl PartialEq for EdgeCandidate {
    fn eq(&self, other: &Self) -> bool {
        self.cost.to_bits() == other.cost.to_bits()
            && self.v0 == other.v0
            && self.v1 == other.v1
            && self.gen0 == other.gen0
            && self.gen1 == other.gen1
    }
}

impl Eq for EdgeCandidate {}

impl PartialOrd for EdgeCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for EdgeCandidate {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reversed for min-heap behaviour in `BinaryHeap`.
        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| other.v0.cmp(&self.v0))
            .then_with(|| other.v1.cmp(&self.v1))
            .then_with(|| other.gen0.cmp(&self.gen0))
            .then_with(|| other.gen1.cmp(&self.gen1))
    }
}

#[derive(Debug, Clone)]
pub(super) struct Face {
    pub(super) v: [u32; 3],
    pub(super) uv: [[f64; 2]; 3],
    pub(super) material: u16,
    pub(super) alive: bool,
}

#[derive(Debug, Clone)]
pub(super) struct Cluster {
    pub(super) pos: Vec3,
    pub(super) quadric: Quadric,
    pub(super) faces: Vec<u32>,
    pub(super) gen: u32,
    pub(super) alive: bool,
    /// Head of intrusive linked list into `orig_positions` of all original
    /// clusters merged into this cluster (for exact Hausdorff error).
    pub(super) orig_head: u32,
    pub(super) orig_tail: u32,
}

pub(super) fn canonical_edge(a: u32, b: u32) -> (u32, u32) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}

pub(super) fn evaluate_edge(clusters: &[Cluster], a: u32, b: u32) -> EdgeCandidate {
    let ca = &clusters[a as usize];
    let cb = &clusters[b as usize];
    let q = ca.quadric.add(&cb.quadric);
    let pa = ca.pos;
    let pb = cb.pos;
    let mid = (pa + pb) * 0.5;
    let edge = pb - pa;
    let edge_len_sq = edge.length_squared();

    let mut best_pos = mid;
    let mut best_cost = q.evaluate(mid);
    let mut best_t = 0.5;

    let ca_cost = q.evaluate(pa);
    if ca_cost < best_cost {
        best_cost = ca_cost;
        best_pos = pa;
        best_t = 0.0;
    }
    let cb_cost = q.evaluate(pb);
    if cb_cost < best_cost {
        best_cost = cb_cost;
        best_pos = pb;
        best_t = 1.0;
    }

    if let Some(opt) = q.optimal_point() {
        // Guard against wildly far solutions on near-coplanar vertices.
        let dist_sq = (opt - mid).length_squared();
        if dist_sq <= edge_len_sq.max(1e-8) * 4.0 {
            let c = q.evaluate(opt);
            if c < best_cost {
                best_cost = c;
                best_pos = opt;
                best_t = if edge_len_sq > 1e-18 {
                    ((opt - pa).dot(edge) / edge_len_sq).clamp(0.0, 1.0)
                } else {
                    0.5
                };
            }
        }
    }

    // Small edge-length tie-breaker keeps triangles well-shaped on flat regions.
    let cost = best_cost + 1e-12 * edge_len_sq;
    EdgeCandidate {
        cost,
        v0: a,
        v1: b,
        gen0: ca.gen,
        gen1: cb.gen,
        pos: best_pos,
        t: best_t,
    }
}

pub(super) fn would_flip_or_degenerate(
    clusters: &[Cluster],
    faces: &[Face],
    a: u32,
    b: u32,
    new_pos: Vec3,
) -> bool {
    for &c in &[a, b] {
        for &fi in &clusters[c as usize].faces {
            let f = &faces[fi as usize];
            if !f.alive {
                continue;
            }
            if (f.v[0] == a || f.v[1] == a || f.v[2] == a)
                && (f.v[0] == b || f.v[1] == b || f.v[2] == b)
            {
                continue;
            }
            let p0 = clusters[f.v[0] as usize].pos;
            let p1 = clusters[f.v[1] as usize].pos;
            let p2 = clusters[f.v[2] as usize].pos;
            let old_n = (p1 - p0).cross(p2 - p0);
            let old_len = old_n.length();
            if old_len <= 1e-18 {
                continue;
            }
            let np0 = if f.v[0] == a || f.v[0] == b {
                new_pos
            } else {
                p0
            };
            let np1 = if f.v[1] == a || f.v[1] == b {
                new_pos
            } else {
                p1
            };
            let np2 = if f.v[2] == a || f.v[2] == b {
                new_pos
            } else {
                p2
            };
            let new_n = (np1 - np0).cross(np2 - np0);
            let new_len = new_n.length();
            if new_len <= 1e-18 {
                return true;
            }
            if old_n.dot(new_n) / (old_len * new_len) < 0.2 {
                return true;
            }
        }
    }
    false
}

pub(super) fn find_shared_uv_pair(
    faces: &[Face],
    a_faces: &[u32],
    a: u32,
    b: u32,
) -> Option<([f64; 2], [f64; 2])> {
    for &fi in a_faces {
        let f = &faces[fi as usize];
        if !f.alive {
            continue;
        }
        let mut ua = None;
        let mut ub = None;
        for k in 0..3 {
            if f.v[k] == a {
                ua = Some(f.uv[k]);
            } else if f.v[k] == b {
                ub = Some(f.uv[k]);
            }
        }
        if let (Some(ua), Some(ub)) = (ua, ub) {
            return Some((ua, ub));
        }
    }
    None
}
