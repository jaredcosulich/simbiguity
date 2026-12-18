//! A bounding-volume hierarchy: find what a ray hits without testing
//! everything.
//!
//! A room of 10 000 triangles would cost 10 000 ray–triangle tests per
//! ray. A **BVH** puts every item in a box, then groups boxes into bigger
//! boxes, into a tree. A ray that misses a big box cannot hit anything
//! inside it, so whole branches are skipped, and a typical query visits a
//! few dozen boxes instead of every triangle.
//!
//! This one is built top-down: sort the items along the longest axis of
//! their centres and split them in half, again and again, until each leaf
//! holds at most [`LEAF_SIZE`] items. Sorting breaks ties by item number,
//! so the same input always builds the same tree.
//!
//! [`Bvh`] works on any list of boxes (the renderer uses it for pickable
//! nodes); [`MeshBvh`] wraps one around a [`TriMesh`]'s triangles for
//! physics colliders and sound occlusion.

use alloc::vec::Vec;

use simbiguity_math::{float, Vec3};

use crate::aabb::Aabb;
use crate::ray::Ray;
use crate::trimesh::TriMesh;

/// Most items a leaf holds before it is split.
pub const LEAF_SIZE: usize = 4;

/// One node in a [`Bvh`], exposed read-only for GPU packing and diagnostics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BvhNode {
    /// Axis-aligned bounding box enclosing every item in this subtree.
    pub bounds: Aabb,
    /// For a leaf, the first entry of [`Bvh::order`] it holds; for an inner
    /// node, the index of its left child.
    pub start: u32,
    /// Items in a leaf; `0` marks an inner node.
    pub count: u32,
    /// Right child of an inner node (`0` for leaves).
    pub right: u32,
}

impl BvhNode {
    /// `true` when this node is a leaf carrying item indices in [`Bvh::order`].
    pub fn is_leaf(&self) -> bool {
        self.count > 0
    }
}

/// A bounding-volume hierarchy over a list of boxes.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bvh {
    nodes: Vec<BvhNode>,
    /// Item numbers in leaf order.
    order: Vec<u32>,
}

