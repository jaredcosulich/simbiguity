//! A floor plan of rooms and doorways, and what a listener hears in it.
//!
//! [`Scene`] puts the pieces from [`crate::spatial`] together: rooms placed
//! on a plan, the portals between them, and a source and a listener. It finds
//! the reverberant level in every room, hop by hop through the walls, then
//! adds the direct sound (from the source in the same room, or from the
//! doorway when the source is next door) to get what the listener hears.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float::{atan2, sin, sqrt};

use crate::acoustics::Room;
use crate::error::AudioError;
use crate::spatial::{
    db, undb, Heard, Listener, PlacedRoom, Portal, PortalId, RoomId, Source, MIN_DISTANCE,
};
use crate::BANDS_HZ;

/// Rooms on a plan, the doorways between them, and the sound in them.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Scene {
    rooms: Vec<PlacedRoom>,
    portals: Vec<Portal>,
}

impl Scene {
    /// An empty plan.
    pub fn new() -> Scene {
        Scene::default()
    }

    /// Converts a plain-number [`simbiguity_geometry::AcousticLayout`] (such as
    /// one exported by the whole-house scene) into an acoustic [`Scene`] plus a
    /// map from each layout portal index to its interior [`PortalId`] (`None`
    /// for exterior portals).
    #[inline(never)]
    pub fn from_acoustic_layout(
        layout: &simbiguity_geometry::AcousticLayout,
    ) -> Result<(Scene, Vec<Option<PortalId>>), AudioError> {
        layout
            .validate()
            .map_err(|_| AudioError::InvalidParameter("acoustic layout"))?;
        if layout.rooms.is_empty() {
            return Err(AudioError::InvalidParameter("at least one room required"));
        }
        crate::soundscape::scene_build::build_scene(layout)
    }

    /// Adds a room covering the rectangle `min..max` on the plan and returns
    /// its [`RoomId`].
    pub fn add_room(&mut self, room: Room, min: [f64; 2], max: [f64; 2]) -> RoomId {
        let id = RoomId(self.rooms.len());
        self.rooms.push(PlacedRoom { room, min, max });
        id
    }

    /// Adds a wall-and-doorway between two rooms and returns its [`PortalId`].
    pub fn add_portal(&mut self, portal: Portal) -> Result<PortalId, AudioError> {
        for r in portal.rooms {
            if r.index() >= self.rooms.len() {
                return Err(AudioError::NoSuchRoom);
            }
        }
        let id = PortalId(self.portals.len());
        self.portals.push(portal);
        Ok(id)
    }

    /// The rooms, in the order they were added.
    pub fn rooms(&self) -> &[PlacedRoom] {
        &self.rooms
    }

    /// The room with identifier `id`, if it exists.
    pub fn room(&self, id: RoomId) -> Option<&PlacedRoom> {
        self.rooms.get(id.index())
    }

    /// Mutable access to the room with identifier `id`, if it exists.
    pub fn room_mut(&mut self, id: RoomId) -> Option<&mut PlacedRoom> {
        self.rooms.get_mut(id.index())
    }

    /// The doorways, in the order they were added.
    pub fn portals(&self) -> &[Portal] {
        &self.portals
    }

    /// The doorway with identifier `id`, if it exists.
    pub fn portal(&self, id: PortalId) -> Option<&Portal> {
        self.portals.get(id.index())
    }

    /// A doorway, to open or close.
    pub fn portal_mut(&mut self, id: PortalId) -> Option<&mut Portal> {
        self.portals.get_mut(id.index())
    }

    /// The first room whose rectangle contains `p`.
    pub fn room_at(&self, p: [f64; 2]) -> Option<RoomId> {
        self.rooms.iter().position(|r| r.contains(p)).map(RoomId)
    }

