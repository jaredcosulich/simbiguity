//! The world as the probes' rays see it: boxes in a BVH, the lamps that
//! light them, and the sky beyond.

use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, Bvh, Ray};
use simbiguity_math::{float, Vec3};

use crate::brdf::{illuminance_with_ies_cached, PI};
use crate::photometry::IesProfile;
use crate::scene::{LightShape, LightSource, Scene, Shading};

/// Surfaces are hit a little short (metres), so a shadow ray or bounce
/// starting there does not hit the surface it started on.
pub const EPSILON: f64 = 1e-4;

/// One surface rays can hit: a box of one diffuse colour that may glow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiBox {
    /// Where it is.
    pub bounds: Aabb,
    /// Diffuse albedo, linear RGB `0..1`: the fraction of light it scatters.
    pub albedo: [f64; 3],
    /// Light it gives off itself: luminance, cd/m² (nits), per channel.
    pub emission: [f64; 3],
}

/// Where a ray met a [`GiScene`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SurfaceHit {
    /// Distance along the ray, metres.
    pub distance: f64,
    /// The point hit.
    pub point: Vec3,
    /// The face's outward normal.
    pub normal: Vec3,
    /// Which box.
    pub index: usize,
    /// The ray started inside the box: it saw a back face. (A probe stuck
    /// inside a wall sees nothing but back faces.)
    pub inside: bool,
}

/// One world-space triangle in a [`GiScene`] built from a mesh [`Scene`],
/// referencing its owning [`GiBox`] for albedo and emission.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct GiTri([Vec3; 3], u32);

/// The world as the probes see it: boxes in a bounding volume hierarchy
/// ([`Bvh`], shared with physics and picking), optional exact mesh triangles
/// when built from a [`Scene`], the lamps that light them, and the sky that
/// escaping rays see.
#[derive(Debug, Clone, PartialEq)]
pub struct GiScene {
    /// The surfaces.
    pub boxes: Vec<GiBox>,
    /// Shared BVH over `triangles` (when non-empty) or `boxes` otherwise.
    bvh: Bvh,
    pub(super) triangles: Vec<GiTri>,
    /// The lamps (direct light, with shadow rays).
    pub lights: Vec<LightSource>,
    /// Photometric IES profiles referenced by [`LightSource::Area::ies`].
    pub ies_profiles: Vec<IesProfile>,
    /// Cached average candela (`total_lumens() / 4π`) per `ies_profiles` entry.
    ies_avg_cd: Vec<f64>,
    /// Radiance of whatever a ray sees when it escapes (nits).
    pub sky: [f64; 3],
    /// Light assumed to reach surfaces outside every probe grid, lux: the
    /// same even glow the shader uses there.
    pub ambient_lux: f64,
}

impl GiScene {
    /// A scene of `boxes` lit by `lights`, with a black sky.
    pub fn new(boxes: Vec<GiBox>, lights: Vec<LightSource>) -> GiScene {
        let bvh = Bvh::build(&boxes.iter().map(|b| b.bounds).collect::<Vec<_>>());
        GiScene {
            boxes,
            bvh,
            triangles: Vec::new(),
            lights,
            ies_profiles: Vec::new(),
            ies_avg_cd: Vec::new(),
            sky: [0.0; 3],
            ambient_lux: 0.0,
        }
    }

    /// The boxes and exact mesh triangles of every visible, opaque PBR node of
    /// `scene`, with its diffuse colour (a metal scatters nothing diffusely)
    /// and glow, and the scene's lamps and ambient light.
    pub fn from_scene(scene: &Scene) -> GiScene {
        Self::build_from_scene(scene, false, true)
    }

    /// Multi-room variant of [`Self::from_scene`] that proxies high-polygon
    /// compact props by their bounding box so multi-room probe baking stays
    /// responsive in WebAssembly while walls, doorways and large surfaces keep
    /// exact triangles.
    pub(crate) fn from_scene_multi_room(scene: &Scene) -> GiScene {
        Self::build_from_scene(scene, true, true)
    }

