//! Core types for rule-based deterministic room dressing (`RoomUse`,
//! `ClutterCategory`, `CategoryMask`, `PlacementSurface`, `PlacedItemKind`,
//! `PlacedClutter`, `RoomDressingSpec`, `RoomDressing`).

use alloc::vec::Vec;

use simbiguity_geometry::{Aabb, Transform};
use simbiguity_math::Vec3;

/// Intended functional use of a room, controlling which clutter categories
/// and object mixes [`super::dress_room`] favours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoomUse {
    /// Writing desk, bookshelves, lamp, books, cup, clock.
    Study,
    /// Dining table, bottles, cups, candleholders, ceramic vessels.
    Dining,
    /// Seating area, vases, coffee/side table books, candlesticks, paintings.
    Parlour,
    /// Bedside table, alarm clock, stacked books, teacup, quiet art.
    Bedroom,
    /// Dense book rows, stacked volumes, reading clutter, brass vessels.
    Library,
    /// Artist's studio: bottles, ceramic jars, stacked folios, writing box.
    Studio,
    /// Passage or vestibule: console keepsakes, vases, framed art, runner rug.
    Hallway,
}

impl RoomUse {
    /// Deterministic mapping from an arbitrary room index (`0..`) to a varied
    /// room use across a multi-room building.
    pub const fn from_index(index: usize) -> RoomUse {
        match index % 7 {
            0 => RoomUse::Study,
            1 => RoomUse::Dining,
            2 => RoomUse::Parlour,
            3 => RoomUse::Library,
            4 => RoomUse::Studio,
            5 => RoomUse::Bedroom,
            _ => RoomUse::Hallway,
        }
    }

    /// Human-readable label for demos and readouts.
    pub const fn label(self) -> &'static str {
        match self {
            RoomUse::Study => "Study",
            RoomUse::Dining => "Dining room",
            RoomUse::Parlour => "Parlour",
            RoomUse::Bedroom => "Bedroom",
            RoomUse::Library => "Library",
            RoomUse::Studio => "Studio",
            RoomUse::Hallway => "Hallway",
        }
    }

    /// Categories naturally suited to this room use.
    pub const fn preferred_categories(self) -> CategoryMask {
        match self {
            RoomUse::Study => CategoryMask(
                CategoryMask::BOOKS.0
                    | CategoryMask::TABLEWARE.0
                    | CategoryMask::LIGHTING.0
                    | CategoryMask::ART.0
                    | CategoryMask::KEEPSAKES.0
                    | CategoryMask::TEXTILES.0,
            ),
            RoomUse::Dining => CategoryMask(
                CategoryMask::TABLEWARE.0
                    | CategoryMask::LIGHTING.0
                    | CategoryMask::ART.0
                    | CategoryMask::KEEPSAKES.0
                    | CategoryMask::TEXTILES.0,
            ),
            RoomUse::Parlour => CategoryMask(
                CategoryMask::BOOKS.0
                    | CategoryMask::TABLEWARE.0
                    | CategoryMask::LIGHTING.0
                    | CategoryMask::ART.0
                    | CategoryMask::KEEPSAKES.0
                    | CategoryMask::TEXTILES.0,
            ),
            RoomUse::Bedroom => CategoryMask(
                CategoryMask::BOOKS.0
                    | CategoryMask::LIGHTING.0
                    | CategoryMask::ART.0
                    | CategoryMask::KEEPSAKES.0
                    | CategoryMask::TEXTILES.0,
            ),
            RoomUse::Library => CategoryMask(
                CategoryMask::BOOKS.0
                    | CategoryMask::LIGHTING.0
                    | CategoryMask::ART.0
                    | CategoryMask::KEEPSAKES.0
                    | CategoryMask::TEXTILES.0,
            ),
            RoomUse::Studio => CategoryMask(
                CategoryMask::BOOKS.0
                    | CategoryMask::TABLEWARE.0
                    | CategoryMask::ART.0
                    | CategoryMask::KEEPSAKES.0
                    | CategoryMask::TEXTILES.0,
            ),
            RoomUse::Hallway => CategoryMask(
                CategoryMask::ART.0
                    | CategoryMask::KEEPSAKES.0
                    | CategoryMask::LIGHTING.0
                    | CategoryMask::TEXTILES.0,
            ),
        }
    }
}

