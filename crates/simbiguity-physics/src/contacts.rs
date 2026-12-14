//! Contact manifolds: *where* two convex shapes touch, not just whether.
//!
//! A box resting on a table touches it along a whole face. If the solver
//! only knew one point of that face, the box would teeter around it. So a
//! collision produces a **manifold**: one shared normal and up to four
//! contact points spread over the touching area, each with its own
//! separation (negative when the surfaces overlap).
//!
//! ## Shapes as a core plus a radius
//!
//! Every shape is a [`ConvexCore`]: a handful of points whose convex hull
//! is the "core", inflated by a radius. A sphere is one point plus its
//! radius; a capsule is a segment plus its radius; a box, a convex hull or
//! a triangle of the room is its corners with radius zero. One routine then
//! collides any pair.
//!
//! ## Building a manifold
//!
//! 1. [`crate::gjk::proximity`] finds the closest points of the two cores
//!    (or their penetration) and from them the contact **normal** `n`,
//!    pointing from A to B.
//! 2. Each shape's *feature* facing the other is the set of its corners
//!    within [`FEATURE_TOLERANCE`] of its extreme along `n`: a face (a
//!    polygon), an edge (a segment) or a corner (a point).
//! 3. Both features are flattened onto the plane across `n` and **clipped**
//!    against each other (Sutherland–Hodgman for two polygons). Every
//!    corner of the overlap is a contact point; its separation is the gap
//!    between the two features measured along `n` at that spot.
//! 4. More than four points are cut back to the four that span the
//!    largest area, starting from the deepest.
//!
//! Points a little *apart* (up to a margin) are kept on purpose: the
//! solver treats them as *speculative* contacts that only stop the shapes
//! closing the gap faster than it can be closed in one step.

use alloc::vec::Vec;

use simbiguity_math::vec::Vec2;
use simbiguity_math::Vec3;

use crate::gjk::{proximity, support, Proximity};

/// Corners within this distance (metres) of a shape's extreme along the
/// contact normal count as part of its touching feature. A box tilted so
/// one edge is 1 cm up still rests on its whole face.
pub const FEATURE_TOLERANCE: f64 = 0.01;

/// The most points a manifold keeps: four spread corners hold a face
/// steady, and more add work without adding support.
pub const MAX_MANIFOLD_POINTS: usize = 4;

/// Contact points closer than this (metres) are the same point.
const DUPLICATE_DISTANCE: f64 = 1e-6;

/// A convex shape for collision: the convex hull of `points` (world
/// space), inflated by `radius`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConvexCore {
    /// The core's corners (one for a sphere, two for a capsule).
    pub points: Vec<Vec3>,
    /// How far the surface sits outside the core, metres.
    pub radius: f64,
}

impl ConvexCore {
    /// The average of the corners (inside the core).
    pub fn centre(&self) -> Vec3 {
        let mut c = Vec3::ZERO;
        for &p in &self.points {
            c += p;
        }
        c * (1.0 / self.points.len().max(1) as f64)
    }
}

/// One contact point of a manifold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ManifoldPoint {
    /// Halfway between the two surfaces, world space.
    pub point: Vec3,
    /// Gap between the surfaces along the normal, metres: negative when
    /// they overlap.
    pub separation: f64,
}

/// Where two shapes touch: a normal from A toward B and up to
/// [`MAX_MANIFOLD_POINTS`] points.
#[derive(Debug, Clone, PartialEq)]
pub struct Manifold {
    /// Unit normal from A toward B.
    pub normal: Vec3,
    /// The contact points.
    pub points: Vec<ManifoldPoint>,
}

