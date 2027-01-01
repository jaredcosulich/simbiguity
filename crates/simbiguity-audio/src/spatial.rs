//! Where a sound comes from and how loud it is where you stand.
//!
//! ## In the same room
//!
//! A source of sound power `W` sends out energy in every direction. At
//! distance `r` that energy has spread over a sphere of area `4πr²`, so the
//! *direct* sound's intensity is `Q·W / (4πr²)`: double the distance and it
//! drops to a quarter, 6.02 dB quieter (the **inverse-square law**; `Q` is
//! the directivity, 1 for a source in mid-air, 2 for one on the floor).
//!
//! The echoes add a *reverberant* sound that is about the same everywhere in
//! the room, with intensity `4W/R` where `R` is the room constant
//! ([`crate::Room::room_constant`]). Together:
//!
//! `Lp = Lw + 10·log10(Q/(4πr²) + 4/R)`
//!
//! Close to the source the first term wins and you hear it clearly from its
//! direction; past the *critical distance* the room takes over and the sound
//! seems to come from everywhere.
//!
//! ## Through a wall or a doorway
//!
//! The reverberant sound in one room presses on the wall it shares with the
//! next. A fraction `τ` of what hits the wall gets through (its
//! *transmission coefficient*, `τ = 10^(−TL/10)` from the transmission loss
//! in dB). A doorway is part of that wall: open, it lets everything through
//! (`τ = 1`); closed, only what passes through the door panel. The whole
//! partition's average `τ̄ = Σ Sᵢ·τᵢ / Σ Sᵢ` is why a door left ajar ruins a
//! soundproof wall: a little open area lets through more than all the brick.
//!
//! The partition then acts as a new source in the next room with power
//! `Lw₂ = Lp₁ − 6 + 10·log10(S·τ̄)` (the −6 dB turns the diffuse sound level
//! into the intensity striking one side), placed at the doorway. Sound
//! reaches rooms further away the same way, hop by hop.
//!
//! High notes lose more at each wall (the mass law), so sound from the next
//! room is not only quieter but duller: [`Heard::cutoff_hz`] reports where a
//! low-pass filter should start rolling it off.

use simbiguity_math::float::ln;

use crate::acoustics::Room;
use crate::error::{positive, within, AudioError};
use crate::materials;

/// `10·log10(x)`, the decibel form of an energy ratio. Zero and below map to
/// a very quiet −400 dB rather than −∞, so sums stay finite.
pub(crate) fn db(x: f64) -> f64 {
    if x > 0.0 {
        10.0 * ln(x) / core::f64::consts::LN_10
    } else {
        -400.0
    }
}

/// `10^(level/10)`, back from decibels to an energy ratio.
pub(crate) fn undb(level: f64) -> f64 {
    simbiguity_math::float::exp(level * core::f64::consts::LN_10 / 10.0)
}

/// How many decibels quieter the direct sound is at `far` metres than at
/// `near` metres: `20·log10(far/near)`. Doubling the distance gives
/// 20·log10 2 ≈ 6.02 dB: the inverse-square law.
pub fn inverse_square_drop_db(near: f64, far: f64) -> Result<f64, AudioError> {
    let n = positive(near, "distance")?;
    let f = positive(far, "distance")?;
    Ok(db((f / n) * (f / n)))
}

/// The closest a listener is treated as being to a source, in metres, so
/// standing on top of it does not give an infinite level.
pub const MIN_DISTANCE: f64 = 0.1;

/// A room placed on the floor plan: its acoustics and its rectangle, in
/// metres, seen from above.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacedRoom {
    /// The room's volume and surfaces.
    pub room: Room,
    /// The corner with the smallest x and y.
    pub min: [f64; 2],
    /// The corner with the largest x and y.
    pub max: [f64; 2],
}

impl PlacedRoom {
    /// Whether `p` is inside the rectangle (edges included).
    pub fn contains(&self, p: [f64; 2]) -> bool {
        p[0] >= self.min[0] && p[0] <= self.max[0] && p[1] >= self.min[1] && p[1] <= self.max[1]
    }
}

/// Identifier of a room in a [`crate::Scene`], returned by
/// [`crate::Scene::add_room`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoomId(pub usize);

