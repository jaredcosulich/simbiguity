//! Ray-sampling, lightweight proxy BVH, and traffic-distance helpers for
//! scene-wide lived-in wear bakes.

use alloc::vec::Vec;

#[cfg(target_arch = "wasm32")]
use simbiguity_geometry::Ray;
use simbiguity_geometry::{Aabb, Bvh, Opening, Wall};
use simbiguity_math::{clamp_f64, float, Vec3};

use crate::pathtrace::cosine_direction_uv;
use crate::probes::EPSILON;
use crate::scene::{NodeId, Scene};
use crate::trace::scene::TraceScene;

/// Short-range hemisphere AO ray count per vertex during [`super::bake_scene_wear`].
pub(super) const AO_RAYS: usize = 3;
/// Short-range AO ray reach in metres (catches corners, wall-floor crevices, and furniture recesses).
const AO_RADIUS_M: f64 = 0.25;
/// Cosine-weighted hemisphere daylight ray count per vertex for open-sky queries.
const DAYLIGHT_RAYS: usize = 16;

/// Minimal ray-occlusion interface shared between [`TraceScene`] (public
/// daylight queries) and [`WearBvh`] (fast scene-wide wear baking).
pub(super) trait Occluder {
    fn occluded(&self, origin: Vec3, dir: Vec3, max_t: f64) -> bool;
}

impl Occluder for TraceScene {
    #[inline]
    fn occluded(&self, origin: Vec3, dir: Vec3, max_t: f64) -> bool {
        TraceScene::occluded(self, origin, dir, max_t)
    }
}

/// Compact world-space AABB BVH built solely for wear AO and window
/// visibility queries (no BSDFs, tangents, light packing, or refit metadata).
pub(super) struct WearBvh {
    bvh: Bvh,
    boxes: Vec<Aabb>,
}

impl WearBvh {
    #[inline(never)]
    pub(super) fn from_scene(scene: &Scene) -> WearBvh {
        let mut boxes = Vec::new();
        for ni in 0..scene.nodes.len() {
            if !super::is_wear_node(scene, ni)
                || scene.dynamic_meshes.contains(&scene.nodes[ni].mesh)
            {
                continue;
            }
            boxes.push(scene.world_bounds(NodeId(ni)));
        }
        WearBvh {
            bvh: Bvh::build(&boxes),
            boxes,
        }
    }
}

impl Occluder for WearBvh {
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn occluded(&self, origin: Vec3, dir: Vec3, max_t: f64) -> bool {
        let nodes = self.bvh.nodes();
        if max_t <= EPSILON || nodes.is_empty() {
            return false;
        }
        // Native builds precompute inverse ray direction once per ray to avoid
        // repeated f64 divisions across BVH traversal; wasm32 reuses
        // `Aabb::intersect` so the bridge binary stays within its size budget.
        #[cfg(not(target_arch = "wasm32"))]
        let inv = Vec3::new(
            if dir.x == 0.0 { 0.0 } else { 1.0 / dir.x },
            if dir.y == 0.0 { 0.0 } else { 1.0 / dir.y },
            if dir.z == 0.0 { 0.0 } else { 1.0 / dir.z },
        );
        #[cfg(not(target_arch = "wasm32"))]
        let hit_box = |b: &Aabb| -> Option<f64> {
            let mut t_near = 0.0f64;
            let mut t_far = max_t;
            for (ov, dv, iv, lo, hi) in [
                (origin.x, dir.x, inv.x, b.min.x, b.max.x),
                (origin.y, dir.y, inv.y, b.min.y, b.max.y),
                (origin.z, dir.z, inv.z, b.min.z, b.max.z),
            ] {
                if dv == 0.0 {
                    if ov < lo || ov > hi {
                        return None;
                    }
                    continue;
                }
                let t0 = (lo - ov) * iv;
                let t1 = (hi - ov) * iv;
                let (a, c) = if t0 < t1 { (t0, t1) } else { (t1, t0) };
                if a > t_near {
                    t_near = a;
                }
                if c < t_far {
                    t_far = c;
                }
                if t_near > t_far {
                    return None;
                }
            }
            Some(t_near)
        };
        #[cfg(target_arch = "wasm32")]
        let ray = Ray::new(origin, dir);
        #[cfg(target_arch = "wasm32")]
        let hit_box = |b: &Aabb| -> Option<f64> { b.intersect(&ray).filter(|&t| t <= max_t) };

        if hit_box(&nodes[0].bounds).is_none() {
            return false;
        }
        let order = self.bvh.order();
        let mut stack = [0u32; 64];
        let mut sp = 1usize;
        while sp > 0 {
            sp -= 1;
            let Some(&node) = nodes.get(stack[sp] as usize) else {
                continue;
            };
            if node.count == 0 {
                for child in [node.start, node.right] {
                    if let Some(cn) = nodes.get(child as usize) {
                        if hit_box(&cn.bounds).is_some() && sp < 64 {
                            stack[sp] = child;
                            sp += 1;
                        }
                    }
                }
            } else {
                let s = node.start as usize;
                let e = (s + node.count as usize).min(order.len());
                for &item in &order[s..e] {
                    if let Some(b) = self.boxes.get(item as usize) {
                        if let Some(t) = hit_box(b) {
                            if t > EPSILON && t < max_t {
                                return true;
                            }
                        }
                    }
                }
            }
        }
        false
    }
}

