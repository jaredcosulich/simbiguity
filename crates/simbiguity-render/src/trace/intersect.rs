//! Ray intersection, shadow occlusion, area-light intersection, and sky
//! radiance evaluation for [`TraceScene`].

use simbiguity_geometry::Ray;
use simbiguity_math::Vec3;

use crate::pathtrace::basis;
use crate::probes::EPSILON;
#[cfg(feature = "trace-outdoor")]
use crate::trace::outdoor::alpha_mask_passes;
use crate::trace::scene::{TraceHit, TraceScene};

impl TraceScene {
    /// Evaluates directional sky radiance (nits) along `dir` on a ray miss.
    #[inline]
    pub fn sky_radiance(&self, dir: Vec3) -> [f64; 3] {
        #[cfg(feature = "trace-outdoor")]
        if let Some(ibl) = &self.sky_ibl {
            return ibl.sample_prefiltered(dir, 0.0);
        }
        let _ = dir;
        self.sky
    }

    /// Nearest triangle hit along `ray` strictly between `EPSILON` and `max_t`.
    pub fn intersect(&self, ray: &Ray, max_t: f64) -> Option<TraceHit> {
        self.intersect_from(ray, EPSILON, max_t)
    }

    /// Nearest triangle hit along `ray` strictly between `min_t` and `max_t`.
    pub(crate) fn intersect_from(&self, ray: &Ray, min_t: f64, max_t: f64) -> Option<TraceHit> {
        let mut best_uv = (0.0, 0.0);
        let mut best_tri = usize::MAX;
        let mut best_t = max_t;
        let (triangle, distance) = self.bvh.nearest(ray, |i| {
            let tri = &self.triangles[i];
            let h = ray.intersect_triangle(tri.p[0], tri.p[1], tri.p[2])?;
            if !self.alpha_passes(i, tri.material, h.u, h.v) {
                return None;
            }
            if h.t > min_t && h.t < max_t {
                if h.t < best_t || (h.t == best_t && i < best_tri) {
                    best_t = h.t;
                    best_tri = i;
                    best_uv = (h.u, h.v);
                }
                Some(h.t)
            } else {
                None
            }
        })?;
        let tri = &self.triangles[triangle];
        let (u, v) = best_uv;
        let w = 1.0 - u - v;
        let front_face = tri.face_normal.dot(ray.dir) < 0.0;
        let geo_normal = if front_face {
            tri.face_normal
        } else {
            -tri.face_normal
        };
        let mut normal = (tri.n[0] * w + tri.n[1] * u + tri.n[2] * v)
            .normalize()
            .unwrap_or(geo_normal);
        if normal.dot(geo_normal) < 0.0 {
            normal = -normal;
        }
        let (tangent, bitangent) = if let Some(&(ts, sign)) = self.tangents.get(triangle) {
            let raw = ts[0] * w + ts[1] * u + ts[2] * v;
            let ortho = raw - normal * normal.dot(raw);
            if let Some(t) = ortho.normalize() {
                (t, normal.cross(t) * if sign < 0.0 { -1.0 } else { 1.0 })
            } else {
                basis(normal)
            }
        } else {
            basis(normal)
        };
        Some(TraceHit {
            distance,
            point: ray.at(distance),
            normal,
            geo_normal,
            front_face,
            tangent,
            bitangent,
            triangle,
            material: tri.material,
        })
    }

    /// `true` if any shadow-casting triangle blocks the segment from `origin`
    /// along unit `dir` up to `max_t`.
    pub fn occluded(&self, origin: Vec3, dir: Vec3, max_t: f64) -> bool {
        self.occluded_inner(origin, dir, max_t, false)
    }

    /// `true` if any shadow-casting *opaque* (non-transmissive) triangle blocks
    /// the segment from `origin` along unit `dir` up to `max_t`.
    ///
    /// Used by the sun's next-event estimation when a [`crate::trace::CausticMap`]
    /// is attached: glass triangles are skipped so the caustic map supplies
    /// their exact Fresnel, absorption, and focusing transmittance instead of
    /// throwing a solid black shadow.
    pub fn occluded_opaque(&self, origin: Vec3, dir: Vec3, max_t: f64) -> bool {
        self.occluded_inner(origin, dir, max_t, true)
    }

    fn occluded_inner(&self, origin: Vec3, dir: Vec3, max_t: f64, skip_transmissive: bool) -> bool {
        if max_t <= EPSILON {
            return false;
        }
        let ray = Ray::new(origin, dir);
        let mut hit = false;
        self.bvh
            .nearest(&ray, |i| {
                if hit {
                    return None;
                }
                let tri = &self.triangles[i];
                if !self.casts_shadow.get(tri.material).copied().unwrap_or(true) {
                    return None;
                }
                if skip_transmissive
                    && matches!(
                        self.materials.get(tri.material).map(|m| &m.bsdf),
                        Some(crate::trace::bsdf::Bsdf::Dielectric { .. })
                    )
                {
                    return None;
                }
                let h = ray.intersect_triangle(tri.p[0], tri.p[1], tri.p[2])?;
                if !self.alpha_passes(i, tri.material, h.u, h.v) {
                    return None;
                }
                if h.t > EPSILON && h.t < max_t {
                    hit = true;
                    // Return negative distance so Bvh::nearest prunes all remaining nodes (enter >= 0).
                    Some(-1.0)
                } else {
                    None
                }
            })
            .is_some()
    }

    #[inline]
    #[allow(unused_variables)]
    fn alpha_passes(&self, tri_idx: usize, mat_idx: usize, u: f64, v: f64) -> bool {
        #[cfg(feature = "trace-outdoor")]
        {
            let mask = self.alpha_masks.get(tri_idx).copied().unwrap_or(0);
            let cutoff = self.alpha_cutoffs.get(mat_idx).copied().unwrap_or(0.0);
            alpha_mask_passes(mask, cutoff, u, v)
        }
        #[cfg(not(feature = "trace-outdoor"))]
        true
    }

    /// Nearest spherical area light hit along `ray` closer than `max_t`.
    pub fn intersect_area_light(&self, ray: &Ray, max_t: f64) -> Option<(usize, f64)> {
        let mut best: Option<(usize, f64)> = None;
        let mut limit = max_t;
        for (i, light) in self.area_lights.iter().enumerate() {
            if let Some(t) = light.intersect(ray) {
                if t < limit {
                    limit = t;
                    best = Some((i, t));
                }
            }
        }
        best
    }
}
