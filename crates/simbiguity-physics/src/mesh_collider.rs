//! Static triangle-mesh colliders: the floors, walls and stairs of a level.
//!
//! A level is drawn as triangles, so the simplest honest collider is the
//! very same triangles. A [`MeshCollider`] keeps a [`TriMesh`] together
//! with the shared [`MeshBvh`] from `simbiguity-geometry`, so a program
//! loads a room once and hands the same mesh to the renderer and to
//! physics. The tree means a query looks at the handful of triangles near
//! it instead of every triangle in the room.
//!
//! Three kinds of question are answered here:
//!
//! - **Ray casts** — "what is under the crosshair?" The first triangle
//!   along a half-line ([`MeshCollider::ray_cast`]).
//! - **Overlaps** — "what is this capsule touching?" Every triangle within
//!   a small margin of a [`Capsule`] ([`capsule_contacts`]), and the
//!   closest point of the mesh to a point ([`MeshCollider::closest_point`]).
//! - **Sweeps** — "if this capsule slides along `motion`, how far does it
//!   get before it touches something?" ([`sweep_capsule`]). A sphere is a
//!   capsule whose two ends coincide ([`Capsule::sphere`]).
//!
//! ## How the sweep works: conservative advancement
//!
//! A capsule is every point within `radius` of a line segment, so "how far
//! is the capsule from a triangle?" is "how far is the segment from the
//! triangle, minus the radius?" — the *gap*. If the gap is `g` and the
//! capsule moves in a straight line, no point of it can reach the triangle
//! before it has moved `g`. So it is always safe to move `g` (a little
//! less, to leave a hair of space), measure again, and repeat. Each move
//! closes the gap; when it is under the *skin* width the capsule has
//! arrived and that triangle is the hit. This is **conservative
//! advancement**: it never tunnels, and it needs nothing but a distance.
//!
//! One more fact makes it cheap. The distance between two convex shapes
//! sliding past each other in a straight line can only fall, bottom out,
//! and rise again (it is a *convex* function of how far you have moved).
//! So once a triangle's gap is no longer shrinking, it never will be again
//! on this move, and that triangle is dropped from the search.
//!
//! Everything is deterministic: candidate triangles are visited in a fixed
//! order and ties go to the lower collider, then the lower triangle.

use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, MeshBvh, MeshHit, Ray, TriMesh};
use simbiguity_math::vec::Vec3;

use crate::error::PhysicsError;
pub use crate::mesh_geometry::{
    closest_point_on_triangle, closest_points_on_segments, segment_triangle_closest,
};

/// Triangles with less area than this, m², are refused by
/// [`MeshCollider::new`]: a sliver with no area has no facing to push
/// along (a square micrometre is far below anything a level contains).
pub const MIN_TRIANGLE_AREA: f64 = 1e-12;

/// Most distance-and-advance rounds [`sweep_capsule`] takes before it
/// stops where it is. Head-on approaches arrive in one or two rounds; only
/// a capsule skimming a surface at a shallow angle uses many.
pub const MAX_SWEEP_ROUNDS: usize = 32;

/// A motion counts as approaching a surface only when it closes the gap
/// faster than this fraction of its own length. Sliding exactly along a
/// wall rounds to a tiny ± number; this keeps it from counting as a hit.
const APPROACH_EPS: f64 = 1e-9;

/// A capsule: every point within `radius` of the segment from `a` to `b`.
/// A standing person is a capsule with the segment upright; a ball is a
/// capsule whose ends coincide.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Capsule {
    /// One end of the core segment.
    pub a: Vec3,
    /// The other end of the core segment.
    pub b: Vec3,
    /// Radius, metres.
    pub radius: f64,
}

impl Capsule {
    /// The capsule around the segment `a`–`b`.
    pub const fn new(a: Vec3, b: Vec3, radius: f64) -> Capsule {
        Capsule { a, b, radius }
    }

    /// A ball: a capsule with both ends at `centre`.
    pub const fn sphere(centre: Vec3, radius: f64) -> Capsule {
        Capsule {
            a: centre,
            b: centre,
            radius,
        }
    }

    /// The same capsule moved by `offset`.
    pub fn translated(self, offset: Vec3) -> Capsule {
        Capsule {
            a: self.a + offset,
            b: self.b + offset,
            radius: self.radius,
        }
    }

    /// The smallest axis-aligned box holding the capsule.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn bounds(&self) -> Aabb {
        Aabb::around([self.a, self.b]).expanded(self.radius)
    }
}

