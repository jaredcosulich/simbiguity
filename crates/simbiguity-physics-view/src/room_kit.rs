//! Shared helper for placing a [`simbiguity_props::RoomPreset`] into a
//! [`simbiguity_render::Scene`] with batched static meshes, triplanar catalog
//! textures from [`simbiguity_render::MaterialCache`], and automatic in-frame
//! texture upload.

use alloc::vec::Vec;

use simbiguity_geometry::TriMesh;
use simbiguity_math::Mat4;
use simbiguity_props::RoomPreset;
use simbiguity_render::{
    catalog_material, Finish, Material, MaterialCache, Mesh, Scene, PREVIEW_TEXTURE_SIZE,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct BatchKey {
    material: &'static str,
    finish: u8,
    tint_bits: [u32; 3],
    emissive_bits: u32,
    is_floor: bool,
}

/// Resolves a triplanar catalog material from `cache`, falling back cleanly
/// to scalar catalog PBR when a material id has no procedural texture recipe.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(crate) fn resolve_kit_material(
    cache: &mut MaterialCache,
    scene: &mut Scene,
    material_id: &str,
    finish: Finish,
    tint: [f32; 3],
    seed: u64,
    emissive: f32,
    is_floor: bool,
) -> Material {
    let base = if is_floor && material_id == "oak" {
        cache.floorboards(scene, finish, 0.0, seed, true)
    } else if is_floor && material_id == "pine" {
        cache.pine_floorboards(scene, finish, 0.0, seed, true)
    } else {
        cache.material_triplanar(scene, material_id, finish, 0.0, seed)
    };
    let mut mat = base.unwrap_or_else(|_| catalog_material(material_id, finish, 0.0, seed));
    mat = mat.with_tint(tint);
    if emissive > 0.0 {
        mat = mat.with_emissive(emissive);
    }
    mat
}

/// Metadata for a floor batch node placed by [`place_room_preset_tracked`],
/// allowing the floor material to be swapped in place without rebuilding room
/// geometry.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FloorBatch {
    pub(crate) node_index: usize,
    pub(crate) finish: Finish,
    pub(crate) tint: [f32; 3],
    pub(crate) emissive: f32,
    pub(crate) seed: u64,
}

/// Result of placing a [`RoomPreset`] into a [`Scene`]: the texture
/// [`MaterialCache`] and the node indices of every floor batch so callers can
/// swap floor materials incrementally without rebuilding the room.
pub(crate) struct PlacedRoom {
    pub(crate) cache: MaterialCache,
    pub(crate) floor_batches: Vec<FloorBatch>,
}

/// Builds `preset` and appends its batched static meshes into `scene`.
#[inline]
pub(crate) fn place_room_preset(scene: &mut Scene, preset: &RoomPreset) -> MaterialCache {
    place_room_preset_tracked(scene, preset).cache
}

/// Builds `preset`, appends its batched static meshes into `scene`, and returns
/// the [`MaterialCache`] together with metadata for each placed floor node.
#[inline(never)]
pub(crate) fn place_room_preset_tracked(scene: &mut Scene, preset: &RoomPreset) -> PlacedRoom {
    match preset.build() {
        Ok(built) => place_built_room(scene, built, preset.offset.y),
        Err(_) => PlacedRoom {
            cache: MaterialCache::new(PREVIEW_TEXTURE_SIZE),
            floor_batches: Vec::new(),
        },
    }
}

struct PartBatch {
    key: BatchKey,
    finish: Finish,
    tint: [f32; 3],
    emissive: f32,
    seed: u64,
    mesh: TriMesh,
}

/// Groups non-empty static parts sharing `(material, finish, tint, emissive,
/// is_floor)` into merged triangle meshes so shadow and main passes issue one
/// draw call per distinct material group.
fn batch_room_parts(built: simbiguity_props::BuiltRoom, floor_y: f64) -> Vec<PartBatch> {
    let mut batches: Vec<PartBatch> = Vec::new();
    for (idx, part) in built.prop.parts.into_iter().enumerate() {
        if part.mesh.triangle_count() == 0 {
            continue;
        }
        let b = part.mesh.bounds();
        let is_floor = idx < built.shell_parts && b.max.y <= floor_y + 0.02;
        let key = BatchKey {
            material: part.material,
            finish: part.finish as u8,
            tint_bits: [
                part.tint[0].to_bits(),
                part.tint[1].to_bits(),
                part.tint[2].to_bits(),
            ],
            emissive_bits: part.emissive.to_bits(),
            is_floor,
        };
        if let Some(entry) = batches.iter_mut().find(|e| e.key == key) {
            entry.mesh.append(&part.mesh);
        } else {
            batches.push(PartBatch {
                key,
                finish: part.finish,
                tint: part.tint,
                emissive: part.emissive,
                seed: part.seed,
                mesh: part.mesh,
            });
        }
    }
    batches
}

