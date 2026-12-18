//! Rule-based deterministic room dressing and clutter placement.
//!
//! Given a room's [`RoomUse`], supporting [`PlacementSurface`]s (tabletops,
//! shelf tiers, mantels, wall segments, floor zones), [`RoomDressingSpec::keep_out`]
//! regions, density and a `u64` seed, [`dress_room`] places lived-in clutter
//! without hand layout: book rows and stacks on shelves, cups and bottles on
//! tables, candlesticks and clocks on mantels, framed paintings along walls,
//! and scanned CC0 household assets — all strictly non-overlapping and
//! bit-for-bit deterministic from the seed.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::Aabb;

use crate::{clutter, Prop};

mod pools;
mod surfaces;
mod types;

pub use types::{
    CategoryMask, ClutterCategory, PlacedClutter, PlacedItemKind, PlacementSurface, RoomDressing,
    RoomDressingSpec, RoomUse, SurfaceKind,
};

use surfaces::{dress_floor, dress_mantel, dress_shelf_tier, dress_table_top, dress_wall};

impl RoomDressing {
    /// Builds the procedural [`Prop`] for `item` (already positioned by
    /// `item.transform`), or returns `None` for [`PlacedItemKind::ScannedAsset`]
    /// items so callers can instantiate the scanned `.sbmesh` model with its
    /// LOD chain and lowest-LOD collider.
    pub fn build_procedural_prop(item: &PlacedClutter) -> Option<Prop> {
        let prop = match item.kind {
            PlacedItemKind::BookRow { width, depth } => {
                clutter::book_row(width, depth, item.seed).ok()?
            }
            PlacedItemKind::BookStack { count } => clutter::book_stack(count, item.seed).ok()?,
            PlacedItemKind::Cup => clutter::cup(item.seed),
            PlacedItemKind::Bottle => clutter::bottle(item.seed),
            PlacedItemKind::Candlestick { lit } => {
                let cs = clutter::candlestick(item.seed).ok()?;
                if lit {
                    cs.to_prop_lit()
                } else {
                    cs.to_prop()
                }
            }
            PlacedItemKind::WritingBox => clutter::writing_box(item.seed).ok()?.to_prop(),
            PlacedItemKind::PocketWatch => clutter::pocket_watch(item.seed).ok()?.to_prop(),
            PlacedItemKind::PictureFrame { width, height } => {
                clutter::picture_frame(width, height, item.seed).ok()?
            }
            PlacedItemKind::Rug { width, depth } => clutter::rug(width, depth, item.seed).ok()?,
            PlacedItemKind::ScannedAsset { .. } => return None,
        };
        Some(prop.transformed(&item.transform))
    }

    /// Materializes every procedural item in this dressing layout.
    pub fn build_all_procedural_props(&self) -> Vec<(usize, Prop)> {
        let mut out = Vec::new();
        for (i, item) in self.items.iter().enumerate() {
            if let Some(p) = Self::build_procedural_prop(item) {
                out.push((i, p));
            }
        }
        out
    }
}

/// Deterministically dresses a room according to `spec` (room use, surface
/// rules, density, keep-out zones and seed).
///
/// Calling `dress_room` twice with identical inputs returns identical items,
/// transforms, footprints and seeds with zero variance.
#[inline(never)]
pub fn dress_room(spec: &RoomDressingSpec) -> RoomDressing {
    let density = if spec.density.is_finite() {
        simbiguity_math::float::clamp_f64(spec.density, 0.0, 1.0)
    } else {
        0.0
    };
    let mut items = Vec::new();
    if density <= 0.0 || spec.surfaces.is_empty() {
        return RoomDressing {
            room_use: spec.room_use,
            seed: spec.seed,
            items,
        };
    }

    let mut rng = Rng::with_stream(spec.seed, 97);
    let room_mask = spec.room_use.preferred_categories();
    let mut occupied: Vec<Aabb> = spec.keep_out.clone();

    for (sidx, surface) in spec.surfaces.iter().enumerate() {
        let allowed = surface.categories.intersect(room_mask);
        if allowed == CategoryMask::NONE
            || !(surface.size[0].is_finite()
                && surface.size[1].is_finite()
                && surface.size[0] > 0.05
                && surface.size[1] > 0.05)
        {
            continue;
        }
        match surface.kind {
            SurfaceKind::ShelfTier => dress_shelf_tier(
                spec,
                sidx,
                surface,
                allowed,
                density,
                &mut rng,
                &mut occupied,
                &mut items,
            ),
            SurfaceKind::TableTop => dress_table_top(
                spec,
                sidx,
                surface,
                allowed,
                density,
                &mut rng,
                &mut occupied,
                &mut items,
            ),
            SurfaceKind::Mantel => dress_mantel(
                spec,
                sidx,
                surface,
                allowed,
                density,
                &mut rng,
                &mut occupied,
                &mut items,
            ),
            SurfaceKind::WallSegment => dress_wall(
                sidx,
                surface,
                allowed,
                density,
                &mut rng,
                &mut occupied,
                &mut items,
            ),
            SurfaceKind::FloorZone => dress_floor(
                sidx,
                surface,
                allowed,
                density,
                &mut rng,
                &mut occupied,
                &mut items,
            ),
        }
    }

    RoomDressing {
        room_use: spec.room_use,
        seed: spec.seed,
        items,
    }
}

#[cfg(test)]
#[path = "dress_tests.rs"]
mod tests;