/// The manifold between `a` and `b` if their surfaces come within
/// `margin` metres, else `None`.
pub fn collide(a: &ConvexCore, b: &ConvexCore, margin: f64) -> Option<Manifold> {
    let (normal, separation, on_a, on_b) = match proximity(&a.points, &b.points) {
        Proximity::Separated {
            distance,
            on_a,
            on_b,
        } => (
            (on_b - on_a) * (1.0 / distance),
            distance - a.radius - b.radius,
            on_a,
            on_b,
        ),
        Proximity::Overlapping {
            normal,
            depth,
            on_a,
            on_b,
        } => (normal, -depth - a.radius - b.radius, on_a, on_b),
    };
    if separation > margin {
        return None;
    }
    manifold_along(a, b, normal, separation, on_a, on_b, margin, true)
}

/// The manifold between `a` and `b` along a normal chosen in advance
/// (unit, from A toward B), if their surfaces come within `margin` metres
/// measured along it.
///
/// Used to keep a contact on the side it started on. A key resting on a
/// 0.4 mm sheet that is pressed 0.3 mm into it is nearer the sheet's
/// *bottom* face than its top, so the shortest way out is down, through
/// the paper. Measured along last step's normal instead, the key is still
/// just 0.3 mm too low and is pushed back up.
pub fn collide_along(
    a: &ConvexCore,
    b: &ConvexCore,
    normal: Vec3,
    margin: f64,
) -> Option<Manifold> {
    let top_a = support(&a.points, normal);
    let bottom_b = support(&b.points, -normal);
    let separation = (bottom_b - top_a).dot(normal) - a.radius - b.radius;
    if separation > margin {
        return None;
    }
    manifold_along(a, b, normal, separation, top_a, bottom_b, margin, true)
}

/// The manifold between a static triangle `tri` (whose winding gives the
/// unit `face_normal`) and a body `body`, with the normal pointing from
/// the triangle toward the body.
///
/// A triangle is one-sided: a body behind it is ignored. When the body
/// rests on the face, the face normal is used, so a box sliding over a
/// floor made of many triangles never catches on the edges between them.
/// Otherwise (a body striking a corner or rim) the closest-point normal is
/// used, unless it leans within about 25° of the face normal: that case is
/// a body near a seam between flat triangles, which the face test of the
/// neighbouring triangle already covers.
pub fn collide_triangle(
    tri: [Vec3; 3],
    face_normal: Vec3,
    body: &ConvexCore,
    margin: f64,
) -> Option<Manifold> {
    let plane = face_normal.dot(tri[0]);
    if face_normal.dot(body.centre()) - plane < 0.0 {
        return None; // behind the triangle
    }
    let core = ConvexCore {
        points: alloc::vec![tri[0], tri[1], tri[2]],
        radius: 0.0,
    };
    let lowest = body
        .points
        .iter()
        .map(|p| p.dot(face_normal))
        .fold(f64::INFINITY, f64::min);
    let separation = lowest - body.radius - plane;
    if separation > margin {
        return None;
    }
    if let Some(m) = manifold_along(
        &core,
        body,
        face_normal,
        separation,
        Vec3::ZERO,
        Vec3::ZERO,
        margin,
        false,
    ) {
        return Some(m);
    }
    let m = collide(&core, body, margin)?;
    let along = m.normal.dot(face_normal);
    if along <= 0.0 || along > 0.9 {
        return None;
    }
    Some(m)
}

/// The manifold between the half-space below the plane `normal · x =
/// offset` (solid on the side opposite `normal`) and `body`, with the
/// normal pointing out of the solid. This is the infinite ground.
pub fn collide_half_space(
    normal: Vec3,
    offset: f64,
    body: &ConvexCore,
    margin: f64,
) -> Option<Manifold> {
    let (lowest, highest) = extent_along(&body.points, normal);
    if lowest - body.radius - offset > margin {
        return None;
    }
    // As in a feature: a solid thinner than the tolerance (a sheet lying
    // on the floor) must not count its top face as touching.
    let tolerance = thin_tolerance(body.points.len(), highest - lowest);
    let mut points = Vec::new();
    for &p in &body.points {
        let h = p.dot(normal);
        if h > lowest + tolerance {
            continue;
        }
        let separation = h - body.radius - offset;
        if separation > margin {
            continue;
        }
        let surface = p - normal * body.radius;
        points.push(ManifoldPoint {
            point: surface - normal * (separation * 0.5),
            separation,
        });
    }
    if points.is_empty() {
        return None;
    }
    let (t1, t2) = tangent_basis(normal);
    Some(Manifold {
        normal,
        points: reduce(points, t1, t2),
    })
}

