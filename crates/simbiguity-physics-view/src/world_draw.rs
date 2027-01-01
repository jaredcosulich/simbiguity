//! Scene-building helpers for [`PhysicsView::update`]: catalog palette
//! caching, mass-spring cloth grids, particles/springs/rods/rigid bodies, and
//! orbit trails.

use crate::PhysicsView;
use simbiguity_math::mat::Mat4;
use simbiguity_math::vec::Vec3;
use simbiguity_physics::World;
use simbiguity_render::{catalog_material, Finish, Material, MaterialCache, Mesh, MeshId, Scene};

pub(crate) struct ViewPalette {
    pub(crate) particles: [Material; 6],
    pub(crate) pinned: Material,
    pub(crate) spring: Material,
    pub(crate) rod: Material,
    pub(crate) ground: Material,
}

#[inline(never)]
fn cached_material(
    cache: &mut MaterialCache,
    scene: &mut Scene,
    id: &str,
    finish: Finish,
    seed: u64,
    triplanar: bool,
) -> Material {
    let res = if triplanar {
        cache.material_triplanar(scene, id, finish, 0.0, seed)
    } else {
        cache.material(scene, id, finish, 0.0, seed)
    };
    res.unwrap_or_else(|_| catalog_material("oak", Finish::Raw, 0.0, seed))
}

const PARTICLE_SPECS: [(&str, Finish, u64); 6] = [
    ("copper", Finish::Polished, 1),
    ("brass", Finish::Polished, 2),
    ("slate", Finish::Raw, 3),
    ("marble", Finish::Polished, 4),
    ("oak", Finish::Varnished, 5),
    ("walnut", Finish::Varnished, 6),
];

impl PhysicsView {
    pub(crate) fn build_palette(&mut self) -> ViewPalette {
        let particles = core::array::from_fn(|i| {
            let (id, finish, seed) = PARTICLE_SPECS[i];
            cached_material(
                &mut self.materials,
                &mut self.scene,
                id,
                finish,
                seed,
                false,
            )
        });
        let pinned = cached_material(
            &mut self.materials,
            &mut self.scene,
            "cast-iron",
            Finish::Raw,
            7,
            false,
        );
        let spring = cached_material(
            &mut self.materials,
            &mut self.scene,
            "steel",
            Finish::Polished,
            8,
            false,
        );
        let rod = cached_material(
            &mut self.materials,
            &mut self.scene,
            "brushed-steel",
            Finish::Raw,
            9,
            false,
        );
        let ground = cached_material(
            &mut self.materials,
            &mut self.scene,
            "granite",
            Finish::Raw,
            10,
            true,
        );
        ViewPalette {
            particles,
            pinned,
            spring,
            rod,
            ground,
        }
    }

    pub(crate) fn draw_cloth_grid(&mut self, world: &World, n: u32) {
        let m_id = if let Some(id) = self.cloth_mesh {
            id
        } else {
            let id = self.scene.add_mesh(Mesh::default());
            self.scene.dynamic_meshes.push(id);
            self.cloth_mesh = Some(id);
            id
        };
        let m = &mut self.scene.meshes[m_id.0 as usize];
        m.vertices.clear();
        m.indices.clear();
        self.norms_buf.clear();
        self.norms_buf.resize(world.particles.len(), Vec3::ZERO);
        for z in 0..n - 1 {
            for x in 0..n - 1 {
                let a = z * n + x;
                let b = a + 1;
                let c = a + n;
                let d = c + 1;
                let p0 = world.particles[a as usize].position;
                let p1 = world.particles[b as usize].position;
                let p2 = world.particles[c as usize].position;
                let p3 = world.particles[d as usize].position;
                let n1 = (p1 - p0).cross(p2 - p0);
                let n2 = (p3 - p1).cross(p2 - p1);
                self.norms_buf[a as usize] += n1;
                self.norms_buf[b as usize] += n1 + n2;
                self.norms_buf[c as usize] += n1 + n2;
                self.norms_buf[d as usize] += n2;
            }
        }
        for (i, p) in world.particles.iter().enumerate() {
            let norm = self.norms_buf[i].normalize().unwrap_or(Vec3::Y);
            m.vertices.extend_from_slice(&[
                p.position.x as f32,
                p.position.y as f32,
                p.position.z as f32,
                norm.x as f32,
                norm.y as f32,
                norm.z as f32,
            ]);
        }
        for z in 0..n - 1 {
            for x in 0..n - 1 {
                let a = z * n + x;
                let b = a + 1;
                let c = a + n;
                let d = c + 1;
                m.indices.extend_from_slice(&[a, b, c, b, d, c]);
            }
        }
        let cloth_mat = cached_material(
            &mut self.materials,
            &mut self.scene,
            "linen",
            Finish::Raw,
            11,
            true,
        );
        self.scene.add_node(m_id, Mat4::IDENTITY, cloth_mat);
    }

