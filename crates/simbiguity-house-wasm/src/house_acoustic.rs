//! Acoustic layout construction and WASM exports for the ten-room house.

use std::vec::Vec;

use simbiguity_geometry::{
    material_index, AcousticLayout, Emitter, EmitterKind, LayoutPortal, LayoutRoom,
};
use simbiguity_math::Vec3;
use simbiguity_render::Level;

use crate::house::{with_fn, with_ptr_fn};
use crate::house_scene::{
    room_bounds, room_centre, Door, ScannedSlot, COLUMNS, DOOR_HEIGHT, DOOR_WIDTH, ROWS,
};

#[inline(never)]
fn mat_idx(id: &str) -> u16 {
    material_index(id).unwrap_or(0)
}

#[inline(never)]
fn collect_house_acoustic(
    level: &Level,
    doors: &[Door],
    scanned_slots: &[ScannedSlot],
) -> (Vec<LayoutRoom>, Vec<LayoutPortal>, Emitter) {
    let oak = mat_idx("oak");
    let plaster = mat_idx("lime-plaster");
    let walnut = mat_idx("walnut");

    let mut rooms = Vec::with_capacity(COLUMNS * ROWS);
    for r in 0..ROWS {
        for c in 0..COLUMNS {
            let bb = room_bounds(c, r);
            rooms.push(LayoutRoom {
                min: [bb.min.x, bb.min.y, bb.min.z],
                max: [bb.max.x, bb.max.y, bb.max.z],
                floor: oak,
                walls: plaster,
                ceiling: plaster,
            });
        }
    }

    let mut portals = Vec::with_capacity(doors.len());
    for d in doors {
        if let Some(p) = level.portals.get(d.portal) {
            let centre = if p.polygon.len() >= 3 {
                (p.polygon[0] + p.polygon[2]) * 0.5
            } else {
                Vec3::ZERO
            };
            portals.push(LayoutPortal {
                rooms: [p.a.0 as u16, p.b.0 as u16],
                centre: [centre.x, centre.y, centre.z],
                width: DOOR_WIDTH,
                height: DOOR_HEIGHT,
                leaf: walnut,
                open: if p.open { 1.0 } else { 0.0 },
            });
        }
    }

    let clock = scanned_slots
        .iter()
        .find(|s| s.id == "alarm_clock")
        .map(|s| {
            let pos = s.transform.transform_point(Vec3::ZERO);
            Emitter {
                kind: EmitterKind::Clock,
                room: s.room.0 as u16,
                position: [pos.x, pos.y, pos.z],
            }
        })
        .unwrap_or_else(|| {
            let c0 = room_centre(0, 0);
            Emitter {
                kind: EmitterKind::Clock,
                room: 0,
                position: [c0.x, 0.85, c0.z],
            }
        });
    (rooms, portals, clock)
}

/// Builds the ten-room house's [`AcousticLayout`]: one room per `room_bounds(c, r)`,
/// walnut door portals matching [`crate::house_scene::HouseLayout::doors`], and
/// the alarm-clock emitter.
#[inline(never)]
pub fn build_house_acoustic_layout(
    level: &Level,
    doors: &[Door],
    scanned_slots: &[ScannedSlot],
) -> AcousticLayout {
    let (rooms, portals, clock) = collect_house_acoustic(level, doors, scanned_slots);
    AcousticLayout {
        rooms,
        patches: Vec::new(),
        portals,
        absorbers: Vec::new(),
        emitters: std::vec![clock],
    }
}

/// Encodes the ten-room house's [`AcousticLayout`] directly without allocating
/// an intermediate [`AcousticLayout`] struct.
#[inline(never)]
pub(crate) fn encode_house_acoustic_layout(
    level: &Level,
    doors: &[Door],
    scanned_slots: &[ScannedSlot],
) -> Vec<f64> {
    let (rooms, portals, clock) = collect_house_acoustic(level, doors, scanned_slots);
    AcousticLayout::encode_parts(&rooms, &[], &portals, &[], &[clock])
}

/// Number of `f64` values in the house's encoded [`simbiguity_geometry::AcousticLayout`].
#[no_mangle]
pub extern "C" fn house_acoustic_layout_len(h: u32) -> i32 {
    with_fn(h, |v, _| v.layout.acoustic_layout.len() as i32)
}

/// Pointer to the house's encoded [`simbiguity_geometry::AcousticLayout`] `f64` buffer.
#[no_mangle]
pub extern "C" fn house_acoustic_layout_ptr(h: u32) -> *const f64 {
    with_ptr_fn(h, |v, _| v.layout.acoustic_layout.as_ptr().cast()).cast()
}

#[cfg(test)]
mod tests {
    use simbiguity_geometry::{material_id, AcousticLayout, EmitterKind};

    use super::build_house_acoustic_layout;
    use crate::house_scene::{house_scene, COLUMNS, HEIGHT, ROOM, ROWS};

    /// The house's acoustic layout tiles all ten 4 × 2.6 × 4 m rooms with one
    /// walnut portal per door and places the alarm-clock emitter inside the house.
    #[test]
    fn house_acoustic_layout_tiles_rooms_with_one_portal_per_door() {
        let (_, house) = house_scene();
        let built = build_house_acoustic_layout(&house.level, &house.doors, &house.scanned_slots);
        let layout =
            AcousticLayout::decode(&house.acoustic_layout).expect("valid house acoustic layout");
        assert_eq!(built, layout);
        assert_eq!(layout.rooms.len(), COLUMNS * ROWS);
        for r in &layout.rooms {
            assert_eq!(r.size(), [ROOM, HEIGHT, ROOM]);
            assert_eq!(material_id(r.floor), Some("oak"));
            assert_eq!(material_id(r.walls), Some("lime-plaster"));
        }
        assert_eq!(layout.portals.len(), house.doors.len());
        for p in &layout.portals {
            assert_eq!(material_id(p.leaf), Some("walnut"));
        }
        assert_eq!(layout.emitters.len(), 1);
        assert_eq!(layout.emitters[0].kind, EmitterKind::Clock);
    }
}
