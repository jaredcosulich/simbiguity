//! Frustum culling: skip anything the camera cannot possibly see.
//!
//! A camera sees a truncated pyramid of space, the **view frustum**,
//! bounded by six planes (left, right, bottom, top, near, far). Anything
//! wholly outside one of those planes is invisible, so it need not be drawn
//! at all. Testing an object's bounding box against six planes is far
//! cheaper than sending its triangles to the GPU.
//!
//! The same idea works for any convex region bounded by planes. Looking
//! through a doorway, you see a narrower pyramid: the planes through your
//! eye and each edge of the doorway. [`Frustum::through_polygon`] builds
//! that, which is what [`crate::portals`] uses to see room by room.

use alloc::vec::Vec;

use simbiguity_math::{Mat4, Vec3};

use crate::pick::Aabb;

/// How far outside a plane a point may sit and still count as inside.
/// Culling must never drop something visible, so every test leans toward
/// "keep" by this much (in metres): rounding errors cost a few extra draws,
/// never a hole in the picture.
pub const CULL_EPSILON: f64 = 1e-7;

/// An infinite flat plane: the points `p` with `normal · p + d = 0`.
///
/// `normal · p + d` is the **signed distance** from the plane when the
/// normal has unit length: positive on the side the normal points to
/// ("inside", for culling), negative behind it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane {
    /// Unit normal, pointing to the kept side.
    pub normal: Vec3,
    /// Offset: `−normal · (any point on the plane)`.
    pub d: f64,
}

impl Plane {
    /// The plane through `point` facing `normal` (normalised here); `None`
    /// if `normal` has no length.
    pub fn from_point_normal(point: Vec3, normal: Vec3) -> Option<Plane> {
        let n = normal.normalize()?;
        Some(Plane {
            normal: n,
            d: -n.dot(point),
        })
    }

    /// Signed distance of `p` from the plane (positive = kept side).
    pub fn distance(&self, p: Vec3) -> f64 {
        self.normal.dot(p) + self.d
    }

    /// The plane from the four numbers `a x + b y + c z + w = 0`,
    /// normalised so `distance` is in metres; `None` if degenerate.
    fn from_coefficients(a: f64, b: f64, c: f64, w: f64) -> Option<Plane> {
        let n = Vec3::new(a, b, c);
        let len = n.length();
        if len.is_nan() || len <= 0.0 || !len.is_finite() {
            return None;
        }
        Some(Plane {
            normal: n * (1.0 / len),
            d: w / len,
        })
    }

    /// `true` when some part of `b` is on the kept side (within
    /// [`CULL_EPSILON`]). Only the box corner furthest along the normal,
    /// the "positive vertex", needs checking: if even that one is behind
    /// the plane, the whole box is.
    pub fn keeps_aabb(&self, b: &Aabb) -> bool {
        let n = self.normal;
        let p = Vec3::new(
            if n.x >= 0.0 { b.max.x } else { b.min.x },
            if n.y >= 0.0 { b.max.y } else { b.min.y },
            if n.z >= 0.0 { b.max.z } else { b.min.z },
        );
        self.distance(p) >= -CULL_EPSILON
    }
}

/// A convex region of space bounded by planes: what a camera (or a camera
/// looking through a doorway) can see.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Frustum {
    /// Every plane faces inward; a point is inside when it is on the kept
    /// side of all of them.
    pub planes: Vec<Plane>,
}

impl Frustum {
    /// The six planes of a camera's view, read straight out of its
    /// world → clip matrix.
    ///
    /// A world point `p` lands in clip space at `(x, y, z, w) = M·p`, and it
    /// is on screen when `−w ≤ x ≤ w`, `−w ≤ y ≤ w` and `−w ≤ z ≤ w`. Each
    /// of those six inequalities, say `x + w ≥ 0`, is linear in `p`, so it is
    /// a plane: (row 4 + row 1) · p ≥ 0. This is the Gribb–Hartmann method.
    pub fn from_view_projection(m: &Mat4) -> Frustum {
        let row = |r: usize| [m.get(r, 0), m.get(r, 1), m.get(r, 2), m.get(r, 3)];
        let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
        let mut planes = Vec::with_capacity(6);
        for (r, sign) in [
            (r0, 1.0),
            (r0, -1.0),
            (r1, 1.0),
            (r1, -1.0),
            (r2, 1.0),
            (r2, -1.0),
        ] {
            let c = |i: usize| r3[i] + sign * r[i];
            if let Some(p) = Plane::from_coefficients(c(0), c(1), c(2), c(3)) {
                planes.push(p);
            }
        }
        Frustum { planes }
    }

