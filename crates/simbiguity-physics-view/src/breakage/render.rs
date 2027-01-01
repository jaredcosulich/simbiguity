//! Scene rendering helpers and furnished kitchen room preset for [`Breakage`].

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::{Mat4, Vec3};
use simbiguity_physics::fracture::ConvexPolyhedron;
use simbiguity_physics::rigid::Shape;
use simbiguity_props::{RoomKind, RoomPalette, RoomPreset};
use simbiguity_render::{LightSource, Look, Mesh, Scene};

use crate::room_kit::{place_room_preset_tracked, resolve_kit_material};

use super::scenes::{add_preset_scenery, body_render_material};
use super::{Breakage, BreakagePreset, FloorKind};

/// Fixed triangle capacity per dynamic shard mesh (unused slots stay zeroed
/// degenerate triangles so `UpdateMesh` keeps an invariant vertex buffer size).
pub(super) const MAX_SHARD_TRIS: usize = 1200;

/// Furnished kitchen room preset for the Breakage demo using the active
/// `floor` material (`granite`, `oak`, or `wool-carpet`) and a keep-out box
/// protecting the drop zone and fracture trajectory.
#[inline(never)]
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

/// Fingerprint of the static preset scenery nodes added by
/// [`super::scenes::add_preset_scenery`]. Identical fingerprints mean the
/// static scenery geometry and transforms are unchanged, so both nodes and the
/// cached shadow map can stay intact.
pub(super) fn scenery_fingerprint(preset: BreakagePreset, drop_height: f64) -> u64 {
    match preset {
        BreakagePreset::GlassOnStone | BreakagePreset::GlassOnCarpet => 1,
        BreakagePreset::WindowPane => 2,
        BreakagePreset::PorcelainHeights => 3,
        BreakagePreset::DropBench => {
            let bits = if drop_height == 0.0 {
                0
            } else {
                drop_height.to_bits()
            };
            0x0004_0000_0000_0000_u64 ^ bits.rotate_left(7)
        }
    }
}

impl Breakage {
    /// Builds the initial scene or incrementally updates only changed floor
    /// material and preset scenery while keeping the furnished kitchen and
    /// cached shadow map intact whenever static geometry is unchanged.
    pub(super) fn build_scene(&mut self) {
        let next_scenery_fp = scenery_fingerprint(self.preset, self.drop_height);
        if self.kitchen_built {
            self.update_existing_scene(next_scenery_fp);
        } else {
            self.build_initial_scene(next_scenery_fp);
        }
    }

    fn update_existing_scene(&mut self, next_scenery_fp: u64) {
        if self.floor != self.built_floor {
            self.swap_floor_material();
            self.built_floor = self.floor;
        }
        if next_scenery_fp != self.scenery_fingerprint {
            self.scene.nodes.truncate(self.kitchen_nodes);
            add_preset_scenery(
                &mut self.scene,
                self.cuboid_mesh,
                self.preset,
                self.drop_height,
            );
            self.static_nodes = self.scene.nodes.len();
            self.scenery_fingerprint = next_scenery_fp;
            self.frame_buf.invalidate_shadows();
        }
    }

    fn build_initial_scene(&mut self, next_scenery_fp: u64) {
        let mut scene = Scene::new();
        scene.clear = [0.09, 0.10, 0.13, 1.0];
        scene.ambient_lux = 85.0;
        scene.ev100 = 7.5;
        scene.lights.push(LightSource::Sun {
            direction: Vec3::new(0.45, 0.92, 0.60).normalize().unwrap_or(Vec3::Y),
            lux: 430.0,
            color: [1.0, 0.97, 0.92],
        });

        self.cuboid_mesh = scene.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        self.sphere_mesh = scene.add_mesh(Mesh::sphere(1.0, 20, 28));
        self.cylinder_mesh = scene.add_mesh(Mesh::cylinder(1.0, 1.0, 24));
        self.glass_shards_mesh = scene.add_mesh(empty_shard_mesh());
        self.porcelain_shards_mesh = scene.add_mesh(empty_shard_mesh());
        scene.dynamic_meshes.push(self.glass_shards_mesh);
        scene.dynamic_meshes.push(self.porcelain_shards_mesh);

        // Furnished kitchen from `simbiguity-props` with the active floor
        // material (`granite`, `oak`, or `wool-carpet`) and keep-out volume
        // protecting the drop zone and fracture trajectory.
        let kitchen = kitchen_room_preset(self.floor);
        let placed = place_room_preset_tracked(&mut scene, &kitchen);
        self.kitchen_nodes = scene.nodes.len();
        self.floor_batches = placed.floor_batches;
        self.material_cache = placed.cache;
        self.built_floor = self.floor;
        self.kitchen_built = true;
        self.kitchen_builds += 1;

        add_preset_scenery(&mut scene, self.cuboid_mesh, self.preset, self.drop_height);

        Look::realistic().apply_to_scene(&mut scene);
        self.static_nodes = scene.nodes.len();
        self.scenery_fingerprint = next_scenery_fp;
        self.scene = scene;
    }

