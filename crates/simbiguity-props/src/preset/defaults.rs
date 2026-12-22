//! Default dimensions, offsets, openings and catalog material palettes for
//! each [`RoomKind`].

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use alloc::vec;
use alloc::vec::Vec;

use simbiguity_geometry::Opening;
#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use simbiguity_geometry::Wall;
use simbiguity_math::Vec3;

#[cfg(feature = "rooms-physics")]
use crate::dimensions::{STANDARD_DOOR_HEIGHT, STANDARD_DOOR_WIDTH};

use super::{RoomKind, RoomPalette};

pub(super) struct RoomDefaults {
    pub size: Vec3,
    pub offset: Vec3,
    pub include_ceiling: bool,
    pub include_front_wall: bool,
    pub openings: Vec<Opening>,
}

/// Default catalog material palette for `kind`.
pub(super) const fn palette_for_kind(kind: RoomKind) -> RoomPalette {
    const FALLBACK: RoomPalette = RoomPalette {
        floor: "oak",
        walls: "lime-plaster",
        ceiling: "lime-plaster",
        trim: "pine",
        wall_tint: [0.76, 0.74, 0.68],
        trim_tint: [0.93, 0.91, 0.86],
    };
    match kind {
        #[cfg(feature = "rooms-physics")]
        RoomKind::Study => RoomPalette {
            floor: "oak",
            walls: "lime-plaster",
            ceiling: "lime-plaster",
            trim: "pine",
            wall_tint: [0.50, 0.52, 0.47],
            trim_tint: [0.92, 0.90, 0.85],
        },
        #[cfg(feature = "rooms-physics")]
        RoomKind::Workshop => RoomPalette {
            floor: "oak",
            walls: "lime-plaster",
            ceiling: "lime-plaster",
            trim: "pine",
            wall_tint: [0.50, 0.49, 0.46],
            trim_tint: [0.90, 0.88, 0.82],
        },
        #[cfg(feature = "rooms-physics")]
        RoomKind::Playroom => RoomPalette {
            floor: "oak",
            walls: "lime-plaster",
            ceiling: "lime-plaster",
            trim: "pine",
            wall_tint: [0.76, 0.74, 0.68],
            trim_tint: [0.94, 0.92, 0.88],
        },
        #[cfg(feature = "rooms-physics")]
        RoomKind::Kitchen => RoomPalette {
            floor: "granite",
            walls: "lime-plaster",
            ceiling: "lime-plaster",
            trim: "pine",
            wall_tint: [0.60, 0.58, 0.54],
            trim_tint: [0.93, 0.91, 0.86],
        },
        #[cfg(feature = "rooms-walk")]
        RoomKind::Courtyard => RoomPalette {
            floor: "sandstone",
            walls: "sandstone",
            ceiling: "lime-plaster",
            trim: "sandstone",
            wall_tint: [0.92, 0.88, 0.82],
            trim_tint: [0.84, 0.80, 0.74],
        },
        #[cfg(feature = "rooms-render")]
        RoomKind::Bedroom => RoomPalette {
            floor: "pine",
            walls: "lime-plaster",
            ceiling: "lime-plaster",
            trim: "pine",
            wall_tint: [0.86, 0.84, 0.78],
            trim_tint: [0.94, 0.92, 0.88],
        },
        #[cfg(feature = "rooms-render")]
        RoomKind::SittingRoom => RoomPalette {
            floor: "oak",
            walls: "lime-plaster",
            ceiling: "lime-plaster",
            trim: "pine",
            wall_tint: [0.84, 0.82, 0.76],
            trim_tint: [0.94, 0.92, 0.88],
        },
        #[cfg(feature = "rooms-physics")]
        RoomKind::StairwellHall => RoomPalette {
            floor: "oak",
            walls: "lime-plaster",
            ceiling: "lime-plaster",
            trim: "pine",
            wall_tint: [0.64, 0.62, 0.56],
            trim_tint: [0.93, 0.91, 0.86],
        },
        #[allow(unreachable_patterns)]
        _ => FALLBACK,
    }
}

