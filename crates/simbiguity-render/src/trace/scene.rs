//! Triangle-mesh scene representation and spherical area lights for the
//! reference path tracer.
//!
//! [`TraceScene::from_scene`] builds world-space triangles, a shared
//! [`simbiguity_geometry::Bvh`], per-triangle materials, and lights directly
//! from the [`Scene`] the live WebGL2 renderer draws.

use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, Bvh, Ray};
use simbiguity_math::{Mat4, Vec3};

use crate::brdf::{exposure, multiscatter_lut, PI};
use crate::pathtrace::basis;
use crate::photometry::IesProfile;
use crate::probes::EPSILON;
use crate::scene::{LightSource, Scene, Shading, Texture};
use crate::trace::bsdf::Bsdf;
#[cfg(feature = "trace-outdoor")]
use crate::trace::outdoor::{
    alpha_mask_passes, append_alpha_tested_triangles, append_outdoor_geometry, detect_alpha_cutoff,
    TraceBuilder,
};
use crate::trace::sphere_light::collect_scene_lights;
pub use crate::trace::sphere_light::SphereLight;

/// One world-space triangle in a [`TraceScene`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceTriangle {
    /// World-space vertex positions.
    pub p: [Vec3; 3],
    /// World-space vertex shading normals (unit length).
    pub n: [Vec3; 3],
    /// Flat geometric normal from counter-clockwise winding (unit length).
    pub face_normal: Vec3,
    /// Index into [`TraceScene::materials`].
    pub material: usize,
}

/// Surface BSDF and self-emission stored in a [`TraceScene`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceMaterial {
    /// Scattering model.
    pub bsdf: Bsdf,
    /// Self-emitted radiance per RGB channel, nits (`cd/m²`).
    pub emission: [f64; 3],
}

/// Where a ray hits a triangle in a [`TraceScene`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TraceHit {
    /// Distance along the ray, metres.
    pub distance: f64,
    /// World-space hit point.
    pub point: Vec3,
    /// Interpolated shading normal (unit length, flipped to face the ray).
    pub normal: Vec3,
    /// Flat geometric normal (unit length, flipped to face the ray).
    pub geo_normal: Vec3,
    /// `true` when the ray struck the outside (counter-clockwise front) of the
    /// triangle, `false` when exiting from inside a closed solid.
    pub front_face: bool,
    /// Orthonormal world-space tangent at the hit point (for anisotropy).
    pub tangent: Vec3,
    /// Orthonormal world-space bitangent at the hit point (for anisotropy).
    pub bitangent: Vec3,
    /// Hit triangle index.
    pub triangle: usize,
    /// Material index in [`TraceScene::materials`].
    pub material: usize,
}

/// Triangle-mesh scene accelerated by a shared [`Bvh`] for path tracing.
#[derive(Debug, Clone)]
pub struct TraceScene {
    /// World-space triangles.
    pub triangles: Vec<TraceTriangle>,
    /// Per-triangle vertex tangents and bitangent signs (`empty` if none).
    tangents: Vec<([Vec3; 3], f64)>,
    /// Per-triangle packed barycentric alpha mask (`0` = opaque).
    alpha_masks: Vec<u32>,
    bvh: Bvh,
    /// Surface materials indexed by [`TraceTriangle::material`].
    pub materials: Vec<TraceMaterial>,
    /// Per-material shadow-casting flag (mirrors `shadow_pass::casts_shadow`:
    /// emissive luminaire housings such as glowing bulbs and translucent drum
    /// shades do not occlude direct shadow rays).
    casts_shadow: Vec<bool>,
    /// Per-material alpha cutout threshold (`0.0` = opaque; `> 0.0` = alpha-tested
    /// foliage or octahedral impostor silhouette).
    alpha_cutoffs: Vec<f32>,
    /// Analytic lights evaluated by next-event estimation.
    pub lights: Vec<LightSource>,
    /// Photometric IES profiles referenced by [`LightSource::Area::ies`].
    pub ies_profiles: Vec<IesProfile>,
    /// Cached average candela (`total_lumens() / 4π`) per `ies_profiles` entry.
    pub(crate) ies_avg_cd: Vec<f64>,
    /// Spherical area lights evaluated by MIS (light + BSDF sampling).
    pub area_lights: Vec<SphereLight>,
    /// Uniform sky radiance (nits) returned when a ray misses everything.
    pub sky: [f64; 3],
    /// Camera exposure value EV₁₀₀.
    pub ev100: f64,
    /// Cached 32×32 GGX directional-albedo LUT when any material uses
    /// multiple-scattering energy compensation.
    pub ess_lut: Option<Texture>,
}