    /// The region seen from `eye` through the convex `polygon` (a doorway,
    /// a window): one plane through the eye and each edge, plus the
    /// polygon's own plane so nothing on the eye's side of the opening
    /// counts. `None` when the eye lies (almost) in the polygon's plane,
    /// where the region is not a proper pyramid; callers then keep the view
    /// they already had.
    ///
    /// The polygon's winding does not matter: each side plane is turned to
    /// face the polygon's centre.
    pub fn through_polygon(eye: Vec3, polygon: &[Vec3]) -> Option<Frustum> {
        if polygon.len() < 3 {
            return None;
        }
        let centre = centroid(polygon);
        let normal = polygon_normal(polygon)?;
        let mut portal = Plane::from_point_normal(centre, normal)?;
        let eye_side = portal.distance(eye);
        if eye_side.abs() < 1e-6 {
            return None;
        }
        if eye_side > 0.0 {
            // Keep the far side of the opening, away from the eye.
            portal = Plane {
                normal: -portal.normal,
                d: -portal.d,
            };
        }
        let mut planes = Vec::with_capacity(polygon.len() + 1);
        for (i, &a) in polygon.iter().enumerate() {
            let b = polygon[(i + 1) % polygon.len()];
            let n = (a - eye).cross(b - eye);
            let Some(mut p) = Plane::from_point_normal(eye, n) else {
                continue; // edge seen end-on: adds no constraint
            };
            if p.distance(centre) < 0.0 {
                p = Plane {
                    normal: -p.normal,
                    d: -p.d,
                };
            }
            planes.push(p);
        }
        planes.push(portal);
        Some(Frustum { planes })
    }

    /// `true` when any part of `b` may be inside. Conservative: a box
    /// that straddles two planes near a corner can pass while being just
    /// outside, which only costs a draw, but a box that is inside never
    /// fails.
    pub fn intersects_aabb(&self, b: &Aabb) -> bool {
        !b.is_empty() && self.planes.iter().all(|p| p.keeps_aabb(b))
    }

    /// `true` when the point is inside (within [`CULL_EPSILON`]).
    pub fn contains_point(&self, p: Vec3) -> bool {
        self.planes.iter().all(|pl| pl.distance(p) >= -CULL_EPSILON)
    }

    /// The part of the convex `polygon` inside this region (empty if none).
    ///
    /// Sutherland–Hodgman clipping: cut the polygon by one plane at a
    /// time, keeping the inside part. Each cut walks the edges; an edge
    /// that crosses the plane contributes the crossing point.
    pub fn clip_polygon(&self, polygon: &[Vec3]) -> Vec<Vec3> {
        let mut poly: Vec<Vec3> = polygon.to_vec();
        let mut next = Vec::with_capacity(polygon.len() + self.planes.len());
        for plane in &self.planes {
            if poly.is_empty() {
                break;
            }
            next.clear();
            for (i, &a) in poly.iter().enumerate() {
                let b = poly[(i + 1) % poly.len()];
                let (da, db) = (
                    plane.distance(a) + CULL_EPSILON,
                    plane.distance(b) + CULL_EPSILON,
                );
                if da >= 0.0 {
                    next.push(a);
                }
                if (da >= 0.0) != (db >= 0.0) {
                    let t = da / (da - db);
                    next.push(a + (b - a) * t);
                }
            }
            core::mem::swap(&mut poly, &mut next);
        }
        if poly.len() < 3 {
            poly.clear();
        }
        poly
    }
}

/// The average of a polygon's corners.
pub fn centroid(polygon: &[Vec3]) -> Vec3 {
    let mut c = Vec3::ZERO;
    for &p in polygon {
        c += p;
    }
    c * (1.0 / polygon.len().max(1) as f64)
}

/// A unit normal of a flat polygon (Newell's method, which tolerates
/// nearly-collinear corners); `None` if it has no area.
pub fn polygon_normal(polygon: &[Vec3]) -> Option<Vec3> {
    let mut n = Vec3::ZERO;
    for (i, &a) in polygon.iter().enumerate() {
        let b = polygon[(i + 1) % polygon.len()];
        n += Vec3::new(
            (a.y - b.y) * (a.z + b.z),
            (a.z - b.z) * (a.x + b.x),
            (a.x - b.x) * (a.y + b.y),
        );
    }
    n.normalize()
}

