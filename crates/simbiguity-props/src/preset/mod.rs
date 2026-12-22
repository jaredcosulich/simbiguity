//! One-call furnished room presets ([`RoomPreset`]) bundling shell dimensions,
//! catalog material palette, architectural mouldings, openings, furniture and
//! deterministic [`crate::dress`] clutter while keeping a simulation's
//! `keep_out` volume strictly clear of kit geometry.

mod assembly;
mod defaults;
#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
mod furnish_living;
#[cfg(any(feature = "rooms-physics", feature = "rooms-walk"))]
mod furnish_work;
mod util;

use alloc::vec::Vec;

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use simbiguity_geometry::Transform;
use simbiguity_geometry::{Aabb, Opening};
use simbiguity_math::Vec3;

use crate::dress::RoomUse;
use crate::{Prop, PropError};

use defaults::{defaults_for_kind, palette_for_kind};
use util::strictly_overlaps;

/// Architectural archetype for a furnished indoor room or courtyard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoomKind {
    /// Quiet period study with oak floors, bookcase, chair, radiator and art.
    Study,
    /// Sturdy timber-and-brick workshop with shelving, worktable and trim.
    Workshop,
    /// Bright playroom / gym with pale plaster, oak floor, shelving and seating.
    Playroom,
    /// Kitchen with stone/tiled floor, dresser shelves, worktable and window.
    Kitchen,
    /// Open-sky sandstone courtyard ringed by period house facades and an alcove.
    Courtyard,
    /// Calm bedroom with oak floor, bedside chest, seating, rug and window.
    Bedroom,
    /// Sunlit sitting room with a framed sash window, sofa, bookcase and rug.
    SittingRoom,
    /// Period stairwell hall with panelled door, console table, radiator and art.
    StairwellHall,
}

impl RoomKind {
    /// All eight built-in room archetypes.
    pub const ALL: [RoomKind; 8] = [
        RoomKind::Study,
        RoomKind::Workshop,
        RoomKind::Playroom,
        RoomKind::Kitchen,
        RoomKind::Courtyard,
        RoomKind::Bedroom,
        RoomKind::SittingRoom,
        RoomKind::StairwellHall,
    ];

    /// Human-readable label for demos and diagnostics.
    pub const fn label(self) -> &'static str {
        match self {
            RoomKind::Study => "Study",
            RoomKind::Workshop => "Workshop",
            RoomKind::Playroom => "Playroom",
            RoomKind::Kitchen => "Kitchen",
            RoomKind::Courtyard => "Stone courtyard",
            RoomKind::Bedroom => "Bedroom",
            RoomKind::SittingRoom => "Sitting room",
            RoomKind::StairwellHall => "Stairwell hall",
        }
    }

    /// Corresponding [`RoomUse`] for rule-based clutter dressing.
    pub const fn room_use(self) -> RoomUse {
        match self {
            RoomKind::Study => RoomUse::Study,
            RoomKind::Workshop => RoomUse::Studio,
            RoomKind::Playroom => RoomUse::Parlour,
            RoomKind::Kitchen => RoomUse::Dining,
            RoomKind::Courtyard => RoomUse::Study,
            RoomKind::Bedroom => RoomUse::Bedroom,
            RoomKind::SittingRoom => RoomUse::Parlour,
            RoomKind::StairwellHall => RoomUse::Hallway,
        }
    }
}

/// Catalog material palette and linear RGB tints for a room shell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RoomPalette {
    /// Catalog material id for the floor (e.g. `"oak"`, `"granite"`, `"sandstone"`).
    pub floor: &'static str,
    /// Catalog material id for the walls (e.g. `"lime-plaster"`, `"brick"`, `"sandstone"`).
    pub walls: &'static str,
    /// Catalog material id for the ceiling (e.g. `"lime-plaster"`).
    pub ceiling: &'static str,
    /// Catalog material id for skirting, cornice, picture rail and architrave.
    pub trim: &'static str,
    /// Linear RGB tint applied to vertical plaster/wall panels.
    pub wall_tint: [f32; 3],
    /// Linear RGB tint applied to painted timber trim.
    pub trim_tint: [f32; 3],
}

impl RoomPalette {
    /// Default catalog material palette for `kind`.
    pub const fn for_kind(kind: RoomKind) -> RoomPalette {
        palette_for_kind(kind)
    }
}

/// Complete room specification bundling archetype, shell dimensions, world
/// offset, catalog material palette, wall openings, keep-out simulation
/// volumes and dressing seed.
#[derive(Debug, Clone, PartialEq)]
pub struct RoomPreset {
    /// Architectural room archetype.
    pub kind: RoomKind,
    /// Interior shell dimensions `(width, height, depth)` in metres.
    pub size: Vec3,
    /// World-space translation `(cx, floor_y, cz)` applied to the room.
    pub offset: Vec3,
    /// Catalog material palette for floor, walls, ceiling and trim.
    pub palette: RoomPalette,
    /// Deterministic seed driving imperfections and clutter layout.
    pub seed: u64,
    /// Wall openings cut into the shell (doors and windows).
    pub openings: Vec<Opening>,
    /// World-space simulation volumes that no kit geometry may intrude into.
    pub keep_out: Vec<Aabb>,
    /// Whether to emit the architectural shell and mouldings at all.
    pub include_shell: bool,
    /// Whether to keep the shell's floor plane (`false` when the demo supplies its own floor).
    pub include_floor: bool,
    /// Whether to keep the shell's ceiling plane (`false` when overhead sunlight enters open top).
    pub include_ceiling: bool,
    /// Whether to keep the `+Z` front wall (`false` for cutaway orbit-camera demos).
    pub include_front_wall: bool,
    /// Deterministic clutter dressing density (`0.0..=1.0`).
    pub dressing_density: f64,
}

