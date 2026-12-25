//! Dynamic soft-body rendering helpers and furnished playroom preset for
//! [`SoftBodies`] and [`PhysicsView`].

use simbiguity_geometry::Aabb;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::rigid::Shape;
use simbiguity_physics::World;
use simbiguity_props::RoomPreset;
use simbiguity_render::{catalog_material, Finish, Mesh};

use crate::PhysicsView;

use super::scenes::rigid_material_for;
use super::SoftBodies;

/// Furnished playroom / gym room preset for the Soft Bodies demo with a
/// keep-out volume protecting the active interaction zone.
#[inline(always)]
pub(crate) fn playroom_preset() -> RoomPreset {
    RoomPreset::playroom(303).with_keep_out(Aabb {
        min: Vec3::new(-0.85, 0.02, -0.75),
        max: Vec3::new(0.85, 1.35, 0.75),
    })
}

impl PhysicsView {
    /// Draws every volumetric [`simbiguity_physics::SoftBody`] in `world` as a
    /// dynamic deforming mesh, reusing one GPU mesh slot per soft body across
    /// frames.
    pub(crate) fn draw_soft_bodies(&mut self, world: &World) {
        let soft_mats = [
            catalog_material("rubber", Finish::Raw, 0.0, 1)
                .with_tint([1.0, 0.26, 0.24])
                .with_roughness(0.55),
            catalog_material("leather", Finish::Raw, 0.0, 2).with_roughness(0.72),
            catalog_material("steel", Finish::Raw, 0.0, 3).with_roughness(0.35),
            catalog_material("cotton", Finish::Raw, 0.0, 4)
                .with_tint([0.35, 0.70, 0.98])
                .with_roughness(0.55),
        ];
        for (k, sb) in world.soft_bodies.iter().enumerate() {
            if self.soft_body_meshes.len() <= k {
                self.soft_body_meshes.resize(k + 1, None);
            }
            let id = match self.soft_body_meshes[k] {
                Some(id) => id,
                None => {
                    let mut mesh = Mesh::default();
                    for tri in sb.render_triangles() {
                        mesh.indices.extend_from_slice(tri);
                    }
                    let id = self.scene.add_mesh(mesh);
                    self.scene.dynamic_meshes.push(id);
                    self.soft_body_meshes[k] = Some(id);
                    id
                }
            };
            sb.write_vertices(&mut self.vertex_buf);
            let m = &mut self.scene.meshes[id.0 as usize];
            m.vertices.clear();
            m.vertices.extend_from_slice(&self.vertex_buf);
            self.scene
                .add_node(id, Mat4::IDENTITY, soft_mats[k % soft_mats.len()]);
        }
    }
}

impl SoftBodies {
    /// Updates dynamic render meshes and rigid body scene nodes from `self.world`.
    pub(super) fn sync_scene(&mut self) {
        self.scene.nodes.truncate(self.static_nodes);

        // Draw rigid bodies (tables, shelves, vices, levers, hand presser, rigid box).
        for (i, b) in self.world.bodies.iter().enumerate() {
            let mat = rigid_material_for(self.preset, i);
            let xform = Mat4::translation(b.position) * Mat4::rotation(b.orientation);
            match b.shape {
                Shape::Sphere { r } => {
                    self.scene.add_node(
                        self.sphere_mesh,
                        xform * Mat4::scale(Vec3::new(r, r, r)),
                        mat,
                    );
                }
                Shape::Capsule { half_height, r } => {
                    self.scene.add_node(
                        self.cylinder_mesh,
                        xform * Mat4::scale(Vec3::new(r, half_height * 2.0 + r * 2.0, r)),
                        mat,
                    );
                }
                _ => {
                    let size = b.shape.half_extents() * 2.0;
                    self.scene
                        .add_node(self.cuboid_mesh, xform * Mat4::scale(size), mat);
                }
            }
        }

        // Update each soft body's dynamic mesh vertices and add its scene node.
        for (k, sb) in self.world.soft_bodies.iter().enumerate() {
            if let Some(&mesh_id) = self.soft_meshes.get(k) {
                sb.write_vertices(&mut self.vertex_buf);
                let mesh = &mut self.scene.meshes[mesh_id.0 as usize];
                mesh.vertices.clear();
                mesh.vertices.extend_from_slice(&self.vertex_buf);
                let mat = self.soft_materials.get(k).copied().unwrap_or_else(|| {
                    catalog_material("rubber", Finish::Raw, 0.0, 0).with_roughness(0.55)
                });
                self.scene.add_node(mesh_id, Mat4::IDENTITY, mat);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Soft Bodies playroom preset builds without intruding into the
    /// active soft-body interaction volume.
    #[test]
    fn playroom_preset_keeps_interaction_zone_clear() {
        let preset = playroom_preset();
        let built = preset.build().expect("playroom preset");
        assert_eq!(built.intrusions(&preset.keep_out), 0);
        assert!(!built.prop.parts.is_empty());
    }
}
