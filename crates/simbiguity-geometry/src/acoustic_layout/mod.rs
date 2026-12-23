//! One plain-number description of a place's acoustics, shared between scene
//! bridges and the audio engine.
//!
//! Scene bridges (`simbiguity-render-wasm`, `simbiguity-house-wasm`,
//! `simbiguity-walk-wasm`) never depend on `simbiguity-audio`. Instead, each
//! scene exports an [`AcousticLayout`] encoded as a flat `f64` buffer — rooms,
//! floor patches (rugs, ramps), portals (doors, windows), furniture absorbers,
//! and sound emitters (clocks, curtains) — using material indices into
//! [`simbiguity_materials::all`]. JavaScript copies those plain numbers into
//! `simbiguity-audio-wasm`, which decodes them and simulates the soundscape.

mod codec;
#[cfg(test)]
mod tests;

use alloc::vec::Vec;

use crate::GeometryError;

/// Format version stored in word 0 of every encoded [`AcousticLayout`].
pub const ACOUSTIC_LAYOUT_VERSION: f64 = 1.0;

/// Sentinel room index denoting the outside world on one side of a portal
/// (for example an exterior window).
pub const OUTSIDE_ROOM: u16 = u16::MAX;

const PATCH_EPS: f64 = 1e-9;

/// Returns the stable index of catalog material `id` inside
/// [`simbiguity_materials::all`], or `None` if no catalog entry matches.
pub fn material_index(id: &str) -> Option<u16> {
    simbiguity_materials::all()
        .iter()
        .position(|m| m.id == id)
        .and_then(|i| u16::try_from(i).ok())
}

/// Returns the catalog material id at `index` inside
/// [`simbiguity_materials::all`], or `None` if out of range.
pub fn material_id(index: u16) -> Option<&'static str> {
    simbiguity_materials::all()
        .get(usize::from(index))
        .map(|m| m.id)
}

/// One shoebox room in world metres (`Y` up, `X`/`Z` horizontal floor plan).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutRoom {
    /// Minimum corner `[x, y, z]`, metres.
    pub min: [f64; 3],
    /// Maximum corner `[x, y, z]`, metres.
    pub max: [f64; 3],
    /// Floor material index into [`simbiguity_materials::all`].
    pub floor: u16,
    /// Wall material index into [`simbiguity_materials::all`].
    pub walls: u16,
    /// Ceiling material index into [`simbiguity_materials::all`].
    pub ceiling: u16,
}

impl LayoutRoom {
    /// Interior dimensions `[dx, dy, dz]` in metres.
    pub fn size(&self) -> [f64; 3] {
        [
            self.max[0] - self.min[0],
            self.max[1] - self.min[1],
            self.max[2] - self.min[2],
        ]
    }
}

/// A rectangular patch covering part of a room's floor (e.g. a wool rug or
/// a pine ramp footprint) in horizontal `[x, z]` coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FloorPatch {
    /// Index of the owning [`LayoutRoom`].
    pub room: u16,
    /// Minimum horizontal corner `[x, z]`, metres.
    pub min: [f64; 2],
    /// Maximum horizontal corner `[x, z]`, metres.
    pub max: [f64; 2],
    /// Material index into [`simbiguity_materials::all`].
    pub material: u16,
}

impl FloorPatch {
    /// Area of the patch in square metres.
    pub fn area(&self) -> f64 {
        (self.max[0] - self.min[0]).max(0.0) * (self.max[1] - self.min[1]).max(0.0)
    }

    /// Whether horizontal point `[x, z]` lies inside this patch.
    pub fn contains_xz(&self, x: f64, z: f64) -> bool {
        x >= self.min[0] && x <= self.max[0] && z >= self.min[1] && z <= self.max[1]
    }
}

/// A doorway or window connecting two rooms, or connecting one room to
/// [`OUTSIDE_ROOM`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutPortal {
    /// The two connected room indices (`u16::MAX` = outside).
    pub rooms: [u16; 2],
    /// Portal centre `[x, y, z]` in world metres.
    pub centre: [f64; 3],
    /// Opening width, metres.
    pub width: f64,
    /// Opening height, metres.
    pub height: f64,
    /// Door leaf or window pane material index into [`simbiguity_materials::all`].
    pub leaf: u16,
    /// Opening fraction from `0.0` (closed) to `1.0` (wide open).
    pub open: f64,
}

/// Extra absorbing surface inside a room (furniture, curtains, books).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Absorber {
    /// Index of the room containing this absorber.
    pub room: u16,
    /// Material index into [`simbiguity_materials::all`].
    pub material: u16,
    /// Surface area in square metres.
    pub area: f64,
}