/// Default fractional cross-fade band width around each screen-size LOD switch
/// threshold (`0.20` = ±10% around `below_pixels`).
pub const DEFAULT_LOD_FADE_BAND: f64 = 0.20;

/// Result of screen-size LOD selection for a mesh with a chain of levels.
///
/// Outside any transition band, `secondary` is `None` and `fade` is `1.0`, so
/// only `primary` is drawn with zero overdraw. Inside a transition band around
/// a switch threshold, `primary` (finer level) fades out with keep fraction
/// `fade ∈ (0, 1)` while `secondary` (coarser level) fades in with the exact
/// complementary 4×4 Bayer screen-door pattern (`1 − fade`), avoiding visual
/// popping.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodChoice {
    /// Active level index (`0` = base LOD 0 mesh, `k + 1` = `lods[k]`).
    pub primary: usize,
    /// Optional neighbouring coarser level drawn with complementary dither
    /// during a cross-fade transition.
    pub secondary: Option<usize>,
    /// Keep fraction in `(0.0, 1.0]` for `primary` (`1.0` when not fading).
    pub fade: f32,
}

impl LodChoice {
    /// Single active LOD level with no cross-fade.
    pub const fn single(level: usize) -> LodChoice {
        LodChoice {
            primary: level,
            secondary: None,
            fade: 1.0,
        }
    }
}

/// Selects a screen-size LOD (and optional dithered cross-fade partner) from
/// descending `below_pixels` `thresholds` given projected object height
/// `pixels` and fractional transition band `fade_band` (clamped to `0..=0.5`).
///
/// `thresholds[k]` is the pixel height below which level `k + 1` replaces
/// level `k`. Around each threshold `t`, the transition band spans
/// `[t * (1 − 0.5·band), t * (1 + 0.5·band)]` (clamped so adjacent bands never
/// overlap).
pub fn select_lod_chain(thresholds: &[f64], pixels: f64, fade_band: f64) -> LodChoice {
    if thresholds.is_empty() || !pixels.is_finite() {
        return LodChoice::single(0);
    }
    let band = fade_band.clamp(0.0, 0.5);
    let half = 0.5 * band;

    if half > 0.0 {
        for (k, &t) in thresholds.iter().enumerate() {
            if !(t.is_finite() && t > 0.0) {
                continue;
            }
            let mut hi = t * (1.0 + half);
            let mut lo = t * (1.0 - half);
            if k > 0 {
                let prev = thresholds[k - 1];
                if prev.is_finite() && prev > t {
                    hi = hi.min(0.5 * (prev + t));
                }
            }
            if k + 1 < thresholds.len() {
                let next = thresholds[k + 1];
                if next.is_finite() && next < t {
                    lo = lo.max(0.5 * (t + next));
                }
            }
            if pixels < hi && pixels > lo && hi > lo {
                let frac = ((pixels - lo) / (hi - lo)).clamp(0.02, 0.98) as f32;
                return LodChoice {
                    primary: k,
                    secondary: Some(k + 1),
                    fade: frac,
                };
            }
        }
    }

    for (k, &t) in thresholds.iter().enumerate().rev() {
        if pixels < t {
            return LodChoice::single(k + 1);
        }
    }
    LodChoice::single(0)
}

/// Projected bounding-sphere height (diameter) in screen pixels for an object
/// of bounding radius `radius_m` at camera distance `distance_m`.
pub fn projected_height_pixels(
    radius_m: f64,
    distance_m: f64,
    viewport_height_px: f64,
    fov_y_rad: f64,
) -> f64 {
    if distance_m <= radius_m {
        return f64::INFINITY;
    }
    let half_tan = simbiguity_math::float::tan(fov_y_rad * 0.5).max(1e-9);
    (radius_m / distance_m) * (viewport_height_px / half_tan)
}

