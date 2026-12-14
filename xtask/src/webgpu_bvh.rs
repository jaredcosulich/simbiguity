//! 8-bin SAH GPU BVH builder and ray traversal counter for the WebGPU prototype.
//!
//! Produces compact 32-byte nodes aligned for WGSL storage buffers and reorders
//! triangle indices into contiguous leaf ranges, matching `TraceScene` geometry.

use simbiguity_geometry::{Aabb, Ray};
use simbiguity_math::Vec3;
use simbiguity_render::probes::EPSILON;
use simbiguity_render::trace::TraceTriangle;

/// Maximum triangles per GPU BVH leaf (matches `simbiguity_geometry::bvh::LEAF_SIZE`).
pub(crate) const LEAF_SIZE: usize = 4;
const SAH_BINS: usize = 8;
const MAX_SAH_DEPTH: usize = 32;
const MAX_BVH_DEPTH: usize = 48;

/// Compact 32-byte GPU BVH node (aligned to 16 bytes for WGSL storage arrays).
#[derive(Debug, Clone, Copy)]
pub(crate) struct GpuBvhNode {
    pub bmin: [f32; 3],
    /// Left child index (inner) or first triangle index (leaf).
    pub left_or_start: u32,
    pub bmax: [f32; 3],
    /// Right child index (inner, bit 31 = 0) or `0x8000_0000 | count` (leaf).
    pub right_or_count: u32,
}

impl GpuBvhNode {
    /// Returns `true` when this node is a leaf carrying triangle indices.
    pub(crate) fn is_leaf(self) -> bool {
        (self.right_or_count & 0x8000_0000) != 0
    }

    /// Returns the number of triangles in a leaf node.
    pub(crate) fn count(self) -> u32 {
        self.right_or_count & 0x7FFF_FFFF
    }
}

/// Computes half the surface area of an axis-aligned bounding box for SAH evaluation.
pub(crate) fn aabb_half_area(b: &Aabb) -> f64 {
    let s = b.size();
    s.x * s.y + s.y * s.z + s.z * s.x
}

/// Evaluates 8-bin SAH splits across all three axes and returns the lowest-cost `(axis, split_bin)`.
pub(crate) fn find_best_sah_split(
    items: &[u32],
    boxes: &[Aabb],
    centres: &[Vec3],
    cmin: [f64; 3],
    cext: [f64; 3],
) -> Option<(usize, usize)> {
    let mut best_cost = f64::INFINITY;
    let mut best_split: Option<(usize, usize)> = None;

    for axis in 0..3 {
        let extent = cext[axis];
        if extent <= 1e-12 {
            continue;
        }
        let inv = SAH_BINS as f64 / extent;
        let mut bin_bounds = [Aabb::EMPTY; SAH_BINS];
        let mut bin_counts = [0usize; SAH_BINS];
        for &i in items {
            let c = centres[i as usize];
            let v = [c.x, c.y, c.z][axis];
            let b = (((v - cmin[axis]) * inv) as usize).min(SAH_BINS - 1);
            bin_bounds[b] = bin_bounds[b].union(boxes[i as usize]);
            bin_counts[b] += 1;
        }

        let mut left_area = [0.0_f64; SAH_BINS - 1];
        let mut left_cnt = [0usize; SAH_BINS - 1];
        let mut lb = Aabb::EMPTY;
        let mut lc = 0usize;
        for k in 0..SAH_BINS - 1 {
            lb = lb.union(bin_bounds[k]);
            lc += bin_counts[k];
            left_area[k] = aabb_half_area(&lb);
            left_cnt[k] = lc;
        }

        let mut rb = Aabb::EMPTY;
        let mut rc = 0usize;
        for k in (1..SAH_BINS).rev() {
            rb = rb.union(bin_bounds[k]);
            rc += bin_counts[k];
            let l_cnt = left_cnt[k - 1];
            if l_cnt > 0 && rc > 0 {
                let cost = l_cnt as f64 * left_area[k - 1] + rc as f64 * aabb_half_area(&rb);
                if cost < best_cost {
                    best_cost = cost;
                    best_split = Some((axis, k));
                }
            }
        }
    }
    best_split
}

