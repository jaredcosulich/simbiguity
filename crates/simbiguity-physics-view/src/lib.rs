#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![deny(missing_docs)]
//! # simbiguity-physics-view
//!
//! Turns a [`simbiguity_physics::World`] into a 3D [`Scene`] for the
//! renderer: particles become spheres, springs and rods become cylinders,
//! rigid bodies become boxes and balls, and cloth becomes a deforming mesh.
//! It only reads the simulation; physics never depends on this crate.
extern crate alloc;

pub mod breakage;
mod cloth;
pub mod granular;
pub mod hands;
pub mod mechanisms;
pub(crate) mod room_kit;
pub mod smooth;
pub mod softbody;
mod world_draw;

use simbiguity_math::float::acos;
use simbiguity_math::mat::Mat4;
use simbiguity_math::quat::Quat;
use simbiguity_math::vec::Vec3;
use simbiguity_physics::World;
use simbiguity_render::{
    catalog_material, render_material, Finish, Instances, LightSource, Look, Material,
    MaterialCache, Mesh, MeshId, OrbitCamera, Scene,
};

/// Keeps a renderable scene in step with a physics world. Call
/// [`PhysicsView::update`] after each physics step, then draw `scene` from
/// `camera`.
pub struct PhysicsView {
    /// The 3D scene rebuilt from the world on every update.
    pub scene: Scene,
    /// The camera that orbits the scene; the user drags it to look around.
    pub camera: OrbitCamera,
    particle_mesh: MeshId,
    spring_mesh: MeshId,
    rod_mesh: MeshId,
    ground_mesh: MeshId,
    box_mesh: MeshId,
    /// If `Some(n)`, the world's particles form an n × n grid that is drawn
    /// as one surface (mass-spring cloth) instead of separate balls.
    pub cloth_grid: Option<u32>,
    /// The dynamic mesh used to draw that grid, created on first use.
    pub cloth_mesh: Option<MeshId>,
    /// When `true`, each particle leaves a trail of its recent positions, so
    /// orbits are visible as curves.
    pub orbit_trail: bool,
    /// The recorded trail positions, in metres, one list per particle (the
    /// most recent 500 points).
    pub trails: alloc::vec::Vec<alloc::vec::Vec<Vec3>>,
    /// Scratch buffer of per-particle surface normals for shading the cloth
    /// grid, reused between frames to avoid reallocating.
    pub norms_buf: alloc::vec::Vec<Vec3>,
    rope_mesh: MeshId,
    /// One deforming mesh per sheet in `World::cloths` (ropes have none).
    xpbd_meshes: alloc::vec::Vec<Option<MeshId>>,
    /// One deforming mesh per volumetric soft body in `World::soft_bodies`.
    soft_body_meshes: alloc::vec::Vec<Option<MeshId>>,
    /// One deforming mesh per deformable height field in `World::ground_fields`.
    ground_field_meshes: alloc::vec::Vec<Option<MeshId>>,
    /// Low-poly sphere mesh shared by instanced granular particles.
    grain_mesh: MeshId,
    /// Cached procedural catalog textures registered on [`Self::scene`].
    materials: MaterialCache,
    vertex_buf: alloc::vec::Vec<f32>,
    /// Optional per-particle material overrides, indexed by particle index.
    pub particle_materials: alloc::vec::Vec<Option<Material>>,
    /// Optional per-rod material overrides, indexed by rod index.
    pub rod_materials: alloc::vec::Vec<Option<Material>>,
}

