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

/// Builds `preset` and appends its batched static meshes into `scene`.
#[inline(never)]
pub(crate) fn place_room_preset(scene: &mut Scene, preset: &RoomPreset) -> MaterialCache {
    match preset.build() {
        Ok(built) => place_built_room(scene, built, preset.offset.y),
        Err(_) => MaterialCache::new(PREVIEW_TEXTURE_SIZE),
    }
}

/// Merges static parts sharing `(material, finish, tint, emissive, is_floor)`
/// into ~6–10 batched GPU meshes (cutting shadow and main draw calls by ~10×),
/// and appends them into `scene` with in-frame texture streaming enabled.
#[inline(never)]
fn place_built_room(
    scene: &mut Scene,
    built: simbiguity_props::BuiltRoom,
    floor_y: f64,
) -> MaterialCache {
    let mut cache = MaterialCache::new(PREVIEW_TEXTURE_SIZE);
    scene.upload_textures_in_frame = true;

    let mut batches: Vec<(BatchKey, Finish, [f32; 3], f32, u64, TriMesh)> = Vec::new();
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
        if let Some(entry) = batches.iter_mut().find(|e| e.0 == key) {
            entry.5.append(&part.mesh);
        } else {
            batches.push((
                key,
                part.finish,
                part.tint,
                part.emissive,
                part.seed,
                part.mesh,
            ));
        }
    }

    for (key, finish, tint, emissive, seed, mesh) in batches {
        let mesh_id = scene.add_mesh(Mesh::from_trimesh(&mesh));
        let mat = resolve_kit_material(
            &mut cache,
            scene,
            key.material,
            finish,
            tint,
            seed,
            emissive,
            key.is_floor,
        );
        scene.add_node(mesh_id, Mat4::IDENTITY, mat);
    }
    cache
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
}
