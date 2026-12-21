//! Top-down BVH construction (native 8-bin SAH, compact `wasm32` median split)
//! and deterministic no-alloc-bloat heapsorts.

use simbiguity_math::Vec3;

use crate::aabb::Aabb;

use super::{Bvh, BvhNode, LEAF_SIZE};

impl Bvh {
    /// Surface area of an [`Aabb`] (half-area, sufficient for SAH ratios).
    #[cfg(not(target_arch = "wasm32"))]
    fn half_area(b: &Aabb) -> f64 {
        let s = b.size();
        s.x * s.y + s.y * s.z + s.z * s.x
    }

    /// Builds the node for `order[lo..hi]` and returns its index. On native
    /// targets this uses an 8-bin Surface Area Heuristic (3× faster path
    /// tracing); on `wasm32` it uses the compact longest-axis median split to
    /// preserve WASM binary budgets while returning identical ray hits.
    pub(super) fn split(
        &mut self,
        boxes: &[Aabb],
        centres: &[Vec3],
        lo: usize,
        hi: usize,
        depth: usize,
    ) -> u32 {
        let Some(items) = self.order.get_mut(lo..hi) else {
            return 0;
        };
        let bounds = items.iter().fold(Aabb::EMPTY, |b, &i| {
            boxes.get(i as usize).map_or(b, |&bx| b.union(bx))
        });
        let me = self.nodes.len() as u32;
        self.nodes.push(BvhNode {
            bounds,
            start: lo as u32,
            count: (hi - lo) as u32,
            right: 0,
        });
        if hi - lo <= LEAF_SIZE {
            return me;
        }
        let cbounds = Aabb::around(
            items
                .iter()
                .filter_map(|&i| centres.get(i as usize).copied()),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let mid = {
            let csize = cbounds.size();
            let cmin = [cbounds.min.x, cbounds.min.y, cbounds.min.z];
            let cext = [csize.x, csize.y, csize.z];

            const BINS: usize = 8;
            let mut best_cost = f64::INFINITY;
            let mut best_split: Option<(usize, usize)> = None;
            if depth < 32 {
                for axis in 0..3 {
                    let extent = cext[axis];
                    if extent <= 1e-12 {
                        continue;
                    }
                    let inv = BINS as f64 / extent;
                    let mut bin_bounds = [Aabb::EMPTY; BINS];
                    let mut bin_counts = [0usize; BINS];
                    for &i in items.iter() {
                        let c = centres[i as usize];
                        let v = [c.x, c.y, c.z][axis];
                        let b = (((v - cmin[axis]) * inv) as usize).min(BINS - 1);
                        bin_bounds[b] = bin_bounds[b].union(boxes[i as usize]);
                        bin_counts[b] += 1;
                    }
                    let mut left_area = [0.0_f64; BINS - 1];
                    let mut left_cnt = [0usize; BINS - 1];
                    let mut lb = Aabb::EMPTY;
                    let mut lc = 0usize;
                    for k in 0..BINS - 1 {
                        lb = lb.union(bin_bounds[k]);
                        lc += bin_counts[k];
                        left_area[k] = Self::half_area(&lb);
                        left_cnt[k] = lc;
                    }
                    let mut rb = Aabb::EMPTY;
                    let mut rc = 0usize;
                    for k in (1..BINS).rev() {
                        rb = rb.union(bin_bounds[k]);
                        rc += bin_counts[k];
                        let l_cnt = left_cnt[k - 1];
                        if l_cnt > 0 && rc > 0 {
                            let cost =
                                l_cnt as f64 * left_area[k - 1] + rc as f64 * Self::half_area(&rb);
                            if cost < best_cost {
                                best_cost = cost;
                                best_split = Some((axis, k));
                            }
                        }
                    }
                }
            }

            if let Some((axis, split_bin)) = best_split {
                let inv = BINS as f64 / cext[axis];
                let mut i = 0usize;
                let mut j = items.len();
                while i < j {
                    let c = centres[items[i] as usize];
                    let v = [c.x, c.y, c.z][axis];
                    let b = (((v - cmin[axis]) * inv) as usize).min(BINS - 1);
                    if b < split_bin {
                        i += 1;
                    } else {
                        j -= 1;
                        items.swap(i, j);
                    }
                }
                if i > 0 && i < items.len() {
                    lo + i
                } else {
                    lo + (hi - lo) / 2
                }
            } else {
                let axis = cbounds.longest_axis();
                let key = |i: u32| {
                    let c = centres[i as usize];
                    [c.x, c.y, c.z][axis]
                };
                heapsort_u32(items, |a, b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
                lo + (hi - lo) / 2
            }
        };
        #[cfg(target_arch = "wasm32")]
        let mid = {
            let _ = depth;
            let axis = cbounds.longest_axis();
            let key = |i: u32| {
                let c = centres.get(i as usize).copied().unwrap_or(Vec3::ZERO);
                match axis {
                    0 => c.x,
                    1 => c.y,
                    _ => c.z,
                }
            };
            heapsort_u32(items, |a, b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
            lo + (hi - lo) / 2
        };

        let left = self.split(boxes, centres, lo, mid, depth + 1);
        let right = self.split(boxes, centres, mid, hi, depth + 1);
        if let Some(node) = self.nodes.get_mut(me as usize) {
            node.start = left;
            node.count = 0;
            node.right = right;
        }
        me
    }

    #[inline(never)]
    pub(super) fn recompute_node_bounds(&mut self, i: usize, boxes: &[Aabb]) {
        let Some(&node) = self.nodes.get(i) else {
            return;
        };
        let bounds = if node.is_leaf() {
            let s = node.start as usize;
            self.order
                .get(s..s + node.count as usize)
                .unwrap_or(&[])
                .iter()
                .fold(Aabb::EMPTY, |b, &item| {
                    boxes.get(item as usize).map_or(b, |&bx| b.union(bx))
                })
        } else {
            let l = self
                .nodes
                .get(node.start as usize)
                .map_or(Aabb::EMPTY, |n| n.bounds);
            let r = self
                .nodes
                .get(node.right as usize)
                .map_or(Aabb::EMPTY, |n| n.bounds);
            l.union(r)
        };
        if let Some(dst) = self.nodes.get_mut(i) {
            dst.bounds = bounds;
        }
    }
}

fn swap_copy<T: Copy>(s: &mut [T], a: usize, b: usize) {
    if let (Some(&va), Some(&vb)) = (s.get(a), s.get(b)) {
        if let Some(da) = s.get_mut(a) {
            *da = vb;
        }
        if let Some(db) = s.get_mut(b) {
            *db = va;
        }
    }
}

/// Compact deterministic heapsort for `u32` BVH item indices (avoids
/// `core::slice::sort` monomorphization bloat in WASM builds).
pub(super) fn heapsort_u32(slice: &mut [u32], cmp: impl Fn(u32, u32) -> core::cmp::Ordering) {
    let n = slice.len();
    if n < 2 {
        return;
    }
    let sift = |s: &mut [u32], mut root: usize, end: usize| loop {
        let mut child = root * 2 + 1;
        if child >= end {
            break;
        }
        if child + 1 < end {
            if let (Some(&c0), Some(&c1)) = (s.get(child), s.get(child + 1)) {
                if cmp(c0, c1).is_lt() {
                    child += 1;
                }
            }
        }
        if let (Some(&r), Some(&c)) = (s.get(root), s.get(child)) {
            if cmp(r, c).is_lt() {
                swap_copy(s, root, child);
                root = child;
                continue;
            }
        }
        break;
    };
    for start in (0..n / 2).rev() {
        sift(slice, start, n);
    }
    for end in (1..n).rev() {
        swap_copy(slice, 0, end);
        sift(slice, 0, end);
    }
}

/// Compact deterministic ascending heapsort for `usize` overlap results.
pub(super) fn heapsort_usize(slice: &mut [usize]) {
    let n = slice.len();
    if n < 2 {
        return;
    }
    let sift = |s: &mut [usize], mut root: usize, end: usize| loop {
        let mut child = root * 2 + 1;
        if child >= end {
            break;
        }
        if child + 1 < end {
            if let (Some(&c0), Some(&c1)) = (s.get(child), s.get(child + 1)) {
                if c0 < c1 {
                    child += 1;
                }
            }
        }
        if let (Some(&r), Some(&c)) = (s.get(root), s.get(child)) {
            if r < c {
                swap_copy(s, root, child);
                root = child;
                continue;
            }
        }
        break;
    };
    for start in (0..n / 2).rev() {
        sift(slice, start, n);
    }
    for end in (1..n).rev() {
        swap_copy(slice, 0, end);
        sift(slice, 0, end);
    }
}
