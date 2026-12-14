//! Constants, mode/readout types, and flat-buffer packing helpers for
//! [`crate::roots_sim::RootSubsystem`].

use std::vec;
use std::vec::Vec;

use simbiguity_plants::RootSystem;

/// Horizontal cells in the vertical cut-away soil profile.
pub const SOIL_NX: usize = 32;
/// Vertical cells in the vertical cut-away soil profile.
pub const SOIL_NY: usize = 20;
/// Cell spacing of the cut-away soil grid, metres (`2.4 m × 1.5 m`).
pub const SOIL_CELL_M: f64 = 0.075;
/// Out-of-plane slab thickness represented by the 2D Richards soil sheet, metres.
pub const SOIL_THICKNESS_M: f64 = 0.40;
/// Half-width of the cut-away soil panel (`x ∈ [-1.2, +1.2]`), metres.
pub const SOIL_HALF_W_M: f64 = (SOIL_NX as f64) * SOIL_CELL_M * 0.5;
/// Total depth of the cut-away soil panel (`y ∈ [-1.5, 0.0]`), metres.
pub const SOIL_DEPTH_M: f64 = (SOIL_NY as f64) * SOIL_CELL_M;

#[inline]
pub(crate) fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Underground root-and-soil preset modes matching the demo scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootMode {
    /// Seedling taproot growing straight down in uniform moist soil (`1 cm/day`).
    Taproot = 0,
    /// Watering can wets the right side; roots curve toward the wet soil.
    Hydrotropism = 1,
    /// Severe drought near/below `−1.5 MPa`: uptake stops and canopy wilts.
    Drought = 2,
    /// Two neighbouring plants sharing one soil profile and depleting the overlap.
    Competition = 3,
}

impl RootMode {
    /// Decodes a numeric WASM root mode code (`0..=3`).
    pub const fn from_code(code: u32) -> Option<RootMode> {
        match code {
            0 => Some(RootMode::Taproot),
            1 => Some(RootMode::Hydrotropism),
            2 => Some(RootMode::Drought),
            3 => Some(RootMode::Competition),
            _ => None,
        }
    }

    /// Stable lowercase slug for JSON readouts.
    pub const fn slug(self) -> &'static str {
        match self {
            RootMode::Taproot => "taproot",
            RootMode::Hydrotropism => "hydrotropism",
            RootMode::Drought => "drought",
            RootMode::Competition => "competition",
        }
    }
}

/// Live root and soil readout snapshot serialized into `plants_readouts`.
#[derive(Debug, Clone, Copy)]
pub struct RootReadouts {
    /// Active root mode slug.
    pub mode_slug: &'static str,
    /// Elapsed root growth age, days.
    pub age_days: f64,
    /// Total root length across primary (and competitor if present), metres.
    pub total_length_m: f64,
    /// Primary plant taproot arc length, metres.
    pub taproot_length_m: f64,
    /// Maximum root depth below ground surface, metres.
    pub max_depth_m: f64,
    /// Primary plant horizontal root centroid offset relative to its collar, cm.
    pub centroid_shift_cm: f64,
    /// Mean soil matric water potential in the primary root zone, MPa.
    pub mean_potential_mpa: f64,
    /// Actual daily water uptake across active plants, litres/day.
    pub uptake_l_day: f64,
    /// Total daily transpiration demand, litres/day.
    pub demand_l_day: f64,
    /// Fraction of transpiration demand met (`0..=1`).
    pub uptake_fraction: f64,
    /// Canopy wilting fraction (`0` = turgid, `1` = wilted).
    pub wilting_fraction: f64,
    /// Drought slider level (`0..=1`).
    pub drought_level: f64,
    /// Number of plants sharing the soil profile (`1` or `2`).
    pub competing_plants: u32,
    /// Total root segments packed for rendering.
    pub segment_count: usize,
    /// Total active growing root tips.
    pub active_tips: usize,
}

/// Daily transpiration demand (`m³/day`) scaled smoothly by total root length.
pub(crate) fn plant_daily_demand(sys: &RootSystem) -> f64 {
    let len = sys.total_length();
    (0.00004 + 0.00006 * len).min(0.00065)
}

/// Flips a `SOIL_NX × SOIL_NY` grid vertically between top-down (`Sheet`) and
/// bottom-up (`SoilGrid`) row layouts, optionally multiplying each cell by `scale`.
pub(crate) fn flip_soil_rows(src: &[f64], scale: f64) -> Vec<f64> {
    let mut out = vec![0.0; SOIL_NX * SOIL_NY];
    for iy in 0..SOIL_NY {
        let rev_row = (SOIL_NY - 1) - iy;
        for ix in 0..SOIL_NX {
            out[iy * SOIL_NX + ix] = src[rev_row * SOIL_NX + ix] * scale;
        }
    }
    out
}

/// Packs a [`RootSystem`]'s segments as `[x0, y0, x1, y1, r0, r1, order, flags]` floats.
pub(crate) fn pack_root_system(sys: &RootSystem, plant_idx: u32, out: &mut Vec<f32>) {
    let segs = sys.segments();
    let tips = sys.active_tip_positions();
    out.reserve(segs.len() * 8);
    for seg in segs {
        let is_tip = tips.iter().any(|p| {
            let d = *p - seg.end;
            d.dot(d) <= 1.0e-10
        });
        let flags = plant_idx | if is_tip { 2 } else { 0 };
        out.push(seg.start.x as f32);
        out.push(seg.start.y as f32);
        out.push(seg.end.x as f32);
        out.push(seg.end.y as f32);
        out.push(seg.radius_start as f32);
        out.push(seg.radius as f32);
        out.push(seg.order as f32);
        out.push(flags as f32);
    }
}