    /// The reverberant level, per band, in every room, for `source`.
    ///
    /// The source's own room gets `Lw + 10·log10(4/R)`. Every other room is
    /// reached hop by hop through portals, keeping the loudest route (a
    /// longest-path relaxation that only ever lowers levels, so it settles in
    /// at most one pass per room).
    pub fn reverberant_levels(&self, source: &Source) -> Result<Vec<[f64; 6]>, AudioError> {
        let src_idx = source.room.index();
        let src = self.rooms.get(src_idx).ok_or(AudioError::NoSuchRoom)?;
        let mut levels = vec![[-400.0; 6]; self.rooms.len()];
        let r = src.room.room_constant();
        for i in 0..6 {
            levels[src_idx][i] = source.power_db[i] + db(4.0 / r[i]);
        }
        for _ in 0..self.rooms.len() {
            let mut changed = false;
            for p in &self.portals {
                let (r0, r1) = (p.rooms[0].index(), p.rooms[1].index());
                for (from, to) in [(r0, r1), (r1, r0)] {
                    let lw = p.radiated(&levels[from]);
                    let r_to = self.rooms[to].room.room_constant();
                    for i in 0..6 {
                        // A wall never makes the far side louder than the near.
                        let candidate = (lw[i] + db(4.0 / r_to[i])).min(levels[from][i]);
                        if candidate > levels[to][i] + 1e-9 {
                            levels[to][i] = candidate;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
        Ok(levels)
    }

    /// What `listener` hears of `source`: level per band, how much is direct,
    /// where it seems to come from, how muffled it is, and the room's
    /// reverberation time.
    pub fn hear(&self, source: &Source, listener: &Listener) -> Result<Heard, AudioError> {
        let here = self
            .rooms
            .get(listener.room.index())
            .ok_or(AudioError::NoSuchRoom)?;
        let levels = self.reverberant_levels(source)?;
        let mut direct = [0.0_f64; 6];
        let mut loudest = (f64::NEG_INFINITY, source.position);
        if listener.room == source.room {
            let r2 = distance_sq(listener.position, source.position);
            for (i, d) in direct.iter_mut().enumerate() {
                *d = undb(source.power_db[i]) * source.directivity
                    / (4.0 * core::f64::consts::PI * r2);
            }
        } else {
            for p in &self.portals {
                let Some(from) = p.other(listener.room) else {
                    continue;
                };
                let from_idx = from.index();
                let lw = p.radiated(&levels[from_idx]);
                let r2 = distance_sq(listener.position, p.position);
                let mut energy = 0.0;
                for i in 0..6 {
                    let e = undb(lw[i]) * 2.0 / (4.0 * core::f64::consts::PI * r2);
                    // Clamp to the near side's level: never louder than the room it came from.
                    let e = e.min(undb(levels[from_idx][i]));
                    direct[i] += e;
                    energy += e;
                }
                if energy > loudest.0 {
                    loudest = (energy, p.position);
                }
            }
        }
        let reverb = levels[listener.room.index()].map(undb);
        let mut level_db = [0.0; 6];
        let (mut total, mut total_direct) = (0.0, 0.0);
        for i in 0..6 {
            level_db[i] = db(direct[i] + reverb[i]);
            total += direct[i] + reverb[i];
            total_direct += direct[i];
        }
        let apparent_position = loudest.1;
        let dx = apparent_position[0] - listener.position[0];
        let dy = apparent_position[1] - listener.position[1];
        let pan = if dx == 0.0 && dy == 0.0 {
            0.0
        } else {
            -sin(atan2(dy, dx) - listener.facing)
        };
        Ok(Heard {
            level_db,
            broadband_db: db(total),
            direct_fraction: if total > 0.0 {
                total_direct / total
            } else {
                0.0
            },
            apparent_position,
            pan,
            cutoff_hz: cutoff(&source.power_db, &level_db),
            rt60: here.room.rt60_sabine()?,
        })
    }
}

/// Squared distance between two plan points, never closer than
/// [`MIN_DISTANCE`].
fn distance_sq(a: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (a[0] - b[0], a[1] - b[1]);
    (dx * dx + dy * dy).max(MIN_DISTANCE * MIN_DISTANCE)
}

/// How many dB more a band may lose than the 125 Hz band before the sound
/// counts as muffled above it.
pub const MUFFLE_DB: f64 = 9.0;

/// The low-pass cutoff that matches how the path dulled the sound: the
/// edge between the last band within [`MUFFLE_DB`] of the lowest band's
/// loss and the first band past it, or 20 kHz if none is.
fn cutoff(emitted: &[f64; 6], heard: &[f64; 6]) -> f64 {
    let loss0 = emitted[0] - heard[0];
    for i in 1..6 {
        if emitted[i] - heard[i] - loss0 > MUFFLE_DB {
            return sqrt(BANDS_HZ[i - 1] * BANDS_HZ[i]);
        }
    }
    20_000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo's house: a 10 × 8 × 5 m stone hall (room 0) beside an
    /// 8 × 8 × 3 m carpeted library (room 1), sharing a brick wall at x = 10
    /// with a 1 × 2 m oak door at y = 4. A 60 dB clock sits in the hall.
    fn house() -> (Scene, Source) {
        let mut scene = Scene::new();
        let hall = Room::shoebox(10.0, 8.0, 5.0, "slate", "brick", "oak").unwrap();
        let library = Room::shoebox(8.0, 8.0, 3.0, "wool-carpet", "oak", "lime-plaster").unwrap();
        let hall_id = scene.add_room(hall, [0.0, 0.0], [10.0, 8.0]);
        let library_id = scene.add_room(library, [10.0, 0.0], [18.0, 8.0]);
        let portal = Portal::new(
            [hall_id, library_id],
            [10.0, 4.0],
            "brick",
            24.0,
            "oak",
            2.0,
        )
        .unwrap();
        scene.add_portal(portal).unwrap();
        (scene, Source::new(hall_id, [1.5, 5.5], 60.0))
    }

    fn in_library() -> Listener {
        Listener {
            room: RoomId(1),
            position: [13.0, 3.4],
            facing: 0.0,
        }
    }

    /// The plan's required check: standing in the library, the hall's clock
    /// is quieter with the door shut than with it open, at every band. With
    /// the door open the sound pours through the doorway; shut, only what
    /// passes through 5 cm of oak gets through.
    #[test]
    fn closed_door_attenuates_more_than_open() {
        let (mut scene, clock) = house();
        let shut = scene.hear(&clock, &in_library()).unwrap();
        scene
            .portal_mut(PortalId(0))
            .unwrap()
            .set_open(1.0)
            .unwrap();
        let open = scene.hear(&clock, &in_library()).unwrap();
        assert!(
            open.broadband_db > shut.broadband_db + 10.0,
            "open {} shut {}",
            open.broadband_db,
            shut.broadband_db
        );
        for b in 0..6 {
            assert!(open.level_db[b] > shut.level_db[b], "band {b}");
        }
    }

    /// Through a closed door the high notes lose more than the low (the mass
    /// law), so the clock sounds muffled: the cutoff drops below 20 kHz.
    /// Open the door and nothing is filtered: 20 kHz.
    #[test]
    fn a_closed_door_muffles_the_sound() {
        let (mut scene, clock) = house();
        assert!(scene.hear(&clock, &in_library()).unwrap().cutoff_hz < 20_000.0);
        scene
            .portal_mut(PortalId(0))
            .unwrap()
            .set_open(1.0)
            .unwrap();
        assert_eq!(
            scene.hear(&clock, &in_library()).unwrap().cutoff_hz,
            20_000.0
        );
    }

    /// In the same room, close to the clock, most of what you hear comes
    /// straight from it; the sound seems to come from the clock itself.
    /// Next door, it seems to come from the doorway.
    #[test]
    fn sound_comes_from_the_source_or_the_doorway() {
        let (scene, clock) = house();
        let near = Listener {
            room: RoomId(0),
            position: [2.0, 5.5],
            facing: 0.0,
        };
        let heard = scene.hear(&clock, &near).unwrap();
        assert_eq!(heard.apparent_position, clock.position);
        assert!(
            heard.direct_fraction > 0.5,
            "direct {}",
            heard.direct_fraction
        );
        let next_door = scene.hear(&clock, &in_library()).unwrap();
        assert_eq!(next_door.apparent_position, [10.0, 4.0]);
    }

    /// Walking away from the clock in the same room, the level falls (but
    /// by less than 6 dB per doubling, because the room's echoes stay).
    #[test]
    fn walking_away_gets_quieter_but_the_room_keeps_some_sound() {
        let (scene, clock) = house();
        let at = |x: f64| {
            let l = Listener {
                room: RoomId(0),
                position: [1.5 + x, 5.5],
                facing: 0.0,
            };
            scene.hear(&clock, &l).unwrap().broadband_db
        };
        let (one, two) = (at(1.0), at(2.0));
        assert!(one > two);
        assert!(one - two < 6.03);
    }

    /// Facing +x, a sound at +y is on the listener's left, so it pans to −1;
    /// one at −y pans to +1. Straight ahead pans to the centre.
    #[test]
    fn pan_follows_the_direction_of_the_sound() {
        let (scene, _) = house();
        let ear = Listener {
            room: RoomId(0),
            position: [5.0, 4.0],
            facing: 0.0,
        };
        let pan = |p: [f64; 2]| {
            scene
                .hear(&Source::new(RoomId(0), p, 60.0), &ear)
                .unwrap()
                .pan
        };
        assert!((pan([5.0, 7.0]) + 1.0).abs() < 1e-9);
        assert!((pan([5.0, 1.0]) - 1.0).abs() < 1e-9);
        assert!(pan([8.0, 4.0]).abs() < 1e-9);
    }

    /// The listener's room's reverberation time comes along with what they
    /// hear: the stone hall rings longer than the carpeted library.
    #[test]
    fn heard_carries_the_rooms_reverberation_time() {
        let (scene, clock) = house();
        let hall = scene
            .hear(
                &clock,
                &Listener {
                    room: RoomId(0),
                    position: [5.0, 4.0],
                    facing: 0.0,
                },
            )
            .unwrap();
        let library = scene.hear(&clock, &in_library()).unwrap();
        assert!(hall.rt60[2] > library.rt60[2]);
    }

    /// In the clock's own room the reverberant level is Lw + 10·log10(4/R):
    /// the source's power spread by the room constant. Next door it is lower
    /// at every band, and lower still with the door shut than open.
    #[test]
    fn reverberant_levels_fall_room_by_room() {
        let (mut scene, clock) = house();
        let shut = scene.reverberant_levels(&clock).unwrap();
        let r = scene.rooms()[0].room.room_constant();
        for b in 0..6 {
            assert!((shut[0][b] - (60.0 + db(4.0 / r[b]))).abs() < 1e-9);
            assert!(shut[1][b] < shut[0][b]);
        }
        scene
            .portal_mut(PortalId(0))
            .unwrap()
            .set_open(1.0)
            .unwrap();
        let open = scene.reverberant_levels(&clock).unwrap();
        assert!(open[1][2] > shut[1][2]);
        let lost = Source::new(RoomId(7), [0.0, 0.0], 60.0);
        assert_eq!(scene.reverberant_levels(&lost), Err(AudioError::NoSuchRoom));
    }

    /// Room indices are checked: a portal or a listener naming a room that
    /// does not exist is refused.
    #[test]
    fn unknown_rooms_are_refused() {
        let (mut scene, clock) = house();
        let p = Portal::new(
            [RoomId(0), RoomId(5)],
            [0.0, 0.0],
            "brick",
            10.0,
            "oak",
            2.0,
        )
        .unwrap();
        assert_eq!(scene.add_portal(p), Err(AudioError::NoSuchRoom));
        let lost = Listener {
            room: RoomId(9),
            position: [0.0, 0.0],
            facing: 0.0,
        };
        assert_eq!(scene.hear(&clock, &lost), Err(AudioError::NoSuchRoom));
    }

    /// `room_at` finds which room a point on the plan is in, or none.
    #[test]
    fn room_at_finds_the_room_on_the_plan() {
        let (scene, _) = house();
        assert_eq!(scene.room_at([3.0, 3.0]), Some(RoomId(0)));
        assert_eq!(scene.room_at([15.0, 3.0]), Some(RoomId(1)));
        assert_eq!(scene.room_at([30.0, 3.0]), None);
    }

    /// The cutoff sits between the last band that kept up and the first
    /// that fell more than 9 dB behind 125 Hz: here at 1 kHz, so the edge is
    /// √(500·1000) ≈ 707 Hz. No extra loss anywhere gives 20 kHz.
    #[test]
    fn cutoff_lands_between_octave_bands() {
        let emitted = [60.0; 6];
        let heard = [40.0, 40.0, 35.0, 30.0, 20.0, 10.0];
        assert!((cutoff(&emitted, &heard) - 707.1).abs() < 0.1);
        assert_eq!(cutoff(&emitted, &[40.0; 6]), 20_000.0);
    }

    /// Standing right on top of a source is treated as 10 cm away, so the
    /// level stays finite.
    #[test]
    fn distance_never_reaches_zero() {
        assert_eq!(
            distance_sq([1.0, 1.0], [1.0, 1.0]),
            MIN_DISTANCE * MIN_DISTANCE
        );
        assert_eq!(distance_sq([0.0, 0.0], [3.0, 4.0]), 25.0);
    }

    /// Typed `RoomId`/`PortalId` getters look up live rooms and portals and
    /// return `None` for out-of-bounds handles.
    #[test]
    fn typed_room_and_portal_getters_check_bounds() {
        let (mut scene, _) = house();
        assert_eq!(RoomId(1).index(), 1);
        assert_eq!(PortalId(0).index(), 0);
        assert!(scene.room(RoomId(0)).is_some());
        assert!(scene.room(RoomId(1)).is_some());
        assert!(scene.room(RoomId(9)).is_none());
        assert!(scene.portal(PortalId(0)).is_some());
        assert!(scene.portal(PortalId(9)).is_none());
        assert!(scene.portal_mut(PortalId(9)).is_none());
    }

    /// `Scene::from_acoustic_layout` converts a multi-room `AcousticLayout`
    /// with interior portals, exterior portals (mapped to `None`), floor
    /// patches, and absorbers into a live `Scene`, and rejects empty layouts.
    #[test]
    fn from_acoustic_layout_converts_rooms_portals_and_rejects_empty() {
        use simbiguity_geometry::{
            material_index, Absorber, AcousticLayout, FloorPatch, LayoutPortal, LayoutRoom,
            OUTSIDE_ROOM,
        };

        let empty = AcousticLayout {
            rooms: Vec::new(),
            patches: Vec::new(),
            portals: Vec::new(),
            absorbers: Vec::new(),
            emitters: Vec::new(),
        };
        assert!(Scene::from_acoustic_layout(&empty).is_err());

        let idx = |id: &str| material_index(id).expect("catalog material");
        let layout = AcousticLayout {
            rooms: vec![
                LayoutRoom {
                    min: [0.0, 0.0, -4.0],
                    max: [4.0, 2.6, 0.0],
                    floor: idx("slate"),
                    walls: idx("brick"),
                    ceiling: idx("oak"),
                },
                LayoutRoom {
                    min: [4.0, 0.0, -4.0],
                    max: [8.0, 2.6, 0.0],
                    floor: idx("oak"),
                    walls: idx("lime-plaster"),
                    ceiling: idx("lime-plaster"),
                },
            ],
            patches: vec![FloorPatch {
                room: 1,
                min: [4.5, -3.5],
                max: [7.5, -0.5],
                material: idx("wool-carpet"),
            }],
            portals: vec![
                LayoutPortal {
                    rooms: [0, OUTSIDE_ROOM],
                    centre: [2.0, 1.4, 0.0],
                    width: 1.2,
                    height: 1.4,
                    leaf: idx("glass"),
                    open: 0.0,
                },
                LayoutPortal {
                    rooms: [0, 1],
                    centre: [4.0, 1.02, -2.0],
                    width: 0.9,
                    height: 2.04,
                    leaf: idx("walnut"),
                    open: 0.0,
                },
            ],
            absorbers: vec![Absorber {
                room: 1,
                material: idx("linen"),
                area: 2.0,
            }],
            emitters: Vec::new(),
        };

        let (mut scene, portal_map) = Scene::from_acoustic_layout(&layout).unwrap();
        assert_eq!(scene.rooms().len(), 2);
        assert_eq!(scene.portals().len(), 1);
        assert_eq!(portal_map, vec![None, Some(PortalId(0))]);

        let clock = Source::new(RoomId(0), [1.5, -1.1], 60.0);
        let ear = Listener {
            room: RoomId(1),
            position: [6.0, -2.0],
            facing: 0.0,
        };
        let shut = scene.hear(&clock, &ear).unwrap();
        scene
            .portal_mut(PortalId(0))
            .unwrap()
            .set_open(1.0)
            .unwrap();
        let open = scene.hear(&clock, &ear).unwrap();
        assert!(open.broadband_db > shut.broadband_db + 10.0);
    }

    /// `Scene::room_mut` modifies an existing room in place and returns `None`
    /// for out-of-bounds handles.
    #[test]
    fn room_mut_updates_room_acoustics_and_checks_bounds() {
        let (mut scene, _) = house();
        let before = scene.room(RoomId(1)).unwrap().room.rt60_sabine().unwrap()[2];
        let live_hall = Room::shoebox(12.0, 10.0, 6.0, "slate", "brick", "oak").unwrap();
        scene.room_mut(RoomId(1)).unwrap().room = live_hall;
        let after = scene.room(RoomId(1)).unwrap().room.rt60_sabine().unwrap()[2];
        assert!(after > before);
        assert!(scene.room_mut(RoomId(9)).is_none());
    }
}
