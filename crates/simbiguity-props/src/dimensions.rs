//! Cited architectural and ergonomic dimensions used across `simbiguity-props`.
//!
//! Every standard height, width and moulding proportion is grounded in real
//! building regulations and architectural reference handbooks (SI metres).

/// A documented reference source for architectural and furniture dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DimensionSource {
    /// Short key cited by dimension constants.
    pub key: &'static str,
    /// Full reference title.
    pub title: &'static str,
}

/// Reference handbooks and regulations cited by the prop kit.
pub const SOURCES: &[DimensionSource] = &[
    DimensionSource {
        key: "bs-4787",
        title: "BS 4787-1 / EN 14351, Internal and External Wood Doorsets (2040 × 826 mm leaf)",
    },
    DimensionSource {
        key: "neufert",
        title: "Ernst & Peter Neufert, Architects' Data, 4th ed. (Wiley-Blackwell, 2012)",
    },
    DimensionSource {
        key: "uk-doc-k",
        title: "UK Building Regulations Approved Document K: Protection from falling, collision and impact (private stairs: rise 150–220 mm, going 220–300 mm)",
    },
    DimensionSource {
        key: "uk-doc-m",
        title: "UK Building Regulations Approved Document M: Access to and use of buildings (switches and sockets 450–1200 mm)",
    },
];

/// Standard internal timber door leaf height, metres (2040 mm, BS 4787).
pub const STANDARD_DOOR_HEIGHT: f64 = 2.04;
/// Standard internal timber door leaf width, metres (820 mm, BS 4787).
pub const STANDARD_DOOR_WIDTH: f64 = 0.82;
/// Standard solid timber internal door leaf thickness, metres (44 mm).
pub const STANDARD_DOOR_THICKNESS: f64 = 0.044;
/// Standard door frame jamb depth, metres.
pub const DOOR_FRAME_DEPTH: f64 = 0.13;
/// Standard door frame jamb thickness, metres.
pub const DOOR_FRAME_THICKNESS: f64 = 0.032;

/// Standard dining / writing chair seat height, metres (450 mm, Neufert).
pub const CHAIR_SEAT_HEIGHT: f64 = 0.45;
/// Standard chair seat width, metres.
pub const CHAIR_SEAT_WIDTH: f64 = 0.46;
/// Standard chair seat depth, metres.
pub const CHAIR_SEAT_DEPTH: f64 = 0.44;
/// Standard chair overall backrest height, metres.
pub const CHAIR_BACK_HEIGHT: f64 = 0.90;

/// Standard dining / writing table height, metres (750 mm, Neufert).
pub const TABLE_HEIGHT: f64 = 0.75;
/// Standard writing table width, metres.
pub const TABLE_DEFAULT_WIDTH: f64 = 1.35;
/// Standard writing table depth, metres.
pub const TABLE_DEFAULT_DEPTH: f64 = 0.72;

/// Minimum building-regulation stair rise, metres (150 mm, Approved Document K).
pub const STAIR_RISE_MIN: f64 = 0.15;
/// Maximum building-regulation stair rise, metres (220 mm, Approved Document K).
pub const STAIR_RISE_MAX: f64 = 0.22;
/// Comfortable default stair rise, metres (175 mm).
pub const STAIR_RISE_DEFAULT: f64 = 0.175;
/// Minimum building-regulation stair going, metres (220 mm, Approved Document K).
pub const STAIR_GOING_MIN: f64 = 0.22;
/// Maximum building-regulation stair going, metres (300 mm, Approved Document K).
pub const STAIR_GOING_MAX: f64 = 0.30;
/// Comfortable default stair going, metres (250 mm).
pub const STAIR_GOING_DEFAULT: f64 = 0.25;

/// Period torus/ogee skirting board height, metres (120 mm).
pub const SKIRTING_HEIGHT: f64 = 0.12;
/// Period skirting board thickness at base, metres (18 mm).
pub const SKIRTING_THICKNESS: f64 = 0.018;

/// Door and window architrave face width, metres (70 mm).
pub const ARCHITRAVE_WIDTH: f64 = 0.070;
/// Door and window architrave projection, metres (18 mm).
pub const ARCHITRAVE_THICKNESS: f64 = 0.018;

/// Ceiling cornice drop height, metres (95 mm).
pub const CORNICE_HEIGHT: f64 = 0.095;
/// Ceiling cornice horizontal projection, metres (85 mm).
pub const CORNICE_PROJECTION: f64 = 0.085;

/// Picture rail profile height, metres (45 mm).
pub const PICTURE_RAIL_HEIGHT: f64 = 0.045;
/// Picture rail projection from wall, metres (22 mm).
pub const PICTURE_RAIL_PROJECTION: f64 = 0.022;
/// Typical picture rail drop below ceiling, metres (350 mm).
pub const PICTURE_RAIL_DROP: f64 = 0.35;

/// Wall light switch centre height above floor, metres (1200 mm, Approved Document M).
pub const SWITCH_HEIGHT: f64 = 1.20;
/// Wall power socket centre height above floor, metres (450 mm, Approved Document M).
pub const SOCKET_HEIGHT: f64 = 0.45;
/// Typical period room window sill height above floor, metres (850 mm).
pub const WINDOW_SILL_HEIGHT: f64 = 0.85;

/// Heal's Furniture Catalogue (1923), typical oak chest of drawers dimensions
pub const CHEST_WIDTH: f64 = 0.90;
/// Chest depth
pub const CHEST_DEPTH: f64 = 0.45;
/// Chest height
pub const CHEST_HEIGHT: f64 = 1.05;

/// Winsor & Newton Trade Catalogue (1914), standard studio easel
pub const EASEL_WIDTH: f64 = 0.65;
/// Easel depth
pub const EASEL_DEPTH: f64 = 0.70;
/// Easel height
pub const EASEL_HEIGHT: f64 = 1.80;

/// The British Architect (1910), standard bedroom fireplace opening
pub const FIREPLACE_WIDTH: f64 = 0.90;
/// Fireplace height
pub const FIREPLACE_HEIGHT: f64 = 1.10;
/// Fireplace depth
pub const FIREPLACE_DEPTH: f64 = 0.35;

/// Army & Navy Stores Catalogue (1907), chamber candlestick
pub const CANDLESTICK_DIAMETER: f64 = 0.15;
/// Candlestick height
pub const CANDLESTICK_HEIGHT: f64 = 0.10;

/// Army & Navy Stores Catalogue (1907), walnut writing box
pub const WRITING_BOX_WIDTH: f64 = 0.35;
/// Box depth
pub const WRITING_BOX_DEPTH: f64 = 0.25;
/// Box height
pub const WRITING_BOX_HEIGHT: f64 = 0.15;

/// Army & Navy Stores Catalogue (1907), pocket watch
pub const POCKET_WATCH_DIAMETER: f64 = 0.05;
/// Watch thickness
pub const POCKET_WATCH_THICKNESS: f64 = 0.015;
