//! Distance and penetration between two convex shapes: GJK and EPA.
//!
//! Every solid the rigid-body engine collides is *convex*: a sphere, a
//! box, a capsule, a convex hull, a triangle of the room. For convex shapes
//! one question answers everything: **how close do they come, and in which
//! direction?** Two classic algorithms answer it using nothing but a
//! *support function* — "which of your points is furthest in direction
//! `d`?" — so the same code serves every shape.
//!
//! ## The Minkowski difference
//!
//! Take every point of shape A and subtract every point of shape B. The
//! cloud of differences `a − b` is itself a convex shape, the *Minkowski
//! difference* `A ⊖ B`. Two facts make it useful:
//!
//! - A and B overlap exactly when `A ⊖ B` contains the origin (some `a`
//!   equals some `b`).
//! - Otherwise the distance between A and B is the distance from the
//!   origin to `A ⊖ B`, and the closest point tells you which way to push.
//!
//! We never build `A ⊖ B`. Its support point in direction `d` is A's
//! support in `d` minus B's support in `−d`, which is all GJK and EPA need.
//!
//! ## GJK (Gilbert–Johnson–Keerthi, 1988)
//!
//! GJK walks a *simplex* (a point, segment, triangle or tetrahedron of
//! support points) toward the origin. Each round it finds the simplex point
//! closest to the origin, asks for the support point in the opposite
//! direction, and keeps only the simplex corners still needed. When a new
//! support point no longer gets closer, the closest point is found: that is
//! the distance. If the simplex ever swallows the origin, the shapes
//! overlap.
//!
//! ## EPA (Expanding Polytope Algorithm, van den Bergen 2001)
//!
//! When they overlap, the *penetration depth* is the distance from the
//! origin to the surface of `A ⊖ B`: the shortest push that separates them.
//! EPA starts from GJK's tetrahedron around the origin and keeps pushing
//! out its face nearest the origin to the true surface until that face
//! stops moving. Its normal is the push direction and its distance the
//! depth.
//!
//! Both run in a fixed order with fixed tolerances, so they are
//! deterministic.

use alloc::vec::Vec;

use simbiguity_math::{F64x2, Vec3};

/// Most GJK rounds. Polytopes converge in a handful; smooth shapes are
/// handled as a core point or segment plus a radius, so they converge too.
pub const MAX_GJK_ROUNDS: usize = 64;

/// Most faces EPA expands before it settles for the best it has.
pub const MAX_EPA_ROUNDS: usize = 64;

/// GJK stops when a round improves the squared distance by less than this
/// fraction of it.
const GJK_RELATIVE_TOLERANCE: f64 = 1e-12;

/// EPA stops when the true surface is within this many metres of the
/// nearest face.
const EPA_TOLERANCE: f64 = 1e-9;

/// The answer to "how do these two convex point sets sit?".
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Proximity {
    /// Apart by `distance` (> 0). `on_a` and `on_b` are the closest points
    /// of each shape.
    Separated {
        /// Gap between them, metres.
        distance: f64,
        /// The point of A nearest B.
        on_a: Vec3,
        /// The point of B nearest A.
        on_b: Vec3,
    },
    /// Overlapping by `depth` (≥ 0). Moving B by `normal · depth` (or A by
    /// the opposite) just separates them. `on_a` and `on_b` are the deepest
    /// points: `on_b + normal · depth ≈ on_a`.
    Overlapping {
        /// Unit direction from A toward B: the way to push B out.
        normal: Vec3,
        /// How far they overlap, metres.
        depth: f64,
        /// The point of A deepest inside B.
        on_a: Vec3,
        /// The point of B deepest inside A.
        on_b: Vec3,
    },
}

/// A point of the Minkowski difference and the two shape points it came
/// from (so closest points can be read back off the shapes).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Support {
    w: Vec3,
    a: Vec3,
    b: Vec3,
}

/// Updates the running per-lane best dot product and point index for pair
/// `(i, i + 1)` whenever either lane strictly beats its current best.
#[inline(always)]
fn update_best_x2(s: F64x2, i: usize, best_dot: &mut F64x2, best_idx: &mut [usize; 2]) {
    let better = s.gt(*best_dot);
    if better.any() {
        *best_dot = F64x2::select(better, s, *best_dot);
        let [b0, b1] = better.to_bools();
        if b0 {
            best_idx[0] = i;
        }
        if b1 {
            best_idx[1] = i + 1;
        }
    }
}