impl RoomId {
    /// The zero-based index into [`crate::Scene::rooms`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Identifier of a doorway portal in a [`crate::Scene`], returned by
/// [`crate::Scene::add_portal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortalId(pub usize);

impl PortalId {
    /// The zero-based index into [`crate::Scene::portals`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// The wall between two rooms and the doorway in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Portal {
    /// The two rooms it joins in the [`crate::Scene`].
    pub rooms: [RoomId; 2],
    /// Where the doorway is on the plan, in metres. Sound from the other
    /// room seems to come from here.
    pub position: [f64; 2],
    /// Area of the whole shared wall, doorway included, in m².
    pub wall_area: f64,
    /// Transmission loss of the wall itself at each band, in dB.
    pub wall_loss: [f64; 6],
    /// Area of the doorway, in m².
    pub opening_area: f64,
    /// Transmission loss of the closed door at each band, in dB.
    pub door_loss: [f64; 6],
    /// How far the door is open, `0` (shut) to `1` (wide open).
    pub open: f64,
}

impl Portal {
    /// A doorway of `opening_area` m² with a door of catalog material
    /// `door` in a shared wall of `wall_area` m² made of `wall`, joining
    /// rooms `a` and `b`. The door starts closed.
    pub fn new(
        rooms: [RoomId; 2],
        position: [f64; 2],
        wall: &str,
        wall_area: f64,
        door: &str,
        opening_area: f64,
    ) -> Result<Portal, AudioError> {
        let wall_area = positive(wall_area, "wall area")?;
        let opening_area = within(opening_area, 0.0, wall_area, "doorway area")?;
        Ok(Portal {
            rooms,
            position,
            wall_area,
            wall_loss: materials::transmission_loss(wall)?,
            opening_area,
            door_loss: materials::transmission_loss(door)?,
            open: 0.0,
        })
    }

    /// Opens the door to fraction `open` of the way (`0..=1`).
    pub fn set_open(&mut self, open: f64) -> Result<(), AudioError> {
        self.open = within(open, 0.0, 1.0, "door opening")?;
        Ok(())
    }

    /// The partition's average transmission coefficient `τ̄` at each band:
    /// the fraction of the sound striking it that gets through.
    pub fn transmission(&self) -> [f64; 6] {
        let solid = self.wall_area - self.opening_area;
        let mut out = [0.0; 6];
        for (i, t) in out.iter_mut().enumerate() {
            let tau_wall = undb(-self.wall_loss[i]);
            let tau_door = undb(-self.door_loss[i]);
            let tau_doorway = self.open + (1.0 - self.open) * tau_door;
            *t = (solid * tau_wall + self.opening_area * tau_doorway) / self.wall_area;
        }
        out
    }

    /// The partition's composite transmission loss at each band, in dB:
    /// `−10·log10 τ̄`. An open doorway in a wall keeps this low; closing the
    /// door raises it by tens of dB.
    pub fn loss_db(&self) -> [f64; 6] {
        self.transmission().map(|t| -db(t))
    }

    /// The other room, if `room` is one of the two this portal joins.
    pub(crate) fn other(&self, room: RoomId) -> Option<RoomId> {
        if self.rooms[0] == room {
            Some(self.rooms[1])
        } else if self.rooms[1] == room {
            Some(self.rooms[0])
        } else {
            None
        }
    }

    /// Sound power level at each band the partition radiates into the far
    /// side, given the reverberant level `lp` on the near side.
    pub(crate) fn radiated(&self, lp: &[f64; 6]) -> [f64; 6] {
        let t = self.transmission();
        let mut lw = [0.0; 6];
        for i in 0..6 {
            lw[i] = lp[i] - 6.0 + db(self.wall_area * t[i]);
        }
        lw
    }
}

/// Something making a sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    /// Which room it is in.
    pub room: RoomId,
    /// Where it is on the plan, in metres.
    pub position: [f64; 2],
    /// Its sound power level `Lw` at each band, in dB re 1 pW. A ticking
    /// clock is about 40 dB; a voice about 70 dB.
    pub power_db: [f64; 6],
    /// Directivity `Q`: 1 in mid-air, 2 against a floor or wall.
    pub directivity: f64,
}

impl Source {
    /// A source with the same power level at every band, against a surface
    /// (`Q = 2`).
    pub fn new(room: RoomId, position: [f64; 2], power_db: f64) -> Source {
        Source {
            room,
            position,
            power_db: [power_db; 6],
            directivity: 2.0,
        }
    }
}

/// Someone listening: where they stand and which way they face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Listener {
    /// Which room they are in.
    pub room: RoomId,
    /// Where they stand on the plan, in metres.
    pub position: [f64; 2],
    /// The direction they face, in radians anticlockwise from +x on the
    /// plan (+y is to their left when they face +x).
    pub facing: f64,
}