/// A triangle a capsule touches (or nearly touches).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Contact {
    /// Which collider in the slice that was searched.
    pub collider: usize,
    /// Which triangle of that collider's mesh.
    pub triangle: usize,
    /// Space between the capsule's surface and the triangle, metres;
    /// negative when they overlap.
    pub gap: f64,
    /// The point of the triangle nearest the capsule.
    pub point: Vec3,
    /// Unit direction from the triangle toward the capsule: the way to
    /// push the capsule to separate them. On a flat floor it is straight
    /// up; against the edge of a step it leans toward the capsule.
    pub normal: Vec3,
    /// The triangle's own unit normal, from its winding. Whether a surface
    /// can be stood on is decided by this, not by [`Self::normal`], so the
    /// rounded bottom of a capsule resting on the nosing of a stair still
    /// knows it is standing on the tread.
    pub face_normal: Vec3,
}

/// Where a sweep stopped.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SweepHit {
    /// How much of the motion was completed before touching, `0..=1`.
    pub fraction: f64,
    /// What it touched, measured where it stopped.
    pub contact: Contact,
}

/// A static triangle mesh that capsules, spheres and rays collide with.
///
/// Build it once from level geometry (the mesh the renderer draws, or a
/// simplified collision mesh) and query it every step.
#[derive(Debug, Clone, PartialEq)]
pub struct MeshCollider {
    mesh: TriMesh,
    bvh: MeshBvh,
    face_normals: Vec<Vec3>,
}

impl MeshCollider {
    /// A collider over `mesh`'s triangles. Refuses a mesh whose lists
    /// disagree ([`PhysicsError::InvalidMesh`]) or that holds a triangle
    /// with less than [`MIN_TRIANGLE_AREA`] of area
    /// ([`PhysicsError::DegenerateTriangle`] naming the first such one).
    #[cold]
    #[inline(never)]
    pub fn new(mesh: TriMesh) -> Result<MeshCollider, PhysicsError> {
        mesh.validate().map_err(|_| PhysicsError::InvalidMesh)?;
        let mut face_normals = Vec::with_capacity(mesh.triangle_count());
        for i in 0..mesh.triangle_count() {
            let [a, b, c] = mesh.triangle(i);
            let cross = (b - a).cross(c - a);
            // |(b − a) × (c − a)| is twice the triangle's area.
            let area = 0.5 * cross.length();
            if area.is_nan() || area < MIN_TRIANGLE_AREA {
                return Err(PhysicsError::DegenerateTriangle(i));
            }
            face_normals.push(cross * (1.0 / (2.0 * area)));
        }
        let bvh = MeshBvh::new(&mesh);
        Ok(MeshCollider {
            mesh,
            bvh,
            face_normals,
        })
    }

    /// The mesh it was built from.
    pub fn mesh(&self) -> &TriMesh {
        &self.mesh
    }

    /// The bounding-volume hierarchy over its triangles.
    pub fn bvh(&self) -> &MeshBvh {
        &self.bvh
    }

    /// Number of triangles.
    pub fn triangle_count(&self) -> usize {
        self.face_normals.len()
    }

    /// The box around the whole mesh.
    pub fn bounds(&self) -> Aabb {
        self.mesh.bounds()
    }

    /// Triangle `i`'s unit normal (from its counter-clockwise winding).
    pub fn face_normal(&self, i: usize) -> Vec3 {
        self.face_normals[i]
    }

    /// The first triangle along `ray`: the shared BVH's ray cast, so the
    /// renderer's picking and physics always agree on what was hit.
    pub fn ray_cast(&self, ray: &Ray) -> Option<MeshHit> {
        self.bvh.ray_cast(&self.mesh, ray)
    }

    /// The point of the mesh nearest `p`, if one lies within
    /// `max_distance`, as a [`Contact`] whose `gap` is the distance (a
    /// point is a capsule of radius zero).
    pub fn closest_point(&self, p: Vec3, max_distance: f64) -> Option<Contact> {
        capsule_contacts(
            core::slice::from_ref(self),
            &Capsule::sphere(p, 0.0),
            max_distance,
        )
        .into_iter()
        .fold(None, |best: Option<Contact>, c| match best {
            Some(b) if b.gap <= c.gap => Some(b),
            _ => Some(c),
        })
    }

    /// Sweeps `capsule` along `motion` against this mesh alone (see
    /// [`sweep_capsule`]).
    pub fn sweep_capsule(&self, capsule: &Capsule, motion: Vec3, skin: f64) -> Option<SweepHit> {
        sweep_capsule(core::slice::from_ref(self), capsule, motion, skin)
    }