    #[inline(never)]
    pub(super) fn build_from_scene(
        scene: &Scene,
        proxy_compact_props: bool,
        include_triangles: bool,
    ) -> GiScene {
        let tex_means = crate::scene::texture_means(&scene.textures);
        let mut boxes = Vec::new();
        let mut triangles = Vec::new();
        let mut tri_boxes = Vec::new();
        for (i, n) in scene.nodes.iter().enumerate() {
            if !n.visible
                || n.material.shading != Shading::Pbr
                || n.material.is_blended()
                || n.material.is_transmissive()
            {
                continue;
            }
            let bounds = scene.world_bounds(crate::scene::NodeId(i));
            let m = crate::scene::resolve_textured_material(n.material, &tex_means);
            #[cfg(feature = "wear")]
            let m = crate::wear::apply_mean_mesh_wear(m, scene.mesh_wear(n.mesh));
            let diffuse = f64::from(1.0 - m.metallic.clamp(0.0, 1.0));
            let c = m.color.map(f64::from);
            // Zero emission on small bulb shells coincident with a LightSource
            // so probes do not double-count direct lamp radiance.
            let emit = if m.emissive > 0.0 && is_light_bulb_bounds(&bounds, &scene.lights) {
                0.0
            } else {
                f64::from(m.emissive)
            };
            let box_index = boxes.len();
            boxes.push(GiBox {
                bounds,
                albedo: c.map(|x| x * diffuse),
                emission: c.map(|x| x * emit),
            });
            if !include_triangles {
                continue;
            }
            let mesh_id = n.lod.last().map_or(n.mesh, |l| l.mesh);
            if let Some(mesh) = scene.meshes.get(mesh_id.0 as usize) {
                let sz = bounds.size();
                if proxy_compact_props && mesh.indices.len() > 192 && sz.x.min(sz.y).min(sz.z) < 1.2
                {
                    push_aabb_tris(bounds, box_index as u32, &mut triangles, &mut tri_boxes);
                } else {
                    let vc = mesh.vertex_count();
                    for tri in mesh.indices.chunks_exact(3) {
                        let mut p = [Vec3::ZERO; 3];
                        let mut bb = Aabb::EMPTY;
                        let mut ok = true;
                        for (dst, &raw) in p.iter_mut().zip(tri) {
                            let idx = raw as usize;
                            if idx >= vc {
                                ok = false;
                                break;
                            }
                            let pt = n.transform.transform_point(mesh.position(idx));
                            *dst = pt;
                            bb = bb.including(pt);
                        }
                        if ok {
                            triangles.push(GiTri(p, box_index as u32));
                            tri_boxes.push(bb);
                        }
                    }
                }
            }
        }
        if triangles.is_empty() {
            tri_boxes.extend(boxes.iter().map(|b| b.bounds));
        }
        let ies_avg_cd = scene
            .ies_profiles
            .iter()
            .map(|p| p.total_lumens() / (4.0 * PI))
            .collect();
        GiScene {
            boxes,
            bvh: Bvh::build(&tri_boxes),
            triangles,
            lights: scene.lights.clone(),
            ies_profiles: scene.ies_profiles.clone(),
            ies_avg_cd,
            sky: [0.0; 3],
            ambient_lux: scene.ambient_lux,
        }
    }

    /// Distance along `ray` to primitive `i` within `(min_t, max_t]`, or `None`.
    fn hit_t(&self, ray: &Ray, i: usize, min_t: f64, max_t: f64) -> Option<f64> {
        if !self.triangles.is_empty() {
            let tri = self.triangles.get(i)?;
            let h = ray.intersect_triangle(tri.0[0], tri.0[1], tri.0[2])?;
            (h.t > min_t && h.t <= max_t).then_some(h.t)
        } else {
            self.boxes
                .get(i)?
                .bounds
                .intersect(ray)
                .filter(|&t| t <= max_t)
        }
    }