/// The lowest and highest of `points` measured along `n`: `(min, max)` of
/// `p · n`. Their difference is how thick the shape is in that direction.
/// An empty list gives `(+∞, −∞)`.
pub fn extent_along(points: &[Vec3], n: Vec3) -> (f64, f64) {
    points
        .iter()
        .map(|p| p.dot(n))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), h| {
            (lo.min(h), hi.max(h))
        })
}

/// How close (metres) a corner must be to a shape's extreme to count as
/// part of its touching face, for a shape of `corners` corners that is
/// `thickness` metres thick along the normal.
///
/// Usually [`FEATURE_TOLERANCE`], so a slightly tilted box still rests on
/// its whole face. But a solid (four or more corners) thinner than that,
/// such as a sheet of paper or a coin, would then count its *far* face as
/// touching too, and the contact would measure to the wrong side of the
/// sheet. So for a solid the tolerance is at most half its thickness: the
/// near face counts, the far face never does. A point, segment or
/// triangle (fewer than four corners) has no far face to confuse.
pub fn thin_tolerance(corners: usize, thickness: f64) -> f64 {
    if corners >= 4 {
        FEATURE_TOLERANCE.min(0.5 * thickness)
    } else {
        FEATURE_TOLERANCE
    }
}

/// Two unit vectors at right angles to unit `n` and to each other.
pub fn tangent_basis(n: Vec3) -> (Vec3, Vec3) {
    let helper = if n.x.abs() < 0.57 {
        Vec3::X
    } else if n.y.abs() < 0.57 {
        Vec3::Y
    } else {
        Vec3::Z
    };
    let t1 = n.cross(helper).normalize().unwrap_or(Vec3::X);
    let t2 = n.cross(t1);
    (t1, t2)
}

/// A shape's touching feature, flattened onto the contact plane: its
/// corners in order around the flattened outline, each with its height
/// along the normal.
struct Feature {
    flat: Vec<Vec2>,
    height: Vec<f64>,
    /// For a face: a normal of its plane, to read heights between corners.
    plane: Option<(Vec3, Vec3)>,
}

impl Feature {
    /// The corners of `points` within [`FEATURE_TOLERANCE`] of the
    /// extreme along `n` (the top if `top`, else the bottom).
    ///
    /// A solid thinner than that tolerance (a sheet of paper, a coin, a
    /// key) would count its far face as touching too, and the contact
    /// would measure to the wrong side of the sheet. So for a solid (four
    /// or more corners) the tolerance is at most half its thickness along
    /// `n`: the near face counts, the far face never does.
    fn new(points: &[Vec3], n: Vec3, t1: Vec3, t2: Vec3, top: bool) -> Feature {
        let sign = if top { 1.0 } else { -1.0 };
        let (far, extreme) = extent_along(points, n * sign);
        let tolerance = thin_tolerance(points.len(), extreme - far);
        let near: Vec<Vec3> = points
            .iter()
            .copied()
            .filter(|p| sign * p.dot(n) >= extreme - tolerance)
            .collect();
        let order = convex_hull_2d(&near.iter().map(|p| flat(*p, t1, t2)).collect::<Vec<_>>());
        let corners: Vec<Vec3> = order.iter().map(|&i| near[i]).collect();
        let plane = if corners.len() >= 3 {
            newell(&corners).map(|m| (m, corners[0]))
        } else {
            None
        };
        Feature {
            flat: corners.iter().map(|p| flat(*p, t1, t2)).collect(),
            height: corners.iter().map(|p| p.dot(n)).collect(),
            plane,
        }
    }

