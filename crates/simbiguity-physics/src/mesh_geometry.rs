//! Exact closest-point primitives for triangles and line segments used by
//! [`crate::mesh_collider`].

use simbiguity_geometry::Ray;
use simbiguity_math::vec::Vec3;

/// The point of triangle `a b c` closest to `p`.
///
/// Work out which of the triangle's seven regions `p` projects into — near
/// one of the three corners, beside one of the three edges, or over the
/// face — using dot products with the edges (barycentric coordinates in
/// disguise), and project onto that feature. This is the routine from
/// Christer Ericson, *Real-Time Collision Detection* (2005), §5.1.5.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// The closest points between segment `p1`–`q1` and segment `p2`–`q2`,
/// one on each.
///
/// Write a point on each as `p1 + s·d1` and `p2 + t·d2`; the squared
/// distance is a quadratic in `s` and `t`, and setting both derivatives to
/// zero gives two linear equations. Solve them, then clamp `s` and `t` to
/// `0..=1` (re-solving for the other after a clamp). Ericson §5.1.9.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn closest_points_on_segments(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3) -> (Vec3, Vec3) {
    const EPS: f64 = 1e-18;
    let d1 = q1 - p1;
    let d2 = q2 - p2;
    let r = p1 - p2;
    let a = d1.dot(d1);
    let e = d2.dot(d2);
    let f = d2.dot(r);
    if a <= EPS && e <= EPS {
        return (p1, p2);
    }
    let (s, t);
    if a <= EPS {
        s = 0.0;
        t = (f / e).clamp(0.0, 1.0);
    } else {
        let c = d1.dot(r);
        if e <= EPS {
            t = 0.0;
            s = (-c / a).clamp(0.0, 1.0);
        } else {
            let b = d1.dot(d2);
            let denom = a * e - b * b;
            let s0 = if denom > 0.0 {
                ((b * f - c * e) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let t0 = (b * s0 + f) / e;
            if t0 < 0.0 {
                t = 0.0;
                s = (-c / a).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t = 1.0;
                s = ((b - c) / a).clamp(0.0, 1.0);
            } else {
                t = t0;
                s = s0;
            }
        }
    }
    (p1 + d1 * s, p2 + d2 * t)
}

/// The closest points between segment `p`–`q` and triangle `a b c`: one on
/// the segment, one on the triangle.
///
/// If the segment passes through the triangle they are the same point.
/// Otherwise the nearest pair always involves an end of the segment and
/// the triangle, or the segment and one of the triangle's three edges, so
/// try all five and keep the closest.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn segment_triangle_closest(p: Vec3, q: Vec3, a: Vec3, b: Vec3, c: Vec3) -> (Vec3, Vec3) {
    let d = q - p;
    let (da, db, dc) = (d.dot(a), d.dot(b), d.dot(c));
    let dp = d.dot(p);
    // When the entire triangle lies behind the plane through `p` normal to
    // `q - p`, `|(p + t*d) - x|^2` is strictly minimised at `t = 0` (`p`).
    if dp >= da && dp >= db && dp >= dc {
        return (p, closest_point_on_triangle(p, a, b, c));
    }
    let dq = d.dot(q);
    if dq <= da && dq <= db && dq <= dc {
        return (q, closest_point_on_triangle(q, a, b, c));
    }
    if let Some(h) = Ray::new(p, d).intersect_triangle(a, b, c) {
        if h.t <= 1.0 {
            let x = p + d * h.t;
            return (x, x);
        }
    }
    let mut best = (p, closest_point_on_triangle(p, a, b, c));
    let mut best_d = (best.0 - best.1).length_squared();
    let q_pair = (q, closest_point_on_triangle(q, a, b, c));
    let q_d = (q_pair.0 - q_pair.1).length_squared();
    if q_d < best_d {
        best = q_pair;
        best_d = q_d;
    }
    for (e0, e1) in [(a, b), (b, c), (c, a)] {
        let pair = closest_points_on_segments(p, q, e0, e1);
        let dist = (pair.0 - pair.1).length_squared();
        if dist < best_d {
            best = pair;
            best_d = dist;
        }
    }
    best
}
