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
    DimensionSource {
        key: "heals-1923",
        title: "Heal & Son, Simple Bedroom Furniture Catalogue (London, 1923): 3 ft × 18 in × 41 in four-drawer oak chest",
    },
    DimensionSource {
        key: "winsor-newton-1914",
        title: "Winsor & Newton Ltd., Trade Catalogue of Colours and Materials for Oil and Water Colour Painting (London, 1914): No. 1 Studio Easel & 24 × 18 in stretched portrait canvas",
    },
    DimensionSource {
        key: "british-architect-1910",
        title: "The British Architect (1910) & Carron Company Ironfounders Catalogue (1905): 36 × 43 in bedroom chimneypiece with 18 × 25 in cast-iron register grate",
    },
    DimensionSource {
        key: "army-navy-1907",
        title: "Army & Navy Co-operative Society, General Price List (London, 1907): 6 in brass chamber candlestick, 14 in brass-bound walnut writing box, 16-size (2 in) pocket watch, 23 in cast-iron fire poker",
    },
    DimensionSource {
        key: "hamins-2005",
        title: "Hamins, Bundy & Dillon, Characterization of candle flames, J. Fire Prot. Eng. 15 (2005) & Price's Patent Candle Co. 6s paraffin chamber candle (22.5 mm diameter matching PARAFFIN_WAX)",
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

/// Oak four-drawer chest of drawers width, metres (3 ft / 900 mm, Heal's Furniture Catalogue 1923, `heals-1923`).
pub const CHEST_WIDTH: f64 = 0.90;
/// Oak four-drawer chest of drawers depth, metres (18 in / 450 mm, Heal's Furniture Catalogue 1923, `heals-1923`).
pub const CHEST_DEPTH: f64 = 0.45;
/// Oak four-drawer chest of drawers height, metres (41 in / 1050 mm, Heal's Furniture Catalogue 1923, `heals-1923`).
pub const CHEST_HEIGHT: f64 = 1.05;

/// Studio A-frame easel footprint width, metres (25.5 in / 650 mm, Winsor & Newton Trade Catalogue 1914, `winsor-newton-1914`).
pub const EASEL_WIDTH: f64 = 0.65;
/// Studio A-frame easel footprint depth, metres (27.5 in / 700 mm, Winsor & Newton Trade Catalogue 1914, `winsor-newton-1914`).
pub const EASEL_DEPTH: f64 = 0.70;
/// Studio A-frame easel overall height, metres (71 in / 1800 mm, Winsor & Newton Trade Catalogue 1914, `winsor-newton-1914`).
pub const EASEL_HEIGHT: f64 = 1.80;
/// Standard stretched portrait canvas width, metres (18 in / 460 mm, Winsor & Newton Trade Catalogue 1914, `winsor-newton-1914`).
pub const EASEL_CANVAS_WIDTH: f64 = 0.46;
/// Standard stretched portrait canvas height, metres (24 in / 610 mm, Winsor & Newton Trade Catalogue 1914, `winsor-newton-1914`).
pub const EASEL_CANVAS_HEIGHT: f64 = 0.61;

/// Bedroom chimneypiece surround and mantel width, metres (36 in / 900 mm, The British Architect 1910, `british-architect-1910`).
pub const FIREPLACE_WIDTH: f64 = 0.90;
/// Bedroom chimneypiece mantel shelf height, metres (43 in / 1100 mm, The British Architect 1910, `british-architect-1910`).
pub const FIREPLACE_HEIGHT: f64 = 1.10;
/// Bedroom fireplace hearth and surround depth, metres (14 in / 350 mm, The British Architect 1910, `british-architect-1910`).
pub const FIREPLACE_DEPTH: f64 = 0.35;
/// Bedroom cast-iron register grate opening width, metres (18 in / 460 mm, The British Architect 1910, `british-architect-1910`).
pub const FIREPLACE_OPENING_WIDTH: f64 = 0.46;
/// Bedroom cast-iron register grate opening height, metres (25 in / 640 mm, The British Architect 1910, `british-architect-1910`).
pub const FIREPLACE_OPENING_HEIGHT: f64 = 0.64;
/// Forged cast-iron bedroom fire poker length, metres (23 in / 580 mm, Army & Navy Stores Catalogue 1907, `army-navy-1907`).
pub const POKER_LENGTH: f64 = 0.58;

/// Brass chamberstick saucer diameter, metres (6 in / 150 mm, Army & Navy Stores Catalogue 1907, `army-navy-1907`).
pub const CANDLESTICK_DIAMETER: f64 = 0.15;
/// Brass chamberstick holder height to nozzle lip, metres (4 in / 100 mm, Army & Navy Stores Catalogue 1907, `army-navy-1907`).
pub const CANDLESTICK_HEIGHT: f64 = 0.10;
/// Household paraffin candle body & flame base diameter, metres (7/8 in / 22.5 mm, matching `PARAFFIN_WAX.flame_diameter`, `hamins-2005`).
pub const CANDLE_DIAMETER: f64 = 0.0225;
/// Household paraffin chamber candle shaft height, metres (6.3 in / 160 mm, Price's Patent Candle Co., `hamins-2005`).
pub const CANDLE_HEIGHT: f64 = 0.16;
/// Exposed plaited cotton candle wick length above wax cup, metres (10 mm, `hamins-2005`).
pub const CANDLE_WICK_HEIGHT: f64 = 0.010;

/// Brass-bound walnut writing box width, metres (14 in / 350 mm, Army & Navy Stores Catalogue 1907, `army-navy-1907`).
pub const WRITING_BOX_WIDTH: f64 = 0.35;
/// Brass-bound walnut writing box depth, metres (10 in / 250 mm, Army & Navy Stores Catalogue 1907, `army-navy-1907`).
pub const WRITING_BOX_DEPTH: f64 = 0.25;
/// Brass-bound walnut writing box closed height, metres (6 in / 150 mm, Army & Navy Stores Catalogue 1907, `army-navy-1907`).
pub const WRITING_BOX_HEIGHT: f64 = 0.15;

/// Open-face gentleman's pocket watch case diameter, metres (16-size / 2 in / 50 mm, Army & Navy Stores Catalogue 1907, `army-navy-1907`).
pub const POCKET_WATCH_DIAMETER: f64 = 0.05;
/// Open-face pocket watch overall case and crystal thickness, metres (15 mm, Army & Navy Stores Catalogue 1907, `army-navy-1907`).
pub const POCKET_WATCH_THICKNESS: f64 = 0.015;
