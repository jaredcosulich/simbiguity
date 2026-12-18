//! Triangle-mesh scene representation and spherical area lights for the
//! reference path tracer.
//!
//! [`TraceScene::from_scene`] builds world-space triangles, a shared
//! [`simbiguity_geometry::Bvh`], per-triangle materials, and lights directly
//! from the [`Scene`] the live WebGL2 renderer draws.

use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, Bvh, Ray};
use simbiguity_math::Vec3;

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
pub(super) use crate::trace::refit::append_node_triangles;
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
    pub(super) tangents: Vec<([Vec3; 3], f64)>,
    /// Per-triangle packed barycentric alpha mask (`0` = opaque).
    pub(super) alpha_masks: Vec<u32>,
    pub(super) bvh: Bvh,
    /// Surface materials indexed by [`TraceTriangle::material`].
    pub materials: Vec<TraceMaterial>,
    /// Per-material shadow-casting flag (mirrors `shadow_pass::casts_shadow`:
    /// emissive luminaire housings such as glowing bulbs and translucent drum
    /// shades do not occlude direct shadow rays).
    casts_shadow: Vec<bool>,
    /// Per-material alpha cutout threshold (`0.0` = opaque; `> 0.0` = alpha-tested
    /// foliage or octahedral impostor silhouette).
    alpha_cutoffs: Vec<f32>,
    /// Per-material thin-surface diffuse transmission fraction (`0..=1`).
    transmission_diffuse: Vec<f32>,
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
    /// Directional outdoor sky IBL sampled on sky misses when present.
    #[cfg(feature = "trace-outdoor")]
    pub(crate) sky_ibl: Option<crate::ibl::SkyIbl>,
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
        let mut transmission_diffuse = Vec::new();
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
            #[cfg(feature = "surface-weather")]
            let mat = crate::surface_weather::apply_node_surface_weather(
                mat,
                mesh,
                &node.transform,
                &scene.surface_weather,
            );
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
            let alpha_cutoff = if node.material.alpha_cutoff > 0.0 {
                node.material.alpha_cutoff
            } else if node.material.maps.packed_surface {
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
            transmission_diffuse.push(mat.transmission_diffuse);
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
                    transmission_diffuse: &mut transmission_diffuse,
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
                transmission_diffuse: &mut transmission_diffuse,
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
            transmission_diffuse,
            lights,
            ies_profiles: scene.ies_profiles.clone(),
            ies_avg_cd,
            area_lights,
            sky,
            #[cfg(feature = "trace-outdoor")]
            sky_ibl: crate::trace::outdoor_ocean::trace_outdoor_sky_ibl(scene),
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
        let transmission_diffuse = alloc::vec![0.0; materials.len()];
        TraceScene {
            bvh: Bvh::build(&boxes),
            triangles,
            tangents: Vec::new(),
            alpha_masks: Vec::new(),
            materials,
            casts_shadow,
            alpha_cutoffs,
            transmission_diffuse,
            lights,
            ies_profiles: Vec::new(),
            ies_avg_cd: Vec::new(),
            area_lights,
            sky,
            #[cfg(feature = "trace-outdoor")]
            sky_ibl: None,
            ev100: 4.0,
            ess_lut: needs_lut.then(multiscatter_lut),
        }
    }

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

    /// Per-material thin-surface diffuse transmission fraction (`0..=1`),
    /// indexed by [`TraceTriangle::material`].
    pub fn transmission_diffuse(&self) -> &[f32] {
        &self.transmission_diffuse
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

    /// Updates world-space lights, spherical area lights, IES profiles, sky
    /// radiance, and camera exposure from `scene` without touching geometry
    /// or BVH topology.
    #[inline(never)]
    pub fn update_lights_from_scene(&mut self, scene: &Scene) {
        let (lights, area_lights, _promoted) = collect_scene_lights(scene);
        self.lights = lights;
        self.area_lights = area_lights;
        self.ies_profiles = scene.ies_profiles.clone();
        self.ies_avg_cd = scene
            .ies_profiles
            .iter()
            .map(|p| p.total_lumens() / (4.0 * PI))
            .collect();
        self.sky = if scene.ambient_lux > 0.0 {
            [scene.ambient_lux / PI; 3]
        } else {
            [0.0; 3]
        };
        #[cfg(feature = "trace-outdoor")]
        {
            self.sky_ibl = crate::trace::outdoor_ocean::trace_outdoor_sky_ibl(scene);
        }
        self.ev100 = scene.ev100;
    }
}