/// Reduces the two per-lane best dot products and indices into a single
/// `(best_dot, best_idx)`, breaking exact ties in favour of the earliest index.
#[inline(always)]
fn reduce_best_x2(best_dot: F64x2, best_idx: [usize; 2]) -> (f64, usize) {
    let [d0, d1] = best_dot.to_array();
    if d1 > d0 {
        (d1, best_idx[1])
    } else if d0 > d1 {
        (d0, best_idx[0])
    } else {
        (d0, best_idx[0].min(best_idx[1]))
    }
}

/// The point of `points` furthest along `d` (the first such, so ties are
/// broken the same way every time). Vectorised two points at a time via
/// [`F64x2`] and bit-identical to [`support_scalar`].
pub fn support(points: &[Vec3], d: Vec3) -> Vec3 {
    let n = points.len();
    if n == 0 {
        return Vec3::ZERO;
    }
    let dot0 = points[0].dot(d);
    if n == 1 {
        return points[0];
    }
    let zero = F64x2::splat(0.0);
    let dx = F64x2::splat(d.x);
    let dy = F64x2::splat(d.y);
    let dz = F64x2::splat(d.z);
    let mut best_dot = F64x2::splat(dot0);
    let mut best_idx = [0usize, 0usize];
    let mut i = 1;
    while i + 2 <= n {
        let p0 = points[i];
        let p1 = points[i + 1];
        let px = F64x2::new(p0.x, p1.x);
        let py = F64x2::new(p0.y, p1.y);
        let pz = F64x2::new(p0.z, p1.z);
        let s = ((zero + px * dx) + py * dy) + pz * dz;
        update_best_x2(s, i, &mut best_dot, &mut best_idx);
        i += 2;
    }
    let (win_dot, mut win_idx) = reduce_best_x2(best_dot, best_idx);
    if i < n && points[i].dot(d) > win_dot {
        win_idx = i;
    }
    points[win_idx]
}

/// Scalar reference twin of [`support`].
pub fn support_scalar(points: &[Vec3], d: Vec3) -> Vec3 {
    let mut best = points.first().copied().unwrap_or(Vec3::ZERO);
    let mut best_dot = best.dot(d);
    for &p in points.iter().skip(1) {
        let s = p.dot(d);
        if s > best_dot {
            best_dot = s;
            best = p;
        }
    }
    best
}

/// Structure-of-arrays [`support`] returning the index of the first point
/// furthest along `d` (or `0` when empty). Contiguous [`F64x2::from_array`]
/// over `(xs, ys, zs)` with zero per-iteration bounds checks, bit-identical to
/// [`support_scalar`].
pub fn support_soa(xs: &[f64], ys: &[f64], zs: &[f64], d: Vec3) -> usize {
    let n = xs.len().min(ys.len()).min(zs.len());
    if n <= 1 {
        return 0;
    }
    let dot0 = ((0.0 + xs[0] * d.x) + ys[0] * d.y) + zs[0] * d.z;
    let zero = F64x2::splat(0.0);
    let dx = F64x2::splat(d.x);
    let dy = F64x2::splat(d.y);
    let dz = F64x2::splat(d.z);
    let mut best_dot = F64x2::splat(dot0);
    let mut best_idx = [0usize, 0usize];
    let x_chunks = xs[1..n].chunks_exact(2);
    let y_chunks = ys[1..n].chunks_exact(2);
    let z_chunks = zs[1..n].chunks_exact(2);
    let mut i = 1usize;
    for ((xc, yc), zc) in x_chunks.zip(y_chunks).zip(z_chunks) {
        let s = ((zero + F64x2::from_array([xc[0], xc[1]]) * dx)
            + F64x2::from_array([yc[0], yc[1]]) * dy)
            + F64x2::from_array([zc[0], zc[1]]) * dz;
        update_best_x2(s, i, &mut best_dot, &mut best_idx);
        i += 2;
    }
    let (win_dot, mut win_idx) = reduce_best_x2(best_dot, best_idx);
    if i < n {
        let s = ((0.0 + xs[i] * d.x) + ys[i] * d.y) + zs[i] * d.z;
        if s > win_dot {
            win_idx = i;
        }
    }
    win_idx
}