/// The built visual room returned by [`RoomPreset::build`].
#[derive(Debug, Clone, PartialEq)]
pub struct BuiltRoom {
    /// Combined visual parts and colliders for shell, trim, openings, furniture and clutter.
    pub prop: Prop,
    /// Number of leading `prop.parts` belonging to the room shell and mouldings.
    pub shell_parts: usize,
    /// Number of distinct architectural & furniture assemblies placed.
    pub prop_count: usize,
}

impl BuiltRoom {
    /// Deterministic 64-bit FNV-1a hash over every visual part's material id,
    /// finish, tint, seed, vertex positions/normals/UVs and triangle indices.
    #[inline(never)]
    pub fn mesh_hash(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix_bytes = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= u64::from(b);
                *h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        let mix_f64 = |h: &mut u64, v: f64| {
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            mix_bytes(h, &bits.to_le_bytes());
        };
        let mix_f32 = |h: &mut u64, v: f32| {
            let bits = if v == 0.0 { 0u32 } else { v.to_bits() };
            mix_bytes(h, &bits.to_le_bytes());
        };

        mix_bytes(&mut h, &(self.prop.parts.len() as u64).to_le_bytes());
        for part in &self.prop.parts {
            mix_bytes(&mut h, part.material.as_bytes());
            mix_bytes(&mut h, &[part.finish as u8]);
            for c in part.tint {
                mix_f32(&mut h, c);
            }
            mix_bytes(&mut h, &part.seed.to_le_bytes());
            mix_f32(&mut h, part.emissive);
            let m = &part.mesh;
            mix_bytes(&mut h, &(m.positions.len() as u64).to_le_bytes());
            for p in &m.positions {
                mix_f64(&mut h, p.x);
                mix_f64(&mut h, p.y);
                mix_f64(&mut h, p.z);
            }
            for n in &m.normals {
                mix_f64(&mut h, n.x);
                mix_f64(&mut h, n.y);
                mix_f64(&mut h, n.z);
            }
            for uv in &m.uvs {
                mix_f64(&mut h, uv[0]);
                mix_f64(&mut h, uv[1]);
            }
            mix_bytes(&mut h, &(m.indices.len() as u64).to_le_bytes());
            for &idx in &m.indices {
                mix_bytes(&mut h, &idx.to_le_bytes());
            }
        }
        h
    }

    /// Counts how many visual parts in this built room intrude strictly into
    /// any axis-aligned box in `volumes` (with a `1e-4 m` surface tolerance so
    /// flush floors/walls touching a boundary are not flagged).
    #[inline(never)]
    pub fn intrusions(&self, volumes: &[Aabb]) -> usize {
        let mut count = 0usize;
        for part in &self.prop.parts {
            if part.mesh.vertex_count() == 0 {
                continue;
            }
            let b = part.mesh.bounds();
            if volumes.iter().any(|v| strictly_overlaps(&b, v, 1e-4)) {
                count += 1;
            }
        }
        count
    }
}

impl RoomPreset {
    /// Creates a default [`RoomPreset`] for `kind` and `seed`.
    #[inline(never)]
    pub fn new(kind: RoomKind, seed: u64) -> RoomPreset {
        let d = defaults_for_kind(kind);
        RoomPreset {
            kind,
            size: d.size,
            offset: d.offset,
            palette: RoomPalette::for_kind(kind),
            seed,
            openings: d.openings,
            keep_out: Vec::new(),
            include_shell: true,
            include_floor: true,
            include_ceiling: d.include_ceiling,
            include_front_wall: d.include_front_wall,
            dressing_density: 0.65,
        }
    }

    /// Preset for a quiet study (used by the Hands demo).
    pub fn study(seed: u64) -> RoomPreset {
        RoomPreset::new(RoomKind::Study, seed)
    }

    /// Preset for a workshop (used by the Mechanisms demo).
    pub fn workshop(seed: u64) -> RoomPreset {
        RoomPreset::new(RoomKind::Workshop, seed)
    }

    /// Preset for a playroom / gym (used by the Soft Bodies demo).
    pub fn playroom(seed: u64) -> RoomPreset {
        RoomPreset::new(RoomKind::Playroom, seed)
    }

    /// Preset for a kitchen with a tiled floor (used by the Breakage demo).
    pub fn kitchen(seed: u64) -> RoomPreset {
        RoomPreset::new(RoomKind::Kitchen, seed)
    }