/// High-level clutter category used by placement rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClutterCategory {
    /// Upright book rows and horizontal book stacks.
    Books,
    /// Porcelain cups, saucers and glass bottles.
    Tableware,
    /// Brass candlesticks and candleholders.
    Lighting,
    /// Framed wall paintings and prints.
    Art,
    /// Decorative vases, writing boxes, clocks and pocket watches.
    Keepsakes,
    /// Woven floor rugs.
    Textiles,
}

/// Bitmask of [`ClutterCategory`] flags permitted on a surface or room use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CategoryMask(pub u8);

impl CategoryMask {
    /// No categories allowed.
    pub const NONE: CategoryMask = CategoryMask(0);
    /// [`ClutterCategory::Books`].
    pub const BOOKS: CategoryMask = CategoryMask(1 << 0);
    /// [`ClutterCategory::Tableware`].
    pub const TABLEWARE: CategoryMask = CategoryMask(1 << 1);
    /// [`ClutterCategory::Lighting`].
    pub const LIGHTING: CategoryMask = CategoryMask(1 << 2);
    /// [`ClutterCategory::Art`].
    pub const ART: CategoryMask = CategoryMask(1 << 3);
    /// [`ClutterCategory::Keepsakes`].
    pub const KEEPSAKES: CategoryMask = CategoryMask(1 << 4);
    /// [`ClutterCategory::Textiles`].
    pub const TEXTILES: CategoryMask = CategoryMask(1 << 5);
    /// All categories allowed.
    pub const ALL: CategoryMask = CategoryMask(0b0011_1111);

    /// Default categories for a tabletop.
    pub const TABLE_DEFAULTS: CategoryMask =
        CategoryMask(Self::BOOKS.0 | Self::TABLEWARE.0 | Self::LIGHTING.0 | Self::KEEPSAKES.0);
    /// Default categories for a shelf tier.
    pub const SHELF_DEFAULTS: CategoryMask =
        CategoryMask(Self::BOOKS.0 | Self::TABLEWARE.0 | Self::KEEPSAKES.0);
    /// Default categories for a fireplace mantel or chest top.
    pub const MANTEL_DEFAULTS: CategoryMask =
        CategoryMask(Self::BOOKS.0 | Self::LIGHTING.0 | Self::KEEPSAKES.0);
    /// Default categories for a vertical wall segment.
    pub const WALL_DEFAULTS: CategoryMask = Self::ART;
    /// Default categories for an open floor zone.
    pub const FLOOR_DEFAULTS: CategoryMask = Self::TEXTILES;

    /// Combines two masks.
    pub const fn union(self, other: CategoryMask) -> CategoryMask {
        CategoryMask(self.0 | other.0)
    }

    /// Intersects two masks.
    pub const fn intersect(self, other: CategoryMask) -> CategoryMask {
        CategoryMask(self.0 & other.0)
    }

    /// `true` when `cat` is enabled in this mask.
    pub const fn contains(self, cat: ClutterCategory) -> bool {
        let bit = match cat {
            ClutterCategory::Books => Self::BOOKS.0,
            ClutterCategory::Tableware => Self::TABLEWARE.0,
            ClutterCategory::Lighting => Self::LIGHTING.0,
            ClutterCategory::Art => Self::ART.0,
            ClutterCategory::Keepsakes => Self::KEEPSAKES.0,
            ClutterCategory::Textiles => Self::TEXTILES.0,
        };
        (self.0 & bit) != 0
    }
}

/// Kind of architectural or furniture surface that accepts clutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SurfaceKind {
    /// Horizontal table or desk top (`size = [width_x, depth_z]`).
    TableTop,
    /// Horizontal shelf plank (`size = [width_x, depth_z]`, front faces local `+Z`).
    ShelfTier,
    /// Narrow mantel or chest-of-drawers top (`size = [width_x, depth_z]`).
    Mantel,
    /// Vertical wall segment (`centre.y` = floor elevation, `size = [width_x, height_y]`,
    /// room interior is along local `+Z`).
    WallSegment,
    /// Open floor patch (`size = [width_x, depth_z]`, `centre.y` = floor elevation).
    FloorZone,
}