    /// The nearest surface along the ray from `origin` in unit direction
    /// `dir`, no further than `max` metres.
    pub fn cast(&self, origin: Vec3, dir: Vec3, max: f64) -> Option<SurfaceHit> {
        let ray = Ray::new(origin, dir);
        let (index, distance) = self
            .bvh
            .nearest(&ray, |i| self.hit_t(&ray, i, EPSILON, max))?;
        let point = origin + dir * distance;
        if let Some(tri) = self.triangles.get(index) {
            let gn = (tri.0[1] - tri.0[0])
                .cross(tri.0[2] - tri.0[0])
                .normalize()
                .unwrap_or(-dir);
            let box_idx = tri.1 as usize;
            let inside = gn.dot(dir) > 0.0
                && self
                    .boxes
                    .get(box_idx)
                    .is_some_and(|b| b.bounds.contains(origin));
            let normal = if inside {
                -dir
            } else if gn.dot(dir) < 0.0 {
                gn
            } else {
                -gn
            };
            return Some(SurfaceHit {
                distance,
                point,
                normal,
                index: box_idx,
                inside,
            });
        }
        let b = &self.boxes.get(index)?.bounds;
        let inside = distance <= 0.0;
        Some(SurfaceHit {
            distance,
            point,
            normal: face_normal(b, point, dir, inside),
            index,
            inside,
        })
    }

    /// Whether nothing blocks the straight line from `from` toward unit
    /// direction `dir` for `distance` metres.
    pub fn clear(&self, from: Vec3, dir: Vec3, distance: f64) -> bool {
        if distance <= 0.0 {
            return true;
        }
        let ray = Ray::new(from, dir);
        let mut hit = false;
        self.bvh
            .nearest(&ray, |i| {
                if !hit && self.hit_t(&ray, i, -1e-12, distance).is_some() {
                    hit = true;
                    Some(-1.0)
                } else {
                    None
                }
            })
            .is_none()
    }

    /// Light arriving at `point` (on a surface facing `normal`) straight
    /// from the lamps, lux per channel: each lamp's illuminance
    /// ([`crate::brdf::illuminance`]) times its colour, if a shadow ray reaches it.
    pub fn direct(&self, point: Vec3, normal: Vec3) -> [f64; 3] {
        let mut e = [0.0; 3];
        for l in &self.lights {
            let (unit, strength, color) = unit_light(l);
            let lux = self.unit_direct(point, normal, &unit) * strength;
            for (o, c) in e.iter_mut().zip(color) {
                *o += lux * f64::from(c);
            }
        }
        e
    }

    /// Illuminance at `point` facing `normal` from `light` (lux), zero if
    /// anything blocks the way to it.
    pub fn unit_direct(&self, point: Vec3, normal: Vec3, light: &LightSource) -> f64 {
        let from = point + normal * EPSILON;
        let lux =
            illuminance_with_ies_cached(light, from, normal, &self.ies_profiles, &self.ies_avg_cd);
        if lux <= 0.0 {
            return 0.0;
        }
        let (dir, distance) = match light.without_spectrum() {
            LightSource::Sun { direction, .. } => (direction.normalize(), 1.0e4),
            LightSource::Point { position, .. }
            | LightSource::Spot { position, .. }
            | LightSource::Projector { position, .. }
            | LightSource::Area { position, .. } => {
                let to = position - from;
                let d = to.length();
                (to.normalize(), d - EPSILON)
            }
            #[cfg(feature = "spectral-shading")]
            LightSource::Spectral { .. } => (None, 0.0),
        };
        match dir {
            Some(dir) if self.clear(from, dir, distance) => lux,
            _ => 0.0,
        }
    }
}

/// `light` at unit strength (1 lux of sun or projector, 1 lumen of lamp),
/// its real strength, and its colour. Illuminance is proportional to
/// strength, so what a lamp of unit strength gives a point (shadows
/// included) can be worked out once and scaled as the lamp dims.
///
/// The probes count a projector's light as if its picture were white,
/// times its tint: the bounce light of a picture is a soft average of its
/// colours, and a probe cannot afford to look the picture up per ray.
pub fn unit_light(light: &LightSource) -> (LightSource, f64, [f32; 3]) {
    let mut unit = light.without_spectrum();
    let (strength, color) = match &mut unit {
        LightSource::Sun { lux, color, .. } | LightSource::Projector { lux, color, .. } => {
            (core::mem::replace(lux, 1.0), *color)
        }
        LightSource::Point { lumens, color, .. }
        | LightSource::Spot { lumens, color, .. }
        | LightSource::Area { lumens, color, .. } => (core::mem::replace(lumens, 1.0), *color),
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { .. } => (0.0, [0.0; 3]),
    };
    #[cfg(feature = "spectral-shading")]
    let unit = match light.spectrum() {
        Some(bands) => unit.with_bands(bands),
        None => unit,
    };
    (unit, strength, color)
}

