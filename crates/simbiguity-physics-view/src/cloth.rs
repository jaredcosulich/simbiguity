//! Drawing cloth and rope: a rope is a string of thin rods, a sheet is a
//! deforming mesh, and the solids they drape over are drawn as plain
//! shapes so a learner can see what the cloth is colliding with.

use crate::PhysicsView;
use simbiguity_math::mat::Mat4;
use simbiguity_math::vec::Vec3;
use simbiguity_physics::{Collider, World};
use simbiguity_render::Mesh;

impl PhysicsView {
    /// Draws every rope, sheet and the solids they collide with. A sheet
    /// is one mesh made once and then marked dynamic, so each frame only
    /// its vertices travel to the GPU. It is drawn from both sides: the
    /// second half of the mesh is the same surface with the normals
    /// flipped and the triangles wound the other way.
    pub(crate) fn draw_cloths(&mut self, world: &World) {
        use simbiguity_render::{catalog_material, Finish};
        let rope_mat = catalog_material("linen", Finish::Raw, 0.0, 1).with_roughness(0.85);
        let solid_mat = catalog_material("oak", Finish::Raw, 0.0, 2).with_roughness(0.65);
        let cloth_mats = [
            catalog_material("cotton", Finish::Raw, 0.0, 3)
                .with_tint([0.94, 0.25, 0.31])
                .with_roughness(0.88),
            catalog_material("linen", Finish::Raw, 0.0, 4).with_roughness(0.88),
            catalog_material("cotton", Finish::Raw, 0.0, 5)
                .with_tint([0.25, 0.56, 1.0])
                .with_roughness(0.88),
        ];
        for (k, cloth) in world.cloths.iter().enumerate() {
            for col in &cloth.colliders {
                match *col {
                    Collider::Box { center, half } => {
                        let t = Mat4::translation(center) * Mat4::scale(half * 2.0);
                        self.scene.add_node(self.box_mesh, t, solid_mat);
                    }
                    Collider::Sphere { center, radius } => {
                        let t = Mat4::translation(center)
                            * Mat4::scale(Vec3::new(radius, radius, radius));
                        self.scene.add_node(self.particle_mesh, t, solid_mat);
                    }
                    Collider::Capsule { a, b, .. } => self.add_line(a, b, self.rod_mesh, solid_mat),
                    Collider::Plane { .. } => {}
                }
            }
            if cloth.triangles.is_empty() {
                for w in cloth.positions.windows(2) {
                    self.add_line(w[0], w[1], self.rope_mesh, rope_mat);
                }
                continue;
            }
            if self.xpbd_meshes.len() <= k {
                self.xpbd_meshes.resize(k + 1, None);
            }
            let id = match self.xpbd_meshes[k] {
                Some(id) => id,
                None => {
                    let n = cloth.positions.len() as u32;
                    let mut mesh = Mesh::default();
                    for t in &cloth.triangles {
                        mesh.indices.extend_from_slice(t);
                    }
                    for t in &cloth.triangles {
                        mesh.indices
                            .extend_from_slice(&[t[0] + n, t[2] + n, t[1] + n]);
                    }
                    let id = self.scene.add_mesh(mesh);
                    self.scene.dynamic_meshes.push(id);
                    self.xpbd_meshes[k] = Some(id);
                    id
                }
            };
            cloth.write_vertices(&mut self.vertex_buf);
            let m = &mut self.scene.meshes[id.0 as usize];
            m.vertices.clear();
            m.vertices.extend_from_slice(&self.vertex_buf);
            for v in self.vertex_buf.chunks_exact(6) {
                m.vertices
                    .extend_from_slice(&[v[0], v[1], v[2], -v[3], -v[4], -v[5]]);
            }
            self.scene
                .add_node(id, Mat4::IDENTITY, cloth_mats[k % cloth_mats.len()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::PhysicsView;
    use simbiguity_physics::cloth_scenes::ClothScene;

    /// A sheet is drawn from both sides, so its mesh holds every particle
    /// twice (once per side, 6 floats each) and every triangle twice. The
    /// mesh is made on the first frame only, marked dynamic so later frames
    /// send just its new vertices, and reused on the next frame.
    #[test]
    fn sheet_becomes_one_double_sided_dynamic_mesh() {
        let world = ClothScene::Curtain.build().unwrap();
        let cloth = &world.cloths[0];
        let mut view = PhysicsView::new();
        let meshes_before = view.scene.meshes.len();
        view.update(&world);
        assert_eq!(view.scene.meshes.len(), meshes_before + 1);
        assert_eq!(view.scene.dynamic_meshes.len(), 1);
        let id = view.scene.dynamic_meshes[0];
        let mesh = &view.scene.meshes[id.0 as usize];
        assert_eq!(mesh.vertices.len(), cloth.positions.len() * 2 * 6);
        assert_eq!(mesh.indices.len(), cloth.triangles.len() * 2 * 3);
        // The back side's normal is the front side's turned around.
        let back = cloth.positions.len() * 6;
        assert_eq!(mesh.vertices[4], -mesh.vertices[back + 4]);
        view.update(&world);
        assert_eq!(view.scene.meshes.len(), meshes_before + 1);
    }

    /// A rope has no surface, so it is drawn as one thin rod per link (64
    /// for the demo rope) and needs no mesh of its own.
    #[test]
    fn rope_is_drawn_as_one_rod_per_link() {
        let world = ClothScene::Rope.build().unwrap();
        let mut view = PhysicsView::new();
        view.update(&world);
        assert!(view.scene.dynamic_meshes.is_empty());
        assert_eq!(view.scene.nodes.len(), 64);
    }

    /// The solids a cloth drapes over are drawn too: the tablecloth scene's
    /// table top (a box) and four legs (capsules) are five nodes on top of
    /// the cloth's own one; its floor plane is not drawn.
    #[test]
    fn colliders_are_drawn_under_the_cloth() {
        let world = ClothScene::Tablecloth.build().unwrap();
        let mut view = PhysicsView::new();
        view.update(&world);
        assert_eq!(view.scene.nodes.len(), 5 + 1);
    }
}