/// What the listener hears of one source: everything a mixer needs.
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    /// Total sound pressure level at each band, in dB re 20 µPa.
    pub level_db: [f64; 6],
    /// The level of all six bands together, in dB.
    pub broadband_db: f64,
    /// Fraction `0..=1` of the energy that arrives directly (from the source
    /// or the doorway) rather than from the room's echoes. A mixer sends the
    /// rest to the reverb.
    pub direct_fraction: f64,
    /// Where the sound seems to come from: the source itself in the same
    /// room, else the doorway it comes through.
    pub apparent_position: [f64; 2],
    /// Stereo pan `−1` (left) to `1` (right) for that direction.
    pub pan: f64,
    /// Frequency in Hz above which a low-pass filter should roll the sound
    /// off, because walls and doors removed the high bands; 20 kHz if nothing
    /// was taken away.
    pub cutoff_hz: f64,
    /// The listener's room's reverberation time at each band (Sabine), s.
    pub rt60: [f64; 6],
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Doubling the distance spreads the same energy over four times the
    /// sphere, so the direct sound is 10·log10 4 = 6.02 dB quieter. This is
    /// the plan's required acceptance value (±0.01 dB).
    #[test]
    fn inverse_square_level_drop() {
        let d = inverse_square_drop_db(1.0, 2.0).unwrap();
        assert!((d - 6.02).abs() < 0.01, "drop {d}");
    }

    /// Ten times the distance is 100× less intensity, exactly 20 dB, and
    /// moving closer gives a negative drop (it gets louder).
    #[test]
    fn inverse_square_at_ten_times_the_distance() {
        assert!((inverse_square_drop_db(1.0, 10.0).unwrap() - 20.0).abs() < 1e-9);
        assert!(inverse_square_drop_db(2.0, 1.0).unwrap() < 0.0);
        assert!(inverse_square_drop_db(0.0, 1.0).is_err());
    }

    /// Decibels and energy ratios are inverses: 10 dB is ×10, 3.01 dB is ×2,
    /// and `undb(db(x))` gives `x` back. Zero energy maps to a very quiet
    /// −400 dB rather than −∞.
    #[test]
    fn db_and_undb_round_trip() {
        assert!((db(10.0) - 10.0).abs() < 1e-12);
        assert!((db(2.0) - 3.0103).abs() < 1e-4);
        assert!((undb(db(0.37)) - 0.37).abs() < 1e-12);
        assert_eq!(db(0.0), -400.0);
    }

    /// A closed oak door in a brick wall blocks far more than the same
    /// doorway open: the partition's composite loss rises by tens of dB when
    /// the door shuts. This is the plan's required "closed door attenuates
    /// more than open" check, at the partition level.
    #[test]
    fn closing_the_door_raises_the_partition_loss() {
        let mut p = Portal::new(
            [RoomId(0), RoomId(1)],
            [10.0, 4.0],
            "brick",
            32.0,
            "oak",
            2.0,
        )
        .unwrap();
        let shut = p.loss_db()[2];
        p.set_open(1.0).unwrap();
        let open = p.loss_db()[2];
        assert!(shut - open > 10.0, "shut {shut}, open {open}");
        // Wide open, 2 of 32 m² pass everything: loss ≈ 10·log10(16) = 12 dB.
        assert!((open - 12.04).abs() < 0.1, "open {open}");
    }

    /// A doorway cannot be bigger than the wall it is in, and a door cannot
    /// be more than fully open.
    #[test]
    fn portal_inputs_are_checked() {
        assert!(Portal::new([RoomId(0), RoomId(1)], [0.0, 0.0], "brick", 2.0, "oak", 3.0).is_err());
        let mut p = Portal::new(
            [RoomId(0), RoomId(1)],
            [0.0, 0.0],
            "brick",
            10.0,
            "oak",
            2.0,
        )
        .unwrap();
        assert!(p.set_open(1.5).is_err());
        assert_eq!(p.open, 0.0);
    }

    /// A placed room's rectangle includes its edges, so a listener standing
    /// exactly on the line between two rooms is in the first one found.
    #[test]
    fn placed_room_contains_its_edges() {
        let room = Room::shoebox(4.0, 3.0, 2.5, "oak", "brick", "oak").unwrap();
        let placed = PlacedRoom {
            room,
            min: [0.0, 0.0],
            max: [4.0, 3.0],
        };
        assert!(placed.contains([4.0, 3.0]));
        assert!(placed.contains([2.0, 1.0]));
        assert!(!placed.contains([4.1, 1.0]));
    }

    /// A source made with `Source::new` sits against a surface, so it has
    /// directivity Q = 2 and the same power in every band.
    #[test]
    fn a_new_source_sits_on_a_surface() {
        let s = Source::new(RoomId(0), [1.0, 2.0], 60.0);
        assert_eq!(s.directivity, 2.0);
        assert_eq!(s.power_db, [60.0; 6]);
    }
}
