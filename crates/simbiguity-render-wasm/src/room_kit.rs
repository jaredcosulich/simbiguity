//! Shared batched [`simbiguity_props::RoomPreset`] helper for
//! `simbiguity-render-wasm` indoor demos (`night`, `weather`).

use simbiguity_math::Mat4;
use simbiguity_props::{BuiltRoom, PropPart, RoomPreset};
use simbiguity_render::{MaterialCache, Mesh, Scene, PREVIEW_TEXTURE_SIZE};

use crate::flagship_scene::layout::resolve_prop_material;

/// Builds `preset` and appends its batched static meshes into `scene`.
#[inline(never)]
pub(crate) fn place_room_preset(scene: &mut Scene, preset: &RoomPreset) -> MaterialCache {
    match preset.build() {
        Ok(built) => place_built_room(scene, built, preset.offset.y),
        Err(_) => MaterialCache::new(PREVIEW_TEXTURE_SIZE),
    }
}

/// Merges static parts sharing `(material, finish, tint, emissive, is_floor)`
/// in place into compact GPU batches, and appends them to `scene` with
/// triplanar catalog textures and in-frame texture upload enabled.
#[inline(never)]
fn place_built_room(scene: &mut Scene, built: BuiltRoom, floor_y: f64) -> MaterialCache {
    let mut cache = MaterialCache::new(PREVIEW_TEXTURE_SIZE);
    scene.upload_textures_in_frame = true;

    let mut parts: std::vec::Vec<PropPart> = std::vec::Vec::new();
    let mut floors: std::vec::Vec<bool> = std::vec::Vec::new();
    for (idx, part) in built.prop.parts.into_iter().enumerate() {
        if part.mesh.triangle_count() == 0 {
            continue;
        }
        let is_floor = idx < built.shell_parts && part.mesh.bounds().max.y <= floor_y + 0.02;
        if let Some(pos) = parts.iter().enumerate().position(|(i, p)| {
            floors[i] == is_floor
                && p.material == part.material
                && p.finish == part.finish
                && p.tint == part.tint
                && p.emissive == part.emissive
        }) {
            parts[pos].mesh.append(&part.mesh);
        } else {
            parts.push(part);
            floors.push(is_floor);
        }
    }

    for (part, is_floor) in parts.into_iter().zip(floors) {
        let mesh_id = scene.add_mesh(Mesh::from_trimesh(&part.mesh));
        let mat = resolve_prop_material(
            &mut cache,
            scene,
            part.material,
            part.finish,
            part.tint,
            part.seed,
            part.emissive,
            true,
            is_floor,
        );
        scene.add_node(mesh_id, Mat4::IDENTITY, mat);
    }
    cache
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::Vec3;

    /// `place_room_preset` merges kit parts into compact GPU batches, enables
    /// in-frame texture upload, and skips geometry on invalid presets.
    #[test]
    fn place_room_preset_batches_bedroom_and_skips_invalid() {
        let mut scene = Scene::new();
        let preset = RoomPreset::bedroom(606);
        let built = preset.build().expect("bedroom builds");
        let _cache = place_room_preset(&mut scene, &preset);
        assert!(scene.upload_textures_in_frame);
        assert!(!scene.nodes.is_empty());
        assert!(scene.nodes.len() < built.prop.parts.len());

        let mut empty_scene = Scene::new();
        let bad = RoomPreset::bedroom(606).with_size(Vec3::new(-1.0, 3.0, 4.0));
        let _ = place_room_preset(&mut empty_scene, &bad);
        assert!(empty_scene.nodes.is_empty());
    }
}