/// Deterministic 2D Halton-like radical-inverse / golden-ratio quasi-random pair
/// for hemisphere sampling (`u1, u2 ∈ (0, 1)`).
#[inline]
pub(super) fn hemisphere_uv(idx: usize, count: usize, hash: u64) -> (f64, f64) {
    let shift1 = ((hash & 0xffff_ffff) as f64) * (1.0 / 4_294_967_296.0);
    let shift2 = (((hash >> 32) & 0xffff_ffff) as f64) * (1.0 / 4_294_967_296.0);
    let u1 = ((idx as f64 + 0.5) / (count as f64) + shift1) % 1.0;
    let u2 = ((idx as f64) * 0.618_033_988_749_895 + shift2) % 1.0;
    (
        clamp_f64(u1, 1e-6, 1.0 - 1e-6),
        clamp_f64(u2, 1e-6, 1.0 - 1e-6),
    )
}

/// Deterministic FNV-1a mixer for per-vertex ray rotation.
#[inline]
pub(super) fn vertex_hash(seed: u64, node_idx: usize, vert_idx: usize) -> u64 {
    let mut h = seed ^ 0xcbf2_9ce4_8422_2325;
    h ^= node_idx as u64;
    h = h.wrapping_mul(0x0000_0100_0000_01b3);
    h ^= vert_idx as u64;
    h = h.wrapping_mul(0x0000_0100_0000_01b3);
    h ^ (h >> 33)
}

/// World-space rectangle of a window [`Opening`] on a wall of `room`.
#[derive(Debug, Clone, Copy)]
pub(super) struct WindowRect {
    origin: Vec3,
    du: Vec3,
    dv: Vec3,
    normal: Vec3,
    area: f64,
}

impl WindowRect {
    pub(super) fn from_opening(o: &Opening, room: &Aabb) -> WindowRect {
        let (x0, z0, along, normal) = match o.wall {
            Wall::MinusX => (
                room.min.x,
                0.5 * (room.min.z + room.max.z),
                Vec3::Z,
                -Vec3::X,
            ),
            Wall::PlusX => (
                room.max.x,
                0.5 * (room.min.z + room.max.z),
                Vec3::Z,
                Vec3::X,
            ),
            Wall::MinusZ => (
                0.5 * (room.min.x + room.max.x),
                room.min.z,
                Vec3::X,
                -Vec3::Z,
            ),
            Wall::PlusZ => (
                0.5 * (room.min.x + room.max.x),
                room.max.z,
                Vec3::X,
                Vec3::Z,
            ),
        };
        let origin = Vec3::new(x0, room.min.y + o.bottom, z0) + along * (o.centre - o.width * 0.5);
        WindowRect {
            origin,
            du: along * o.width,
            dv: Vec3::Y * o.height,
            normal,
            area: o.width.max(0.0) * o.height.max(0.0),
        }
    }

