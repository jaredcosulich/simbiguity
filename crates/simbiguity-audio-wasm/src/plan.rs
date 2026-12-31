//! Converted multi-room [`AcousticLayout`] management for [`State`].
//!
//! Keeps whole-house layout loading, per-room acoustic overrides, individual
//! portal opening control, and scene construction separate from the legacy
//! two-room default state.

use simbiguity_audio::{AudioError, Portal, Room, RoomId, Scene};
use simbiguity_geometry::{AcousticLayout, EmitterKind, OUTSIDE_ROOM};

use crate::catalog::{materials, DOOR, WALL};
use crate::state::{RoomSpec, State, DOOR_HEIGHT, DOOR_WIDTH};

impl State {
    /// Decodes an encoded [`AcousticLayout`] (for example from the whole-house
    /// plan) and replaces the active floor plan with its rooms and portals.
    #[inline(never)]
    pub fn load_layout(&mut self, encoded: &[f64]) -> Result<(), AudioError> {
        let layout = AcousticLayout::decode(encoded)
            .map_err(|_| AudioError::InvalidParameter("acoustic layout"))?;
        let _ = Scene::from_acoustic_layout(&layout)?;
        let r0 = &layout.rooms[0];
        let c0 = [0.5 * (r0.min[0] + r0.max[0]), 0.5 * (r0.min[2] + r0.max[2])];
        self.source = layout
            .emitters
            .iter()
            .find(|e| e.kind == EmitterKind::Clock)
            .map_or(c0, |e| [e.position[0], e.position[2]]);
        self.listener = c0;
        self.door_open = layout
            .portals
            .iter()
            .find(|p| p.rooms[0] != OUTSIDE_ROOM && p.rooms[1] != OUTSIDE_ROOM)
            .map_or(0.0, |p| p.open);
        self.compare_rooms = [
            0,
            if layout.rooms.len() > 3 {
                3
            } else {
                layout.rooms.len().saturating_sub(1)
            },
        ];
        self.plan_dims = layout
            .rooms
            .iter()
            .map(|r| {
                let [dx, _, dz] = r.size();
                [dx, dz]
            })
            .collect();
        self.plan = Some(layout);
        Ok(())
    }

    /// Updates room `room`'s size and materials, rolling back on invalid inputs.
    #[inline(never)]
    pub fn set_room_spec(&mut self, room: usize, spec: RoomSpec) -> Result<(), AudioError> {
        if let Some(layout) = self.plan.as_mut() {
            let Some(&prev_room) = layout.rooms.get(room) else {
                return Err(AudioError::InvalidParameter("room index"));
            };
            if ![spec.length, spec.width, spec.height]
                .iter()
                .all(|v| v.is_finite() && *v > 0.0)
            {
                return Err(AudioError::InvalidParameter("room dimensions"));
            }
            let prev_dims = self.plan_dims.get(room).copied();
            let mats = materials();
            let to_geo = |idx: usize| {
                let id = mats.get(idx).copied().unwrap_or(WALL);
                simbiguity_geometry::material_index(id).unwrap_or(0)
            };
            let lr = &mut layout.rooms[room];
            lr.max[1] = lr.min[1] + spec.height;
            lr.floor = to_geo(spec.floor);
            lr.walls = to_geo(spec.walls);
            lr.ceiling = to_geo(spec.ceiling);
            if let Some(slot) = self.plan_dims.get_mut(room) {
                *slot = [spec.length, spec.width];
            }
            let checked = self.scene().map(|_| ());
            if checked.is_err() {
                if let Some(layout) = self.plan.as_mut() {
                    layout.rooms[room] = prev_room;
                }
                if let (Some(slot), Some(prev)) = (self.plan_dims.get_mut(room), prev_dims) {
                    *slot = prev;
                }
            }
            return checked;
        }
        if room >= self.rooms.len() {
            return Err(AudioError::InvalidParameter("room index"));
        }
        let previous = self.rooms[room];
        self.rooms[room] = spec;
        let checked = self.scene().map(|_| ());
        if checked.is_err() {
            self.rooms[room] = previous;
        }
        checked
    }

    /// Sets interior portal `portal`'s opening fraction (`0.0` shut to `1.0` open).
    pub fn set_portal_open(&mut self, portal: usize, open: f64) -> Result<(), AudioError> {
        if !(open.is_finite() && (0.0..=1.0).contains(&open)) {
            return Err(AudioError::InvalidParameter("portal opening"));
        }
        if let Some(layout) = self.plan.as_mut() {
            let Some(p) = layout
                .portals
                .iter_mut()
                .filter(|p| p.rooms[0] != OUTSIDE_ROOM && p.rooms[1] != OUTSIDE_ROOM)
                .nth(portal)
            else {
                return Err(AudioError::InvalidParameter("portal index"));
            };
            p.open = open;
            return Ok(());
        }
        if portal != 0 {
            return Err(AudioError::InvalidParameter("portal index"));
        }
        self.door_open = open;
        Ok(())
    }