    /// The feature's height along `n` above flat point `q`.
    fn height_at(&self, q: Vec2, n: Vec3, t1: Vec3, t2: Vec3) -> f64 {
        match self.flat.len() {
            0 => 0.0,
            1 => self.height[0],
            2 => {
                let d = self.flat[1] - self.flat[0];
                let len2 = d.dot(d);
                let t = if len2 > 1e-30 {
                    ((q - self.flat[0]).dot(d) / len2).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                self.height[0] + (self.height[1] - self.height[0]) * t
            }
            _ => {
                if let Some((m, p0)) = self.plane {
                    let mn = m.dot(n);
                    if mn.abs() > 1e-9 {
                        let on_plane = t1 * q.x + t2 * q.y;
                        return (m.dot(p0) - m.dot(on_plane)) / mn;
                    }
                }
                self.height.iter().sum::<f64>() / self.height.len() as f64
            }
        }
    }
}

fn flat(p: Vec3, t1: Vec3, t2: Vec3) -> Vec2 {
    Vec2::new(p.dot(t1), p.dot(t2))
}

/// The normal of a flat polygon by Newell's method (robust even when
/// three corners are nearly in a line).
fn newell(corners: &[Vec3]) -> Option<Vec3> {
    let mut m = Vec3::ZERO;
    for i in 0..corners.len() {
        let a = corners[i];
        let b = corners[(i + 1) % corners.len()];
        m.x += (a.y - b.y) * (a.z + b.z);
        m.y += (a.z - b.z) * (a.x + b.x);
        m.z += (a.x - b.x) * (a.y + b.y);
    }
    m.normalize()
}

/// Indices of `pts` on their convex hull, counter-clockwise, by Andrew's
/// monotone chain. Repeated and collinear points are dropped, so a line
/// of points gives its two ends and one point gives itself.
fn convex_hull_2d(pts: &[Vec2]) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..pts.len()).collect();
    simbiguity_core::sort::insertion_sort_by(&mut idx, |&i, &j| {
        let (a, b) = (pts[i], pts[j]);
        a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
    });
    idx.dedup_by(|i, j| (pts[*i] - pts[*j]).dot(pts[*i] - pts[*j]) < 1e-18);
    if idx.len() < 3 {
        return idx;
    }
    let cross = |o: Vec2, a: Vec2, b: Vec2| (a - o).perp_dot(b - o);
    let mut hull: Vec<usize> = Vec::with_capacity(idx.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let iter: Vec<usize> = if pass == 0 {
            idx.clone()
        } else {
            idx.iter().rev().copied().collect()
        };
        for i in iter {
            while hull.len() >= start + 2 {
                let a = pts[hull[hull.len() - 2]];
                let b = pts[hull[hull.len() - 1]];
                if cross(a, b, pts[i]) <= 1e-12 {
                    hull.pop();
                } else {
                    break;
                }
            }
            hull.push(i);
        }
        hull.pop();
    }
    if hull.len() < 2 {
        // Everything collinear collapsed: keep the two ends.
        return alloc::vec![idx[0], idx[idx.len() - 1]];
    }
    hull
}

/// The flat points where the features overlap (empty if they do not).
fn clip(a: &Feature, b: &Feature) -> Vec<Vec2> {
    match (a.flat.len(), b.flat.len()) {
        (na, nb) if na >= 3 && nb >= 3 => clip_polygons(&b.flat, &a.flat),
        (na, 2) if na >= 3 => clip_segment(b.flat[0], b.flat[1], &a.flat),
        (2, nb) if nb >= 3 => clip_segment(a.flat[0], a.flat[1], &b.flat),
        (na, 1) if na >= 3 => keep_inside(b.flat[0], &a.flat),
        (1, nb) if nb >= 3 => keep_inside(a.flat[0], &b.flat),
        (2, 2) => clip_parallel_segments(a.flat[0], a.flat[1], b.flat[0], b.flat[1]),
        _ => Vec::new(),
    }
}

/// Slack, metres, when deciding whether a point is inside an outline.
const INSIDE_SLACK: f64 = 1e-9;

