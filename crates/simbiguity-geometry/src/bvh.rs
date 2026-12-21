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
//! nodes); [`MeshBvh`] wraps one around a [`crate::TriMesh`]'s triangles for
//! physics colliders and sound occlusion.

use alloc::vec::Vec;

use simbiguity_math::Vec3;

use crate::aabb::Aabb;

mod build;
mod mesh;
mod query;

pub use mesh::{face_normal, ray_cast_brute_force, MeshBvh, MeshHit};
pub use query::is_closer;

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
    pub(super) nodes: Vec<BvhNode>,
    /// Item numbers in leaf order.
    pub(super) order: Vec<u32>,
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
            self.recompute_node_bounds(i, boxes);
        }
        true
    }

    /// Recomputes bounding boxes only for the BVH node indices listed in
    /// `dirty_nodes`, which must be ordered so children precede their parents
    /// (e.g. sorted in descending node-index order, because `split` pushes
    /// each parent before its children).
    ///
    /// Returns `false` (leaving the tree unchanged) when `boxes.len()` does
    /// not match [`Self::len`] or any index in `dirty_nodes` is out of range.
    pub fn refit_nodes_descending(&mut self, dirty_nodes: &[u32], boxes: &[Aabb]) -> bool {
        if boxes.len() != self.order.len() {
            return false;
        }
        let n_nodes = self.nodes.len();
        if dirty_nodes.iter().any(|&idx| (idx as usize) >= n_nodes) {
            return false;
        }
        for &idx in dirty_nodes {
            self.recompute_node_bounds(idx as usize, boxes);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ray::Ray;
    use crate::transform::Transform;
    use crate::trimesh::TriMesh;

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

    /// Partial dirty-node refit (`refit_nodes_descending`) updates only the
    /// listed leaf and its ancestors to match a full `refit`, rejects length
    /// mismatches and out-of-range indices, and accepts empty dirty lists.
    #[test]
    fn bvh_refit_nodes_descending_matches_full_refit_and_guards_bounds() {
        let mut boxes: Vec<Aabb> = (0..16)
            .map(|i| Aabb::point(Vec3::new(f64::from(i) * 2.0, 0.0, 0.0)).expanded(0.4))
            .collect();
        let mut partial = Bvh::build(&boxes);
        let mut full = partial.clone();

        // Reject mismatched box slice and out-of-range node indices.
        assert!(!partial.refit_nodes_descending(&[0], &boxes[..4]));
        assert!(!partial.refit_nodes_descending(&[partial.nodes().len() as u32], &boxes));
        assert!(partial.refit_nodes_descending(&[], &boxes));
        assert_eq!(partial, full);

        // Build parent pointers and find the ancestor chain for moved box 3.
        let mut parents = alloc::vec![u32::MAX; partial.nodes().len()];
        let mut leaf_for_3 = u32::MAX;
        for (idx, node) in partial.nodes().iter().enumerate() {
            if node.is_leaf() {
                let s = node.start as usize;
                let e = s + node.count as usize;
                if partial.order()[s..e].contains(&3) {
                    leaf_for_3 = idx as u32;
                }
            } else {
                parents[node.start as usize] = idx as u32;
                parents[node.right as usize] = idx as u32;
            }
        }
        let mut dirty = Vec::new();
        let mut cur = leaf_for_3;
        while cur != u32::MAX {
            dirty.push(cur);
            cur = parents[cur as usize];
        }
        dirty.sort_unstable_by(|a, b| b.cmp(a));

        boxes[3] = Aabb::point(Vec3::new(6.0, 14.0, -3.0)).expanded(0.6);
        assert!(partial.refit_nodes_descending(&dirty, &boxes));
        assert!(full.refit(&boxes));
        assert_eq!(partial, full);

        let ray = Ray::new(Vec3::new(6.0, 14.0, 4.0), -Vec3::Z);
        assert_eq!(
            partial.nearest(&ray, |i| boxes[i].intersect(&ray)),
            Some((3, 6.4))
        );
    }
}