/// Partitions `items` in-place around `(axis, split_bin)` and returns the split count.
pub(crate) fn partition_by_sah_bin(
    items: &mut [u32],
    centres: &[Vec3],
    cmin: f64,
    cext: f64,
    axis: usize,
    split_bin: usize,
) -> usize {
    let inv = SAH_BINS as f64 / cext;
    let mut i = 0usize;
    let mut j = items.len();
    while i < j {
        let c = centres[items[i] as usize];
        let v = [c.x, c.y, c.z][axis];
        let b = (((v - cmin) * inv) as usize).min(SAH_BINS - 1);
        if b < split_bin {
            i += 1;
        } else {
            j -= 1;
            items.swap(i, j);
        }
    }
    i
}

#[allow(clippy::too_many_arguments)]
fn split_bvh_node(
    nodes: &mut Vec<GpuBvhNode>,
    order: &mut [u32],
    boxes: &[Aabb],
    centres: &[Vec3],
    lo: usize,
    hi: usize,
    depth: usize,
    max_depth: &mut usize,
) -> u32 {
    *max_depth = (*max_depth).max(depth);
    let items = &mut order[lo..hi];
    let bounds = items
        .iter()
        .fold(Aabb::EMPTY, |b, &i| b.union(boxes[i as usize]));
    let me = nodes.len() as u32;
    nodes.push(GpuBvhNode {
        bmin: [
            bounds.min.x as f32,
            bounds.min.y as f32,
            bounds.min.z as f32,
        ],
        left_or_start: lo as u32,
        bmax: [
            bounds.max.x as f32,
            bounds.max.y as f32,
            bounds.max.z as f32,
        ],
        right_or_count: 0x8000_0000 | ((hi - lo) as u32),
    });
    if hi - lo <= LEAF_SIZE || depth >= MAX_BVH_DEPTH {
        return me;
    }

    let cbounds = Aabb::around(items.iter().map(|&i| centres[i as usize]));
    let csize = cbounds.size();
    let cmin = [cbounds.min.x, cbounds.min.y, cbounds.min.z];
    let cext = [csize.x, csize.y, csize.z];

    let best_split = if depth < MAX_SAH_DEPTH {
        find_best_sah_split(items, boxes, centres, cmin, cext)
    } else {
        None
    };

    let mid = if let Some((axis, split_bin)) = best_split {
        let split_at =
            partition_by_sah_bin(items, centres, cmin[axis], cext[axis], axis, split_bin);
        if split_at > 0 && split_at < items.len() {
            lo + split_at
        } else {
            lo + (hi - lo) / 2
        }
    } else {
        let axis = cbounds.longest_axis();
        let key = |i: u32| {
            let c = centres[i as usize];
            [c.x, c.y, c.z][axis]
        };
        items.sort_by(|&a, &b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
        lo + (hi - lo) / 2
    };

    let left = split_bvh_node(nodes, order, boxes, centres, lo, mid, depth + 1, max_depth);
    let right = split_bvh_node(nodes, order, boxes, centres, mid, hi, depth + 1, max_depth);
    nodes[me as usize].left_or_start = left;
    nodes[me as usize].right_or_count = right;
    me
}

/// Builds a flat 32-byte-node 8-bin SAH BVH over `triangles`, returning
/// `(nodes, leaf_triangle_order, max_depth)`.
pub(crate) fn build_gpu_bvh(triangles: &[TraceTriangle]) -> (Vec<GpuBvhNode>, Vec<u32>, usize) {
    if triangles.is_empty() {
        return (Vec::new(), Vec::new(), 0);
    }
    let boxes: Vec<Aabb> = triangles.iter().map(|t| Aabb::around(t.p)).collect();
    let centres: Vec<Vec3> = boxes.iter().map(Aabb::centre).collect();
    let mut order: Vec<u32> = (0..triangles.len() as u32).collect();
    let mut nodes: Vec<GpuBvhNode> = Vec::with_capacity(triangles.len());
    let mut max_depth = 0usize;

    split_bvh_node(
        &mut nodes,
        &mut order,
        &boxes,
        &centres,
        0,
        triangles.len(),
        0,
        &mut max_depth,
    );
    (nodes, order, max_depth)
}

/// Intersects `ray` (with precomputed `inv` direction) against a `GpuBvhNode`'s AABB,
/// returning its entry distance `t_near` when hit.
pub(crate) fn ray_slab_enter(ray: &Ray, inv: Vec3, node: &GpuBvhNode) -> Option<f64> {
    let mut t_near = 0.0f64;
    let mut t_far = f64::INFINITY;
    for (o, d, id, lo, hi) in [
        (
            ray.origin.x,
            ray.dir.x,
            inv.x,
            f64::from(node.bmin[0]),
            f64::from(node.bmax[0]),
        ),
        (
            ray.origin.y,
            ray.dir.y,
            inv.y,
            f64::from(node.bmin[1]),
            f64::from(node.bmax[1]),
        ),
        (
            ray.origin.z,
            ray.dir.z,
            inv.z,
            f64::from(node.bmin[2]),
            f64::from(node.bmax[2]),
        ),
    ] {
        if d == 0.0 {
            if o < lo || o > hi {
                return None;
            }
            continue;
        }
        let a = (lo - o) * id;
        let c = (hi - o) * id;
        let (lt, ht) = if a < c { (a, c) } else { (c, a) };
        t_near = t_near.max(lt);
        t_far = t_far.min(ht);
        if t_near > t_far {
            return None;
        }
    }
    Some(t_near)
}

/// Traces BVH traversal counters over `nodes`/`order` for one ray (for hardware
/// bandwidth & ALU modeling), returning `(aabb_tests, tri_tests, hit_t)`.
pub(crate) fn measure_bvh_ray_stats(
    nodes: &[GpuBvhNode],
    tris: &[TraceTriangle],
    order: &[u32],
    ray: &Ray,
) -> (u64, u64, Option<f64>) {
    if nodes.is_empty() {
        return (0, 0, None);
    }
    let inv = Vec3::new(1.0 / ray.dir.x, 1.0 / ray.dir.y, 1.0 / ray.dir.z);
    let mut aabb_tests = 1u64;
    let mut tri_tests = 0u64;
    let Some(root_t) = ray_slab_enter(ray, inv, &nodes[0]) else {
        return (aabb_tests, tri_tests, None);
    };
    let mut best_t = f64::INFINITY;
    let mut stack = [(0u32, 0.0f64); 64];
    stack[0] = (0, root_t);
    let mut sp = 1usize;

    while sp > 0 {
        sp -= 1;
        let (idx, enter) = stack[sp];
        if enter > best_t {
            continue;
        }
        let n = nodes[idx as usize];
        if n.is_leaf() {
            let s = n.left_or_start as usize;
            let c = n.count() as usize;
            for &ti in &order[s..s + c] {
                tri_tests += 1;
                let t = &tris[ti as usize];
                if let Some(h) = ray.intersect_triangle(t.p[0], t.p[1], t.p[2]) {
                    if h.t > EPSILON && h.t < best_t {
                        best_t = h.t;
                    }
                }
            }
        } else {
            let l = n.left_or_start;
            let r = n.right_or_count;
            aabb_tests += 2;
            let lt = ray_slab_enter(ray, inv, &nodes[l as usize]).filter(|&t| t <= best_t);
            let rt = ray_slab_enter(ray, inv, &nodes[r as usize]).filter(|&t| t <= best_t);
            match (lt, rt) {
                (Some(a), Some(b)) if sp + 2 <= 64 => {
                    if a <= b {
                        stack[sp] = (r, b);
                        stack[sp + 1] = (l, a);
                    } else {
                        stack[sp] = (l, a);
                        stack[sp + 1] = (r, b);
                    }
                    sp += 2;
                }
                (Some(a), None) if sp < 64 => {
                    stack[sp] = (l, a);
                    sp += 1;
                }
                (None, Some(b)) if sp < 64 => {
                    stack[sp] = (r, b);
                    sp += 1;
                }
                _ => {}
            }
        }
    }

    (
        aabb_tests,
        tri_tests,
        if best_t.is_finite() {
            Some(best_t)
        } else {
            None
        },
    )
}
