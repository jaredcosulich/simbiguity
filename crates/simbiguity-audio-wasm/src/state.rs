//! The demo's whole state: two rooms, a door, a clock and a listener, and
//! the engine's answer for what the listener hears.

use std::vec::Vec;

use crate::catalog::{material_index, materials, DOOR, WALL};
use crate::raster::Canvas;
use simbiguity_audio::{AudioError, Listener, Portal, Room, Scene, Source};

/// The doorway's size, metres: 1 m wide, 2 m tall.
pub const DOOR_WIDTH: f64 = 1.0;
/// Door height, metres.
pub const DOOR_HEIGHT: f64 = 2.0;

/// One room's size and materials, as the page sets them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomSpec {
    /// Along x, metres.
    pub length: f64,
    /// Along y, metres.
    pub width: f64,
    /// Floor to ceiling, metres.
    pub height: f64,
    /// Index into [`materials`].
    pub floor: usize,
    /// Index into [`materials`].
    pub walls: usize,
    /// Index into [`materials`].
    pub ceiling: usize,
}

/// How many `f64`s `audio_hear` writes.
pub const HEARD_LEN: usize = 19;

/// The layout of the `audio_heard_ptr` array.
pub mod heard {
    /// Total level, dB.
    pub const BROADBAND_DB: usize = 0;
    /// Fraction of the energy arriving directly, 0–1.
    pub const DIRECT: usize = 1;
    /// Stereo pan, −1 left to 1 right.
    pub const PAN: usize = 2;
    /// Low-pass cutoff, Hz.
    pub const CUTOFF: usize = 3;
    /// Where the sound seems to come from, plan x.
    pub const FROM_X: usize = 4;
    /// Where the sound seems to come from, plan y.
    pub const FROM_Y: usize = 5;
    /// Six band levels, dB, starting here.
    pub const LEVELS: usize = 6;
    /// Six band reverberation times of the listener's room, s, from here.
    pub const RT60: usize = 12;
    /// The listener's room index.
    pub const ROOM: usize = 18;
}

/// The whole demo: two rooms, a door, a clock and a listener.
pub struct State {
    /// Hall then library.
    pub rooms: [RoomSpec; 2],
    /// How far the door is open, 0–1.
    pub door_open: f64,
    /// Listener position on the plan.
    pub listener: [f64; 2],
    /// Direction the listener faces, radians from +x.
    pub facing: f64,
    /// Where the clock is.
    pub source: [f64; 2],
    /// The clock's sound power level, dB.
    pub source_power: f64,
    /// The last `audio_hear` result.
    pub heard: [f64; HEARD_LEN],
    /// The last generated samples.
    pub samples: Vec<f32>,
    /// Where the last rolled ball came to rest, `0..=1` along its box.
    pub roll_end: f64,
    /// The last rendered image.
    pub canvas: Canvas,
}

impl Default for State {
    fn default() -> State {
        State {
            rooms: [
                RoomSpec {
                    length: 10.0,
                    width: 8.0,
                    height: 5.0,
                    floor: material_index("slate"),
                    walls: material_index("brick"),
                    ceiling: material_index("oak"),
                },
                RoomSpec {
                    length: 8.0,
                    width: 8.0,
                    height: 3.0,
                    floor: material_index("wool-carpet"),
                    walls: material_index("oak"),
                    ceiling: material_index("lime-plaster"),
                },
            ],
            door_open: 0.0,
            listener: [5.0, 4.0],
            facing: 0.0,
            source: [3.0, 6.0],
            source_power: 60.0,
            heard: [0.0; HEARD_LEN],
            samples: Vec::new(),
            roll_end: 0.5,
            canvas: Canvas::default(),
        }
    }
}