/// What [`light_key`] returns: the kind of light, then the numbers that
/// fix where its light lands, zero-padded.
pub(super) type LightKey = [f64; 13];

/// Everything about `light` except its strength and colour: where it is,
/// which way it points, its cone (or picture frame) and reach. Two lights
/// with the same key light every point in the same proportions.
pub(super) fn light_key(light: &LightSource) -> LightKey {
    let mut key = [0.0; 13];
    let mut put = |values: &[f64]| key[..values.len()].copy_from_slice(values);
    match light.without_spectrum() {
        LightSource::Sun { direction, .. } => put(&[0.0, direction.x, direction.y, direction.z]),
        LightSource::Point {
            position, range, ..
        } => put(&[1.0, position.x, position.y, position.z, range]),
        LightSource::Spot {
            position,
            direction,
            inner,
            outer,
            range,
            ..
        } => put(&[
            2.0,
            position.x,
            position.y,
            position.z,
            range,
            direction.x,
            direction.y,
            direction.z,
            inner,
            outer,
        ]),
        LightSource::Projector {
            position,
            direction,
            throw,
            half_width,
            half_height,
            image,
            blur,
            range,
            ..
        } => put(&[
            3.0,
            position.x,
            position.y,
            position.z,
            range,
            direction.x,
            direction.y,
            direction.z,
            half_width,
            half_height,
            throw,
            blur,
            f64::from(image.0),
        ]),
        LightSource::Area {
            position,
            shape,
            range,
            axis,
            ies,
            ..
        } => {
            let ies_k = ies.map_or(0.0, |id| f64::from(id.0 + 1));
            match shape {
                LightShape::Point => put(&[
                    4.0, position.x, position.y, position.z, range, axis.x, axis.y, axis.z, ies_k,
                ]),
                LightShape::Sphere { radius } => put(&[
                    5.0, position.x, position.y, position.z, range, radius, axis.x, axis.y, axis.z,
                    ies_k,
                ]),
                LightShape::Tube {
                    axis: t_axis,
                    length,
                    radius,
                } => put(&[
                    6.0, position.x, position.y, position.z, range, t_axis.x, t_axis.y, t_axis.z,
                    length, radius, ies_k,
                ]),
                LightShape::Rect {
                    right,
                    up,
                    width,
                    height,
                } => put(&[
                    7.0,
                    position.x,
                    position.y,
                    position.z,
                    range,
                    right.x,
                    right.y,
                    right.z,
                    crate::ltc::pack_rect_up_angle(right, up),
                    width,
                    height,
                    ies_k,
                ]),
            }
        }
        #[cfg(feature = "spectral-shading")]
        LightSource::Spectral { .. } => {}
    }
    key
}

/// Appends the 12 triangles of `b` so high-polygon compact props stay fast in
/// diffuse probe ray tracing without changing room-scale occlusion.
fn push_aabb_tris(b: Aabb, box_index: u32, out: &mut Vec<GiTri>, boxes: &mut Vec<Aabb>) {
    let pt = |m: u8| {
        Vec3::new(
            if m & 1 == 0 { b.min.x } else { b.max.x },
            if m & 2 == 0 { b.min.y } else { b.max.y },
            if m & 4 == 0 { b.min.z } else { b.max.z },
        )
    };
    const F: [u8; 36] = [
        0, 2, 3, 0, 3, 1, 4, 5, 7, 4, 7, 6, 0, 1, 5, 0, 5, 4, 2, 6, 7, 2, 7, 3, 0, 4, 6, 0, 6, 2,
        1, 3, 7, 1, 7, 5,
    ];
    for t in F.chunks_exact(3) {
        let p = [pt(t[0]), pt(t[1]), pt(t[2])];
        out.push(GiTri(p, box_index));
        boxes.push(b);
    }
}

