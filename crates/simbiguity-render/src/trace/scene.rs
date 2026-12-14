//! Triangle-mesh scene representation and spherical area lights for the
//! reference path tracer.
//!
//! [`TraceScene::from_scene`] builds world-space triangles, a shared
//! [`simbiguity_geometry::Bvh`], per-triangle materials, and lights directly
//! from the [`Scene`] the live WebGL2 renderer draws.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::{Aabb, Bvh, Ray};
use simbiguity_math::{float, Mat4, Vec3};

use crate::brdf::{exposure, multiscatter_lut, point_candela, spot_candela, spot_cone, PI};
use crate::pathtrace::basis;
use crate::photometry::IesProfile;
use crate::probes::EPSILON;
use crate::scene::{LightSource, Scene, Shading, Texture};
use crate::trace::bsdf::Bsdf;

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

/// A spherical area light with uniform surface radiance (optionally shaped
/// by a spotlight cone), sampled over its subtended solid angle for multiple
/// importance sampling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SphereLight {
    /// Centre in world space, metres.
    pub center: Vec3,
    /// Sphere radius, metres (positive).
    pub radius: f64,
    /// Emitted radiance per linear RGB channel, nits (`cd/m²`).
    pub radiance: [f64; 3],
    /// Smooth range cut-off distance (`f64::INFINITY` or `0.0` = none).
    pub range: f64,
    /// Optional spotlight cone `(axis_away_from_lamp, inner_rad, outer_rad)`.
    pub spot: Option<(Vec3, f64, f64)>,
}

impl SphereLight {
    /// Builds a spherical lamp of `radius` metres that puts out `lumens`
    /// uniformly in all directions with linear tint `color`.
    ///
    /// A Lambertian sphere of radius `r` and surface radiance `L` projects a
    /// disc of area `π r²` from afar, so its intensity is `I = L · π r²`
    /// candela (`Φ / 4π`), giving `L = point_candela(Φ) / (π r²)`.
    pub fn from_point(
        center: Vec3,
        radius: f64,
        lumens: f64,
        color: [f32; 3],
        range: f64,
    ) -> SphereLight {
        let r = radius.max(1e-4);
        let l = point_candela(lumens) / (PI * r * r);
        SphereLight {
            center,
            radius: r,
            radiance: color.map(|c| l * f64::from(c)),
            range,
            spot: None,
        }
    }

    /// Builds a spherical spotlight bulb of `radius` metres emitting `lumens`
    /// into the cone `(direction, inner, outer)` so refracted paths from
    /// dielectrics produce physical caustics in photo mode.
    #[allow(clippy::too_many_arguments)]
    pub fn from_spot(
        center: Vec3,
        radius: f64,
        direction: Vec3,
        lumens: f64,
        inner: f64,
        outer: f64,
        color: [f32; 3],
        range: f64,
    ) -> SphereLight {
        let r = radius.max(1e-4);
        let l = spot_candela(lumens, outer) / (PI * r * r);
        let axis = direction.normalize().unwrap_or(-Vec3::Y);
        SphereLight {
            center,
            radius: r,
            radiance: color.map(|c| l * f64::from(c)),
            range,
            spot: Some((axis, inner, outer)),
        }
    }

    /// Emitted radiance leaving the lamp along unit direction `dir_from_light`
    /// (from the lamp toward the illuminated point).
    pub fn radiance_toward(&self, dir_from_light: Vec3) -> [f64; 3] {
        match self.spot {
            Some((axis, inner, outer)) => {
                let c = spot_cone(dir_from_light.dot(axis), inner, outer);
                self.radiance.map(|r| r * c)
            }
            None => self.radiance,
        }
    }