fn support_pair(a: &[Vec3], b: &[Vec3], d: Vec3) -> Support {
    let pa = support(a, d);
    let pb = support(b, -d);
    Support {
        w: pa - pb,
        a: pa,
        b: pb,
    }
}

/// How the convex hulls of point sets `a` and `b` sit: their distance and
/// closest points if apart (GJK), or their penetration if they overlap
/// (EPA). Either set may be a single point or a segment.
pub fn proximity(a: &[Vec3], b: &[Vec3]) -> Proximity {
    let first_a = a.first().copied().unwrap_or(Vec3::ZERO);
    let first_b = b.first().copied().unwrap_or(Vec3::ZERO);
    let mut dir = first_a - first_b;
    if dir.length_squared() < 1e-24 {
        dir = Vec3::X;
    }
    let s0 = support_pair(a, b, -dir);
    let mut simplex: Vec<Support> = alloc::vec![s0];
    let mut weights: Vec<f64> = alloc::vec![1.0];
    let mut v = s0.w;

    for _ in 0..MAX_GJK_ROUNDS {
        let vv = v.length_squared();
        if vv < 1e-24 {
            return overlap(a, b, simplex);
        }
        let s = support_pair(a, b, -v);
        // No support point gets meaningfully closer: v is the answer.
        if vv - v.dot(s.w) <= GJK_RELATIVE_TOLERANCE * vv {
            break;
        }
        if simplex.iter().any(|p| p.w == s.w) {
            break;
        }
        simplex.push(s);
        let (closest, kept) = closest_on_simplex(&simplex);
        v = closest;
        let mut reduced = Vec::with_capacity(kept.len());
        weights.clear();
        for (i, wgt) in kept {
            reduced.push(simplex[i]);
            weights.push(wgt);
        }
        simplex = reduced;
        if simplex.len() == 4 {
            return overlap(a, b, simplex);
        }
    }

    let distance = v.length();
    if distance < 1e-12 {
        return overlap(a, b, simplex);
    }
    let mut on_a = Vec3::ZERO;
    let mut on_b = Vec3::ZERO;
    let total: f64 = weights.iter().sum();
    for (p, &wgt) in simplex.iter().zip(&weights) {
        on_a += p.a * (wgt / total);
        on_b += p.b * (wgt / total);
    }
    Proximity::Separated {
        distance,
        on_a,
        on_b,
    }
}

/// The point of the simplex closest to the origin, and the corners (by
/// index) that are needed to express it, with their barycentric weights.
fn closest_on_simplex(s: &[Support]) -> (Vec3, Vec<(usize, f64)>) {
    match s.len() {
        1 => (s[0].w, alloc::vec![(0, 1.0)]),
        2 => {
            let (p, [u, v]) = closest_on_segment(s[0].w, s[1].w);
            (p, keep(&[(0, u), (1, v)]))
        }
        3 => {
            let (p, [u, v, w]) = closest_on_triangle(s[0].w, s[1].w, s[2].w);
            (p, keep(&[(0, u), (1, v), (2, w)]))
        }
        _ => closest_on_tetrahedron(s),
    }
}

fn keep(weights: &[(usize, f64)]) -> Vec<(usize, f64)> {
    weights.iter().copied().filter(|&(_, w)| w > 0.0).collect()
}

/// Closest point of segment `a`–`b` to the origin, with weights.
fn closest_on_segment(a: Vec3, b: Vec3) -> (Vec3, [f64; 2]) {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 < 1e-30 {
        return (a, [1.0, 0.0]);
    }
    let t = (-a.dot(ab) / len2).clamp(0.0, 1.0);
    (a + ab * t, [1.0 - t, t])
}

/// Closest point of triangle `abc` to the origin, with barycentric
/// weights (Ericson, *Real-Time Collision Detection*, §5.1.5): test the
/// corner regions, then the edge regions, else it is inside the face.
pub fn closest_on_triangle(a: Vec3, b: Vec3, c: Vec3) -> (Vec3, [f64; 3]) {
    closest_point_triangle(Vec3::ZERO, a, b, c)
}