/// Projected screen-space geometric error in pixels for a world-space surface
/// deviation `error_m` at camera distance `distance_m`.
pub fn projected_error_pixels(
    error_m: f64,
    distance_m: f64,
    viewport_height_px: f64,
    fov_y_rad: f64,
) -> f64 {
    if !(error_m.is_finite() && error_m > 0.0 && distance_m.is_finite() && distance_m > 0.0) {
        return 0.0;
    }
    let half_tan = simbiguity_math::float::tan(fov_y_rad * 0.5).max(1e-9);
    (error_m / (2.0 * distance_m * half_tan)) * viewport_height_px
}

/// Computes the `below_pixels` switch threshold for a LOD mesh with bounding
/// radius `radius_m` and measured geometric deviation `error_m`, guaranteeing
/// screen-space error `<= max_error_px` even at the start of a cross-fade band.
pub fn switch_pixels_for_error(
    radius_m: f64,
    error_m: f64,
    max_error_px: f64,
    fade_band: f64,
) -> f64 {
    simbiguity_geometry::switch_pixels_for_error(radius_m, error_m, max_error_px, fade_band)
}

/// 4×4 Bayer ordered-dither threshold in `(0, 1)` for screen pixel `(x, y)`.
/// Matches the GPU `bayer4x4` function in `pbr.frag`, `pbr.wgsl`, `impostor.frag`
/// and `impostor.wgsl`.
pub fn bayer_4x4(x: u32, y: u32) -> f32 {
    const TABLE: [u8; 16] = [
        0, 8, 2, 10, //
        12, 4, 14, 6, //
        3, 11, 1, 9, //
        15, 7, 13, 5,
    ];
    let idx = (((y & 3) << 2) | (x & 3)) as usize;
    (f32::from(TABLE[idx]) + 0.5) / 16.0
}

/// `true` when screen pixel `(x, y)` is kept by the fading-out finer LOD at
/// fraction `fade ∈ (0, 1)`.
pub fn bayer_passes_fine(x: u32, y: u32, fade: f32) -> bool {
    bayer_4x4(x, y) < fade
}