fn inside(edge_a: Vec2, edge_b: Vec2, q: Vec2) -> f64 {
    let e = edge_b - edge_a;
    let len = e.dot(e).max(1e-300);
    e.perp_dot(q - edge_a) / simbiguity_math::float::sqrt(len)
}

/// Sutherland–Hodgman: `subject` clipped to the convex, counter-clockwise
/// `clipper`.
fn clip_polygons(subject: &[Vec2], clipper: &[Vec2]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = subject.to_vec();
    for i in 0..clipper.len() {
        if out.is_empty() {
            break;
        }
        let (ea, eb) = (clipper[i], clipper[(i + 1) % clipper.len()]);
        let input = core::mem::take(&mut out);
        for j in 0..input.len() {
            let p = input[j];
            let q = input[(j + 1) % input.len()];
            let dp = inside(ea, eb, p);
            let dq = inside(ea, eb, q);
            if dp >= -INSIDE_SLACK {
                out.push(p);
            }
            if (dp >= -INSIDE_SLACK) != (dq >= -INSIDE_SLACK) {
                let t = dp / (dp - dq);
                out.push(p + (q - p) * t);
            }
        }
    }
    out
}

/// The part of segment `p`–`q` inside the convex polygon (Cyrus–Beck).
fn clip_segment(p: Vec2, q: Vec2, poly: &[Vec2]) -> Vec<Vec2> {
    let (mut t0, mut t1) = (0.0_f64, 1.0_f64);
    for i in 0..poly.len() {
        let (ea, eb) = (poly[i], poly[(i + 1) % poly.len()]);
        let dp = inside(ea, eb, p);
        let dq = inside(ea, eb, q);
        if dp < -INSIDE_SLACK && dq < -INSIDE_SLACK {
            return Vec::new();
        }
        if dp < -INSIDE_SLACK {
            t0 = t0.max(dp / (dp - dq));
        } else if dq < -INSIDE_SLACK {
            t1 = t1.min(dp / (dp - dq));
        }
    }
    if t0 > t1 {
        return Vec::new();
    }
    let a = p + (q - p) * t0;
    let b = p + (q - p) * t1;
    if (b - a).dot(b - a) < 1e-18 {
        alloc::vec![a]
    } else {
        alloc::vec![a, b]
    }
}

fn keep_inside(p: Vec2, poly: &[Vec2]) -> Vec<Vec2> {
    for i in 0..poly.len() {
        if inside(poly[i], poly[(i + 1) % poly.len()], p) < -INSIDE_SLACK {
            return Vec::new();
        }
    }
    alloc::vec![p]
}

/// Two segments lying along each other (a capsule on a capsule, an edge
/// on an edge) touch along the stretch they share. Crossing segments
/// return nothing: the closest-point contact covers them.
fn clip_parallel_segments(a0: Vec2, a1: Vec2, b0: Vec2, b1: Vec2) -> Vec<Vec2> {
    let da = a1 - a0;
    let db = b1 - b0;
    let la = simbiguity_math::float::sqrt(da.dot(da));
    let lb = simbiguity_math::float::sqrt(db.dot(db));
    if la < 1e-12 || lb < 1e-12 || da.perp_dot(db).abs() > 1e-3 * la * lb {
        return Vec::new();
    }
    let dir = da * (1.0 / la);
    let s0 = (b0 - a0).dot(dir);
    let s1 = (b1 - a0).dot(dir);
    let lo = s0.min(s1).max(0.0);
    let hi = s0.max(s1).min(la);
    if hi < lo {
        return Vec::new();
    }
    let p = a0 + dir * lo;
    let q = a0 + dir * hi;
    if hi - lo < 1e-9 {
        alloc::vec![p]
    } else {
        alloc::vec![p, q]
    }
}