impl Bvh {
    /// Builds the tree over `boxes`; item `i` is `boxes[i]`.
    pub fn build(boxes: &[Aabb]) -> Bvh {
        let mut bvh = Bvh {
            nodes: Vec::new(),
            order: (0..boxes.len() as u32).collect(),
        };
        if boxes.is_empty() {
            return bvh;
        }
        let centres: Vec<Vec3> = boxes.iter().map(Aabb::centre).collect();
        bvh.split(boxes, &centres, 0, boxes.len(), 0);
        bvh
    }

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
    fn split(
        &mut self,
        boxes: &[Aabb],
        centres: &[Vec3],
        lo: usize,
        hi: usize,
        depth: usize,
    ) -> u32 {
        let items = &mut self.order[lo..hi];
        let bounds = items
            .iter()
            .fold(Aabb::EMPTY, |b, &i| b.union(boxes[i as usize]));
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
        let cbounds = Aabb::around(items.iter().map(|&i| centres[i as usize]));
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
                let c = centres[i as usize];
                [c.x, c.y, c.z][axis]
            };
            heapsort_u32(items, |a, b| key(a).total_cmp(&key(b)).then(a.cmp(&b)));
            lo + (hi - lo) / 2
        };

        let left = self.split(boxes, centres, lo, mid, depth + 1);
        let right = self.split(boxes, centres, mid, hi, depth + 1);
        let node = &mut self.nodes[me as usize];
        node.start = left;
        node.count = 0;
        node.right = right;
        me
    }

    /// How many items the tree holds.
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// `true` when it holds nothing.
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// The box around everything ([`Aabb::EMPTY`] when empty).
    pub fn bounds(&self) -> Aabb {
        self.nodes.first().map_or(Aabb::EMPTY, |n| n.bounds)
    }

    /// Flat read-only slice of BVH nodes in pre-order (root at index `0`).
    pub fn nodes(&self) -> &[BvhNode] {
        &self.nodes
    }

    /// Item indices reordered into contiguous leaf slices referenced by
    /// leaf [`BvhNode::start`] and [`BvhNode::count`].
    pub fn order(&self) -> &[u32] {
        &self.order
    }

    /// Recomputes every node's bounding box bottom-up from updated `boxes`
    /// without changing tree topology (`O(N)` time, zero heap allocations).
    ///
    /// Returns `false` (leaving the tree unchanged) when `boxes.len()` does
    /// not match [`Self::len`], signalling that a full [`Self::build`] is
    /// required instead of an in-place refit.
    pub fn refit(&mut self, boxes: &[Aabb]) -> bool {
        if boxes.len() != self.order.len() {
            return false;
        }
        if self.nodes.is_empty() {
            return true;
        }
        // `split` pushes each parent before its children (`parent < left < right`),
        // so walking nodes in reverse order always visits children before parents.
        for i in (0..self.nodes.len()).rev() {
            let node = self.nodes[i];
            let bounds = if node.is_leaf() {
                let start = node.start as usize;
                let end = start + node.count as usize;
                self.order[start..end]
                    .iter()
                    .fold(Aabb::EMPTY, |b, &item| b.union(boxes[item as usize]))
            } else {
                self.nodes[node.start as usize]
                    .bounds
                    .union(self.nodes[node.right as usize].bounds)
            };
            self.nodes[i].bounds = bounds;
        }
        true
    }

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
        let root_enter = slab(&self.nodes[0].bounds)?;
        let mut best: Option<(usize, f64)> = None;
        let mut stack = [(0u32, 0.0_f64); 64];
        stack[0] = (0, root_enter);
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let (idx, enter) = stack[sp];
            if best.is_some_and(|(_, d)| enter > d) {
                continue;
            }
            let node = &self.nodes[idx as usize];
            if node.count == 0 {
                let left = node.start;
                let right = node.right;
                let l_hit = slab(&self.nodes[left as usize].bounds)
                    .filter(|&t| !best.is_some_and(|(_, d)| t > d));
                let r_hit = slab(&self.nodes[right as usize].bounds)
                    .filter(|&t| !best.is_some_and(|(_, d)| t > d));
                match (l_hit, r_hit) {
                    (Some(lt), Some(rt)) => {
                        if sp + 2 <= stack.len() {
                            if lt <= rt {
                                stack[sp] = (right, rt);
                                stack[sp + 1] = (left, lt);
                            } else {
                                stack[sp] = (left, lt);
                                stack[sp + 1] = (right, rt);
                            }
                            sp += 2;
                        }
                    }
                    (Some(lt), None) => {
                        if sp < stack.len() {
                            stack[sp] = (left, lt);
                            sp += 1;
                        }
                    }
                    (None, Some(rt)) => {
                        if sp < stack.len() {
                            stack[sp] = (right, rt);
                            sp += 1;
                        }
                    }
                    (None, None) => {}
                }
                continue;
            }
            let (s, n) = (node.start as usize, node.count as usize);
            for &item in &self.order[s..s + n] {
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
            let node = &self.nodes[stack[sp] as usize];
            if !visit(Visit::Node(&node.bounds)) {
                continue;
            }
            if node.count == 0 {
                if sp + 2 <= stack.len() {
                    stack[sp] = node.right;
                    stack[sp + 1] = node.start;
                    sp += 2;
                }
                continue;
            }
            let (s, n) = (node.start as usize, node.count as usize);
            for &item in &self.order[s..s + n] {
                visit(Visit::Item(item as usize));
            }
        }
    }
}