    /// Distance along unit `ray` to the nearest positive intersection (`> EPSILON`).
    pub fn intersect(&self, ray: &Ray) -> Option<f64> {
        let oc = ray.origin - self.center;
        let b = oc.dot(ray.dir);
        let c = oc.length_squared() - self.radius * self.radius;
        let disc = b * b - c;
        if disc < 0.0 {
            return None;
        }
        let s = float::sqrt(disc);
        let t0 = -b - s;
        if t0 > EPSILON {
            return Some(t0);
        }
        let t1 = -b + s;
        if t1 > EPSILON {
            Some(t1)
        } else {
            None
        }
    }

    /// Solid angle subtended by this sphere as seen from `point`, steradians.
    pub fn solid_angle(&self, point: Vec3) -> f64 {
        let d2 = (self.center - point).length_squared();
        let r2 = self.radius * self.radius;
        if d2 <= r2 {
            return 4.0 * PI;
        }
        let cos_max = float::sqrt((1.0 - r2 / d2).max(0.0));
        2.0 * PI * (1.0 - cos_max)
    }

    /// Solid-angle PDF of sampling `dir` from `point` onto this sphere.
    /// Zero if `dir` does not hit the sphere.
    pub fn pdf(&self, point: Vec3, dir: Vec3) -> f64 {
        if self.intersect(&Ray::new(point, dir)).is_none() {
            return 0.0;
        }
        let omega = self.solid_angle(point);
        if omega > 0.0 {
            1.0 / omega
        } else {
            0.0
        }
    }