/// `true` when screen pixel `(x, y)` is kept by the fading-in coarser LOD at
/// fraction `fade ∈ (0, 1)`. Exact complement of [`bayer_passes_fine`].
pub fn bayer_passes_coarse(x: u32, y: u32, fade: f32) -> bool {
    bayer_4x4(x, y) >= fade
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn unit_box_at(c: Vec3) -> Aabb {
        Aabb {
            min: c - Vec3::new(0.5, 0.5, 0.5),
            max: c + Vec3::new(0.5, 0.5, 0.5),
        }
    }

    /// A 2 m × 2 m doorway in the plane z = −5, centred on the z axis.
    fn doorway() -> Vec<Vec3> {
        vec![
            Vec3::new(-1.0, -1.0, -5.0),
            Vec3::new(1.0, -1.0, -5.0),
            Vec3::new(1.0, 1.0, -5.0),
            Vec3::new(-1.0, 1.0, -5.0),
        ]
    }

    /// The floor plane y = 0 facing up: a point 3 m above it is +3 away, a
    /// point 2 m below is −2. Signed distance tells you the side and how far.
    #[test]
    fn plane_distance_is_signed() {
        let floor = Plane::from_point_normal(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0)).unwrap();
        assert_eq!(floor.normal, Vec3::Y);
        assert_eq!(floor.distance(Vec3::new(7.0, 3.0, -1.0)), 3.0);
        assert_eq!(floor.distance(Vec3::new(0.0, -2.0, 0.0)), -2.0);
    }

    /// A plane needs a direction to face; a zero-length normal has none.
    #[test]
    fn plane_without_a_normal_is_refused() {
        assert!(Plane::from_point_normal(Vec3::ZERO, Vec3::ZERO).is_none());
    }

    /// The positive-vertex test: a box straddling the floor, or above it,
    /// is kept; a box wholly below it is not.
    #[test]
    fn plane_keeps_boxes_on_its_side() {
        let floor = Plane::from_point_normal(Vec3::ZERO, Vec3::Y).unwrap();
        assert!(floor.keeps_aabb(&unit_box_at(Vec3::new(0.0, 2.0, 0.0))));
        assert!(floor.keeps_aabb(&unit_box_at(Vec3::ZERO)));
        assert!(!floor.keeps_aabb(&unit_box_at(Vec3::new(0.0, -2.0, 0.0))));
    }

    /// Read out of a camera's matrix, the frustum has six planes. A camera
    /// at the origin looking down −z sees a box 5 m ahead and not one 5 m
    /// behind, far to the side, or past the far plane.
    #[test]
    fn camera_frustum_keeps_what_is_ahead() {
        let vp = Mat4::perspective(1.0, 1.0, 0.1, 50.0)
            * Mat4::look_at(Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0), Vec3::Y);
        let f = Frustum::from_view_projection(&vp);
        assert_eq!(f.planes.len(), 6);
        assert!(f.intersects_aabb(&unit_box_at(Vec3::new(0.0, 0.0, -5.0))));
        assert!(!f.intersects_aabb(&unit_box_at(Vec3::new(0.0, 0.0, 5.0))));
        assert!(!f.intersects_aabb(&unit_box_at(Vec3::new(20.0, 0.0, -5.0))));
        assert!(!f.intersects_aabb(&unit_box_at(Vec3::new(0.0, 0.0, -60.0))));
        assert!(f.contains_point(Vec3::new(0.0, 0.0, -1.0)));
        assert!(!f.contains_point(Vec3::new(0.0, 0.0, 1.0)));
    }

    /// An empty box is nothing, so nothing to draw.
    #[test]
    fn empty_box_is_never_inside() {
        let f = Frustum::default();
        assert!(!f.intersects_aabb(&Aabb::EMPTY));
        assert!(f.intersects_aabb(&unit_box_at(Vec3::ZERO)));
    }

    /// Looking through a 2 m doorway 5 m away: a point straight beyond it is
    /// seen; a point beyond the wall beside it is not; and a point between
    /// you and the doorway is not "through" it either.
    #[test]
    fn frustum_through_a_doorway() {
        let f = Frustum::through_polygon(Vec3::ZERO, &doorway()).unwrap();
        assert_eq!(f.planes.len(), 5);
        assert!(f.contains_point(Vec3::new(0.0, 0.0, -10.0)));
        // At 10 m the opening has widened to ±2 m.
        assert!(f.contains_point(Vec3::new(1.9, 0.0, -10.0)));
        assert!(!f.contains_point(Vec3::new(2.1, 0.0, -10.0)));
        assert!(!f.contains_point(Vec3::new(0.0, 0.0, -3.0)));
    }

    /// The winding of the doorway's corners does not matter.
    #[test]
    fn through_polygon_ignores_winding() {
        let mut rev = doorway();
        rev.reverse();
        assert_eq!(
            Frustum::through_polygon(Vec3::ZERO, &rev)
                .map(|f| f.contains_point(Vec3::new(0.0, 0.0, -10.0))),
            Some(true)
        );
    }

    /// Standing in the doorway's own plane there is no pyramid to build,
    /// and fewer than three corners is no opening at all.
    #[test]
    fn through_polygon_refuses_degenerate_cases() {
        assert!(Frustum::through_polygon(Vec3::new(0.0, 0.0, -5.0), &doorway()).is_none());
        assert!(Frustum::through_polygon(Vec3::ZERO, &doorway()[..2]).is_none());
    }

    /// Sutherland–Hodgman: the 2 × 2 doorway clipped by the half-space
    /// x ≥ 0 is its right half, still a quadrilateral, running from x = 0
    /// to x = 1. The cut lands [`CULL_EPSILON`] on the outside of the
    /// plane, never inside: clipping leans toward keeping.
    #[test]
    fn clip_polygon_keeps_the_inside_part() {
        let f = Frustum {
            planes: vec![Plane::from_point_normal(Vec3::ZERO, Vec3::X).unwrap()],
        };
        let half = f.clip_polygon(&doorway());
        assert_eq!(half.len(), 4);
        let low = half.iter().map(|p| p.x).fold(f64::MAX, f64::min);
        let high = half.iter().map(|p| p.x).fold(f64::MIN, f64::max);
        assert!((-2.0 * CULL_EPSILON..=0.0).contains(&low), "low x = {low}");
        assert_eq!(high, 1.0);
    }

    /// A polygon wholly inside comes back unchanged; wholly outside, empty.
    #[test]
    fn clip_polygon_all_or_nothing() {
        let keep_all = Frustum::default();
        assert_eq!(keep_all.clip_polygon(&doorway()), doorway());
        let behind = Frustum {
            planes: vec![Plane::from_point_normal(Vec3::ZERO, Vec3::Z).unwrap()],
        };
        assert!(behind.clip_polygon(&doorway()).is_empty());
    }

    /// The centroid of the doorway is its middle, and Newell's normal of a
    /// square in z = −5 points along ±z; three corners in a line have no
    /// normal.
    #[test]
    fn centroid_and_normal_of_a_square() {
        assert_eq!(centroid(&doorway()), Vec3::new(0.0, 0.0, -5.0));
        assert_eq!(polygon_normal(&doorway()).map(|n| n.z.abs()), Some(1.0));
        let line = [Vec3::ZERO, Vec3::X, Vec3::X * 2.0];
        assert!(polygon_normal(&line).is_none());
        assert_eq!(centroid(&[]), Vec3::ZERO);
    }

    /// `select_lod_chain` picks LOD 0 close up, smoothly cross-fades inside
    /// the ±10% band around each threshold, and selects coarser levels far away.
    #[test]
    fn select_lod_chain_picks_levels_and_crossfades_without_overlap() {
        let thresholds = [120.0, 40.0];
        assert_eq!(
            select_lod_chain(&thresholds, 200.0, DEFAULT_LOD_FADE_BAND),
            LodChoice::single(0)
        );
        let fade01 = select_lod_chain(&thresholds, 120.0, DEFAULT_LOD_FADE_BAND);
        assert_eq!(fade01.primary, 0);
        assert_eq!(fade01.secondary, Some(1));
        assert!((fade01.fade - 0.5).abs() < 1e-3);

        assert_eq!(
            select_lod_chain(&thresholds, 80.0, DEFAULT_LOD_FADE_BAND),
            LodChoice::single(1)
        );
        let fade12 = select_lod_chain(&thresholds, 40.0, DEFAULT_LOD_FADE_BAND);
        assert_eq!(fade12.primary, 1);
        assert_eq!(fade12.secondary, Some(2));
        assert!((fade12.fade - 0.5).abs() < 1e-3);

        assert_eq!(
            select_lod_chain(&thresholds, 20.0, DEFAULT_LOD_FADE_BAND),
            LodChoice::single(2)
        );
        assert_eq!(
            select_lod_chain(&[], 50.0, DEFAULT_LOD_FADE_BAND),
            LodChoice::single(0)
        );
    }

    /// Screen-space projection helpers and `switch_pixels_for_error` keep the
    /// projected geometric error at the switch distance <= 1.0 px.
    #[test]
    fn projected_lod_error_stays_subpixel_at_switch_distance() {
        let radius = 0.5;
        let error_m = 0.004;
        let fov = 60.0_f64.to_radians();
        let vp_h = 800.0;
        let below_px = switch_pixels_for_error(radius, error_m, 1.0, DEFAULT_LOD_FADE_BAND);
        let half_tan = simbiguity_math::float::tan(fov * 0.5);
        // Distance where projected bounding-sphere height reaches the top of
        // the cross-fade band (`below_px * 1.10`).
        let top_px = below_px * (1.0 + 0.5 * DEFAULT_LOD_FADE_BAND);
        let dist = (radius * vp_h) / (top_px * half_tan);
        let h_px = projected_height_pixels(radius, dist, vp_h, fov);
        assert!((h_px - top_px).abs() < 1e-6);
        let err_px = projected_error_pixels(error_m, dist, vp_h, fov);
        assert!(err_px <= 1.0, "expected <= 1.0 px error, got {err_px}");
    }

    /// The 4×4 Bayer ordered-dither predicates partition every pixel cleanly
    /// between fading-out fine LOD and fading-in coarse LOD (zero holes, zero
    /// double-draw) and cover all 16 distinct thresholds in `(0, 1)`.
    #[test]
    fn bayer_4x4_crossfade_predicates_form_exact_complement() {
        let mut seen = [false; 16];
        for y in 0..4u32 {
            for x in 0..4u32 {
                let v = bayer_4x4(x, y);
                assert!(v > 0.0 && v < 1.0);
                let bucket = ((v * 16.0).floor() as usize).min(15);
                seen[bucket] = true;
                for &fade in &[0.1_f32, 0.25, 0.5, 0.75, 0.9] {
                    assert_ne!(
                        bayer_passes_fine(x, y, fade),
                        bayer_passes_coarse(x, y, fade),
                        "pixel ({x},{y}) at fade={fade} must pass exactly one LOD"
                    );
                }
            }
        }
        assert!(seen.iter().all(|&s| s));
    }
}