    /// Preset for an open-sky stone courtyard and study alcove (used by the Walk demo).
    pub fn courtyard(seed: u64) -> RoomPreset {
        RoomPreset::new(RoomKind::Courtyard, seed)
    }

    /// Preset for a bedroom (used by the Night Vision demo).
    pub fn bedroom(seed: u64) -> RoomPreset {
        RoomPreset::new(RoomKind::Bedroom, seed)
    }

    /// Preset for a sitting room with an east/west window (used by the Weather demo).
    pub fn sitting_room(seed: u64) -> RoomPreset {
        RoomPreset::new(RoomKind::SittingRoom, seed)
    }

    /// Preset for a stairwell hall (used by the Smoothness demo).
    pub fn stairwell_hall(seed: u64) -> RoomPreset {
        RoomPreset::new(RoomKind::StairwellHall, seed)
    }

    /// Overrides the shell interior dimensions `(width, height, depth)` in metres.
    pub fn with_size(mut self, size: Vec3) -> RoomPreset {
        self.size = size;
        self
    }

    /// Overrides the world-space translation applied to the room.
    pub fn with_offset(mut self, offset: Vec3) -> RoomPreset {
        self.offset = offset;
        self
    }

    /// Overrides the catalog material palette.
    pub fn with_palette(mut self, palette: RoomPalette) -> RoomPreset {
        self.palette = palette;
        self
    }

    /// Adds a world-space keep-out box that no kit geometry may intrude into.
    pub fn with_keep_out(mut self, volume: Aabb) -> RoomPreset {
        self.keep_out.push(volume);
        self
    }

    /// Replaces the wall openings cut into the room shell.
    pub fn with_openings(mut self, openings: Vec<Opening>) -> RoomPreset {
        self.openings = openings;
        self
    }

    /// Controls whether the floor, ceiling and `+Z` front wall are emitted.
    pub fn with_shell_surfaces(
        mut self,
        include_floor: bool,
        include_ceiling: bool,
        include_front_wall: bool,
    ) -> RoomPreset {
        self.include_floor = include_floor;
        self.include_ceiling = include_ceiling;
        self.include_front_wall = include_front_wall;
        self
    }

    /// Controls whether the room shell itself is emitted (set `false` when the
    /// demo provides its own structural walls/floor colliders).
    pub fn with_include_shell(mut self, include_shell: bool) -> RoomPreset {
        self.include_shell = include_shell;
        self
    }

    /// Sets the rule-based clutter dressing density in `0.0..=1.0`.
    pub fn with_dressing_density(mut self, density: f64) -> RoomPreset {
        self.dressing_density = density;
        self
    }

    /// Builds the complete furnished room for this preset, validating
    /// dimensions and catalog materials and excluding any kit prop that would
    /// intrude into [`Self::keep_out`].
    #[inline(never)]
    pub fn build(&self) -> Result<BuiltRoom, PropError> {
        self.validate()?;
        let mut out = Prop::new();
        let mut prop_count = 0usize;
        #[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
        let offset_tf = Transform::from_position(self.offset);

        #[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
        if self.include_shell {
            prop_count += self.build_shell_into(&mut out, &offset_tf)?;
        }

        let shell_parts = out.parts.len();
        let mut surfaces = Vec::new();
        #[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
        if !self.openings.is_empty() {
            prop_count += self.place_openings(&mut out, &offset_tf);
        }
        prop_count += self.furnish_room(&mut out, &mut surfaces);

        if self.dressing_density > 0.0 && !surfaces.is_empty() {
            prop_count += self.dress_surfaces(&mut out, surfaces);
        }

        Ok(BuiltRoom {
            prop: out,
            shell_parts,
            prop_count,
        })
    }

    #[allow(unused_variables, clippy::ptr_arg)]
    fn furnish_room(
        &self,
        out: &mut Prop,
        surfaces: &mut Vec<crate::dress::PlacementSurface>,
    ) -> usize {
        match self.kind {
            #[cfg(feature = "rooms-physics")]
            RoomKind::Study => furnish_living::furnish_study(self, out, surfaces),
            #[cfg(feature = "rooms-physics")]
            RoomKind::Workshop => furnish_work::furnish_workshop(self, out, surfaces),
            #[cfg(feature = "rooms-physics")]
            RoomKind::Playroom => furnish_work::furnish_playroom(self, out, surfaces),
            #[cfg(feature = "rooms-physics")]
            RoomKind::Kitchen => furnish_work::furnish_kitchen(self, out, surfaces),
            #[cfg(feature = "rooms-walk")]
            RoomKind::Courtyard => furnish_work::furnish_courtyard(self, out, surfaces),
            #[cfg(feature = "rooms-render")]
            RoomKind::Bedroom => furnish_living::furnish_bedroom(self, out, surfaces),
            #[cfg(feature = "rooms-render")]
            RoomKind::SittingRoom => furnish_living::furnish_sitting_room(self, out, surfaces),
            #[cfg(feature = "rooms-physics")]
            RoomKind::StairwellHall => furnish_living::furnish_stairwell_hall(self, out, surfaces),
            #[allow(unreachable_patterns)]
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests;