impl TraceScene {
    /// An empty scene with black sky and no lights.
    pub fn empty() -> TraceScene {
        Self::from_parts(Vec::new(), Vec::new(), Vec::new(), Vec::new(), [0.0; 3])
    }

    /// Builds a [`TraceScene`] directly from a renderer [`Scene`].
    ///
    /// Point lights paired with a small unlit bulb mesh centred on the same
    /// position are promoted to [`SphereLight`]s so MIS sees finite lamp
    /// geometry and bulbs do not occlude their own shadow rays.
    pub fn from_scene(scene: &Scene) -> TraceScene {
        let (lights, area_lights, promoted_nodes) = collect_scene_lights(scene);

        let mut triangles = Vec::new();
        let mut tangents = Vec::new();
        #[allow(unused_mut)]
        let mut alpha_masks = Vec::new();
        let mut boxes = Vec::new();
        let mut materials = Vec::new();
        let mut casts_shadow = Vec::new();
        let mut alpha_cutoffs = Vec::new();
        let exp = exposure(scene.ev100).max(1e-12);
        let mut needs_lut = scene.energy_lut.is_some();
        let tex_means = crate::scene::texture_means(&scene.textures);

        for (node_idx, node) in scene.nodes.iter().enumerate() {
            if !node.visible || promoted_nodes[node_idx] || node.material.shading == Shading::Glow {
                continue;
            }
            let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
                continue;
            };
            let mat = crate::scene::resolve_textured_material(node.material, &tex_means);
            let mat_idx = materials.len();
            let emission = match mat.shading {
                Shading::Unlit => mat.color.map(|c| f64::from(c) / exp),
                _ if mat.emissive > 0.0 => mat
                    .color
                    .map(|c| f64::from(c) * f64::from(mat.emissive) / exp),
                _ => [0.0; 3],
            };
            if mat.multiscatter {
                needs_lut = true;
            }
            #[cfg(feature = "trace-outdoor")]
            let alpha_cutoff = if node.material.maps.packed_surface {
                0.0
            } else {
                detect_alpha_cutoff(&scene.textures, node.material.maps.albedo)
            };
            #[cfg(not(feature = "trace-outdoor"))]
            let alpha_cutoff = 0.0;
            materials.push(TraceMaterial {
                bsdf: Bsdf::from_material(&mat),
                emission,
            });
            casts_shadow
                .push(!(node.material.shading == Shading::Unlit && node.material.emissive > 0.0));
            alpha_cutoffs.push(alpha_cutoff);
            #[cfg(feature = "trace-outdoor")]
            {
                let alpha_tex = node
                    .material
                    .maps
                    .albedo
                    .and_then(|id| scene.textures.get(id.0 as usize));
                let mut builder = TraceBuilder {
                    triangles: &mut triangles,
                    tangents: &mut tangents,
                    alpha_masks: &mut alpha_masks,
                    boxes: &mut boxes,
                    materials: &mut materials,
                    casts_shadow: &mut casts_shadow,
                    alpha_cutoffs: &mut alpha_cutoffs,
                    needs_lut: &mut needs_lut,
                };
                append_alpha_tested_triangles(
                    mesh,
                    &node.transform,
                    mat_idx,
                    alpha_tex,
                    alpha_cutoff,
                    &mut builder,
                );
            }
            #[cfg(not(feature = "trace-outdoor"))]
            append_node_triangles(
                mesh,
                &node.transform,
                mat_idx,
                &mut triangles,
                &mut tangents,
                &mut boxes,
            );
        }

        #[cfg(feature = "trace-outdoor")]
        {
            let mut builder = TraceBuilder {
                triangles: &mut triangles,
                tangents: &mut tangents,
                alpha_masks: &mut alpha_masks,
                boxes: &mut boxes,
                materials: &mut materials,
                casts_shadow: &mut casts_shadow,
                alpha_cutoffs: &mut alpha_cutoffs,
                needs_lut: &mut needs_lut,
            };
            append_outdoor_geometry(scene, &tex_means, exp, &mut builder);
        }

        let sky = if scene.ambient_lux > 0.0 {
            [scene.ambient_lux / PI; 3]
        } else {
            [0.0; 3]
        };

        let ess_lut = if needs_lut {
            scene
                .energy_lut
                .and_then(|id| scene.textures.get(id.0 as usize).cloned())
                .or_else(|| Some(multiscatter_lut()))
        } else {
            None
        };

        let ies_avg_cd = scene
            .ies_profiles
            .iter()
            .map(|p| p.total_lumens() / (4.0 * PI))
            .collect();