/// One supporting surface inside a room where [`super::dress_room`] may place items.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacementSurface {
    /// Surface classification.
    pub kind: SurfaceKind,
    /// Surface centre in room/world coordinates (metres).
    pub centre: Vec3,
    /// Span `[width, depth]` (or `[width, height]` for walls) in local axes (metres).
    pub size: [f64; 2],
    /// Orientation around `+Y` (radians); local `+Z` faces outward into the room.
    pub yaw: f64,
    /// Categories permitted on this surface.
    pub categories: CategoryMask,
}

impl PlacementSurface {
    /// Convenience constructor for a horizontal tabletop at `centre`.
    pub const fn table_top(centre: Vec3, width: f64, depth: f64, yaw: f64) -> PlacementSurface {
        PlacementSurface {
            kind: SurfaceKind::TableTop,
            centre,
            size: [width, depth],
            yaw,
            categories: CategoryMask::TABLE_DEFAULTS,
        }
    }

    /// Convenience constructor for a shelf plank facing local `+Z`.
    pub const fn shelf_tier(centre: Vec3, width: f64, depth: f64, yaw: f64) -> PlacementSurface {
        PlacementSurface {
            kind: SurfaceKind::ShelfTier,
            centre,
            size: [width, depth],
            yaw,
            categories: CategoryMask::SHELF_DEFAULTS,
        }
    }

    /// Convenience constructor for a mantel or chest top.
    pub const fn mantel(centre: Vec3, width: f64, depth: f64, yaw: f64) -> PlacementSurface {
        PlacementSurface {
            kind: SurfaceKind::Mantel,
            centre,
            size: [width, depth],
            yaw,
            categories: CategoryMask::MANTEL_DEFAULTS,
        }
    }

    /// Convenience constructor for a vertical wall segment (`centre.y` = floor level).
    pub const fn wall_segment(centre: Vec3, width: f64, height: f64, yaw: f64) -> PlacementSurface {
        PlacementSurface {
            kind: SurfaceKind::WallSegment,
            centre,
            size: [width, height],
            yaw,
            categories: CategoryMask::WALL_DEFAULTS,
        }
    }

    /// Convenience constructor for an open floor zone.
    pub const fn floor_zone(centre: Vec3, width: f64, depth: f64, yaw: f64) -> PlacementSurface {
        PlacementSurface {
            kind: SurfaceKind::FloorZone,
            centre,
            size: [width, depth],
            yaw,
            categories: CategoryMask::FLOOR_DEFAULTS,
        }
    }
}

/// Specific procedural or scanned item chosen by [`super::dress_room`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlacedItemKind {
    /// Upright row of books (`clutter::book_row`).
    BookRow {
        /// Row span along surface local X, metres.
        width: f64,
        /// Available shelf depth, metres.
        depth: f64,
    },
    /// Horizontal stack of `count` books (`clutter::book_stack`).
    BookStack {
        /// Number of stacked books (`2..=4`).
        count: usize,
    },
    /// Porcelain teacup and saucer (`clutter::cup`).
    Cup,
    /// Green glass bottle (`clutter::bottle`).
    Bottle,
    /// Brass chamberstick with candle (`clutter::candlestick`).
    Candlestick {
        /// Whether the flame teardrop is included.
        lit: bool,
    },
    /// Walnut writing box (`clutter::writing_box`).
    WritingBox,
    /// Brass pocket watch (`clutter::pocket_watch`).
    PocketWatch,
    /// Mitred walnut picture frame (`clutter::picture_frame`).
    PictureFrame {
        /// Frame outer width, metres.
        width: f64,
        /// Frame outer height, metres.
        height: f64,
    },
    /// Woven floor rug (`clutter::rug`).
    Rug {
        /// Rug width, metres.
        width: f64,
        /// Rug depth, metres.
        depth: f64,
    },
    /// Real CC0 scanned `.sbmesh` asset referenced by stable model id
    /// (e.g. `"ceramic_vase"`, `"brass_vase"`, `"alarm_clock"`,
    /// `"brass_lantern"`).
    ScannedAsset {
        /// Asset id matching `site/models/<id>.sbmesh`.
        id: &'static str,
        /// Bounding footprint `(width, height, depth)` in metres.
        size: [f64; 3],
    },
}