/// Builds the manifold for normal `n`: clip the features, read each
/// overlap corner's separation. With `fallback`, a single point at the
/// closest points `on_a`/`on_b` is used when the features do not overlap
/// (corner on corner, crossing edges).
#[allow(clippy::too_many_arguments)]
fn manifold_along(
    a: &ConvexCore,
    b: &ConvexCore,
    n: Vec3,
    separation: f64,
    on_a: Vec3,
    on_b: Vec3,
    margin: f64,
    fallback: bool,
) -> Option<Manifold> {
    let (t1, t2) = tangent_basis(n);
    let fa = Feature::new(&a.points, n, t1, t2, true);
    let fb = Feature::new(&b.points, n, t1, t2, false);
    let mut points = Vec::new();
    for q in clip(&fa, &fb) {
        let ha = fa.height_at(q, n, t1, t2) + a.radius;
        let hb = fb.height_at(q, n, t1, t2) - b.radius;
        let sep = hb - ha;
        if sep > margin {
            continue;
        }
        let base = t1 * q.x + t2 * q.y;
        points.push(ManifoldPoint {
            point: base + n * ((ha + hb) * 0.5),
            separation: sep,
        });
    }
    if points.is_empty() {
        if !fallback {
            return None;
        }
        let sa = on_a + n * a.radius;
        let sb = on_b - n * b.radius;
        points.push(ManifoldPoint {
            point: (sa + sb) * 0.5,
            separation,
        });
    }
    Some(Manifold {
        normal: n,
        points: reduce(points, t1, t2),
    })
}

/// Cuts `points` down to [`MAX_MANIFOLD_POINTS`]: the deepest, the one
/// furthest from it, the one making the biggest triangle with those two,
/// and the one furthest outside that triangle.
fn reduce(mut points: Vec<ManifoldPoint>, t1: Vec3, t2: Vec3) -> Vec<ManifoldPoint> {
    // Clipping two coincident outlines produces each corner twice (once
    // as a corner, once as an edge crossing); keep one of each.
    let mut unique: Vec<ManifoldPoint> = Vec::with_capacity(points.len());
    for p in points.drain(..) {
        match unique.iter_mut().find(|q| {
            (q.point - p.point).length_squared() < DUPLICATE_DISTANCE * DUPLICATE_DISTANCE
        }) {
            Some(q) => q.separation = q.separation.min(p.separation),
            None => unique.push(p),
        }
    }
    let points = unique;
    if points.len() <= MAX_MANIFOLD_POINTS {
        return points;
    }
    let f: Vec<Vec2> = points.iter().map(|p| flat(p.point, t1, t2)).collect();
    let pick = |score: &dyn Fn(usize) -> f64, taken: &[usize]| -> Option<usize> {
        let mut best: Option<(usize, f64)> = None;
        for i in 0..points.len() {
            if taken.contains(&i) {
                continue;
            }
            let s = score(i);
            if best.map_or(true, |(_, b)| s > b) {
                best = Some((i, s));
            }
        }
        best.map(|(i, _)| i)
    };
    let mut taken = Vec::with_capacity(MAX_MANIFOLD_POINTS);
    let Some(i0) = pick(&|i| -points[i].separation, &taken) else {
        return points;
    };
    taken.push(i0);
    let Some(i1) = pick(&|i| (f[i] - f[i0]).dot(f[i] - f[i0]), &taken) else {
        return points;
    };
    taken.push(i1);
    let Some(i2) = pick(&|i| (f[i1] - f[i0]).perp_dot(f[i] - f[i0]).abs(), &taken) else {
        return points;
    };
    taken.push(i2);
    // Orient the triangle counter-clockwise, then find the point furthest
    // outside any of its edges.
    let (a, b, c) = if (f[i1] - f[i0]).perp_dot(f[i2] - f[i0]) >= 0.0 {
        (i0, i1, i2)
    } else {
        (i0, i2, i1)
    };
    let outside = |i: usize| {
        let e = |p: usize, q: usize| -(f[q] - f[p]).perp_dot(f[i] - f[p]);
        e(a, b).max(e(b, c)).max(e(c, a))
    };
    if let Some(i3) = pick(&outside, &taken) {
        taken.push(i3);
    }
    taken.into_iter().map(|i| points[i]).collect()
}