    /// Swaps only the kitchen floor batch node material(s) in place without
    /// rebuilding the furnished kitchen geometry or meshes.
    pub(super) fn swap_floor_material(&mut self) {
        let material_id = self.floor.material_id();
        for fb in &self.floor_batches {
            let mat = resolve_kit_material(
                &mut self.material_cache,
                &mut self.scene,
                material_id,
                fb.finish,
                fb.tint,
                fb.seed,
                fb.emissive,
                true,
            );
            if let Some(node) = self.scene.nodes.get_mut(fb.node_index) {
                node.material = mat;
            }
        }
    }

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

    /// `scenery_fingerprint` matches for presets that share static scenery
    /// (`GlassOnStone` / `GlassOnCarpet`), distinguishes presets with distinct
    /// scenery, tracks `drop_height` on `DropBench`, and normalizes signed zero.
    #[test]
    fn scenery_fingerprint_tracks_static_scenery_changes() {
        let stone = scenery_fingerprint(BreakagePreset::GlassOnStone, 0.75);
        let carpet = scenery_fingerprint(BreakagePreset::GlassOnCarpet, 1.80);
        let window = scenery_fingerprint(BreakagePreset::WindowPane, 0.75);
        let porcelain = scenery_fingerprint(BreakagePreset::PorcelainHeights, 0.75);
        let bench_low = scenery_fingerprint(BreakagePreset::DropBench, 0.75);
        let bench_high = scenery_fingerprint(BreakagePreset::DropBench, 1.50);
        let bench_pos_zero = scenery_fingerprint(BreakagePreset::DropBench, 0.0);
        let bench_neg_zero = scenery_fingerprint(BreakagePreset::DropBench, -0.0);

        assert_eq!(stone, carpet);
        assert_ne!(stone, window);
        assert_ne!(stone, porcelain);
        assert_ne!(window, porcelain);
        assert_ne!(bench_low, stone);
        assert_ne!(bench_low, bench_high);
        assert_eq!(bench_pos_zero, bench_neg_zero);
    }

    /// `swap_floor_material` updates kitchen floor node materials in place
    /// without adding meshes or triggering another full kitchen build.
    #[test]
    fn swap_floor_material_updates_floor_nodes_in_place() {
        let mut demo = Breakage::new().expect("default breakage");
        let mesh_count = demo.scene.meshes.len();
        let kitchen_nodes = demo.kitchen_nodes;
        assert!(!demo.floor_batches.is_empty());
        let first_idx = demo.floor_batches[0].node_index;
        let stone_mat = demo.scene.nodes[first_idx].material;

        demo.set_floor(FloorKind::Oak).expect("oak floor");
        assert_eq!(demo.kitchen_build_count(), 1);
        assert_eq!(demo.scene.meshes.len(), mesh_count);
        assert_eq!(demo.kitchen_nodes, kitchen_nodes);
        let oak_mat = demo.scene.nodes[first_idx].material;
        assert_ne!(oak_mat.maps.albedo, stone_mat.maps.albedo);

        demo.set_floor(FloorKind::Carpet).expect("carpet floor");
        assert_eq!(demo.kitchen_build_count(), 1);
        assert_eq!(demo.scene.meshes.len(), mesh_count);
    }
}