impl PhysicsView {
    /// Creates a view with the shared meshes (sphere, cylinders, ground,
    /// box) loaded, a default orbit camera, and trails and cloth off.
    pub fn new() -> Self {
        let mut scene = Scene::new();
        scene.clear = [0.06, 0.07, 0.09, 1.0];
        scene.ev100 = 8.0;
        scene.ambient_lux = 180.0;
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.45, 0.9, 0.6).normalize().unwrap_or(Vec3::Y),
            lux: 850.0,
            color: [1.0, 0.97, 0.92],
        });
        Look::realistic().apply_to_scene(&mut scene);
        let particle_mesh = scene.add_mesh(Mesh::sphere(1.0, 16, 24));
        let spring_mesh = scene.add_mesh(Mesh::bevelled_cylinder(0.04, 1.0, 0.005, 12, 2));
        let rod_mesh = scene.add_mesh(Mesh::bevelled_cylinder(0.06, 1.0, 0.006, 12, 2));
        let ground_mesh = scene.add_mesh(Mesh::bevelled_cylinder(10.0, 0.1, 0.015, 32, 2));
        let box_mesh = scene.add_mesh(Mesh::rounded_cuboid(Vec3::new(1.0, 1.0, 1.0), 0.015, 3));
        let rope_mesh = scene.add_mesh(Mesh::cylinder(0.015, 1.0, 8));
        let grain_mesh = scene.add_mesh(Mesh::sphere(1.0, 6, 8));
        let camera = OrbitCamera::default();

        Self {
            scene,
            camera,
            particle_mesh,
            spring_mesh,
            rod_mesh,
            ground_mesh,
            box_mesh,
            cloth_grid: None,
            cloth_mesh: None,
            orbit_trail: false,
            trails: alloc::vec::Vec::new(),
            norms_buf: alloc::vec::Vec::new(),
            rope_mesh,
            xpbd_meshes: alloc::vec::Vec::new(),
            soft_body_meshes: alloc::vec::Vec::new(),
            ground_field_meshes: alloc::vec::Vec::new(),
            grain_mesh,
            materials: MaterialCache::new(simbiguity_render::PREVIEW_TEXTURE_SIZE),
            vertex_buf: alloc::vec::Vec::new(),
            particle_materials: alloc::vec::Vec::new(),
            rod_materials: alloc::vec::Vec::new(),
        }
    }

    /// Overrides the material drawn for particle `index` in [`Self::update`].
    pub fn set_particle_material(&mut self, index: usize, material: Material) {
        while self.particle_materials.len() <= index {
            self.particle_materials.push(None);
        }
        self.particle_materials[index] = Some(material);
    }

    /// Overrides the material drawn for rod `index` in [`Self::update`].
    pub fn set_rod_material(&mut self, index: usize, material: Material) {
        while self.rod_materials.len() <= index {
            self.rod_materials.push(None);
        }
        self.rod_materials[index] = Some(material);
    }

    /// Rebuilds the scene from the world's current state: ground, particles,
    /// springs, rods, rigid bodies, cloth and (if enabled) orbit trails.
    pub fn update(&mut self, world: &World) {
        self.scene.nodes.clear();
        self.scene.instances.clear();

        let palette = self.build_palette();

        if let Some(ref g) = world.ground {
            self.scene.add_node(
                self.ground_mesh,
                Mat4::translation(Vec3::new(0.0, g.y - 0.05, 0.0)),
                palette.ground,
            );
        }

        if let Some(n) = self.cloth_grid {
            self.draw_cloth_grid(world, n);
        } else {
            self.draw_particles_and_bodies(world, &palette);
        }

        self.draw_cloths(world);
        self.draw_soft_bodies(world);
        self.draw_granular(world);

        if self.orbit_trail {
            self.draw_orbit_trails(world, &palette);
        }
        if self.scene.probes.is_none() && !self.scene.nodes.is_empty() {
            Look::realistic().apply_to_scene(&mut self.scene);
        }
    }

    fn add_line(&mut self, p1: Vec3, p2: Vec3, mesh: MeshId, mat: Material) {
        let diff = p2 - p1;
        let length = diff.length();
        if length < 1e-6 {
            return;
        }
        let center = (p1 + p2) * 0.5;
        let dir = diff / length;
        let up = Vec3::new(0.0, 1.0, 0.0);
        let dot = up.dot(dir);
        let q = if (dot - 1.0).abs() < 1e-6 {
            Quat::IDENTITY
        } else if (dot + 1.0).abs() < 1e-6 {
            Quat::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), core::f64::consts::PI)
        } else {
            let axis = up.cross(dir).normalize();
            let angle = acos(dot);
            if let Some(a) = axis {
                Quat::from_axis_angle(a, angle)
            } else {
                Quat::IDENTITY
            }
        };

        let t = Mat4::translation(center)
            * Mat4::rotation(q)
            * Mat4::scale(Vec3::new(1.0, length, 1.0));
        self.scene.add_node(mesh, t, mat);
    }

    fn draw_granular(&mut self, world: &World) {
        for gs in &world.grain_sets {
            if gs.is_empty() {
                continue;
            }
            let r = gs.radii[0];
            let mat = gs
                .material
                .and_then(|id| render_material(id, Finish::Raw, gs.moisture, 0).ok())
                .unwrap_or_else(|| catalog_material("dry-sand", Finish::Raw, gs.moisture, 0));
            self.scene.instances.push(Instances {
                mesh: self.grain_mesh,
                material: mat,
                scale: r,
                offsets: gs.positions.clone(),
            });
        }
        if self.ground_field_meshes.len() < world.ground_fields.len() {
            self.ground_field_meshes
                .resize(world.ground_fields.len(), None);
        }
        for (i, gf) in world.ground_fields.iter().enumerate() {
            let m_id = if let Some(id) = self.ground_field_meshes[i] {
                id
            } else {
                let id = self.scene.add_mesh(Mesh::default());
                self.scene.dynamic_meshes.push(id);
                self.ground_field_meshes[i] = Some(id);
                id
            };
            granular::write_ground_field_mesh(gf, &mut self.scene.meshes[m_id.0 as usize]);
            let mat = gf
                .material
                .and_then(|id| render_material(id, Finish::Raw, gf.moisture, i as u64 + 1).ok())
                .unwrap_or_else(|| {
                    catalog_material("dry-sand", Finish::Raw, gf.moisture, i as u64 + 1)
                });
            self.scene.add_node(m_id, Mat4::IDENTITY, mat);
        }
    }
}

