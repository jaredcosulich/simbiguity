//! In-place `O(N)` BVH and triangle refit for animated [`TraceScene`] instances.

use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::{Mat4, Vec3};

use crate::brdf::PI;
use crate::pathtrace::basis;
use crate::scene::{Scene, Shading};
use crate::trace::scene::{TraceScene, TraceTriangle};
use crate::trace::sphere_light::collect_scene_lights;

/// Transforms `mesh`'s triangles into world space and appends them to
/// `triangles`, `tangents`, and `boxes`.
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

impl TraceScene {
    /// Refits world-space triangle positions, normals, tangents, lights, and
    /// BVH bounding boxes in-place from an animated `scene`.
    ///
    /// Returns `true` when the scene's triangle topology matched and the BVH
    /// was refitted in `O(N)` without rebuilding SAH splits. Returns `false`
    /// after performing a full [`Self::from_scene`] rebuild when node
    /// visibility or triangle counts changed.
    #[inline(never)]
    pub fn refit_from_scene(&mut self, scene: &Scene) -> bool {
        let (lights, area_lights, promoted_nodes) = collect_scene_lights(scene);
        let expected_tris = self.triangles.len();
        let expected_mats = self.materials.len();

        let mut new_tris = Vec::with_capacity(expected_tris);
        let mut new_tans = Vec::with_capacity(self.tangents.len());
        let mut new_boxes = Vec::with_capacity(expected_tris);
        let mut mat_idx = 0usize;

        for (node_idx, node) in scene.nodes.iter().enumerate() {
            if !node.visible || promoted_nodes[node_idx] || node.material.shading == Shading::Glow {
                continue;
            }
            let Some(mesh) = scene.meshes.get(node.mesh.0 as usize) else {
                continue;
            };
            append_node_triangles(
                mesh,
                &node.transform,
                mat_idx,
                &mut new_tris,
                &mut new_tans,
                &mut new_boxes,
            );
            mat_idx += 1;
        }

        if mat_idx != expected_mats || new_tris.len() != expected_tris {
            *self = Self::from_scene(scene);
            return false;
        }

        if !self.bvh.refit(&new_boxes) {
            *self = Self::from_scene(scene);
            return false;
        }

        self.triangles = new_tris;
        self.tangents = new_tans;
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
        true
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_geometry::Ray;
    use simbiguity_math::{Mat4, Vec3};

    use crate::mesh::Mesh;
    use crate::scene::{LightSource, Material, Scene};
    use crate::trace::TraceScene;

    fn animated_scene() -> Scene {
        let mut scene = Scene::new();
        let cube = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        scene.add_node(
            cube,
            Mat4::translation(Vec3::new(0.0, 0.5, 0.0)),
            Material::pbr([0.8, 0.2, 0.2], 0.7, 0.0),
        );
        scene.add_node(
            cube,
            Mat4::translation(Vec3::new(4.0, 0.5, 0.0)),
            Material::pbr([0.2, 0.8, 0.2], 0.7, 0.0),
        );
        scene.lights.push(LightSource::Point {
            position: Vec3::new(0.0, 3.0, 0.0),
            lumens: 1500.0,
            range: 0.0,
            color: [1.0, 0.9, 0.8],
        });
        scene
    }

    /// Refitting after moving a node and light updates BVH intersection hits
    /// and light coordinates in-place and returns true.
    #[test]
    fn refit_from_scene_updates_moved_geometry_and_lights_in_place() {
        let mut scene = animated_scene();
        let mut trace = TraceScene::from_scene(&scene);

        // Move node 0 from x=0 to x=-3 and shift light 0 to x=-2.
        scene.nodes[0].transform = Mat4::translation(Vec3::new(-3.0, 0.5, 0.0));
        scene.lights[0] = LightSource::Point {
            position: Vec3::new(-2.0, 3.0, 0.0),
            lumens: 1500.0,
            range: 0.0,
            color: [1.0, 0.9, 0.8],
        };
        assert!(trace.refit_from_scene(&scene));

        let ray_old = Ray::new(Vec3::new(0.0, 0.5, 4.0), -Vec3::Z);
        assert!(trace.intersect(&ray_old, 20.0).is_none());

        let ray_new = Ray::new(Vec3::new(-3.0, 0.5, 4.0), -Vec3::Z);
        let hit = trace
            .intersect(&ray_new, 20.0)
            .expect("moved box must be hit after BVH refit");
        assert!((hit.distance - 3.5).abs() < 1e-6);
        assert_eq!(hit.material, 0);

        match trace.lights[0] {
            LightSource::Point { position, .. } => assert_eq!(position, Vec3::new(-2.0, 3.0, 0.0)),
            _ => panic!("expected point light"),
        }
    }

    /// Hiding a node changes triangle topology, so refit_from_scene falls back
    /// to a full rebuild and returns false.
    #[test]
    fn refit_from_scene_rebuilds_when_topology_changes() {
        let mut scene = animated_scene();
        let mut trace = TraceScene::from_scene(&scene);
        let tris_before = trace.triangles.len();

        scene.nodes[1].visible = false;
        assert!(!trace.refit_from_scene(&scene));
        assert!(trace.triangles.len() < tris_before);
        let ray_hidden = Ray::new(Vec3::new(4.0, 0.5, 4.0), -Vec3::Z);
        assert!(trace.intersect(&ray_hidden, 20.0).is_none());
    }

    /// Calling update_lights_from_scene directly refreshes lights, sky radiance,
    /// and camera EV100 in-place without rebuilding BVH geometry.
    #[test]
    fn update_lights_from_scene_refreshes_lights_sky_and_ev100() {
        let mut scene = animated_scene();
        let mut trace = TraceScene::from_scene(&scene);
        let tri_count = trace.triangles.len();

        scene.lights[0] = LightSource::Point {
            position: Vec3::new(1.5, 2.2, -1.0),
            lumens: 3200.0,
            range: 12.0,
            color: [0.9, 0.95, 1.0],
        };
        scene.ambient_lux = 18.0;
        scene.ev100 = 7.5;

        trace.update_lights_from_scene(&scene);
        assert_eq!(trace.triangles.len(), tri_count);
        assert!((trace.ev100 - 7.5).abs() < 1e-6);
        assert!((trace.sky[0] - 18.0 / core::f64::consts::PI).abs() < 1e-6);
        match trace.lights[0] {
            LightSource::Point {
                position, lumens, ..
            } => {
                assert_eq!(position, Vec3::new(1.5, 2.2, -1.0));
                assert!((lumens - 3200.0).abs() < 1e-6);
            }
            _ => panic!("expected updated point light"),
        }
    }
}
