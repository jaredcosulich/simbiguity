//! Acoustic layout construction for the walkable physics test room.

use std::vec::Vec;

use simbiguity_geometry::{material_index, AcousticLayout, FloorPatch, LayoutRoom};

use crate::props::piece_material;
use crate::walk_level::{level, HALF, WALL_HEIGHT};

/// Builds the walk room's [`AcousticLayout`] from [`crate::walk_level::level`]
/// using [`piece_material`] for every walkable surface patch (`"pine"` on the
/// ramp and platform, `"oak"` on stairs and landing, `"concrete"` on the low step).
pub fn build_walk_acoustic_layout() -> AcousticLayout {
    let idx = |id: &str| material_index(id).unwrap_or(0);
    let oak = idx("oak");
    let plaster = idx("lime-plaster");

    let mut patches = Vec::new();
    for piece in level() {
        let first = piece.label.split_whitespace().next().unwrap_or("");
        if !matches!(first, "Ramp" | "Stairs" | "Landing" | "Low") {
            continue;
        }
        let bb = piece.mesh.bounds();
        let min_x = bb.min.x.clamp(-HALF, HALF);
        let max_x = bb.max.x.clamp(-HALF, HALF);
        let min_z = bb.min.z.clamp(-HALF, HALF);
        let max_z = bb.max.z.clamp(-HALF, HALF);
        if max_x > min_x && max_z > min_z {
            patches.push(FloorPatch {
                room: 0,
                min: [min_x, min_z],
                max: [max_x, max_z],
                material: idx(piece_material(piece.label)),
            });
        }
    }

    AcousticLayout {
        rooms: std::vec![LayoutRoom {
            min: [-HALF, 0.0, -HALF],
            max: [HALF, WALL_HEIGHT, HALF],
            floor: oak,
            walls: plaster,
            ceiling: plaster,
        }],
        patches,
        portals: Vec::new(),
        absorbers: Vec::new(),
        emitters: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_geometry::{material_id, AcousticLayout};

    use super::build_walk_acoustic_layout;

    /// The walk room's acoustic layout has an oak floor and includes a pine
    /// floor patch covering the ramp.
    #[test]
    fn walk_acoustic_layout_ramp_patch_is_pine() {
        let encoded = build_walk_acoustic_layout().encode();
        let layout = AcousticLayout::decode(&encoded).expect("valid walk acoustic layout");
        assert_eq!(layout.rooms.len(), 1);
        assert_eq!(material_id(layout.rooms[0].floor), Some("oak"));
        assert!(
            layout
                .patches
                .iter()
                .any(|p| material_id(p.material) == Some("pine")),
            "expected a pine floor patch for the ramp"
        );
    }
}
