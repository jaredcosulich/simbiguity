//! Acoustic layout construction and prop-absorber area accumulation for the
//! flagship period room.

use std::vec::Vec;

use simbiguity_geometry::{
    material_index, Absorber, AcousticLayout, Emitter, EmitterKind, FloorPatch, LayoutPortal,
    LayoutRoom, OUTSIDE_ROOM,
};
use simbiguity_props::dimensions::{STANDARD_DOOR_HEIGHT, STANDARD_DOOR_WIDTH};
use simbiguity_props::{Imperfection, Prop};

use super::ROOM_SIZE;

#[inline(never)]
fn mat_idx(id: &str) -> u16 {
    material_index(id).unwrap_or(0)
}

/// Accumulates surface area per acoustic catalog material from `prop` using
/// [`simbiguity_geometry::TriMesh::area_per_material`], mapping thick porous
/// furnishings (`"leather"`, `"paper"`, upholstered `"linen"`) onto the
/// catalog's thick porous absorption row (`"wool-carpet"`).
#[inline(never)]
pub(super) fn accumulate_prop_absorbers(absorbers: &mut Vec<Absorber>, prop: &Prop) {
    for part in &prop.parts {
        let mat_id = match part.material {
            "leather" | "paper" | "linen" => "wool-carpet",
            other => other,
        };
        let Some(idx) = material_index(mat_id) else {
            continue;
        };
        let mut area = 0.0;
        for &(_, a) in &part.mesh.area_per_material() {
            area += a;
        }
        add_absorber_area(absorbers, idx, area);
    }
}

/// Adds `area` m² to `absorbers` under catalog material index `idx`.
#[inline(never)]
pub(super) fn add_absorber_area(absorbers: &mut Vec<Absorber>, idx: u16, area: f64) {
    if area <= 0.0 {
        return;
    }
    for entry in absorbers.iter_mut() {
        if entry.material == idx {
            entry.area += area;
            return;
        }
    }
    absorbers.push(Absorber {
        room: 0,
        material: idx,
        area,
    });
}

/// Builds and encodes the flagship period room's [`AcousticLayout`]: oak/plaster
/// shell, wool-carpet rug patch, glass window and oak door portals, furniture/prop
/// absorbers, and the alarm-clock and linen-curtain emitters.
#[inline(never)]
pub(super) fn encode_flagship_acoustic_layout(
    seed: u64,
    absorbers: &[Absorber],
    clock_pos: [f64; 3],
    curtain_pos: [f64; 3],
) -> Vec<f64> {
    let (hx, hy, hz) = (ROOM_SIZE.x * 0.5, ROOM_SIZE.y, ROOM_SIZE.z * 0.5);
    let imp = Imperfection::from_seed(seed + 11, 0.015, 0.012, 0.0);
    let rug_cx = 0.32 + imp.offset_xz[0];
    let rug_cz = -0.08 + imp.offset_xz[1];
    let rug_hx = 2.45 * 0.5;
    let rug_hz = 1.85 * 0.5;
    let oak = mat_idx("oak");
    let plaster = mat_idx("lime-plaster");

    let rooms = [LayoutRoom {
        min: [-hx, 0.0, -hz],
        max: [hx, hy, hz],
        floor: oak,
        walls: plaster,
        ceiling: plaster,
    }];
    let patches = [FloorPatch {
        room: 0,
        min: [(rug_cx - rug_hx).max(-hx), (rug_cz - rug_hz).max(-hz)],
        max: [(rug_cx + rug_hx).min(hx), (rug_cz + rug_hz).min(hz)],
        material: mat_idx("wool-carpet"),
    }];
    let portals = [
        LayoutPortal {
            rooms: [0, OUTSIDE_ROOM],
            centre: [hx, 1.60, -0.15],
            width: 1.50,
            height: 1.60,
            leaf: mat_idx("glass"),
            open: 0.0,
        },
        LayoutPortal {
            rooms: [0, OUTSIDE_ROOM],
            centre: [-1.35, STANDARD_DOOR_HEIGHT * 0.5, -hz],
            width: STANDARD_DOOR_WIDTH,
            height: STANDARD_DOOR_HEIGHT,
            leaf: oak,
            open: 0.0,
        },
    ];
    let emitters = [
        Emitter {
            kind: EmitterKind::Clock,
            room: 0,
            position: clock_pos,
        },
        Emitter {
            kind: EmitterKind::Curtain,
            room: 0,
            position: curtain_pos,
        },
    ];
    AcousticLayout::encode_parts(&rooms, &patches, &portals, absorbers, &emitters)
}