/// What kind of world sound source an [`Emitter`] represents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum EmitterKind {
    /// A mechanical mantel or alarm clock ticking at a fixed escapement beat.
    Clock = 0,
    /// A hanging cloth curtain that rustles when moved by a draught.
    Curtain = 1,
}

impl EmitterKind {
    pub(super) fn from_u16(code: u16) -> Result<EmitterKind, GeometryError> {
        match code {
            0 => Ok(EmitterKind::Clock),
            1 => Ok(EmitterKind::Curtain),
            _ => Err(GeometryError::InvalidAcousticLayout("unknown emitter kind")),
        }
    }
}

/// A fixed sound emitter placed in a room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Emitter {
    /// Kind of emitter.
    pub kind: EmitterKind,
    /// Index of the room containing this emitter.
    pub room: u16,
    /// World-space position `[x, y, z]`, metres.
    pub position: [f64; 3],
}

/// Complete plain-number acoustic description of a walkable scene.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AcousticLayout {
    /// Architectural shoebox rooms.
    pub rooms: Vec<LayoutRoom>,
    /// Material overrides on room floors (rugs, ramps, landings).
    pub patches: Vec<FloorPatch>,
    /// Doorways and windows between rooms or to the outside.
    pub portals: Vec<LayoutPortal>,
    /// Furniture and soft-furnishing absorbing surfaces.
    pub absorbers: Vec<Absorber>,
    /// Fixed emitters such as clocks and curtains.
    pub emitters: Vec<Emitter>,
}

impl AcousticLayout {
    /// Checks that all dimensions, room references, material indices, portal
    /// openings and floor patch bounds are valid.
    pub fn validate(&self) -> Result<(), GeometryError> {
        let mat_count = simbiguity_materials::all().len();
        let room_count = self.rooms.len();
        let check_mat = |m: u16| -> Result<(), GeometryError> {
            if usize::from(m) < mat_count {
                Ok(())
            } else {
                Err(GeometryError::InvalidAcousticLayout(
                    "material index out of range",
                ))
            }
        };

        for r in &self.rooms {
            for axis in 0..3 {
                if !(r.min[axis].is_finite()
                    && r.max[axis].is_finite()
                    && r.max[axis] > r.min[axis])
                {
                    return Err(GeometryError::InvalidAcousticLayout("room bounds"));
                }
            }
            check_mat(r.floor)?;
            check_mat(r.walls)?;
            check_mat(r.ceiling)?;
        }

        for p in &self.patches {
            let room = self
                .rooms
                .get(usize::from(p.room))
                .ok_or(GeometryError::InvalidAcousticLayout("patch room index"))?;
            for axis in 0..2 {
                if !(p.min[axis].is_finite()
                    && p.max[axis].is_finite()
                    && p.max[axis] > p.min[axis])
                {
                    return Err(GeometryError::InvalidAcousticLayout("floor patch bounds"));
                }
            }
            if p.min[0] < room.min[0] - PATCH_EPS
                || p.max[0] > room.max[0] + PATCH_EPS
                || p.min[1] < room.min[2] - PATCH_EPS
                || p.max[1] > room.max[2] + PATCH_EPS
            {
                return Err(GeometryError::InvalidAcousticLayout(
                    "floor patch outside its room",
                ));
            }
            check_mat(p.material)?;
        }

        for portal in &self.portals {
            let mut valid_inside = 0usize;
            for r in portal.rooms {
                if r == OUTSIDE_ROOM {
                    continue;
                }
                if usize::from(r) >= room_count {
                    return Err(GeometryError::InvalidAcousticLayout("portal room index"));
                }
                valid_inside += 1;
            }
            if valid_inside == 0 {
                return Err(GeometryError::InvalidAcousticLayout(
                    "portal connects no room",
                ));
            }
            if !portal.centre.iter().all(|v| v.is_finite())
                || !(portal.width.is_finite() && portal.width > 0.0)
                || !(portal.height.is_finite() && portal.height > 0.0)
                || !(portal.open.is_finite() && (0.0..=1.0).contains(&portal.open))
            {
                return Err(GeometryError::InvalidAcousticLayout("portal parameters"));
            }
            check_mat(portal.leaf)?;
        }

        for a in &self.absorbers {
            if usize::from(a.room) >= room_count {
                return Err(GeometryError::InvalidAcousticLayout("absorber room index"));
            }
            if !(a.area.is_finite() && a.area >= 0.0) {
                return Err(GeometryError::InvalidAcousticLayout("absorber area"));
            }
            check_mat(a.material)?;
        }

        for e in &self.emitters {
            if usize::from(e.room) >= room_count {
                return Err(GeometryError::InvalidAcousticLayout("emitter room index"));
            }
            if !e.position.iter().all(|v| v.is_finite()) {
                return Err(GeometryError::InvalidAcousticLayout("emitter position"));
            }
        }

        Ok(())
    }
}