impl PlacedItemKind {
    /// Approximate local bounding box `[width_x, height_y, depth_z]` in metres.
    pub const fn approx_size(self) -> [f64; 3] {
        match self {
            PlacedItemKind::BookRow { width, depth } => [width, 0.26, depth],
            PlacedItemKind::BookStack { count } => [0.25, 0.036 * (count as f64), 0.19],
            PlacedItemKind::Cup => [0.16, 0.085, 0.16],
            PlacedItemKind::Bottle => [0.09, 0.31, 0.09],
            PlacedItemKind::Candlestick { .. } => [0.15, 0.22, 0.15],
            PlacedItemKind::WritingBox => [0.34, 0.11, 0.25],
            PlacedItemKind::PocketWatch => [0.07, 0.03, 0.09],
            PlacedItemKind::PictureFrame { width, height } => [width, height, 0.04],
            PlacedItemKind::Rug { width, depth } => [width, 0.015, depth],
            PlacedItemKind::ScannedAsset { size, .. } => size,
        }
    }

    /// Clutter category of this item kind.
    pub const fn category(self) -> ClutterCategory {
        match self {
            PlacedItemKind::BookRow { .. } | PlacedItemKind::BookStack { .. } => {
                ClutterCategory::Books
            }
            PlacedItemKind::Cup | PlacedItemKind::Bottle => ClutterCategory::Tableware,
            PlacedItemKind::Candlestick { .. } => ClutterCategory::Lighting,
            PlacedItemKind::PictureFrame { .. } => ClutterCategory::Art,
            PlacedItemKind::Rug { .. } => ClutterCategory::Textiles,
            PlacedItemKind::WritingBox | PlacedItemKind::PocketWatch => ClutterCategory::Keepsakes,
            PlacedItemKind::ScannedAsset { id, .. } => match id.as_bytes() {
                b"brass_lantern" => ClutterCategory::Lighting,
                _ => ClutterCategory::Keepsakes,
            },
        }
    }
}

/// One placed clutter item with its room-space transform, world footprint
/// AABB, and per-item deterministic seed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedClutter {
    /// Item to instantiate (procedural or scanned CC0 asset).
    pub kind: PlacedItemKind,
    /// Clutter category.
    pub category: ClutterCategory,
    /// Index into [`RoomDressingSpec::surfaces`] where this item rests.
    pub surface_index: usize,
    /// Room/world transform placing the item cleanly on its support surface.
    pub transform: Transform,
    /// World-space bounding box of this placement (used for collision checks).
    pub footprint: Aabb,
    /// Deterministic per-item variation seed.
    pub seed: u64,
}

/// Inputs describing a room to dress procedurally via [`super::dress_room`].
#[derive(Debug, Clone, PartialEq)]
pub struct RoomDressingSpec {
    /// Functional use of the room.
    pub room_use: RoomUse,
    /// Clutter density in `0.0..=1.0` (`0.0` = empty, `0.65` = lived-in, `1.0` = richly cluttered).
    pub density: f64,
    /// Deterministic master seed for layout and item imperfections.
    pub seed: u64,
    /// Available horizontal and wall surfaces in the room.
    pub surfaces: Vec<PlacementSurface>,
    /// Keep-out boxes (existing hero lamps, doorway clearances, etc.) that
    /// placed clutter must never overlap.
    pub keep_out: Vec<Aabb>,
    /// When `true`, allows placement of scanned CC0 household assets.
    pub allow_scanned: bool,
    /// When `true`, placed candlesticks carry a glowing flame teardrop.
    pub lit_candles: bool,
}

impl Default for RoomDressingSpec {
    fn default() -> RoomDressingSpec {
        RoomDressingSpec {
            room_use: RoomUse::Study,
            density: 0.70,
            seed: 101,
            surfaces: Vec::new(),
            keep_out: Vec::new(),
            allow_scanned: true,
            lit_candles: false,
        }
    }
}

/// Complete deterministic clutter layout produced by [`super::dress_room`].
#[derive(Debug, Clone, PartialEq)]
pub struct RoomDressing {
    /// Room use that guided placement.
    pub room_use: RoomUse,
    /// Seed that generated this layout.
    pub seed: u64,
    /// Every placed item in deterministic order.
    pub items: Vec<PlacedClutter>,
}