#[cfg(test)]
mod tests {
    use simbiguity_geometry::{material_id, AcousticLayout, EmitterKind, OUTSIDE_ROOM};

    use crate::flagship_scene::{build_flagship_room_for_bake, FlagshipPreset, DEFAULT_SEED};

    /// Computes Eyring RT60 at octave band `band` (index 2 = 500 Hz) from a
    /// decoded single-room [`AcousticLayout`].
    fn layout_eyring_rt60(layout: &AcousticLayout, band: usize) -> f64 {
        let r = &layout.rooms[0];
        let [dx, dy, dz] = r.size();
        let volume = dx * dy * dz;
        let abs_of = |mat_idx: u16| -> Option<f64> {
            simbiguity_materials::all()
                .get(usize::from(mat_idx))
                .and_then(|m| m.sound.absorption)
                .map(|a| a.value[band])
        };

        let mut total_s = 0.0;
        let mut total_a = 0.0;
        let mut add = |mat_idx: u16, area: f64| {
            if area > 0.0 {
                if let Some(a) = abs_of(mat_idx) {
                    total_s += area;
                    total_a += area * a;
                }
            }
        };

        let mut patch_sum = 0.0;
        for p in &layout.patches {
            let a = p.area();
            patch_sum += a;
            add(p.material, a);
        }
        add(r.floor, (dx * dz - patch_sum).max(0.0));
        add(r.ceiling, dx * dz);

        let mut portal_sum = 0.0;
        for portal in &layout.portals {
            let a = portal.width * portal.height;
            portal_sum += a;
            add(portal.leaf, a);
        }
        add(r.walls, (2.0 * (dx + dz) * dy - portal_sum).max(0.0));

        for abs in &layout.absorbers {
            add(abs.material, abs.area);
        }
        let alpha_bar = total_a / total_s;
        0.161 * volume / (-total_s * (1.0 - alpha_bar).ln())
    }

    /// The flagship room's encoded acoustic layout contains the oak floor,
    /// 4.53 m² wool-carpet rug patch, glass window portal, oak door portal,
    /// furniture absorbers, and clock & curtain emitters, with a realistic
    /// furnished 500 Hz Eyring RT60 (`0.6 ± 0.2 s`).
    #[test]
    fn flagship_acoustic_layout_has_oak_floor_rug_window_and_absorbers() {
        let room = build_flagship_room_for_bake(FlagshipPreset::Noon, DEFAULT_SEED);
        let layout =
            AcousticLayout::decode(&room.acoustic_layout).expect("valid flagship acoustic layout");
        assert_eq!(layout.rooms.len(), 1);
        assert_eq!(material_id(layout.rooms[0].floor), Some("oak"));
        assert_eq!(material_id(layout.rooms[0].walls), Some("lime-plaster"));
        assert_eq!(material_id(layout.rooms[0].ceiling), Some("lime-plaster"));
        assert_eq!(layout.rooms[0].size(), [4.8, 3.0, 4.4]);

        assert_eq!(layout.patches.len(), 1);
        assert_eq!(material_id(layout.patches[0].material), Some("wool-carpet"));
        assert!((layout.patches[0].area() - 2.45 * 1.85).abs() < 1e-6);

        assert_eq!(layout.portals.len(), 2);
        let window = &layout.portals[0];
        assert_eq!(window.rooms, [0, OUTSIDE_ROOM]);
        assert_eq!(material_id(window.leaf), Some("glass"));
        assert!((window.width - 1.50).abs() < 1e-9);
        assert!((window.height - 1.60).abs() < 1e-9);

        assert!(!layout.absorbers.is_empty());
        assert!(layout.emitters.iter().any(|e| e.kind == EmitterKind::Clock));
        assert!(layout
            .emitters
            .iter()
            .any(|e| e.kind == EmitterKind::Curtain));

        let rt60_500 = layout_eyring_rt60(&layout, 2);
        assert!(
            (rt60_500 - 0.6).abs() <= 0.2,
            "flagship furnished 500 Hz Eyring RT60 = {rt60_500:.3} s (expected 0.6 ± 0.2 s; absorbers: {:?})",
            layout.absorbers
        );
    }
}