    /// The engine's view of the plan, rebuilt from the page's settings.
    #[inline(never)]
    pub fn scene(&self) -> Result<Scene, AudioError> {
        if let Some(layout) = &self.plan {
            let (mut scene, _) = Scene::from_acoustic_layout(layout)?;
            for (i, lr) in layout.rooms.iter().enumerate() {
                if let Some(&[l, w]) = self.plan_dims.get(i) {
                    let [dx, dy, dz] = lr.size();
                    if (l - dx).abs() > 1e-9 || (w - dz).abs() > 1e-9 {
                        let floor = simbiguity_geometry::material_id(lr.floor).unwrap_or(WALL);
                        let walls = simbiguity_geometry::material_id(lr.walls).unwrap_or(WALL);
                        let ceil = simbiguity_geometry::material_id(lr.ceiling).unwrap_or(WALL);
                        let custom = Room::shoebox(l, w, dy, floor, walls, ceil)?;
                        if let Some(placed) = scene.room_mut(RoomId(i)) {
                            placed.room = custom;
                        }
                    }
                }
            }
            return Ok(scene);
        }
        let mut scene = Scene::new();
        for i in 0..2 {
            let r = self.rooms[i];
            let room = Room::shoebox(
                r.length,
                r.width,
                r.height,
                self.material(r.floor),
                self.material(r.walls),
                self.material(r.ceiling),
            )?;
            let (min, max) = self.bounds(i);
            scene.add_room(room, min, max);
        }
        let shared = self.rooms[0].width.min(self.rooms[1].width)
            * self.rooms[0].height.min(self.rooms[1].height);
        let mut portal = Portal::new(
            [RoomId(0), RoomId(1)],
            self.door(),
            WALL,
            shared,
            DOOR,
            DOOR_WIDTH * DOOR_HEIGHT,
        )?;
        portal.set_open(self.door_open)?;
        scene.add_portal(portal)?;
        Ok(scene)
    }
}

#[cfg(test)]
pub(crate) mod test_fixtures {
    use simbiguity_geometry::{
        material_index, AcousticLayout, Emitter, EmitterKind, FloorPatch, LayoutPortal, LayoutRoom,
        OUTSIDE_ROOM,
    };