/// Merges static parts sharing `(material, finish, tint, emissive, is_floor)`
/// into ~6–10 batched GPU meshes (cutting shadow and main draw calls by ~10×),
/// and appends them into `scene` with in-frame texture streaming enabled.
#[inline(never)]
fn place_built_room(
    scene: &mut Scene,
    built: simbiguity_props::BuiltRoom,
    floor_y: f64,
) -> PlacedRoom {
    let mut cache = MaterialCache::new(PREVIEW_TEXTURE_SIZE);
    let mut floor_batches = Vec::new();
    scene.upload_textures_in_frame = true;

    for batch in batch_room_parts(built, floor_y) {
        let mesh_id = scene.add_mesh(Mesh::from_trimesh(&batch.mesh));
        let mat = resolve_kit_material(
            &mut cache,
            scene,
            batch.key.material,
            batch.finish,
            batch.tint,
            batch.seed,
            batch.emissive,
            batch.key.is_floor,
        );
        let node_index = scene.nodes.len();
        scene.add_node(mesh_id, Mat4::IDENTITY, mat);
        if batch.key.is_floor {
            floor_batches.push(FloorBatch {
                node_index,
                finish: batch.finish,
                tint: batch.tint,
                emissive: batch.emissive,
                seed: batch.seed,
            });
        }
    }
    PlacedRoom {
        cache,
        floor_batches,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::Vec3;

    /// `place_room_preset` batches kit geometry into a compact set of static
    /// scene nodes with in-frame texture upload enabled, and degrades cleanly
    /// on invalid presets without adding broken geometry.
    #[test]
    fn place_room_preset_batches_meshes_and_handles_invalid_preset() {
        let mut scene = Scene::new();
        let preset = RoomPreset::study(11);
        let built = preset.build().expect("study builds");
        let _cache = place_room_preset(&mut scene, &preset);
        assert!(scene.upload_textures_in_frame);
        assert!(!scene.nodes.is_empty());
        assert!(
            scene.nodes.len() < built.prop.parts.len(),
            "expected batching to merge {} parts into fewer nodes, got {}",
            built.prop.parts.len(),
            scene.nodes.len()
        );

        let mut empty_scene = Scene::new();
        let bad = RoomPreset::study(11).with_size(Vec3::new(0.0, 3.0, 4.0));
        let _ = place_room_preset(&mut empty_scene, &bad);
        assert!(empty_scene.nodes.is_empty());
    }

    /// `place_room_preset_tracked` records every floor batch node index within
    /// `scene.nodes` and returns empty floor metadata on invalid presets.
    #[test]
    fn place_room_preset_tracked_records_floor_batches_and_handles_invalid_preset() {
        let mut scene = Scene::new();
        let preset = RoomPreset::kitchen(404);
        let placed = place_room_preset_tracked(&mut scene, &preset);
        assert!(!placed.floor_batches.is_empty());
        for fb in &placed.floor_batches {
            assert!(fb.node_index < scene.nodes.len());
        }

        let mut empty_scene = Scene::new();
        let bad = RoomPreset::kitchen(404).with_size(Vec3::new(0.0, 3.0, 4.0));
        let bad_placed = place_room_preset_tracked(&mut empty_scene, &bad);
        assert!(bad_placed.floor_batches.is_empty());
        assert!(empty_scene.nodes.is_empty());
    }

    /// `batch_room_parts` merges matching non-floor parts while keeping floor
    /// shell parts separate so floor material swaps never alter walls or props.
    #[test]
    fn batch_room_parts_separates_floor_from_non_floor_parts() {
        let preset = RoomPreset::kitchen(404);
        let built = preset.build().expect("kitchen builds");
        let part_count = built.prop.parts.len();
        let batches = batch_room_parts(built, preset.offset.y);
        assert!(batches.len() < part_count);
        assert!(batches.iter().any(|b| b.key.is_floor));
        assert!(batches.iter().any(|b| !b.key.is_floor));
    }

    /// `resolve_kit_material` selects floorboard recipes for oak/pine floors,
    /// applies tint and emissive overrides, and falls back to scalar PBR on
    /// unknown material ids.
    #[test]
    fn resolve_kit_material_handles_floorboards_tint_emissive_and_fallback() {
        let mut scene = Scene::new();
        let mut cache = MaterialCache::new(PREVIEW_TEXTURE_SIZE);

        let oak_floor = resolve_kit_material(
            &mut cache,
            &mut scene,
            "oak",
            Finish::Polished,
            [0.9, 0.85, 0.8],
            7,
            0.0,
            true,
        );
        assert!(oak_floor.maps.albedo.is_some());

        let pine_floor = resolve_kit_material(
            &mut cache,
            &mut scene,
            "pine",
            Finish::Raw,
            [1.0, 1.0, 1.0],
            8,
            0.0,
            true,
        );
        assert!(pine_floor.maps.albedo.is_some());

        let glowing = resolve_kit_material(
            &mut cache,
            &mut scene,
            "nonexistent-material-id",
            Finish::Raw,
            [0.5, 0.6, 0.7],
            9,
            2.5,
            false,
        );
        assert!(glowing.emissive > 0.0);
    }
}