impl State {
    /// The catalog id of material index `i` (the wall material if `i` is
    /// out of range).
    pub fn material(&self, i: usize) -> &'static str {
        materials().get(i).copied().unwrap_or(WALL)
    }

    /// The plan rectangle of room `i`.
    pub fn bounds(&self, i: usize) -> ([f64; 2], [f64; 2]) {
        let hall = self.rooms[0];
        let r = self.rooms[i];
        let x0 = if i == 0 { 0.0 } else { hall.length };
        ([x0, 0.0], [x0 + r.length, r.width])
    }

    /// Where the door is: in the shared wall, centred on the narrower room.
    pub fn door(&self) -> [f64; 2] {
        [
            self.rooms[0].length,
            self.rooms[0].width.min(self.rooms[1].width) / 2.0,
        ]
    }

    /// The engine's view of the plan, rebuilt from the page's settings.
    pub fn scene(&self) -> Result<Scene, AudioError> {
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
            [simbiguity_audio::RoomId(0), simbiguity_audio::RoomId(1)],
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

    /// Which room a plan point is in.
    pub fn room_of(&self, p: [f64; 2]) -> Option<usize> {
        (0..2).find(|&i| {
            let (min, max) = self.bounds(i);
            p[0] >= min[0] && p[0] <= max[0] && p[1] >= min[1] && p[1] <= max[1]
        })
    }

    /// Runs the engine and stores what the listener hears.
    pub fn hear(&mut self) -> Result<(), AudioError> {
        let scene = self.scene()?;
        let src_room = self.room_of(self.source).ok_or(AudioError::NoSuchRoom)?;
        let room = self.room_of(self.listener).ok_or(AudioError::NoSuchRoom)?;
        let source = Source::new(
            simbiguity_audio::RoomId(src_room),
            self.source,
            self.source_power,
        );
        let listener = Listener {
            room: simbiguity_audio::RoomId(room),
            position: self.listener,
            facing: self.facing,
        };
        let h = scene.hear(&source, &listener)?;
        let out = &mut self.heard;
        out[heard::BROADBAND_DB] = h.broadband_db;
        out[heard::DIRECT] = h.direct_fraction;
        out[heard::PAN] = h.pan;
        out[heard::CUTOFF] = h.cutoff_hz;
        out[heard::FROM_X] = h.apparent_position[0];
        out[heard::FROM_Y] = h.apparent_position[1];
        out[heard::LEVELS..heard::LEVELS + 6].copy_from_slice(&h.level_db);
        out[heard::RT60..heard::RT60 + 6].copy_from_slice(&h.rt60);
        out[heard::ROOM] = room as f64;
        Ok(())
    }

    /// Reverberation time of room `i` at `band` by Sabine (or Eyring).
    pub fn rt60(&self, i: usize, band: usize, eyring: bool) -> Result<f64, AudioError> {
        let scene = self.scene()?;
        let room = &scene.rooms().get(i).ok_or(AudioError::NoSuchRoom)?.room;
        let t = if eyring {
            room.rt60_eyring()?
        } else {
            room.rt60_sabine()?
        };
        t.get(band)
            .copied()
            .ok_or(AudioError::InvalidParameter("band"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The library starts where the hall ends: a 10 m hall puts the library
    /// from x = 10 to x = 18. The door sits in that shared wall, halfway up
    /// the narrower room.
    #[test]
    fn rooms_sit_side_by_side_with_the_door_between() {
        let s = State::default();
        assert_eq!(s.bounds(0), ([0.0, 0.0], [10.0, 8.0]));
        assert_eq!(s.bounds(1), ([10.0, 0.0], [18.0, 8.0]));
        assert_eq!(s.door(), [10.0, 4.0]);
    }

    /// `room_of` says which room a point is in, and none outside the house.
    #[test]
    fn room_of_finds_the_room_on_the_plan() {
        let s = State::default();
        assert_eq!(s.room_of([5.0, 4.0]), Some(0));
        assert_eq!(s.room_of([14.0, 4.0]), Some(1));
        assert_eq!(s.room_of([30.0, 4.0]), None);
    }

    /// The default hall (slate floor, brick walls, oak ceiling, 10 × 8 × 5 m)
    /// rings for several seconds at 500 Hz; the carpeted library rings for
    /// about a second and a half. The page's chart shows exactly these.
    #[test]
    fn the_default_hall_rings_far_longer_than_the_library() {
        let s = State::default();
        let hall = s.rt60(0, 2, false).unwrap();
        let library = s.rt60(1, 2, false).unwrap();
        assert!((hall - 4.5).abs() < 0.3, "hall {hall}");
        assert!((library - 1.56).abs() < 0.1, "library {library}");
        assert!(s.rt60(1, 2, true).unwrap() < library);
        assert!(s.rt60(2, 2, false).is_err());
        assert!(s.rt60(0, 6, false).is_err());
    }

    /// `hear` fills the shared array: the listener's room, a level that
    /// makes sense for a 60 dB clock, and the room's six T60s.
    #[test]
    fn hear_fills_the_shared_array() {
        let mut s = State::default();
        s.hear().unwrap();
        assert_eq!(s.heard[heard::ROOM], 0.0);
        assert!(s.heard[heard::BROADBAND_DB] > 50.0);
        assert!((s.heard[heard::RT60 + 2] - s.rt60(0, 2, false).unwrap()).abs() < 1e-12);
    }

    /// A listener outside both rooms cannot hear anything, and says so.
    #[test]
    fn hearing_from_outside_the_house_is_refused() {
        let mut s = State {
            listener: [40.0, 4.0],
            ..State::default()
        };
        assert_eq!(s.hear(), Err(AudioError::NoSuchRoom));
    }

    /// An out-of-range material index falls back to the wall material
    /// instead of panicking.
    #[test]
    fn unknown_material_index_falls_back_to_brick() {
        assert_eq!(State::default().material(usize::MAX), WALL);
    }
}