    /// Builds a 10-room, 11-interior-doorway whole-house layout (5 × 2 grid of
    /// 4 × 4 × 2.6 m rooms) plus an exterior window portal, matching the
    /// topology exported by `simbiguity-house-wasm`.
    pub(crate) fn ten_room_house_layout() -> AcousticLayout {
        let idx = |id: &str| material_index(id).expect("catalog material");
        let mut rooms = Vec::with_capacity(10);
        for row in 0..2 {
            for col in 0..5 {
                let x0 = (col as f64) * 4.0;
                let z1 = -(row as f64) * 4.0;
                let z0 = z1 - 4.0;
                let is_hall = row == 0 && col == 0;
                let is_lib = row == 0 && col == 3;
                rooms.push(LayoutRoom {
                    min: [x0, 0.0, z0],
                    max: [x0 + 4.0, 2.6, z1],
                    floor: if is_hall {
                        idx("slate")
                    } else if is_lib {
                        idx("wool-carpet")
                    } else {
                        idx("oak")
                    },
                    walls: if is_hall {
                        idx("brick")
                    } else if is_lib {
                        idx("oak")
                    } else {
                        idx("lime-plaster")
                    },
                    ceiling: if is_hall {
                        idx("oak")
                    } else {
                        idx("lime-plaster")
                    },
                });
            }
        }
        let mut portals = Vec::with_capacity(12);
        // 4 east-west doorways in the front row (0-1, 1-2, 2-3, 3-4)
        for col in 0..4u16 {
            portals.push(LayoutPortal {
                rooms: [col, col + 1],
                centre: [(f64::from(col) + 1.0) * 4.0, 1.02, -2.0],
                width: 0.9,
                height: 2.04,
                leaf: idx("walnut"),
                open: 0.0,
            });
        }
        // 4 east-west doorways in the back row (5-6, 6-7, 7-8, 8-9)
        for col in 0..4u16 {
            portals.push(LayoutPortal {
                rooms: [5 + col, 6 + col],
                centre: [(f64::from(col) + 1.0) * 4.0, 1.02, -6.0],
                width: 0.9,
                height: 2.04,
                leaf: idx("walnut"),
                open: 0.0,
            });
        }
        // 3 north-south doorways linking front and back rows (0-5, 2-7, 4-9)
        for col in [0u16, 2, 4] {
            portals.push(LayoutPortal {
                rooms: [col, 5 + col],
                centre: [f64::from(col) * 4.0 + 2.0, 1.02, -4.0],
                width: 0.9,
                height: 2.04,
                leaf: idx("walnut"),
                open: 0.0,
            });
        }
        // 1 exterior window portal that must not count as an interior doorway
        portals.push(LayoutPortal {
            rooms: [0, OUTSIDE_ROOM],
            centre: [2.0, 1.4, 0.0],
            width: 1.2,
            height: 1.4,
            leaf: idx("glass"),
            open: 0.0,
        });
        AcousticLayout {
            rooms,
            patches: vec![FloorPatch {
                room: 3,
                min: [12.5, -3.5],
                max: [15.5, -0.5],
                material: idx("wool-carpet"),
            }],
            portals,
            absorbers: Vec::new(),
            emitters: vec![Emitter {
                kind: EmitterKind::Clock,
                room: 0,
                position: [1.5, 0.9, -1.1],
            }],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_fixtures::ten_room_house_layout;
    use super::*;
    use crate::catalog::material_index;
    use crate::state::heard;

    /// Loading a 10-room house layout replaces the default 2-room state,
    /// ignores exterior portals in `portal_count`, sets compare rooms to
    /// `[0, 3]`, and rejects malformed encoded buffers without mutating state.
    #[test]
    fn load_layout_converts_ten_room_house_and_rejects_invalid_buffers() {
        let mut s = State::default();
        assert_eq!(s.room_count(), 2);
        assert_eq!(s.portal_count(), 1);
        assert!(s.load_layout(&[-1.0, -2.0]).is_err());
        assert_eq!(s.room_count(), 2);

        let encoded = ten_room_house_layout().encode();
        s.load_layout(&encoded).unwrap();
        assert_eq!(s.room_count(), 10);
        assert_eq!(s.portal_count(), 11);
        assert_eq!(s.compare_rooms(), [0, 3]);
        assert_eq!(s.source, [1.5, -1.1]);
        assert_eq!(s.room_floor_material(0), Some("slate"));
        assert_eq!(s.room_floor_material(3), Some("wool-carpet"));
        assert_eq!(s.room_floor_material(99), None);
    }

    /// Multi-hop propagation through the 10-room house reaches both the front
    /// library (room 3) and the back row (room 8), getting louder and clearer
    /// when doors open; `set_portal_open` toggles individual doorways and
    /// validates portal indices and opening bounds.
    #[test]
    fn plan_multi_hop_propagation_and_portal_controls() {
        let mut s = State::default();
        s.load_layout(&ten_room_house_layout().encode()).unwrap();

        // Listen in room 8 (back row, x=14, z=-6.5) with all doors shut.
        s.listener = [14.0, -6.5];
        s.hear().unwrap();
        assert_eq!(s.heard[heard::ROOM], 8.0);
        let shut_db = s.heard[heard::BROADBAND_DB];
        assert!(s.heard[heard::CUTOFF] < 20_000.0);

        // Open all doors: sound through multiple rooms increases substantially.
        s.set_door_open(1.0).unwrap();
        s.hear().unwrap();
        let open_db = s.heard[heard::BROADBAND_DB];
        assert!(open_db > shut_db + 20.0, "open {open_db} shut {shut_db}");

        // Close portal 0 individually and verify out-of-range calls fail.
        s.set_portal_open(0, 0.0).unwrap();
        assert!(s.set_portal_open(11, 0.5).is_err());
        assert!(s.set_portal_open(0, 1.5).is_err());
        assert!(s.set_portal_open(0, f64::NAN).is_err());

        // Compare-room selection validates room bounds.
        s.set_compare_rooms(0, 8).unwrap();
        assert_eq!(s.compare_rooms(), [0, 8]);
        assert!(s.set_compare_rooms(0, 10).is_err());
    }

    /// `set_room_spec` updates a converted room's materials and acoustic
    /// dimensions and rolls back cleanly when given invalid inputs.
    #[test]
    fn plan_set_room_spec_updates_and_rolls_back_on_error() {
        let mut s = State::default();
        s.load_layout(&ten_room_house_layout().encode()).unwrap();
        let before_t60 = s.rt60(3, 2, false).unwrap();

        let oak = material_index("oak");
        let brick = material_index("brick");
        let spec = RoomSpec {
            length: 10.0,
            width: 8.0,
            height: 5.0,
            floor: oak,
            walls: brick,
            ceiling: oak,
        };
        s.set_room_spec(3, spec).unwrap();
        assert_eq!(s.room_floor_material(3), Some("oak"));
        let after_t60 = s.rt60(3, 2, false).unwrap();
        assert!(
            after_t60 > before_t60,
            "after {after_t60} before {before_t60}"
        );

        // Invalid dimensions and out-of-range index leave room 3 unchanged.
        let bad = RoomSpec {
            length: 0.0,
            ..spec
        };
        assert!(s.set_room_spec(3, bad).is_err());
        assert!(s.set_room_spec(99, spec).is_err());
        assert_eq!(s.room_floor_material(3), Some("oak"));
        assert!((s.rt60(3, 2, false).unwrap() - after_t60).abs() < 1e-12);
    }
}
