//! Human-readable surface and node classifiers for [`crate::realism_breakdown`].
//!
//! Maps a `Scene` node index to a stable label (`"lime-plaster floor"`,
//! `"hallway cream wall"`, `"room 2 floorboards"`, …) so region and per-material
//! FLIP attribution tables identify which physical surfaces drive error.

use simbiguity_render::scene::{Scene, Shading};

/// Returns a human-readable surface label for `node_idx` in demo `slug`.
pub(crate) fn describe_node(slug: &str, scene: &Scene, node_idx: usize) -> String {
    match slug {
        "house" => describe_house_node(scene, node_idx),
        "materials" => describe_materials_node(scene, node_idx),
        "indirect" => describe_indirect_node(scene, node_idx),
        _ => describe_generic_node(scene, node_idx),
    }
}

fn describe_materials_node(scene: &Scene, node_idx: usize) -> String {
    let Some(node) = scene.nodes.get(node_idx) else {
        return "sky/background".to_string();
    };
    let b = scene.world_bounds(simbiguity_render::NodeId(node_idx));
    let c = b.centre();
    let ext = b.size();
    let m = node.material;
    if m.shading == Shading::Unlit {
        "tungsten bulb (unlit)".to_string()
    } else if ext.x > 4.0 && ext.y < 0.1 {
        "lime-plaster floor".to_string()
    } else if ext.x > 4.0 && ext.z < 0.2 {
        "lime-plaster back wall".to_string()
    } else if m.metallic > 0.5 {
        "polished brass sphere".to_string()
    } else if c.x < 0.0 {
        "raw oak sphere".to_string()
    } else {
        format!("swatch node {node_idx}")
    }
}

fn describe_indirect_node(scene: &Scene, node_idx: usize) -> String {
    let Some(node) = scene.nodes.get(node_idx) else {
        return "sky/background".to_string();
    };
    let b = scene.world_bounds(simbiguity_render::NodeId(node_idx));
    let c = b.centre();
    let ext = b.size();
    let m = node.material;
    let in_hall = c.z < -6.12;
    if m.shading == Shading::Unlit {
        if in_hall {
            "hall lamp shade (unlit)".to_string()
        } else {
            "chandelier bulb (unlit)".to_string()
        }
    } else if in_hall {
        if b.max.y <= 0.02 {
            "hallway walnut floor".to_string()
        } else if b.min.y >= 2.95 {
            "hallway plaster ceiling".to_string()
        } else {
            "hallway cream wall".to_string()
        }
    } else if b.min.y >= 3.15 {
        "foyer plaster ceiling".to_string()
    } else if b.max.y <= 0.02 && ext.x > 4.0 {
        "foyer walnut floor".to_string()
    } else if b.max.y <= 0.20 && ext.x.max(ext.z) > 2.0 {
        "foyer skirting board".to_string()
    } else if m.metallic > 0.7 {
        if b.min.y >= 2.4 {
            "chandelier brass arms".to_string()
        } else if c.z < -5.0 {
            "brass umbrella stand".to_string()
        } else {
            "brass console spheres".to_string()
        }
    } else if c.x < 1.0 && b.max.y < 1.0 {
        "walnut console table".to_string()
    } else if c.x > 5.0 && b.max.y < 0.6 {
        "walnut window bench".to_string()
    } else {
        "foyer red wallpaper".to_string()
    }
}

fn describe_generic_node(scene: &Scene, node_idx: usize) -> String {
    let Some(node) = scene.nodes.get(node_idx) else {
        return "sky/background".to_string();
    };
    let m = node.material;
    if m.shading == Shading::Unlit {
        "unlit/emitter".to_string()
    } else if m.transmission > 0.5 {
        "transmissive glass".to_string()
    } else if m.has_subsurface() {
        "subsurface material".to_string()
    } else if m.metallic > 0.5 {
        "metallic surface".to_string()
    } else {
        format!("pbr node {node_idx}")
    }
}

fn describe_house_node(scene: &Scene, node_idx: usize) -> String {
    let Some(node) = scene.nodes.get(node_idx) else {
        return "sky/background".to_string();
    };
    let b = scene.world_bounds(simbiguity_render::NodeId(node_idx));
    let c = b.centre();
    let ext = b.size();
    let room_col = (c.x / 4.0).floor().clamp(0.0, 4.0) as usize;
    let room_row = if c.z < -4.0 { 1 } else { 0 };
    let room_id = room_row * 5 + room_col;
    let m = node.material;

    let kind = if m.emissive >= 0.5 && ext.x > 0.3 && ext.x < 0.6 {
        "pendant drum shade"
    } else if m.shading == Shading::Unlit && m.emissive >= 0.5 {
        "lamp bulb (unlit)"
    } else if m.shading == Shading::Unlit && ext.y > 0.2 && ext.x < 0.05 {
        "lamp cord"
    } else if b.min.y >= 2.55 {
        "ceiling"
    } else if b.max.y <= 0.02 && ext.x > 3.0 {
        "floorboards"
    } else if b.max.y <= 0.05 && ext.x > 1.0 {
        "rug"
    } else if ext.y > 2.2 && (ext.x < 0.25 || ext.z < 0.25) {
        if ext.x < 0.25 {
            "east/west wall"
        } else {
            "north/south wall"
        }
    } else if b.min.y >= 2.05 && b.max.y <= 2.65 && (ext.x < 0.25 || ext.z < 0.25) {
        "doorway lintel"
    } else if m.metallic > 0.7 && ext.x > 0.25 && ext.x < 0.45 {
        "brass sphere (tabletop)"
    } else if b.max.y > 0.70 && b.max.y < 0.85 && ext.x > 0.8 {
        "table"
    } else if b.max.y > 0.80 && b.max.y < 1.15 && ext.x < 0.75 {
        "chair"
    } else if b.min.y > 1.1 && b.max.y < 2.0 {
        "picture frame"
    } else if b.max.y < 0.25 {
        "skirting board"
    } else {
        "furniture/prop"
    };
    format!("room {room_id} {kind}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::realism_demos::build_demo;

    /// `describe_node` returns `"sky/background"` for out-of-range node indices
    /// and assigns domain labels for materials, indirect, and generic scenes.
    #[test]
    fn describe_node_labels_known_and_out_of_range_nodes() {
        let materials = build_demo("materials").expect("materials demo must build");
        assert_eq!(
            describe_node("materials", &materials.scene, usize::MAX),
            "sky/background"
        );
        let mat_labels: Vec<String> = (0..materials.scene.nodes.len())
            .map(|i| describe_node("materials", &materials.scene, i))
            .collect();
        assert!(mat_labels.iter().any(|l| l == "lime-plaster floor"));
        assert!(mat_labels.iter().any(|l| l == "polished brass sphere"));
        assert!(mat_labels.iter().any(|l| l == "raw oak sphere"));

        let indirect = build_demo("indirect").expect("indirect demo must build");
        let ind_labels: Vec<String> = (0..indirect.scene.nodes.len())
            .map(|i| describe_node("indirect", &indirect.scene, i))
            .collect();
        assert!(ind_labels.iter().any(|l| l == "hallway cream wall"));
        assert!(ind_labels.iter().any(|l| l == "foyer red wallpaper"));

        assert_eq!(
            describe_node("house", &materials.scene, usize::MAX),
            "sky/background"
        );
        assert!(describe_node("house", &materials.scene, 0).starts_with("room "));

        assert_eq!(
            describe_node("other", &materials.scene, usize::MAX),
            "sky/background"
        );
    }
}