    /// Uniformly samples a direction within the cone subtended by this sphere
    /// from `point`. Returns `(unit_dir, hit_distance, pdf_solid_angle)`.
    pub fn sample(&self, point: Vec3, rng: &mut Rng) -> Option<(Vec3, f64, f64)> {
        let to_c = self.center - point;
        let d2 = to_c.length_squared();
        let r2 = self.radius * self.radius;
        if d2 <= r2 {
            return None;
        }
        let d = float::sqrt(d2);
        let w = to_c * (1.0 / d);
        let cos_max = float::sqrt((1.0 - r2 / d2).max(0.0));
        let omega = 2.0 * PI * (1.0 - cos_max);
        if omega <= 0.0 {
            return None;
        }
        let u1 = rng.next_f64();
        let u2 = rng.next_f64();
        let cos_theta = 1.0 - u1 + u1 * cos_max;
        let sin_theta = float::sqrt((1.0 - cos_theta * cos_theta).max(0.0));
        let (s_phi, c_phi) = float::sin_cos(2.0 * PI * u2);
        let (u, v) = basis(w);
        let dir =
            (u * (sin_theta * c_phi) + v * (sin_theta * s_phi) + w * cos_theta).normalize()?;
        let dist = self.intersect(&Ray::new(point, dir))?;
        Some((dir, dist, 1.0 / omega))
    }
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
    bvh: Bvh,
    /// Surface materials indexed by [`TraceTriangle::material`].
    pub materials: Vec<TraceMaterial>,
    /// Per-material shadow-casting flag (mirrors `shadow_pass::casts_shadow`:
    /// emissive luminaire housings such as glowing bulbs and translucent drum
    /// shades do not occlude direct shadow rays).
    casts_shadow: Vec<bool>,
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
        TraceScene {
            triangles: Vec::new(),
            tangents: Vec::new(),
            bvh: Bvh::build(&[]),
            materials: Vec::new(),
            casts_shadow: Vec::new(),
            lights: Vec::new(),
            ies_profiles: Vec::new(),
            ies_avg_cd: Vec::new(),
            area_lights: Vec::new(),
            sky: [0.0; 3],
            ev100: 4.0,
            ess_lut: None,
        }
    }

    /// Builds a [`TraceScene`] directly from a renderer [`Scene`].
    ///
    /// Point lights paired with a small unlit bulb mesh centred on the same
    /// position are promoted to [`SphereLight`]s so MIS sees finite lamp
    /// geometry and bulbs do not occlude their own shadow rays.
    pub fn from_scene(scene: &Scene) -> TraceScene {
        let mut area_lights = Vec::new();
        let mut lights = Vec::new();
        let mut promoted_nodes = alloc::vec![false; scene.nodes.len()];

        for &light in &scene.lights {
            match light {
                LightSource::Point {
                    position,
                    lumens,
                    range,
                    color,
                } => {
                    if let Some((node_idx, radius)) =
                        find_bulb_node(scene, position, &promoted_nodes)
                    {
                        promoted_nodes[node_idx] = true;
                        area_lights.push(SphereLight::from_point(
                            position, radius, lumens, color, range,
                        ));
                        continue;
                    }
                }
                LightSource::Spot {
                    position,
                    direction,
                    lumens,
                    inner,
                    outer,
                    range,
                    color,
                } => {
                    if let Some((node_idx, radius)) =
                        find_bulb_node(scene, position, &promoted_nodes)
                    {
                        promoted_nodes[node_idx] = true;
                        area_lights.push(SphereLight::from_spot(
                            position, radius, direction, lumens, inner, outer, color, range,
                        ));
                        continue;
                    }
                }
                LightSource::Area {
                    position,
                    shape: crate::scene::LightShape::Sphere { radius },
                    lumens,
                    range,
                    color,
                    ies: None,
                    ..
                } => {
                    if let Some((node_idx, _)) = find_bulb_node(scene, position, &promoted_nodes) {
                        promoted_nodes[node_idx] = true;
                    }
                    area_lights.push(SphereLight::from_point(
                        position, radius, lumens, color, range,
                    ));
                    continue;
                }
                _ => {}
            }
            lights.push(light);
        }

        let mut triangles = Vec::new();
        let mut tangents = Vec::new();
        let mut boxes = Vec::new();
        let mut materials = Vec::new();
        let mut casts_shadow = Vec::new();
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
            materials.push(TraceMaterial {
                bsdf: Bsdf::from_material(&mat),
                emission,
            });
            casts_shadow
                .push(!(node.material.shading == Shading::Unlit && node.material.emissive > 0.0));
            append_node_triangles(
                mesh,
                &node.transform,
                mat_idx,
                &mut triangles,
                &mut tangents,
                &mut boxes,
            );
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
            materials,
            casts_shadow,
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
        let needs_lut = materials.iter().any(|m| {
            matches!(
                m.bsdf,
                Bsdf::Clearcoat {
                    multiscatter: true,
                    ..
                } | Bsdf::AnisoGgx {
                    multiscatter: true,
                    ..
                } | Bsdf::Layered {
                    multiscatter: true,
                    ..
                } | Bsdf::Spectral {
                    multiscatter: true,
                    ..
                }
            )
        });
        let casts_shadow = alloc::vec![true; materials.len()];
        TraceScene {
            bvh: Bvh::build(&boxes),
            triangles,
            tangents: Vec::new(),
            materials,
            casts_shadow,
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

/// Checks whether a visible unlit bulb mesh sits at `position` so the point
/// light and bulb sphere merge into one [`SphereLight`].
fn find_bulb_node(scene: &Scene, position: Vec3, used: &[bool]) -> Option<(usize, f64)> {
    for (i, node) in scene.nodes.iter().enumerate() {
        if used[i] || !node.visible || node.material.shading != Shading::Unlit {
            continue;
        }
        let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
            continue;
        };
        let bounds = mesh.bounds().transformed(&node.transform);
        let centre = bounds.centre();
        if (centre - position).length() > 0.01 {
            continue;
        }
        let ext = (bounds.max - bounds.min) * 0.5;
        let radius = (ext.x + ext.y + ext.z) / 3.0;
        if radius > 1e-4 && radius < 0.5 {
            return Some((i, radius));
        }
    }
    None
}

/// Transforms `mesh`'s triangles into world space and appends them to
/// `triangles` and `boxes`.
fn append_node_triangles(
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
