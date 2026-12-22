//! Scene rendering helpers and furnished kitchen room preset for [`Breakage`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::fracture::ConvexPolyhedron;
use simbiguity_physics::rigid::Shape;
use simbiguity_props::{RoomKind, RoomPalette, RoomPreset};
use simbiguity_render::Mesh;

use super::scenes::body_render_material;
use super::{Breakage, FloorKind};

/// Fixed triangle capacity per dynamic shard mesh (unused slots stay zeroed
/// degenerate triangles so `UpdateMesh` keeps an invariant vertex buffer size).
pub(super) const MAX_SHARD_TRIS: usize = 1200;

/// Furnished kitchen room preset for the Breakage demo using the active
/// `floor` material (`granite`, `oak`, or `wool-carpet`) and a keep-out box
/// protecting the drop zone and fracture trajectory.
#[inline(always)]
pub(crate) fn kitchen_room_preset(floor: FloorKind) -> RoomPreset {
    let mut palette = RoomPalette::for_kind(RoomKind::Kitchen);
    palette.floor = floor.material_id();
    RoomPreset::kitchen(404)
        .with_palette(palette)
        .with_keep_out(Aabb {
            min: Vec3::new(-1.05, 0.02, -0.75),
            max: Vec3::new(1.05, 2.65, 0.75),
        })
}

pub(super) fn empty_shard_mesh() -> Mesh {
    let vert_count = MAX_SHARD_TRIS * 3;
    Mesh {
        vertices: vec![0.0_f32; vert_count * 6],
        indices: (0..vert_count as u32).collect(),
        surface: Vec::new(),
    }
}

impl Breakage {
    /// Rebuilds dynamic scene nodes and packs convex Voronoi shard triangles.
    pub(super) fn sync_scene(&mut self) {
        self.scene.nodes.truncate(self.static_nodes);

        if self.hull_cache.len() < self.world.bodies.len() {
            self.hull_cache.resize(self.world.bodies.len(), None);
        }

        let mut glass_verts: Vec<f32> = Vec::with_capacity(MAX_SHARD_TRIS * 18);
        let mut porcelain_verts: Vec<f32> = Vec::with_capacity(MAX_SHARD_TRIS * 18);

        for (idx, body) in self.world.bodies.iter().enumerate() {
            let mat = body_render_material(body.material);
            let xform = Mat4::translation(body.position) * Mat4::rotation(body.orientation);
            match &body.shape {
                Shape::Sphere { r } => {
                    self.scene.add_node(
                        self.sphere_mesh,
                        xform * Mat4::scale(Vec3::new(*r, *r, *r)),
                        mat,
                    );
                }
                Shape::Box { half_extents } => {
                    let size = *half_extents * 2.0;
                    // Draw intact glass/porcelain/brass cups as sleek cylinders;
                    // keep tabletop, sill and window pane as crisp boxes.
                    let is_cup = matches!(body.material, Some("glass" | "porcelain" | "brass"))
                        && !body.kinematic
                        && (half_extents.x - half_extents.z).abs() < 0.015;
                    if is_cup {
                        self.scene.add_node(
                            self.cylinder_mesh,
                            xform
                                * Mat4::scale(Vec3::new(
                                    half_extents.x,
                                    half_extents.y * 2.0,
                                    half_extents.z,
                                )),
                            mat,
                        );
                    } else {
                        self.scene
                            .add_node(self.cuboid_mesh, xform * Mat4::scale(size), mat);
                    }
                }
                Shape::Capsule { half_height, r } => {
                    self.scene.add_node(
                        self.cylinder_mesh,
                        xform * Mat4::scale(Vec3::new(*r, (half_height + r) * 2.0, *r)),
                        mat,
                    );
                }
                Shape::Hull { points } => {
                    let tris = self.hull_cache[idx].get_or_insert_with(|| {
                        ConvexPolyhedron::from_points(points)
                            .map(|p| p.triangles())
                            .unwrap_or_default()
                    });
                    let target = match body.material {
                        Some("porcelain") => &mut porcelain_verts,
                        _ => &mut glass_verts,
                    };
                    for tri in tris.iter() {
                        if target.len() + 18 > MAX_SHARD_TRIS * 18 {
                            break;
                        }
                        let a = body.to_world(tri[0]);
                        let b = body.to_world(tri[1]);
                        let c = body.to_world(tri[2]);
                        let n = (b - a).cross(c - a).normalize().unwrap_or(Vec3::Y);
                        for v in [a, b, c] {
                            target.extend_from_slice(&[
                                v.x as f32, v.y as f32, v.z as f32, n.x as f32, n.y as f32,
                                n.z as f32,
                            ]);
                        }
                    }
                }
            }
        }

        // Pad dynamic shard buffers to fixed capacity and attach draw nodes.
        let glass_used = !glass_verts.is_empty();
        glass_verts.resize(MAX_SHARD_TRIS * 18, 0.0);
        self.scene.meshes[self.glass_shards_mesh.0 as usize].vertices = glass_verts;
        if glass_used {
            self.scene.add_node(
                self.glass_shards_mesh,
                Mat4::IDENTITY,
                body_render_material(Some("glass")),
            );
        }

        let porcelain_used = !porcelain_verts.is_empty();
        porcelain_verts.resize(MAX_SHARD_TRIS * 18, 0.0);
        self.scene.meshes[self.porcelain_shards_mesh.0 as usize].vertices = porcelain_verts;
        if porcelain_used {
            self.scene.add_node(
                self.porcelain_shards_mesh,
                Mat4::IDENTITY,
                body_render_material(Some("porcelain")),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Breakage kitchen preset builds for every floor material without
    /// intruding into the drop-zone keep-out volume.
    #[test]
    fn kitchen_room_preset_keeps_drop_zone_clear() {
        for floor in [FloorKind::Stone, FloorKind::Oak, FloorKind::Carpet] {
            let preset = kitchen_room_preset(floor);
            let built = preset.build().expect("kitchen preset");
            assert_eq!(built.intrusions(&preset.keep_out), 0);
            assert_eq!(preset.palette.floor, floor.material_id());
        }
    }
}
