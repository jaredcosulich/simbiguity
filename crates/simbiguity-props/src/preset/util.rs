//! Geometry, keep-out filtering and compact clutter placement utilities for
//! [`RoomPreset`].

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
#[cfg(any(
    feature = "rooms-render",
    feature = "rooms-physics",
    feature = "rooms-walk"
))]
use simbiguity_geometry::Transform;
#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use simbiguity_geometry::{Opening, Wall};
#[cfg(any(
    feature = "rooms-render",
    feature = "rooms-physics",
    feature = "rooms-walk"
))]
use simbiguity_math::{Quat, Vec3};

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use crate::dress::PlacementSurface;
use crate::dress::{PlacedClutter, PlacedItemKind};
use crate::{clutter, Prop};
#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
use crate::{fixtures, furniture};

#[cfg(any(
    feature = "rooms-render",
    feature = "rooms-physics",
    feature = "rooms-walk"
))]
use super::RoomPreset;

pub(super) fn build_compact_clutter(item: &PlacedClutter) -> Option<Prop> {
    let prop = match item.kind {
        PlacedItemKind::BookRow { width, depth } => {
            clutter::book_row(width, depth, item.seed).ok()?
        }
        PlacedItemKind::BookStack { count } => clutter::book_stack(count, item.seed).ok()?,
        PlacedItemKind::Cup => clutter::cup(item.seed),
        PlacedItemKind::Bottle => clutter::bottle(item.seed),
        PlacedItemKind::PictureFrame { width, height } => {
            clutter::picture_frame(width, height, item.seed).ok()?
        }
        PlacedItemKind::Rug { width, depth } => clutter::rug(width, depth, item.seed).ok()?,
        PlacedItemKind::Candlestick { .. }
        | PlacedItemKind::WritingBox
        | PlacedItemKind::PocketWatch => clutter::book_stack(2, item.seed).ok()?,
        PlacedItemKind::ScannedAsset { .. } => return None,
    };
    Some(prop.transformed(&item.transform))
}

#[cfg(any(
    feature = "rooms-render",
    feature = "rooms-physics",
    feature = "rooms-walk"
))]
#[inline(never)]
pub(super) fn yaw_tf(position: Vec3, yaw: f64) -> Transform {
    if yaw == 0.0 {
        Transform::from_position(position)
    } else {
        Transform {
            position,
            rotation: Quat::from_axis_angle(Vec3::Y, yaw),
            ..Transform::IDENTITY
        }
    }
}

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
#[inline(never)]
pub(super) fn opening_transform(o: &Opening, hx: f64, hz: f64, is_door: bool) -> Transform {
    let y = if is_door {
        0.0
    } else {
        o.bottom + o.height * 0.5
    };
    let (pos, yaw) = match o.wall {
        Wall::MinusZ => (Vec3::new(o.centre, y, -hz), 0.0),
        Wall::PlusZ => (Vec3::new(o.centre, y, hz), core::f64::consts::PI),
        Wall::MinusX => (Vec3::new(-hx, y, o.centre), core::f64::consts::FRAC_PI_2),
        Wall::PlusX => (Vec3::new(hx, y, o.centre), -core::f64::consts::FRAC_PI_2),
    };
    yaw_tf(pos, yaw)
}

#[inline(never)]
pub(super) fn strictly_overlaps(a: &Aabb, b: &Aabb, eps: f64) -> bool {
    a.min.x < b.max.x - eps
        && b.min.x < a.max.x - eps
        && a.min.y < b.max.y - eps
        && b.min.y < a.max.y - eps
        && a.min.z < b.max.z - eps
        && b.min.z < a.max.z - eps
}

#[inline(never)]
pub(super) fn try_push_prop(out: &mut Prop, prop: Prop, keep_out: &[Aabb]) -> bool {
    if prop.parts.is_empty() {
        return false;
    }
    let bounds = prop.bounds();
    if keep_out.iter().any(|v| strictly_overlaps(&bounds, v, 1e-4)) {
        return false;
    }
    out.append(prop);
    true
}

#[cfg(any(
    feature = "rooms-render",
    feature = "rooms-physics",
    feature = "rooms-walk"
))]
#[inline(never)]
pub(super) fn add_prop(preset: &RoomPreset, out: &mut Prop, p: Prop, pos: Vec3, yaw: f64) -> bool {
    try_push_prop(out, p.transformed(&yaw_tf(pos, yaw)), &preset.keep_out)
}

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn add_shelf_tiers(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
    dims: [f64; 3],
    pos: Vec3,
    yaw: f64,
    tier_count: usize,
    tier_step: f64,
    seed: u64,
) -> usize {
    let Ok(sh) = furniture::shelf(dims[0], dims[1], dims[2], 4, true, seed) else {
        return 0;
    };
    if !add_prop(preset, out, sh, pos, yaw) {
        return 0;
    }
    let (s, c) = simbiguity_math::float::sin_cos(yaw);
    let forward = Vec3::new(s * 0.02, 0.0, c * 0.02);
    for tier in 0..tier_count {
        surfaces.push(PlacementSurface::shelf_tier(
            pos + forward + Vec3::Y * (0.12 + tier as f64 * tier_step),
            dims[0] - 0.12,
            dims[1] - 0.06,
            yaw,
        ));
    }
    1
}

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
#[inline(never)]
pub(super) fn add_table_top(
    preset: &RoomPreset,
    out: &mut Prop,
    surfaces: &mut Vec<PlacementSurface>,
    dims: [f64; 3],
    pos: Vec3,
    yaw: f64,
    seed: u64,
) -> usize {
    let Ok(tbl) = furniture::table(dims[0], dims[1], dims[2], seed) else {
        return 0;
    };
    if !add_prop(preset, out, tbl, pos, yaw) {
        return 0;
    }
    surfaces.push(PlacementSurface::table_top(
        pos + Vec3::Y * dims[2],
        dims[0] - 0.10,
        dims[1] - 0.10,
        yaw,
    ));
    1
}

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
#[inline(never)]
pub(super) fn add_radiator(
    preset: &RoomPreset,
    out: &mut Prop,
    sections: usize,
    height: f64,
    pos: Vec3,
    yaw: f64,
    seed: u64,
) -> usize {
    fixtures::radiator(sections, height, seed)
        .ok()
        .map_or(0, |r| usize::from(add_prop(preset, out, r, pos, yaw)))
}

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
#[inline(never)]
pub(super) fn add_rug(
    preset: &RoomPreset,
    out: &mut Prop,
    w: f64,
    d: f64,
    pos: Vec3,
    seed: u64,
) -> usize {
    clutter::rug(w, d, seed)
        .ok()
        .map_or(0, |r| usize::from(add_prop(preset, out, r, pos, 0.0)))
}

#[cfg(any(feature = "rooms-render", feature = "rooms-physics"))]
#[inline(never)]
pub(super) fn add_frame(
    preset: &RoomPreset,
    out: &mut Prop,
    w: f64,
    h: f64,
    pos: Vec3,
    seed: u64,
) -> usize {
    clutter::picture_frame(w, h, seed)
        .ok()
        .map_or(0, |pf| usize::from(add_prop(preset, out, pf, pos, 0.0)))
}