    pub(crate) fn draw_particles_and_bodies(&mut self, world: &World, palette: &ViewPalette) {
        for (i, p) in world.particles.iter().enumerate() {
            let mat = self
                .particle_materials
                .get(i)
                .copied()
                .flatten()
                .unwrap_or_else(|| {
                    if p.pinned {
                        palette.pinned
                    } else {
                        palette.particles[i % palette.particles.len()]
                    }
                });

            let r = if p.radius > 0.0 { p.radius } else { 0.1 };
            let t = Mat4::translation(p.position) * Mat4::scale(Vec3::new(r, r, r));
            let n = self.scene.add_node(self.particle_mesh, t, mat);
            self.scene.nodes[n.0].pick = Some(i as u32);
        }

        for s in &world.springs {
            let p1 = world.particles[s.p1.index()].position;
            let p2 = world.particles[s.p2.index()].position;
            self.add_line(p1, p2, self.spring_mesh, palette.spring);
        }

        for (i, r) in world.rods.iter().enumerate() {
            let p1 = world.particles[r.p1.index()].position;
            let p2 = world.particles[r.p2.index()].position;
            let mat = self
                .rod_materials
                .get(i)
                .copied()
                .flatten()
                .unwrap_or(palette.rod);
            self.add_line(p1, p2, self.rod_mesh, mat);
        }

        self.draw_rigid_bodies(world);
    }

    pub(crate) fn body_mesh_and_transform(
        &self,
        b: &simbiguity_physics::rigid::RigidBody,
    ) -> (MeshId, Mat4) {
        let transform = Mat4::translation(b.position) * Mat4::rotation(b.orientation);
        match b.shape {
            simbiguity_physics::rigid::Shape::Sphere { r } => (
                self.particle_mesh,
                transform * Mat4::scale(Vec3::new(r, r, r)),
            ),
            _ => {
                // The unit rounded cuboid has size 1 (extents -0.5 to 0.5);
                // other shapes are drawn as their bevelled bounding box.
                let size = b.shape.half_extents() * 2.0;
                (self.box_mesh, transform * Mat4::scale(size))
            }
        }
    }

    pub(crate) fn draw_rigid_bodies(&mut self, world: &World) {
        for (idx, b) in world.bodies.iter().enumerate() {
            let id = b.material.unwrap_or("oak");
            let mat = cached_material(
                &mut self.materials,
                &mut self.scene,
                id,
                Finish::Raw,
                100 + idx as u64,
                true,
            );
            let (mesh, t) = self.body_mesh_and_transform(b);
            self.scene.add_node(mesh, t, mat);
            if self.axis_gizmo {
                self.draw_body_axis_gizmo(b);
            }
        }
    }

    pub(crate) fn draw_body_axis_gizmo(&mut self, b: &simbiguity_physics::rigid::RigidBody) {
        const AXES: [(Vec3, [f32; 3]); 3] = [
            (Vec3::X, [0.92, 0.18, 0.18]),
            (Vec3::Y, [0.18, 0.85, 0.25]),
            (Vec3::Z, [0.20, 0.45, 0.95]),
        ];
        let he = b.shape.half_extents();
        let extents = [he.x, he.y, he.z];
        for (i, &(dir, color)) in AXES.iter().enumerate() {
            let len = (extents[i] * 1.5).max(0.25);
            let tip = b.position + b.orientation.rotate(dir * len);
            self.add_line(
                b.position,
                tip,
                self.rope_mesh,
                Material::debug_pbr(color, 0.4, 0.0),
            );
        }
    }

    pub(crate) fn draw_orbit_trails(&mut self, world: &World, palette: &ViewPalette) {
        if self.trails.len() < world.particles.len() {
            self.trails
                .resize(world.particles.len(), alloc::vec::Vec::new());
        }
        for (i, p) in world.particles.iter().enumerate() {
            self.trails[i].push(p.position);
            if self.trails[i].len() > 500 {
                self.trails[i].remove(0);
            }
            for j in 0..self.trails[i].len().saturating_sub(1) {
                let w0 = self.trails[i][j];
                let w1 = self.trails[i][j + 1];
                self.add_line(
                    w0,
                    w1,
                    self.rod_mesh,
                    palette.particles[i % palette.particles.len()],
                );
            }
        }
    }
}