/// Default interior dimensions, world offset, cutaway flags and wall openings
/// for `kind`.
#[inline(never)]
pub(super) fn defaults_for_kind(kind: RoomKind) -> RoomDefaults {
    match kind {
        #[cfg(feature = "rooms-physics")]
        RoomKind::Study => RoomDefaults {
            size: Vec3::new(7.0, 3.1, 4.4),
            offset: Vec3::new(0.0, 0.0, 1.2),
            include_ceiling: false,
            include_front_wall: false,
            openings: vec![
                Opening {
                    wall: Wall::MinusZ,
                    centre: -1.65,
                    bottom: 0.0,
                    width: 0.94,
                    height: 2.02,
                },
                Opening {
                    wall: Wall::PlusX,
                    centre: -0.65,
                    bottom: 0.85,
                    width: 1.45,
                    height: 1.55,
                },
            ],
        },
        #[cfg(feature = "rooms-physics")]
        RoomKind::Workshop => RoomDefaults {
            size: Vec3::new(8.4, 3.2, 6.4),
            offset: Vec3::new(0.0, 0.0, 0.65),
            include_ceiling: false,
            include_front_wall: false,
            openings: vec![Opening {
                wall: Wall::PlusX,
                centre: -0.5,
                bottom: 0.90,
                width: 1.40,
                height: 1.50,
            }],
        },
        #[cfg(feature = "rooms-physics")]
        RoomKind::Playroom => RoomDefaults {
            size: Vec3::new(5.4, 3.0, 4.8),
            offset: Vec3::ZERO,
            include_ceiling: false,
            include_front_wall: false,
            openings: vec![Opening {
                wall: Wall::MinusX,
                centre: -0.45,
                bottom: 0.85,
                width: 1.40,
                height: 1.50,
            }],
        },
        #[cfg(feature = "rooms-physics")]
        RoomKind::Kitchen => RoomDefaults {
            size: Vec3::new(5.4, 3.1, 4.8),
            offset: Vec3::ZERO,
            include_ceiling: false,
            include_front_wall: false,
            openings: vec![Opening {
                wall: Wall::PlusX,
                centre: -0.45,
                bottom: 0.88,
                width: 1.40,
                height: 1.45,
            }],
        },
        #[cfg(feature = "rooms-walk")]
        RoomKind::Courtyard => RoomDefaults {
            size: Vec3::new(16.0, 3.0, 16.0),
            offset: Vec3::ZERO,
            include_ceiling: false,
            include_front_wall: true,
            openings: Vec::new(),
        },
        #[cfg(feature = "rooms-render")]
        RoomKind::Bedroom => RoomDefaults {
            size: Vec3::new(4.6, 2.9, 4.4),
            offset: Vec3::new(0.0, 0.0, 0.2),
            include_ceiling: false,
            include_front_wall: false,
            openings: vec![Opening {
                wall: Wall::PlusX,
                centre: -0.35,
                bottom: 0.85,
                width: 1.35,
                height: 1.45,
            }],
        },
        #[cfg(feature = "rooms-render")]
        RoomKind::SittingRoom => RoomDefaults {
            size: Vec3::new(4.0, 2.6, 4.0),
            offset: Vec3::ZERO,
            include_ceiling: true,
            include_front_wall: true,
            openings: vec![Opening {
                wall: Wall::PlusX,
                centre: 0.0,
                bottom: 0.80,
                width: 1.40,
                height: 1.20,
            }],
        },
        #[cfg(feature = "rooms-physics")]
        RoomKind::StairwellHall => RoomDefaults {
            size: Vec3::new(8.8, 3.4, 6.2),
            offset: Vec3::new(0.7, 0.0, 2.3),
            include_ceiling: false,
            include_front_wall: false,
            openings: vec![
                Opening {
                    wall: Wall::MinusZ,
                    centre: -3.55,
                    bottom: 0.0,
                    width: STANDARD_DOOR_WIDTH + 0.06,
                    height: STANDARD_DOOR_HEIGHT + 0.03,
                },
                Opening {
                    wall: Wall::PlusX,
                    centre: -1.4,
                    bottom: 0.90,
                    width: 1.45,
                    height: 1.65,
                },
            ],
        },
        #[allow(unreachable_patterns)]
        _ => RoomDefaults {
            size: Vec3::new(4.0, 2.8, 4.0),
            offset: Vec3::ZERO,
            include_ceiling: false,
            include_front_wall: false,
            openings: Vec::new(),
        },
    }
}
