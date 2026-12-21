//! Nearest-ray traversal, AABB overlap queries, and depth-first tree walking
//! for [`Bvh`].

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::aabb::Aabb;
use crate::ray::Ray;

use super::build::heapsort_usize;
use super::Bvh;

impl Bvh {
    /// The nearest item along `ray`. `hit(i)` is asked only for items whose
    /// box the ray enters closer than the best hit so far, and returns the
    /// distance at which the ray really hits item `i` (or `None`). Equal
    /// distances go to the lower item number, so the answer never depends
    /// on how the tree happened to be built.
    pub fn nearest(
        &self,
        ray: &Ray,
        mut hit: impl FnMut(usize) -> Option<f64>,
    ) -> Option<(usize, f64)> {
        self.nearest_dyn(ray, &mut hit)
    }

    fn nearest_dyn(
        &self,
        ray: &Ray,
        hit: &mut dyn FnMut(usize) -> Option<f64>,
    ) -> Option<(usize, f64)> {
        if self.nodes.is_empty() {
            return None;
        }
        let inv = Vec3::new(1.0 / ray.dir.x, 1.0 / ray.dir.y, 1.0 / ray.dir.z);
        let slab = |b: &Aabb| -> Option<f64> {
            let mut t_near = 0.0_f64;
            let mut t_far = f64::INFINITY;
            for (o, d, id, lo, hi) in [
                (ray.origin.x, ray.dir.x, inv.x, b.min.x, b.max.x),
                (ray.origin.y, ray.dir.y, inv.y, b.min.y, b.max.y),
                (ray.origin.z, ray.dir.z, inv.z, b.min.z, b.max.z),
            ] {
                if d == 0.0 {
                    if o < lo || o > hi {
                        return None;
                    }
                    continue;
                }
                let a = (lo - o) * id;
                let c = (hi - o) * id;
                let (mut lo_t, mut hi_t) = if a < c { (a, c) } else { (c, a) };
                // Widen slab bounds by a tiny relative margin so reciprocal-multiply
                // rounding never falsely rejects flat triangles or prunes coplanar
                // ties differently between SAH (native) and median-split (wasm32) trees.
                lo_t -= float::abs(lo_t) * 1e-12 + 1e-12;
                hi_t += float::abs(hi_t) * 1e-12 + 1e-12;
                if lo_t > t_near {
                    t_near = lo_t;
                }
                if hi_t < t_far {
                    t_far = hi_t;
                }
                if t_near > t_far {
                    return None;
                }
            }
            Some(t_near)
        };
        let root_enter = slab(&self.nodes.first()?.bounds)?;
        let mut best: Option<(usize, f64)> = None;
        let mut stack = [(0u32, 0.0_f64); 64];
        stack[0] = (0, root_enter);
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let Some(&(idx, enter)) = stack.get(sp) else {
                break;
            };
            if best.is_some_and(|(_, d)| enter > d) {
                continue;
            }
            let Some(node) = self.nodes.get(idx as usize) else {
                continue;
            };
            if node.count == 0 {
                let left = node.start;
                let right = node.right;
                let l_hit = self
                    .nodes
                    .get(left as usize)
                    .and_then(|n| slab(&n.bounds))
                    .filter(|&t| !best.is_some_and(|(_, d)| t > d));
                let r_hit = self
                    .nodes
                    .get(right as usize)
                    .and_then(|n| slab(&n.bounds))
                    .filter(|&t| !best.is_some_and(|(_, d)| t > d));
                match (l_hit, r_hit) {
                    (Some(lt), Some(rt)) => {
                        if let Some(pair) = stack.get_mut(sp..sp + 2) {
                            if lt <= rt {
                                pair[0] = (right, rt);
                                pair[1] = (left, lt);
                            } else {
                                pair[0] = (left, lt);
                                pair[1] = (right, rt);
                            }
                            sp += 2;
                        }
                    }
                    (Some(lt), None) => {
                        if let Some(dst) = stack.get_mut(sp) {
                            *dst = (left, lt);
                            sp += 1;
                        }
                    }
                    (None, Some(rt)) => {
                        if let Some(dst) = stack.get_mut(sp) {
                            *dst = (right, rt);
                            sp += 1;
                        }
                    }
                    (None, None) => {}
                }
                continue;
            }
            let (s, n) = (node.start as usize, node.count as usize);
            for &item in self.order.get(s..s + n).unwrap_or(&[]) {
                if let Some(d) = hit(item as usize) {
                    if is_closer(best, item as usize, d) {
                        best = Some((item as usize, d));
                    }
                }
            }
        }
        best
    }

    /// Every item whose box overlaps `query`, in increasing item order.
    pub fn overlapping(&self, query: &Aabb, boxes: &[Aabb]) -> Vec<usize> {
        let mut out = Vec::new();
        self.walk(|visit| match visit {
            Visit::Node(bounds) => bounds.overlaps(query),
            Visit::Item(item) => {
                if boxes.get(item).is_some_and(|b| b.overlaps(query)) {
                    out.push(item);
                }
                true
            }
        });
        heapsort_usize(&mut out);
        out
    }

    /// Depth-first walk of the tree, the one traversal both queries share.
    /// `visit` sees each node's box first and returns whether to go inside;
    /// for a leaf it is then shown every item the leaf holds. A branch is
    /// skipped (with everything under it) as soon as `visit` says no.
    fn walk(&self, mut visit: impl FnMut(Visit<'_>) -> bool) {
        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        if !self.nodes.is_empty() {
            stack[0] = 0;
            sp = 1;
        }
        while sp > 0 {
            sp -= 1;
            let Some(&idx) = stack.get(sp) else {
                break;
            };
            let Some(node) = self.nodes.get(idx as usize) else {
                continue;
            };
            if !visit(Visit::Node(&node.bounds)) {
                continue;
            }
            if node.count == 0 {
                if let Some(pair) = stack.get_mut(sp..sp + 2) {
                    pair[0] = node.right;
                    pair[1] = node.start;
                    sp += 2;
                }
                continue;
            }
            let (s, n) = (node.start as usize, node.count as usize);
            for &item in self.order.get(s..s + n).unwrap_or(&[]) {
                visit(Visit::Item(item as usize));
            }
        }
    }
}

/// What [`Bvh::walk`] shows its visitor.
enum Visit<'a> {
    /// A node's bounding box: return `true` to look inside it.
    Node(&'a Aabb),
    /// An item in a leaf that was entered.
    Item(usize),
}

/// `true` when a hit on `item` at distance `d` beats `best`: nearer, or
/// equally near with a lower item number. Breaking ties by number makes
/// the answer independent of the order the tree visits items in.
pub fn is_closer(best: Option<(usize, f64)>, item: usize, d: f64) -> bool {
    match best {
        None => true,
        Some((bi, bd)) => d < bd || (d == bd && item < bi),
    }
}