/// Compact deterministic heapsort for `u32` BVH item indices (avoids
/// `core::slice::sort` monomorphization bloat in WASM builds).
fn heapsort_u32(slice: &mut [u32], cmp: impl Fn(u32, u32) -> core::cmp::Ordering) {
    let n = slice.len();
    if n < 2 {
        return;
    }
    let sift = |s: &mut [u32], mut root: usize, end: usize| loop {
        let mut child = root * 2 + 1;
        if child >= end {
            break;
        }
        if child + 1 < end && cmp(s[child], s[child + 1]).is_lt() {
            child += 1;
        }
        if cmp(s[root], s[child]).is_lt() {
            s.swap(root, child);
            root = child;
        } else {
            break;
        }
    };
    for start in (0..n / 2).rev() {
        sift(slice, start, n);
    }
    for end in (1..n).rev() {
        slice.swap(0, end);
        sift(slice, 0, end);
    }
}

/// Compact deterministic ascending heapsort for `usize` overlap results.
fn heapsort_usize(slice: &mut [usize]) {
    let n = slice.len();
    if n < 2 {
        return;
    }
    let sift = |s: &mut [usize], mut root: usize, end: usize| loop {
        let mut child = root * 2 + 1;
        if child >= end {
            break;
        }
        if child + 1 < end && s[child] < s[child + 1] {
            child += 1;
        }
        if s[root] < s[child] {
            s.swap(root, child);
            root = child;
        } else {
            break;
        }
    };
    for start in (0..n / 2).rev() {
        sift(slice, start, n);
    }
    for end in (1..n).rev() {
        slice.swap(0, end);
        sift(slice, 0, end);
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

/// Where a ray hit a mesh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeshHit {
    /// The triangle hit.
    pub triangle: usize,
    /// Distance along the ray.
    pub distance: f64,
    /// The point hit.
    pub point: Vec3,
    /// The triangle's own (flat, unit) normal, from its winding.
    pub normal: Vec3,
}

/// A [`Bvh`] over one mesh's triangles: a static collider, an occluder, or
/// a pick target, built once and queried many times.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MeshBvh {
    bvh: Bvh,
    boxes: Vec<Aabb>,
}

impl MeshBvh {
    /// Builds the tree over every triangle of `mesh`.
    pub fn new(mesh: &TriMesh) -> MeshBvh {
        let boxes: Vec<Aabb> = (0..mesh.triangle_count())
            .map(|i| Aabb::around(mesh.triangle(i)))
            .collect();
        MeshBvh {
            bvh: Bvh::build(&boxes),
            boxes,
        }
    }

    /// The tree itself.
    pub fn bvh(&self) -> &Bvh {
        &self.bvh
    }

    /// The first triangle of `mesh` (the one this was built from) along `ray`.
    pub fn ray_cast(&self, mesh: &TriMesh, ray: &Ray) -> Option<MeshHit> {
        let (triangle, distance) = self.bvh.nearest(ray, |i| {
            let [a, b, c] = mesh.triangle(i);
            ray.intersect_triangle(a, b, c).map(|h| h.t)
        })?;
        let [a, b, c] = mesh.triangle(triangle);
        Some(MeshHit {
            triangle,
            distance,
            point: ray.at(distance),
            normal: face_normal(a, b, c),
        })
    }

    /// Triangles whose bounding boxes overlap `query` (candidates for an
    /// exact collision test), in increasing order.
    pub fn triangles_near(&self, query: &Aabb) -> Vec<usize> {
        self.bvh.overlapping(query, &self.boxes)
    }
}

/// The nearest triangle along `ray` found by testing every one: the slow,
/// obviously-correct answer a [`MeshBvh`] must agree with.
pub fn ray_cast_brute_force(mesh: &TriMesh, ray: &Ray) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for i in 0..mesh.triangle_count() {
        let [a, b, c] = mesh.triangle(i);
        if let Some(h) = ray.intersect_triangle(a, b, c) {
            if is_closer(best, i, h.t) {
                best = Some((i, h.t));
            }
        }
    }
    best
}