/// Closest point of triangle `abc` to `p`, with barycentric weights.
pub fn closest_point_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (Vec3, [f64; 3]) {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    // d1 - d3 is |ab|²: when a and b coincide there is no edge to land on
    // (and v would be 0/0), so the other regions decide.
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 && d1 - d3 > 0.0 {
        let v = d1 / (d1 - d3);
        return (a + ab * v, [1.0 - v, v, 0.0]);
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (a + ac * w, [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (b + (c - b) * w, [0.0, 1.0 - w, w]);
    }
    let sum = va + vb + vc;
    if sum.abs() < 1e-300 {
        // A degenerate (flat) triangle: use its best edge.
        let candidates = [
            (closest_segment_point(p, a, b), 0usize),
            (closest_segment_point(p, b, c), 1),
            (closest_segment_point(p, a, c), 2),
        ];
        let mut best = candidates[0];
        for cand in &candidates[1..] {
            if (cand.0 .0 - p).length_squared() < (best.0 .0 - p).length_squared() {
                best = *cand;
            }
        }
        let ((q, [u, v]), edge) = best;
        let w = match edge {
            0 => [u, v, 0.0],
            1 => [0.0, u, v],
            _ => [u, 0.0, v],
        };
        return (q, w);
    }
    let denom = 1.0 / sum;
    let v = vb * denom;
    let w = vc * denom;
    (a + ab * v + ac * w, [1.0 - v - w, v, w])
}

/// Closest point of segment `ab` to `p`, with the weights of `a` and `b`.
pub(crate) fn closest_segment_point(p: Vec3, a: Vec3, b: Vec3) -> (Vec3, [f64; 2]) {
    let (q, w) = closest_on_segment(a - p, b - p);
    (q + p, w)
}

/// Closest point of a tetrahedron to the origin. If the origin is inside,
/// all four corners are kept (the caller reads that as "overlapping").
fn closest_on_tetrahedron(s: &[Support]) -> (Vec3, Vec<(usize, f64)>) {
    let faces = [[0usize, 1, 2, 3], [0, 2, 3, 1], [0, 3, 1, 2], [1, 3, 2, 0]];
    // (squared distance, closest point, the corners kept with their weights)
    type Candidate = (f64, Vec3, Vec<(usize, f64)>);
    let mut best: Option<Candidate> = None;
    let mut any_outside = false;
    for [i, j, k, opp] in faces {
        let (a, b, c, d) = (s[i].w, s[j].w, s[k].w, s[opp].w);
        let n = (b - a).cross(c - a);
        let side_origin = (-a).dot(n);
        let side_opp = (d - a).dot(n);
        // The origin is beyond this face (on the far side from the fourth
        // corner), or the tetrahedron is flat here: test the face.
        let outside = side_origin * side_opp < 0.0 || side_opp.abs() < 1e-18;
        if !outside {
            continue;
        }
        any_outside = true;
        let (p, [u, v, w]) = closest_on_triangle(a, b, c);
        let d2 = p.length_squared();
        if best.as_ref().map_or(true, |(bd, _, _)| d2 < *bd) {
            best = Some((d2, p, keep(&[(i, u), (j, v), (k, w)])));
        }
    }
    match (any_outside, best) {
        (true, Some((_, p, kept))) => (p, kept),
        _ => (
            Vec3::ZERO,
            alloc::vec![(0, 0.25), (1, 0.25), (2, 0.25), (3, 0.25)],
        ),
    }
}

/// The overlap answer, by EPA from GJK's final simplex. If EPA cannot get
/// going (the shapes are both flat and coplanar, say), the overlap is
/// reported with zero depth along the line between their first points.
fn overlap(a: &[Vec3], b: &[Vec3], simplex: Vec<Support>) -> Proximity {
    if let Some(p) = epa(a, b, simplex) {
        return p;
    }
    let pa = a.first().copied().unwrap_or(Vec3::ZERO);
    let pb = b.first().copied().unwrap_or(Vec3::ZERO);
    let normal = (pb - pa).normalize().unwrap_or(Vec3::Y);
    Proximity::Overlapping {
        normal,
        depth: 0.0,
        on_a: pa,
        on_b: pa,
    }
}

#[derive(Debug, Clone, Copy)]
struct Face {
    v: [usize; 3],
    normal: Vec3,
    distance: f64,
}

fn make_face(verts: &[Support], i: usize, j: usize, k: usize) -> Option<Face> {
    let n = (verts[j].w - verts[i].w).cross(verts[k].w - verts[i].w);
    let normal = n.normalize()?;
    Some(Face {
        v: [i, j, k],
        normal,
        distance: normal.dot(verts[i].w),
    })
}

/// Grows a degenerate simplex (a point, segment or triangle around the
/// origin) into a tetrahedron, by asking for support points in directions
/// that leave its line or plane.
fn blow_up(a: &[Vec3], b: &[Vec3], mut s: Vec<Support>) -> Option<Vec<Support>> {
    const AXES: [Vec3; 6] = [
        Vec3::X,
        Vec3::Y,
        Vec3::Z,
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, 0.0, -1.0),
    ];
    if s.len() == 1 {
        for d in AXES {
            let p = support_pair(a, b, d);
            if (p.w - s[0].w).length_squared() > 1e-18 {
                s.push(p);
                break;
            }
        }
    }
    if s.len() == 2 {
        let line = s[1].w - s[0].w;
        let mut found = None;
        for axis in AXES {
            let perp = line.cross(axis);
            if perp.length_squared() < 1e-18 {
                continue;
            }
            let p = support_pair(a, b, perp);
            let off = (p.w - s[0].w).cross(line);
            if off.length_squared() > 1e-18 {
                found = Some(p);
                break;
            }
        }
        s.push(found?);
    }
    if s.len() == 3 {
        let n = (s[1].w - s[0].w).cross(s[2].w - s[0].w);
        let mut found = None;
        for d in [n, -n] {
            let p = support_pair(a, b, d);
            if (p.w - s[0].w).dot(n).abs() > 1e-12 * n.length().max(1e-12) {
                found = Some(p);
                break;
            }
        }
        s.push(found?);
    }
    if s.len() == 4 {
        Some(s)
    } else {
        None
    }
}

/// Penetration by the Expanding Polytope Algorithm.
fn epa(a: &[Vec3], b: &[Vec3], simplex: Vec<Support>) -> Option<Proximity> {
    let mut verts = blow_up(a, b, simplex)?;
    // Orient the tetrahedron's faces outward.
    let mut faces: Vec<Face> = Vec::new();
    for [i, j, k, opp] in [[0usize, 1, 2, 3], [0, 3, 1, 2], [0, 2, 3, 1], [1, 3, 2, 0]] {
        let mut f = make_face(&verts, i, j, k)?;
        if f.normal.dot(verts[opp].w - verts[i].w) > 0.0 {
            f = make_face(&verts, i, k, j)?;
        }
        faces.push(f);
    }

    let mut best = nearest_face(&faces)?;
    for _ in 0..MAX_EPA_ROUNDS {
        best = nearest_face(&faces)?;
        let p = support_pair(a, b, best.normal);
        let reach = p.w.dot(best.normal);
        if reach - best.distance < EPA_TOLERANCE {
            break;
        }
        let new_index = verts.len();
        verts.push(p);
        // Remove every face that can see the new point; the edges they
        // leave unpaired form the horizon to stitch the new point to.
        let mut horizon: Vec<(usize, usize)> = Vec::new();
        let mut kept: Vec<Face> = Vec::with_capacity(faces.len());
        for f in &faces {
            if f.normal.dot(p.w - verts[f.v[0]].w) > 1e-12 {
                for e in [(f.v[0], f.v[1]), (f.v[1], f.v[2]), (f.v[2], f.v[0])] {
                    if let Some(pos) = horizon.iter().position(|&h| h == (e.1, e.0)) {
                        horizon.remove(pos);
                    } else {
                        horizon.push(e);
                    }
                }
            } else {
                kept.push(*f);
            }
        }
        if horizon.is_empty() {
            break;
        }
        for (i, j) in horizon {
            if let Some(f) = make_face(&verts, i, j, new_index) {
                kept.push(f);
            }
        }
        if kept.is_empty() {
            break;
        }
        faces = kept;
    }

    let normal = best.normal;
    let depth = best.distance.max(0.0);
    let [i, j, k] = best.v;
    let (_, [u, v, w]) =
        closest_point_triangle(normal * best.distance, verts[i].w, verts[j].w, verts[k].w);
    let on_a = verts[i].a * u + verts[j].a * v + verts[k].a * w;
    let on_b = verts[i].b * u + verts[j].b * v + verts[k].b * w;
    Some(Proximity::Overlapping {
        normal,
        depth,
        on_a,
        on_b,
    })
}

fn nearest_face(faces: &[Face]) -> Option<Face> {
    let mut best: Option<Face> = None;
    for f in faces {
        if best.map_or(true, |b| f.distance < b.distance) {
            best = Some(*f);
        }
    }
    best
}