    /// Direct stratified analytical solid-angle daylight factor through this
    /// window rectangle (`∫ (cos θ_s · cos θ_w / (π r²)) dA`). Uses 2×2
    /// stratification when `high_res` is `true` (e.g. fabrics/curtains) and
    /// 1×1 centre sampling otherwise.
    pub(super) fn daylight_form_factor<O: Occluder>(
        &self,
        occ: &O,
        origin: Vec3,
        n: Vec3,
        high_res: bool,
    ) -> f64 {
        if self.area <= 1e-12 || (self.origin - origin).dot(self.normal) <= 0.02 {
            return 0.0;
        }
        let grid = if high_res { 2usize } else { 1usize };
        let inv_g = 1.0 / (grid as f64);
        let sub_area = self.area * (inv_g * inv_g) / core::f64::consts::PI;
        let mut sum = 0.0;
        for iu in 0..grid {
            let u = (iu as f64 + 0.5) * inv_g;
            for iv in 0..grid {
                let v = (iv as f64 + 0.5) * inv_g;
                let to_w = (self.origin + self.du * u + self.dv * v) - origin;
                let d2 = to_w.length_squared();
                if d2 <= 1e-6 {
                    continue;
                }
                let dist = float::sqrt(d2);
                let dir = to_w * (1.0 / dist);
                let cos_s = n.dot(dir);
                let cos_w = dir.dot(self.normal);
                if cos_s <= 1e-4 || cos_w <= 1e-4 {
                    continue;
                }
                let check_t = dist - 0.12;
                if check_t <= 1e-3 || !occ.occluded(origin, dir, check_t) {
                    sum += cos_s * cos_w * sub_area / d2;
                }
            }
        }
        sum
    }
}

/// Cosine-weighted daylight factor (`0..=1`) at `(pos, normal)`: the fraction
/// of cosine-weighted hemisphere rays that reach open sky (when `windows` is
/// empty) or exit unoccluded through one of `windows` on `room`.
pub fn compute_daylight_factor(
    trace: &TraceScene,
    pos: Vec3,
    normal: Vec3,
    windows: &[Opening],
    room: &Aabb,
    seed: u64,
) -> f64 {
    let Some(n) = normal.normalize() else {
        return 0.0;
    };
    if windows.is_empty() {
        let origin = pos + n * 1.5e-3;
        let mut hits = 0usize;
        for k in 0..DAYLIGHT_RAYS {
            let (u1, u2) = hemisphere_uv(k, DAYLIGHT_RAYS, seed ^ 0x9e37_79b9_7f4a_7c15);
            let dir = cosine_direction_uv(n, u1, u2);
            if !trace.occluded(origin, dir, 1e6) {
                hits += 1;
            }
        }
        return (hits as f64) / (DAYLIGHT_RAYS as f64);
    }
    let rects: Vec<WindowRect> = windows
        .iter()
        .map(|o| WindowRect::from_opening(o, room))
        .collect();
    compute_daylight_factor_rects(trace, pos, n, &rects, true)
}

pub(super) fn compute_daylight_factor_rects<O: Occluder>(
    occ: &O,
    pos: Vec3,
    n: Vec3,
    rects: &[WindowRect],
    high_res: bool,
) -> f64 {
    if rects.is_empty() {
        return 0.0;
    }
    let origin = pos + n * 1.5e-3;
    let mut sum = 0.0;
    for r in rects {
        sum += r.daylight_form_factor(occ, origin, n, high_res);
    }
    clamp_f64(sum, 0.0, 1.0)
}

pub(super) fn compute_vertex_ao<O: Occluder>(occ: &O, pos: Vec3, n: Vec3, hash: u64) -> f64 {
    let origin = pos + n * 1.5e-3;
    let mut open = 0usize;
    for k in 0..AO_RAYS {
        let (u1, u2) = hemisphere_uv(k, AO_RAYS, hash);
        let dir = cosine_direction_uv(n, u1, u2);
        if !occ.occluded(origin, dir, AO_RADIUS_M) {
            open += 1;
        }
    }
    (open as f64) / (AO_RAYS as f64)
}

#[inline]
fn dist2_to_segment_2d(px: f64, pz: f64, a: [f64; 2], b: [f64; 2]) -> f64 {
    let abx = b[0] - a[0];
    let abz = b[1] - a[1];
    let len2 = abx * abx + abz * abz;
    let t = if len2 <= 1e-18 {
        0.0
    } else {
        clamp_f64(((px - a[0]) * abx + (pz - a[1]) * abz) / len2, 0.0, 1.0)
    };
    let dx = px - (a[0] + t * abx);
    let dz = pz - (a[1] + t * abz);
    dx * dx + dz * dz
}

/// Shortest horizontal distance in metres from `(x, z)` to any polyline in `traffic`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn min_traffic_distance(x: f64, z: f64, traffic: &[Vec<[f64; 2]>]) -> f64 {
    let mut best2 = f64::INFINITY;
    for poly in traffic {
        for pair in poly.windows(2) {
            let d2 = dist2_to_segment_2d(x, z, pair[0], pair[1]);
            if d2 < best2 {
                best2 = d2;
            }
        }
    }
    if best2.is_finite() {
        float::sqrt(best2)
    } else {
        10.0
    }
}