        TraceScene {
            bvh: Bvh::build(&boxes),
            triangles,
            tangents,
            alpha_masks,
            materials,
            casts_shadow,
            alpha_cutoffs,
            lights,
            ies_profiles: scene.ies_profiles.clone(),
            ies_avg_cd,
            area_lights,
            sky,
            ev100: scene.ev100,
            ess_lut,
        }
    }

    /// Adds a mesh with `transform` and `material`, then rebuilds the BVH.
    /// Useful for building focused test scenes directly.
    pub fn from_parts(
        triangles: Vec<TraceTriangle>,
        materials: Vec<TraceMaterial>,
        lights: Vec<LightSource>,
        area_lights: Vec<SphereLight>,
        sky: [f64; 3],
    ) -> TraceScene {
        let boxes: Vec<Aabb> = triangles.iter().map(|t| Aabb::around(t.p)).collect();
        let needs_lut = materials.iter().any(|m| match m.bsdf {
            Bsdf::Clearcoat { multiscatter, .. }
            | Bsdf::AnisoGgx { multiscatter, .. }
            | Bsdf::Layered { multiscatter, .. }
            | Bsdf::Spectral { multiscatter, .. } => multiscatter,
            _ => false,
        });
        let casts_shadow = alloc::vec![true; materials.len()];
        let alpha_cutoffs = alloc::vec![0.0; materials.len()];
        TraceScene {
            bvh: Bvh::build(&boxes),
            triangles,
            tangents: Vec::new(),
            alpha_masks: Vec::new(),
            materials,
            casts_shadow,
            alpha_cutoffs,
            lights,
            ies_profiles: Vec::new(),
            ies_avg_cd: Vec::new(),
            area_lights,
            sky,
            ev100: 4.0,
            ess_lut: needs_lut.then(multiscatter_lut),
        }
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

    /// Read-only access to the shared triangle [`Bvh`].
    pub fn bvh(&self) -> &Bvh {
        &self.bvh
    }

    /// Per-material shadow-casting flags (indexed by [`TraceTriangle::material`]).
    pub fn casts_shadow(&self) -> &[bool] {
        &self.casts_shadow
    }

    /// Per-material alpha cutout threshold (`0.0` = opaque; `> 0.0` = alpha-tested
    /// foliage or impostor silhouette), indexed by [`TraceTriangle::material`].
    pub fn alpha_cutoffs(&self) -> &[f32] {
        &self.alpha_cutoffs
    }

    /// Per-triangle packed barycentric alpha masks (`0` = opaque).
    pub fn alpha_masks(&self) -> &[u32] {
        &self.alpha_masks
    }

    /// Per-triangle vertex tangents and bitangent signs (`empty` if none).
    pub fn tangents(&self) -> &[([Vec3; 3], f64)] {
        &self.tangents
    }

    /// Serializes this scene and its existing [`Bvh`] into the deterministic
    /// 16-byte-aligned `WGPT` binary buffer consumed by the WebGPU path tracer.
    pub fn pack_gpu_scene(&self) -> Vec<u8> {
        crate::trace::gpu_pack::pack_trace_scene_only(self)
    }
}

/// Transforms `mesh`'s triangles into world space and appends them to
/// `triangles` and `boxes`.
pub(super) fn append_node_triangles(
    mesh: &crate::mesh::Mesh,
    transform: &Mat4,
    material: usize,
    triangles: &mut Vec<TraceTriangle>,
    tangents: &mut Vec<([Vec3; 3], f64)>,
    boxes: &mut Vec<Aabb>,
) {
    let normal_mat = transform
        .inverse()
        .map(|inv| inv.transpose())
        .unwrap_or(*transform);
    let has_surf = mesh.has_surface();
    for tri in mesh.indices.chunks_exact(3) {
        let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let p0 = transform.transform_point(mesh.position(i0));
        let p1 = transform.transform_point(mesh.position(i1));
        let p2 = transform.transform_point(mesh.position(i2));
        let face = (p1 - p0).cross(p2 - p0);
        let Some(face_normal) = face.normalize() else {
            continue;
        };
        let xform_n = |idx: usize| {
            normal_mat
                .transform_vector(mesh.normal(idx))
                .normalize()
                .unwrap_or(face_normal)
        };
        let n0 = xform_n(i0);
        let n1 = xform_n(i1);
        let n2 = xform_n(i2);
        triangles.push(TraceTriangle {
            p: [p0, p1, p2],
            n: [n0, n1, n2],
            face_normal,
            material,
        });
        if has_surf {
            let (t0, w0) = mesh.tangent(i0);
            let (t1, _) = mesh.tangent(i1);
            let (t2, _) = mesh.tangent(i2);
            let xt = |v: Vec3| transform.transform_vector(v).normalize().unwrap_or(Vec3::X);
            tangents.push(([xt(t0), xt(t1), xt(t2)], w0));
        } else {
            let (t, _) = basis(face_normal);
            tangents.push(([t, t, t], 1.0));
        }
        boxes.push(Aabb::around([p0, p1, p2]));
    }
}