/// Returns whether `bounds` is a small bulb shell centred on a positional light.
fn is_light_bulb_bounds(bounds: &Aabb, lights: &[LightSource]) -> bool {
    let diag2 = (bounds.max - bounds.min).length_squared();
    if diag2 <= 0.0 || diag2 >= 0.75 {
        return false;
    }
    let centre = bounds.centre();
    lights.iter().any(|l| match *l {
        LightSource::Point { position, .. }
        | LightSource::Spot { position, .. }
        | LightSource::Area { position, .. } => (centre - position).length_squared() <= 4e-4,
        _ => false,
    })
}

/// The outward normal of the face of `b` that `point` lies on. A ray that
/// started inside sees the inside of the face it leaves through, so its
/// normal points back along the ray.
fn face_normal(b: &Aabb, point: Vec3, dir: Vec3, inside: bool) -> Vec3 {
    if inside {
        return -dir;
    }
    let faces = [
        (float::abs(point.x - b.min.x), -Vec3::X),
        (float::abs(point.x - b.max.x), Vec3::X),
        (float::abs(point.y - b.min.y), -Vec3::Y),
        (float::abs(point.y - b.max.y), Vec3::Y),
        (float::abs(point.z - b.min.z), -Vec3::Z),
        (float::abs(point.z - b.max.z), Vec3::Z),
    ];
    let mut best = faces[0];
    for f in faces {
        if f.0 < best.0 {
            best = f;
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brdf::illuminance;
    use crate::mesh::Mesh;
    use crate::scene::{Material, TextureId};
    use alloc::vec;
    use simbiguity_math::Mat4;

    fn cube(min: Vec3, max: Vec3) -> GiBox {
        GiBox {
            bounds: Aabb { min, max },
            albedo: [0.5; 3],
            emission: [0.0; 3],
        }
    }

    fn lamp(at: Vec3, lumens: f64) -> LightSource {
        LightSource::Point {
            position: at,
            lumens,
            range: f64::INFINITY,
            color: [1.0, 0.5, 0.25],
        }
    }

    fn near(a: f64, b: f64) -> bool {
        float::abs(a - b) <= 1e-9 * float::abs(b).max(1.0)
    }

    /// Two boxes in a row along +x: a ray from the origin hits the nearer
    /// one, 2 m away, on the face that points back at it (−x).
    #[test]
    fn cast_finds_the_nearest_face() {
        let s = GiScene::new(
            vec![
                cube(Vec3::new(5.0, -1.0, -1.0), Vec3::new(6.0, 1.0, 1.0)),
                cube(Vec3::new(2.0, -1.0, -1.0), Vec3::new(3.0, 1.0, 1.0)),
            ],
            vec![],
        );
        let h = s.cast(Vec3::new(0.0, 0.0, 0.0), Vec3::X, 100.0).unwrap();
        assert_eq!(h.index, 1);
        assert!(near(h.distance, 2.0));
        assert_eq!(h.normal, -Vec3::X);
        assert!(!h.inside);
        assert!(near(h.point.x, 2.0));
    }

    /// A ray only looks `max` metres: the box 2 m away is out of reach of
    /// a 1.5 m ray, so `clear` says the way is open.
    #[test]
    fn cast_stops_at_max_distance() {
        let s = GiScene::new(
            vec![cube(Vec3::new(2.0, -1.0, -1.0), Vec3::new(3.0, 1.0, 1.0))],
            vec![],
        );
        assert!(s.cast(Vec3::new(0.0, 0.0, 0.0), Vec3::X, 1.5).is_none());
        assert!(s.clear(Vec3::new(0.0, 0.0, 0.0), Vec3::X, 1.5));
        assert!(!s.clear(Vec3::new(0.0, 0.0, 0.0), Vec3::X, 2.5));
    }

    /// A probe stuck inside a wall sees only the wall's inside: the hit is
    /// marked `inside` at distance 0, with the normal pointing back along
    /// the ray. The probes treat such rays as black.
    #[test]
    fn cast_from_inside_a_box_reports_inside() {
        let s = GiScene::new(
            vec![cube(Vec3::new(-1.0, -1.0, -1.0), Vec3::new(1.0, 1.0, 1.0))],
            vec![],
        );
        let h = s.cast(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, 10.0).unwrap();
        assert!(h.inside);
        assert_eq!(h.normal, -Vec3::Y);
    }

    /// The inverse-square law with a shadow ray: a 1000 lm bulb has
    /// intensity 1000 / 4π cd, so 2 m straight above a floor it gives
    /// E = I / d² = 1000 / (16π) ≈ 19.9 lx, tinted by its colour. Put a box
    /// in the way and the floor gets nothing.
    #[test]
    fn direct_light_is_inverse_square_and_shadowed() {
        let open = GiScene::new(vec![], vec![lamp(Vec3::new(0.0, 2.0, 0.0), 1000.0)]);
        let e = open.direct(Vec3::new(0.0, 0.0, 0.0), Vec3::Y);
        let expected = 1000.0 / (16.0 * core::f64::consts::PI);
        // The shading point is lifted EPSILON off the floor, so allow 0.1 %.
        let about = |a: f64, b: f64| float::abs(a / b - 1.0) < 1e-3;
        assert!(
            about(e[0], expected) && about(e[1], expected * 0.5) && about(e[2], expected * 0.25)
        );
        let blocked = GiScene::new(
            vec![cube(Vec3::new(-0.5, 0.9, -0.5), Vec3::new(0.5, 1.1, 0.5))],
            vec![lamp(Vec3::new(0.0, 2.0, 0.0), 1000.0)],
        );
        assert_eq!(blocked.direct(Vec3::new(0.0, 0.0, 0.0), Vec3::Y), [0.0; 3]);
    }

    /// A sun at 60° from the vertical gives a level floor lux · cos 60° —
    /// half its strength — whatever the distance.
    #[test]
    fn sun_gives_lux_times_cosine() {
        let (s, c) = float::sin_cos(core::f64::consts::FRAC_PI_3);
        let sun = LightSource::Sun {
            direction: Vec3::new(s, c, 0.0),
            lux: 100.0,
            color: [1.0; 3],
        };
        let g = GiScene::new(vec![], vec![sun]);
        assert!(near(
            g.unit_direct(Vec3::new(0.0, 0.0, 0.0), Vec3::Y, &sun),
            50.0
        ));
    }

    /// `unit_light` splits a lamp into "the same lamp at 1 lm", its real
    /// strength and its colour, so cached unit illuminance × strength gives
    /// back the real illuminance.
    #[test]
    fn unit_light_scales_back_to_the_real_light() {
        let l = lamp(Vec3::new(0.0, 2.0, 0.0), 800.0);
        let (unit, strength, color) = unit_light(&l);
        assert_eq!(strength, 800.0);
        assert_eq!(color, [1.0, 0.5, 0.25]);
        let g = GiScene::new(vec![], vec![l]);
        let p = Vec3::new(0.5, 0.0, 0.0);
        let real = illuminance(&l, p + Vec3::Y * EPSILON, Vec3::Y);
        assert!(near(g.unit_direct(p, Vec3::Y, &unit) * strength, real));
    }

    /// A lamp's key ignores how bright and what colour it is (dimming does
    /// not clear the probes' cache) but not where it is (moving it does).
    #[test]
    fn light_key_ignores_strength_but_not_position() {
        let a = lamp(Vec3::new(0.0, 2.0, 0.0), 100.0);
        let b = lamp(Vec3::new(0.0, 2.0, 0.0), 5.0);
        let c = lamp(Vec3::new(0.0, 2.5, 0.0), 100.0);
        assert_eq!(light_key(&a), light_key(&b));
        assert_ne!(light_key(&a), light_key(&c));
    }

    /// A slide projector 3 m above a floor, pointing straight down, set to
    /// give 40 lx at its picture's centre at a 2 m throw. At 3 m the
    /// inverse-square law gives 40 · 2² / 3² ≈ 17.8 lx: the probes count a
    /// projector's light as if its picture were white, times its tint. A
    /// box in the beam shadows the floor; a point outside the picture's
    /// frame gets nothing.
    #[test]
    fn a_projector_lights_its_frame_and_casts_shadows() {
        let proj = LightSource::Projector {
            position: Vec3::new(0.0, 3.0, 0.0),
            direction: Vec3::new(0.0, -1.0, 0.001).normalize().unwrap_or(-Vec3::Y),
            lux: 40.0,
            throw: 2.0,
            half_width: 0.5,
            half_height: 0.5,
            image: TextureId(0),
            blur: 0.0,
            range: 0.0,
            color: [1.0, 0.5, 0.25],
        };
        let open = GiScene::new(vec![], vec![proj]);
        let e = open.direct(Vec3::new(0.0, 0.0, 0.0), Vec3::Y);
        let expected = 40.0 * 4.0 / 9.0;
        let about = |a: f64, b: f64| float::abs(a / b - 1.0) < 2e-3;
        assert!(
            about(e[0], expected) && about(e[1], expected * 0.5),
            "{e:?}"
        );
        assert_eq!(open.direct(Vec3::new(5.0, 0.0, 0.0), Vec3::Y), [0.0; 3]);
        let blocked = GiScene::new(
            vec![cube(Vec3::new(-0.5, 0.9, -0.5), Vec3::new(0.5, 1.1, 0.5))],
            vec![proj],
        );
        assert_eq!(blocked.direct(Vec3::new(0.0, 0.0, 0.0), Vec3::Y), [0.0; 3]);
    }

    /// A projector splits like a lamp: at unit strength it gives 1 lx at
    /// its throw, its real strength is its lux, and turning its lux down
    /// keeps its key (the probes' cache survives dimming), while aiming it
    /// elsewhere or swapping its picture changes the key.
    #[test]
    fn a_projector_has_a_unit_light_and_a_key() {
        let proj = |lux: f64, dir: Vec3, image: u32| LightSource::Projector {
            position: Vec3::new(0.0, 3.0, 0.0),
            direction: dir,
            lux,
            throw: 2.0,
            half_width: 0.5,
            half_height: 0.4,
            image: TextureId(image),
            blur: 0.0,
            range: 0.0,
            color: [1.0; 3],
        };
        let down = Vec3::new(0.0, -1.0, 0.001).normalize().unwrap_or(-Vec3::Y);
        let (unit, strength, _) = unit_light(&proj(40.0, down, 0));
        assert_eq!(strength, 40.0);
        assert!(matches!(unit, LightSource::Projector { lux, .. } if lux == 1.0));
        assert_eq!(
            light_key(&proj(40.0, down, 0)),
            light_key(&proj(3.0, down, 0))
        );
        assert_ne!(
            light_key(&proj(40.0, down, 0)),
            light_key(&proj(40.0, Vec3::X, 0))
        );
        assert_ne!(
            light_key(&proj(40.0, down, 0)),
            light_key(&proj(40.0, down, 1))
        );
    }

    /// The probes see only what the PBR shader lights: a visible PBR box
    /// goes in (a full metal with no diffuse albedo, and a glowing box with
    /// its emission), but unlit, hidden and see-through nodes stay out.
    #[test]
    fn from_scene_keeps_visible_opaque_pbr_nodes() {
        let mut scene = Scene::new();
        let m = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let id = Mat4::IDENTITY;
        scene.add_node(m, id, Material::pbr([0.8, 0.2, 0.2], 0.5, 0.0));
        scene.add_node(m, id, Material::pbr([0.9, 0.8, 0.4], 0.2, 1.0));
        scene.add_node(m, id, Material::pbr([1.0; 3], 0.5, 0.0).with_emissive(2.0));
        scene.add_node(m, id, Material::unlit([1.0; 3]));
        scene.add_node(m, id, Material::pbr([1.0; 3], 0.5, 0.0).with_alpha(0.5));
        let hidden = scene.add_node(m, id, Material::pbr([1.0; 3], 0.5, 0.0));
        scene.node_mut(hidden).visible = false;
        scene.ambient_lux = 7.0;
        let g = GiScene::from_scene(&scene);
        assert_eq!(g.boxes.len(), 3);
        assert!(near(g.boxes[0].albedo[0], f64::from(0.8f32)));
        assert_eq!(g.boxes[1].albedo, [0.0; 3]);
        assert!(near(g.boxes[2].emission[0], 2.0));
        assert_eq!(g.ambient_lux, 7.0);
    }

    /// `GiScene::from_scene_multi_room` proxies compact high-poly furniture
    /// props (`> 64` triangles, shortest dimension `< 1.2 m`) as 12-triangle
    /// AABB boxes while `GiScene::from_scene` retains exact mesh triangles.
    #[test]
    fn from_scene_multi_room_proxies_compact_high_poly_meshes_by_aabb() {
        let mut scene = Scene::new();
        let sphere = scene.add_mesh(Mesh::sphere(0.2, 16, 12)); // 384 triangles, 0.4 m diameter
        let wall = scene.add_mesh(Mesh::cuboid(Vec3::new(4.0, 2.6, 0.1))); // 12 triangles
        scene.add_node(
            sphere,
            Mat4::translation(Vec3::new(1.0, 0.5, 0.0)),
            Material::pbr([0.8, 0.6, 0.3], 0.3, 0.0),
        );
        scene.add_node(
            wall,
            Mat4::translation(Vec3::new(0.0, 1.3, -2.0)),
            Material::pbr([0.7, 0.7, 0.7], 0.8, 0.0),
        );
        let exact = GiScene::from_scene(&scene);
        let multi = GiScene::from_scene_multi_room(&scene);
        assert!(
            exact.triangles.len() > 200,
            "single-room GI keeps exact prop triangles, got {}",
            exact.triangles.len()
        );
        assert_eq!(
            multi.triangles.len(),
            24,
            "multi-room GI proxies compact high-poly sphere + keeps cuboid wall (12 + 12)"
        );
    }

    /// Tracing a mesh triangle from inside a closed cuboid box (`GiScene::from_scene`)
    /// detects the back face (`gn · dir > 0`) and flags `inside = true` with
    /// `normal = -dir`, whereas tracing the same box from outside flags
    /// `inside = false` with an outward-facing normal.
    #[test]
    fn mesh_trace_detects_inside_back_face_when_origin_is_inside_closed_box() {
        let mut scene = Scene::new();
        let cuboid = scene.add_mesh(Mesh::cuboid(Vec3::new(2.0, 2.0, 2.0)));
        scene.add_node(
            cuboid,
            Mat4::IDENTITY,
            Material::pbr([0.6, 0.6, 0.6], 0.8, 0.0),
        );
        let gi = GiScene::from_scene(&scene);
        assert!(
            !gi.triangles.is_empty(),
            "from_scene should populate mesh triangles"
        );

        let inside_hit = gi
            .cast(Vec3::new(0.0, 0.0, 0.0), Vec3::X, 10.0)
            .expect("ray from box center must hit its inner wall");
        assert!(
            inside_hit.inside,
            "ray originating inside a closed mesh box must report inside=true"
        );
        assert!(near(inside_hit.distance, 1.0));
        assert!(
            inside_hit.normal.dot(-Vec3::X) > 0.999,
            "inside hit normal should face back toward ray origin: {:?}",
            inside_hit.normal
        );

        let outside_hit = gi
            .cast(Vec3::new(-3.0, 0.0, 0.0), Vec3::X, 10.0)
            .expect("ray from outside must hit the outer face");
        assert!(
            !outside_hit.inside,
            "ray originating outside a closed mesh box must report inside=false"
        );
        assert!(near(outside_hit.distance, 2.0));
        assert!(
            outside_hit.normal.dot(-Vec3::X) > 0.999,
            "outside hit normal should face outward (-X): {:?}",
            outside_hit.normal
        );
    }
}