impl Default for PhysicsView {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A freshly constructed `PhysicsView` starts with an empty scene graph
    /// before any simulation world is synchronized into it.
    #[test]
    fn test_view() {
        let view = PhysicsView::new();
        assert_eq!(view.scene.nodes.len(), 0);
    }
}

#[cfg(test)]
mod tests_physics_view {
    use super::*;
    /// Verifies the default physics view properties upon creation.
    #[test]
    fn test_physics_view_creation() {
        let view = PhysicsView::default();
        assert!(!view.orbit_trail);
    }

    /// Verifies physics view updates successfully with a complex world.
    /// Test physics view update
    #[test]
    fn test_physics_view_update() {
        let mut world = World::new();
        let p1 = world
            .add_particle(1.0, Vec3::new(0.0, 1.0, 0.0), false)
            .unwrap();
        let p2 = world
            .add_particle(1.0, Vec3::new(0.0, -1.0, 0.0), true)
            .unwrap();
        world.add_spring(p1, p2, 1.0, 1.0, 0.5).unwrap();
        world.add_rod(p1, p2, 2.0).unwrap();

        use simbiguity_physics::rigid::RigidBody;
        world
            .bodies
            .push(RigidBody::new_sphere(1.0, 1.0, Vec3::new(2.0, 0.0, 0.0)).unwrap());
        world.bodies.push(
            RigidBody::new_box(1.0, Vec3::new(1.0, 1.0, 1.0), Vec3::new(4.0, 0.0, 0.0)).unwrap(),
        );
        world.ground = Some(simbiguity_physics::constraints::Ground {
            y: 0.0,
            restitution: 0.5,
            friction: 0.5,
        });

        let mut view = PhysicsView::new();
        view.orbit_trail = true;
        view.update(&world);
        assert!(!view.scene.nodes.is_empty());

        // Add trail points
        view.update(&world);

        // Cloth mode
        view.cloth_grid = Some(2);
        let _p3 = world
            .add_particle(1.0, Vec3::new(1.0, 0.0, 1.0), false)
            .unwrap();
        let _p4 = world
            .add_particle(1.0, Vec3::new(1.0, 0.0, -1.0), false)
            .unwrap();
        view.update(&world);
    }

    /// `set_particle_material` and `set_rod_material` override only the
    /// requested particle and rod indices (resizing sparse tables cleanly),
    /// leaving other particles and rods on their default catalog materials,
    /// and allow subsequent overrides to replace earlier ones.
    #[test]
    fn particle_and_rod_material_overrides_apply_selectively() {
        let mut world = World::new();
        let p0 = world
            .add_particle(1.0, Vec3::new(0.0, 2.0, 0.0), true)
            .unwrap();
        let p1 = world
            .add_particle(1.0, Vec3::new(1.0, 2.0, 0.0), false)
            .unwrap();
        let p2 = world
            .add_particle(1.0, Vec3::new(2.0, 2.0, 0.0), false)
            .unwrap();
        world.add_rod(p0, p1, 1.0).unwrap();
        world.add_rod(p1, p2, 1.0).unwrap();

        let ghost_bob = Material::pbr([0.38, 0.80, 1.0], 0.30, 0.05).with_alpha(0.48);
        let ghost_rod = Material::pbr([0.45, 0.84, 1.0], 0.35, 0.05).with_alpha(0.42);
        let replacement_bob = Material::pbr([0.90, 0.20, 0.20], 0.50, 0.0).with_alpha(0.75);

        let mut view = PhysicsView::new();
        view.set_particle_material(2, ghost_bob);
        view.set_rod_material(1, ghost_rod);
        assert_eq!(view.particle_materials.len(), 3);
        assert!(view.particle_materials[0].is_none());
        assert!(view.particle_materials[1].is_none());
        assert_eq!(view.rod_materials.len(), 2);
        assert!(view.rod_materials[0].is_none());

        view.update(&world);
        // Nodes: 3 particles (0..3) followed by 2 rods (3..5).
        assert_eq!(view.scene.nodes.len(), 5);
        assert!((view.scene.nodes[0].material.alpha - 1.0).abs() < 1e-6);
        assert!((view.scene.nodes[1].material.alpha - 1.0).abs() < 1e-6);
        assert!((view.scene.nodes[2].material.alpha - 0.48).abs() < 1e-6);
        assert_eq!(view.scene.nodes[2].material.color, ghost_bob.color);
        assert!((view.scene.nodes[3].material.alpha - 1.0).abs() < 1e-6);
        assert!((view.scene.nodes[4].material.alpha - 0.42).abs() < 1e-6);
        assert_eq!(view.scene.nodes[4].material.color, ghost_rod.color);

        // Replacing an existing override updates the rendered node on next update.
        view.set_particle_material(2, replacement_bob);
        view.update(&world);
        assert!((view.scene.nodes[2].material.alpha - 0.75).abs() < 1e-6);
        assert_eq!(view.scene.nodes[2].material.color, replacement_bob.color);
    }
}
