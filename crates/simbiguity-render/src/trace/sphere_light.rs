//! Spherical area light representation and solid-angle sampling for MIS path
//! tracing.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Ray;
use simbiguity_math::{float, Vec3};

use crate::brdf::{point_candela, spot_candela, spot_cone, PI};
use crate::pathtrace::basis;
use crate::probes::EPSILON;
use crate::scene::{LightShape, LightSource, Scene, Shading};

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

/// Checks whether a visible unlit bulb mesh sits at `position` so the point
/// light and bulb sphere merge into one [`SphereLight`].
pub(super) fn find_bulb_node(scene: &Scene, position: Vec3, used: &[bool]) -> Option<(usize, f64)> {
    for (i, node) in scene.nodes.iter().enumerate() {
        if used.get(i).copied().unwrap_or(false)
            || !node.visible
            || node.material.shading != Shading::Unlit
        {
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

/// Splits `scene.lights` into analytic lights and promoted [`SphereLight`]s,
/// returning `(lights, area_lights, promoted_nodes)`.
pub(super) fn collect_scene_lights(
    scene: &Scene,
) -> (Vec<LightSource>, Vec<SphereLight>, Vec<bool>) {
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
                if let Some((node_idx, radius)) = find_bulb_node(scene, position, &promoted_nodes) {
                    if let Some(slot) = promoted_nodes.get_mut(node_idx) {
                        *slot = true;
                    }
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
                if let Some((node_idx, radius)) = find_bulb_node(scene, position, &promoted_nodes) {
                    if let Some(slot) = promoted_nodes.get_mut(node_idx) {
                        *slot = true;
                    }
                    area_lights.push(SphereLight::from_spot(
                        position, radius, direction, lumens, inner, outer, color, range,
                    ));
                    continue;
                }
            }
            LightSource::Area {
                position,
                shape: LightShape::Sphere { radius },
                lumens,
                range,
                color,
                ies: None,
                ..
            } => {
                if let Some((node_idx, _)) = find_bulb_node(scene, position, &promoted_nodes) {
                    if let Some(slot) = promoted_nodes.get_mut(node_idx) {
                        *slot = true;
                    }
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
    (lights, area_lights, promoted_nodes)
}