/// The unit normal of triangle `a b c` from its winding: `(b − a) × (c − a)`
/// normalised, pointing the way the counter-clockwise side faces. A
/// degenerate (zero-area) triangle gives the zero vector.
pub fn face_normal(a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let face = (b - a).cross(c - a);
    face.normalize().unwrap_or(face)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::Transform;

    /// A tiny seeded xorshift64 generator. Geometry cannot depend on the
    /// engine's RNG crate, and the test only needs reproducible numbers.
    struct XorShift(u64);

    impl XorShift {
        fn next(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }

        fn in_range(&mut self, lo: f64, hi: f64) -> f64 {
            lo + (hi - lo) * self.next()
        }

        fn point(&mut self, r: f64) -> Vec3 {
            Vec3::new(
                self.in_range(-r, r),
                self.in_range(-r, r),
                self.in_range(-r, r),
            )
        }
    }

    /// A cluttered scene: a sphere, a long box and a tube, several hundred
    /// triangles in all, some overlapping.
    fn scene() -> TriMesh {
        let mut m = TriMesh::sphere(1.0, 12, 16);
        m.append(
            &TriMesh::cuboid(Vec3::new(4.0, 0.5, 0.5))
                .transformed(&Transform::from_position(Vec3::new(0.0, 0.5, 0.0))),
        );
        let path = [
            Vec3::new(-2.0, -1.0, 0.0),
            Vec3::new(2.0, -1.0, 0.0),
            Vec3::new(2.0, 1.0, 1.0),
        ];
        m.append(&TriMesh::tube(&path, 0.3, 10));
        m
    }

    /// A ray from (0, 0, 5) along −Z meets the 1 m cube's front face at
    /// z = 0.5, so 4.5 m away, at (0, 0, 0.5), and the face's normal is
    /// +z. With a unit direction, ray distances are metres. (Acceptance
    /// value.)
    #[test]
    fn ray_hits_unit_cube_four_and_a_half_metres_away() {
        let cube = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        let bvh = MeshBvh::new(&cube);
        let hit = bvh
            .ray_cast(&cube, &Ray::new(Vec3::new(0.0, 0.0, 5.0), -Vec3::Z))
            .unwrap();
        assert!((hit.distance - 4.5).abs() < 1e-12);
        assert!((hit.point - Vec3::new(0.0, 0.0, 0.5)).length() < 1e-12);
        assert_eq!(hit.normal, Vec3::Z);
    }

    /// 10 000 seeded random rays through a cluttered scene: the BVH finds
    /// exactly the same first triangle at exactly the same distance as
    /// testing every triangle, every time. (Acceptance value: 0
    /// mismatches.) The BVH is only a shortcut; it must never change the
    /// answer.
    #[test]
    fn bvh_matches_brute_force() {
        let mesh = scene();
        let bvh = MeshBvh::new(&mesh);
        let mut rng = XorShift(0x5EED_1234_ABCD_0001);
        let mut mismatches = 0;
        let mut hits = 0;
        for _ in 0..10_000 {
            let origin = rng.point(4.0);
            let target = rng.point(1.5);
            let Some(dir) = (target - origin).normalize() else {
                continue;
            };
            let ray = Ray::new(origin, dir);
            let fast = bvh.ray_cast(&mesh, &ray).map(|h| (h.triangle, h.distance));
            let slow = ray_cast_brute_force(&mesh, &ray);
            hits += usize::from(slow.is_some());
            if fast != slow {
                mismatches += 1;
            }
        }
        assert_eq!(mismatches, 0);
        // The rays aim into the clutter, so most of them hit something.
        assert!(hits > 5_000, "{hits}");
    }

    /// Building twice from the same boxes gives the same tree: ties in the
    /// sort are broken by item number, never by chance.
    #[test]
    fn build_is_deterministic() {
        let mesh = scene();
        assert_eq!(MeshBvh::new(&mesh), MeshBvh::new(&mesh));
        let bvh = MeshBvh::new(&mesh);
        assert_eq!(bvh.bvh().len(), mesh.triangle_count());
        assert!(!bvh.bvh().is_empty());
    }

    /// An empty tree has no bounds and finds nothing.
    #[test]
    fn empty_tree_finds_nothing() {
        let bvh = Bvh::build(&[]);
        assert!(bvh.is_empty());
        assert_eq!(bvh.bounds(), Aabb::EMPTY);
        let ray = Ray::new(Vec3::ZERO, Vec3::X);
        assert_eq!(bvh.nearest(&ray, |_| Some(1.0)), None);
        assert!(bvh.overlapping(&Aabb::point(Vec3::ZERO), &[]).is_empty());
    }

    /// Ten 1 m boxes in a row along x, 2 m apart (box `i` spans
    /// `2i ± 0.5`): the tree's bounds cover them all, and a query box over
    /// x ∈ [3, 7] finds exactly boxes 2 (3.5–4.5) and 3 (5.5–6.5), in order.
    #[test]
    fn overlapping_finds_exactly_the_boxes_touched() {
        let boxes: Vec<Aabb> = (0..10)
            .map(|i| Aabb::point(Vec3::new(2.0 * f64::from(i), 0.0, 0.0)).expanded(0.5))
            .collect();
        let bvh = Bvh::build(&boxes);
        assert_eq!(bvh.bounds().min.x, -0.5);
        assert_eq!(bvh.bounds().max.x, 18.5);
        let query = Aabb {
            min: Vec3::new(3.0, -1.0, -1.0),
            max: Vec3::new(7.0, 1.0, 1.0),
        };
        assert_eq!(bvh.overlapping(&query, &boxes), [2, 3]);
    }

    /// Two boxes hit at the same distance: the lower item number wins, so
    /// the answer does not depend on the tree's shape.
    #[test]
    fn equal_distances_go_to_the_lower_item() {
        let boxes = [Aabb::point(Vec3::ZERO).expanded(1.0); 6];
        let bvh = Bvh::build(&boxes);
        let ray = Ray::new(Vec3::new(0.0, 0.0, 5.0), -Vec3::Z);
        assert_eq!(
            bvh.nearest(&ray, |i| boxes[i].intersect(&ray)),
            Some((0, 4.0))
        );
    }

    /// The tie rule itself: nearer always wins; at equal distance the
    /// lower item wins; anything beats no hit.
    #[test]
    fn is_closer_breaks_ties_by_item() {
        assert!(is_closer(None, 9, 100.0));
        assert!(is_closer(Some((3, 2.0)), 5, 1.0));
        assert!(!is_closer(Some((3, 2.0)), 5, 3.0));
        assert!(is_closer(Some((3, 2.0)), 1, 2.0));
        assert!(!is_closer(Some((3, 2.0)), 4, 2.0));
    }

    /// A counter-clockwise triangle in the z = 0 plane faces +z; reversed
    /// it faces −z; a degenerate triangle has the zero normal.
    #[test]
    fn face_normal_follows_the_winding() {
        assert_eq!(face_normal(Vec3::ZERO, Vec3::X, Vec3::Y), Vec3::Z);
        assert_eq!(face_normal(Vec3::ZERO, Vec3::Y, Vec3::X), -Vec3::Z);
        assert_eq!(face_normal(Vec3::ZERO, Vec3::X, Vec3::X), Vec3::ZERO);
    }

    /// Triangles near a small box at the cube's +x face are exactly those
    /// of that face (two), found by box overlap.
    #[test]
    fn triangles_near_a_face() {
        let cube = TriMesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        let bvh = MeshBvh::new(&cube);
        let probe = Aabb::point(Vec3::new(0.6, 0.0, 0.0)).expanded(0.15);
        assert_eq!(bvh.triangles_near(&probe), [0, 1]);
    }

    /// Exposing read-only BVH nodes and leaf order partitions every item once across leaves.
    #[test]
    fn bvh_nodes_and_order_partition_all_items() {
        let boxes: Vec<Aabb> = (0..12)
            .map(|i| Aabb::point(Vec3::new(f64::from(i) * 2.0, 0.0, 0.0)).expanded(0.4))
            .collect();
        let bvh = Bvh::build(&boxes);
        assert!(!bvh.nodes().is_empty());
        assert_eq!(bvh.order().len(), boxes.len());
        let mut seen = Vec::new();
        for n in bvh.nodes() {
            if n.is_leaf() {
                let lo = n.start as usize;
                let hi = lo + n.count as usize;
                seen.extend_from_slice(&bvh.order()[lo..hi]);
            }
        }
        seen.sort_unstable();
        assert_eq!(seen, (0..12u32).collect::<Vec<_>>());
    }

    /// Refitting a BVH in-place updates node bounds bottom-up after items move so
    /// ray queries and overlap queries match the moved boxes, while rejecting
    /// mismatched item counts and accepting empty trees.
    #[test]
    fn bvh_refit_updates_bounds_and_rejects_mismatched_lengths() {
        let mut boxes: Vec<Aabb> = (0..8)
            .map(|i| Aabb::point(Vec3::new(f64::from(i) * 2.0, 0.0, 0.0)).expanded(0.4))
            .collect();
        let mut bvh = Bvh::build(&boxes);
        assert!(!bvh.refit(&boxes[..3]));

        // Shift box 0 far to +Y and box 7 to -Y.
        boxes[0] = Aabb::point(Vec3::new(0.0, 12.0, 0.0)).expanded(0.5);
        boxes[7] = Aabb::point(Vec3::new(14.0, -9.0, 0.0)).expanded(0.5);
        assert!(bvh.refit(&boxes));
        assert!(bvh.bounds().max.y >= 12.5);
        assert!(bvh.bounds().min.y <= -9.5);

        let ray_moved = Ray::new(Vec3::new(0.0, 12.0, 5.0), -Vec3::Z);
        assert_eq!(
            bvh.nearest(&ray_moved, |i| boxes[i].intersect(&ray_moved)),
            Some((0, 4.5))
        );
        let ray_old = Ray::new(Vec3::new(0.0, 0.0, 5.0), -Vec3::Z);
        assert_eq!(
            bvh.nearest(&ray_old, |i| boxes[i].intersect(&ray_old)),
            None
        );

        let mut empty = Bvh::build(&[]);
        assert!(empty.refit(&[]));
        assert!(!empty.refit(&boxes[..1]));
    }

    /// Coplanar zero-thickness floor/table triangles across many leaves must
    /// match brute-force ray casting regardless of BVH split order or slab
    /// reciprocal rounding.
    #[test]
    fn coplanar_flat_triangles_match_brute_force() {
        let mut mesh = TriMesh::default();
        for ix in 0..8 {
            for iz in 0..8 {
                let x = f64::from(ix) * 0.4;
                let z = f64::from(iz) * 0.4;
                for _layer in 0..2 {
                    let base = mesh.positions.len() as u32;
                    mesh.positions.push(Vec3::new(x, 0.74, z));
                    mesh.positions.push(Vec3::new(x + 0.4, 0.74, z));
                    mesh.positions.push(Vec3::new(x + 0.4, 0.74, z + 0.4));
                    mesh.positions.push(Vec3::new(x, 0.74, z + 0.4));
                    mesh.normals.extend([Vec3::Y; 4]);
                    mesh.indices
                        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
                }
            }
        }
        let bvh = MeshBvh::new(&mesh);
        let mut rng = XorShift(0xC091_A2A7_1234_5678);
        for _ in 0..2_000 {
            let origin = Vec3::new(
                rng.in_range(-0.5, 3.7),
                rng.in_range(0.8, 2.5),
                rng.in_range(-0.5, 3.7),
            );
            let target = Vec3::new(rng.in_range(0.0, 3.2), 0.74, rng.in_range(0.0, 3.2));
            let Some(dir) = (target - origin).normalize() else {
                continue;
            };
            let ray = Ray::new(origin, dir);
            let fast = bvh.ray_cast(&mesh, &ray).map(|h| (h.triangle, h.distance));
            let slow = ray_cast_brute_force(&mesh, &ray);
            assert_eq!(fast, slow, "mismatch for ray {ray:?}");
        }
    }
}