    /// The contact between `capsule` and triangle `i`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn contact(&self, collider: usize, triangle: usize, capsule: &Capsule) -> Contact {
        let [a, b, c] = self.mesh.triangle(triangle);
        let face_normal = self.face_normals[triangle];
        let (on_segment, on_triangle) = segment_triangle_closest(capsule.a, capsule.b, a, b, c);
        let d = on_segment - on_triangle;
        let distance = d.length();
        let normal = if distance > 1e-12 {
            d * (1.0 / distance)
        } else {
            // The core segment passes through the triangle: push out the
            // side the capsule's middle is on.
            let mid = (capsule.a + capsule.b) * 0.5;
            if face_normal.dot(mid - on_triangle) < 0.0 {
                -face_normal
            } else {
                face_normal
            }
        };
        Contact {
            collider,
            triangle,
            gap: distance - capsule.radius,
            point: on_triangle,
            normal,
            face_normal,
        }
    }
}

/// The nearest hit along `ray` among all `colliders`: which collider, and
/// where. Equal distances go to the lower collider.
pub fn ray_cast(colliders: &[MeshCollider], ray: &Ray) -> Option<(usize, MeshHit)> {
    let mut best: Option<(usize, MeshHit)> = None;
    for (i, c) in colliders.iter().enumerate() {
        if let Some(hit) = c.ray_cast(ray) {
            if best.map_or(true, |(_, b)| hit.distance < b.distance) {
                best = Some((i, hit));
            }
        }
    }
    best
}

/// Every triangle of `colliders` within `margin` of `capsule` (gap ≤
/// `margin`, overlaps included), ordered by collider then triangle.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn capsule_contacts(
    colliders: &[MeshCollider],
    capsule: &Capsule,
    margin: f64,
) -> Vec<Contact> {
    let query = capsule.bounds().expanded(margin.max(0.0));
    let mut out = Vec::new();
    for (ci, collider) in colliders.iter().enumerate() {
        for t in collider.bvh.triangles_near(&query) {
            let c = collider.contact(ci, t, capsule);
            if c.gap <= margin {
                out.push(c);
            }
        }
    }
    out
}

/// Moves `capsule` along `motion` until it comes within `skin` metres of a
/// triangle it is moving toward, by conservative advancement (see the
/// module docs). Returns `None` if it gets all the way; otherwise how much
/// of the motion it completed and what it touched there.
///
/// Surfaces the capsule is sliding along or moving away from never stop
/// it, even when it is already touching them, so a character standing on
/// a floor can walk across it and one leaning on a wall can slide along it.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn sweep_capsule(
    colliders: &[MeshCollider],
    capsule: &Capsule,
    motion: Vec3,
    skin: f64,
) -> Option<SweepHit> {
    let length = motion.length();
    if length.is_nan() || length <= 0.0 {
        return None;
    }
    let skin = skin.max(0.0);
    let swept = capsule
        .bounds()
        .union(capsule.translated(motion).bounds())
        .expanded(skin);
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn consider(
        c: Contact,
        motion: Vec3,
        length: f64,
        skin: f64,
        remaining: f64,
        nearest: &mut Option<Contact>,
        min_step: &mut f64,
    ) -> bool {
        let closing = -motion.dot(c.normal);
        if closing <= APPROACH_EPS * length
            || (c.gap > skin && (c.gap - skin) > remaining * closing)
        {
            return false;
        }
        if nearest.map_or(true, |n| c.gap < n.gap) {
            *nearest = Some(c);
        }
        if c.gap > skin {
            *min_step = (*min_step).min((c.gap - 0.5 * skin) / closing);
        }
        true
    }
    let mut candidates: Vec<(usize, usize)> = Vec::new();
    let mut fraction = 0.0;
    let mut nearest: Option<Contact> = None;
    for round in 0..MAX_SWEEP_ROUNDS {
        let here = capsule.translated(motion * fraction);
        nearest = None;
        let mut min_step = f64::INFINITY;
        let remaining = 1.0 - fraction;
        if round == 0 {
            for (ci, collider) in colliders.iter().enumerate() {
                for t in collider.bvh.triangles_near(&swept) {
                    let c = collider.contact(ci, t, &here);
                    if consider(
                        c,
                        motion,
                        length,
                        skin,
                        remaining,
                        &mut nearest,
                        &mut min_step,
                    ) && c.gap > skin
                    {
                        candidates.push((ci, t));
                    }
                }
            }
        } else {
            candidates.retain(|&(ci, t)| {
                consider(
                    colliders[ci].contact(ci, t, &here),
                    motion,
                    length,
                    skin,
                    remaining,
                    &mut nearest,
                    &mut min_step,
                )
            });
        }
        let contact = nearest?;
        if contact.gap <= skin {
            return Some(SweepHit { fraction, contact });
        }
        fraction += min_step;
        if fraction >= 1.0 {
            return None;
        }
    }
    nearest.map(|contact| SweepHit { fraction, contact })
}
