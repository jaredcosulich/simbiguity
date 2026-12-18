//! Per-surface clutter placement rules and AABB non-overlap guards for
//! [`super::dress_room`].

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_geometry::{Aabb, Transform};
use simbiguity_math::{float, Quat, Vec3};

use crate::Imperfection;

use super::pools::{mantel_pool, pick_varied_item, shelf_pool, table_pool};
use super::types::{
    CategoryMask, ClutterCategory, PlacedClutter, PlacedItemKind, PlacementSurface,
    RoomDressingSpec, RoomUse,
};

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn dress_shelf_tier(
    spec: &RoomDressingSpec,
    sidx: usize,
    s: &PlacementSurface,
    allowed: CategoryMask,
    density: f64,
    rng: &mut Rng,
    occupied: &mut Vec<Aabb>,
    out: &mut Vec<PlacedClutter>,
) {
    let usable_w = (s.size[0] - 0.06).max(0.0);
    let depth = s.size[1];
    if usable_w < 0.16 {
        return;
    }

    let prefer_books = allowed.contains(ClutterCategory::Books)
        && matches!(
            spec.room_use,
            RoomUse::Study
                | RoomUse::Library
                | RoomUse::Parlour
                | RoomUse::Bedroom
                | RoomUse::Studio
        );

    let mut cursor = -usable_w * 0.5;
    let right_end = usable_w * 0.5;

    if prefer_books && rng.next_f64() < (0.45 + 0.45 * density) {
        let frac = 0.42 + rng.next_f64() * 0.36;
        let row_w = float::clamp_f64(usable_w * frac, 0.18, (usable_w - 0.02).max(0.18));
        let cx = cursor + row_w * 0.5;
        let kind = PlacedItemKind::BookRow {
            width: row_w,
            depth: depth.min(0.24),
        };
        let item_seed = rng.next_u64() | 1;
        if try_place_horizontal(s, sidx, cx, 0.0, 0.0, kind, item_seed, occupied, out) {
            cursor += row_w + 0.05;
        }
    }

    let pool = shelf_pool(spec.room_use, allowed, spec.allow_scanned);
    if pool.is_empty() {
        return;
    }
    while cursor + 0.14 < right_end {
        if rng.next_f64() > (0.35 + 0.55 * density) {
            cursor += 0.14;
            continue;
        }
        let kind = pick_varied_item(&pool, rng.next_u64().wrapping_add(sidx as u64), out);
        let sz = kind.approx_size();
        if sz[0] > right_end - cursor || sz[2] > depth + 0.04 {
            cursor += 0.12;
            continue;
        }
        let item_seed = rng.next_u64() | 1;
        let imp = Imperfection::from_seed(item_seed, 0.22, 0.015, 0.0);
        let cx = cursor + sz[0] * 0.5 + float::clamp_f64(imp.offset_xz[0], -0.01, 0.01);
        let cz = float::clamp_f64(imp.offset_xz[1], -depth * 0.12, depth * 0.12);
        if try_place_horizontal(s, sidx, cx, cz, imp.yaw, kind, item_seed, occupied, out) {
            cursor += sz[0] + 0.05 + rng.next_f64() * 0.07;
        } else {
            cursor += 0.12;
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn dress_table_top(
    spec: &RoomDressingSpec,
    sidx: usize,
    s: &PlacementSurface,
    allowed: CategoryMask,
    density: f64,
    rng: &mut Rng,
    occupied: &mut Vec<Aabb>,
    out: &mut Vec<PlacedClutter>,
) {
    let pool = table_pool(spec.room_use, allowed, spec.allow_scanned, spec.lit_candles);
    if pool.is_empty() {
        return;
    }
    let area = s.size[0] * s.size[1];
    let target_items = (float::round(area * 5.2 * density) as usize).clamp(1, 9);
    let margin_x = 0.09_f64.min(s.size[0] * 0.18);
    let margin_z = 0.09_f64.min(s.size[1] * 0.18);
    let span_x = (s.size[0] - 2.0 * margin_x).max(0.04);
    let span_z = (s.size[1] - 2.0 * margin_z).max(0.04);

    let mut placed = 0usize;
    let attempts = target_items * 6;
    for attempt in 0..attempts {
        if placed >= target_items {
            break;
        }
        let kind = pick_varied_item(
            &pool,
            rng.next_u64().wrapping_add((attempt + sidx) as u64),
            out,
        );
        let sz = kind.approx_size();
        let hx = (span_x * 0.5 - sz[0] * 0.5).max(0.0);
        let hz = (span_z * 0.5 - sz[2] * 0.5).max(0.0);
        let lx = (rng.next_f64() * 2.0 - 1.0) * hx;
        let lz = (rng.next_f64() * 2.0 - 1.0) * hz;
        let item_seed = rng.next_u64() | 1;
        let max_yaw = match kind {
            PlacedItemKind::WritingBox
            | PlacedItemKind::ScannedAsset {
                id: "alarm_clock", ..
            } => 0.22,
            _ => core::f64::consts::TAU,
        };
        let imp = Imperfection::from_seed(item_seed, max_yaw, 0.01, 0.0);
        if try_place_horizontal(s, sidx, lx, lz, imp.yaw, kind, item_seed, occupied, out) {
            placed += 1;
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn dress_mantel(
    spec: &RoomDressingSpec,
    sidx: usize,
    s: &PlacementSurface,
    allowed: CategoryMask,
    density: f64,
    rng: &mut Rng,
    occupied: &mut Vec<Aabb>,
    out: &mut Vec<PlacedClutter>,
) {
    let pool = mantel_pool(spec.room_use, allowed, spec.allow_scanned, spec.lit_candles);
    if pool.is_empty() {
        return;
    }
    let slots = (float::floor(s.size[0] / 0.28) as usize).clamp(1, 5);
    let want = float::round((slots as f64) * (0.45 + 0.55 * density)) as usize;
    let usable = (s.size[0] - 0.16).max(0.08);
    let mut placed = 0usize;

    for slot in 0..slots {
        if placed >= want {
            break;
        }
        let frac = if slots == 1 {
            0.0
        } else {
            (slot as f64) / ((slots - 1) as f64) - 0.5
        };
        let kind = pick_varied_item(
            &pool,
            rng.next_u64().wrapping_add((slot + sidx) as u64),
            out,
        );
        let item_seed = rng.next_u64() | 1;
        let imp = Imperfection::from_seed(item_seed, 0.18, 0.018, 0.0);
        let lx = frac * usable + imp.offset_xz[0];
        let lz = float::clamp_f64(imp.offset_xz[1], -s.size[1] * 0.15, s.size[1] * 0.15);
        if try_place_horizontal(s, sidx, lx, lz, imp.yaw, kind, item_seed, occupied, out) {
            placed += 1;
        }
    }
}

#[inline(never)]
pub(super) fn dress_wall(
    sidx: usize,
    s: &PlacementSurface,
    allowed: CategoryMask,
    density: f64,
    rng: &mut Rng,
    occupied: &mut Vec<Aabb>,
    out: &mut Vec<PlacedClutter>,
) {
    if !allowed.contains(ClutterCategory::Art) || s.size[0] < 0.85 || s.size[1] < 1.9 {
        return;
    }
    let count = if s.size[0] >= 2.6 && density >= 0.55 {
        2
    } else {
        1
    };
    for i in 0..count {
        if rng.next_f64() > (0.45 + 0.55 * density) {
            continue;
        }
        let w = 0.54 + rng.next_f64() * 0.22;
        let h = 0.44 + rng.next_f64() * 0.24;
        let lx = if count == 1 {
            (rng.next_f64() - 0.5) * (s.size[0] - w - 0.3).max(0.0) * 0.35
        } else {
            let offset = s.size[0] * 0.24;
            if i == 0 {
                -offset
            } else {
                offset
            }
        };
        let ly = 1.54 + (rng.next_f64() - 0.5) * 0.10;
        let (sy, cy) = float::sin_cos(s.yaw);
        let pos = Vec3::new(
            s.centre.x + cy * lx + sy * 0.008,
            s.centre.y + ly,
            s.centre.z - sy * lx + cy * 0.008,
        );
        let kind = PlacedItemKind::PictureFrame {
            width: w,
            height: h,
        };
        let footprint = oriented_aabb(pos, Vec3::new(w * 0.5, h * 0.5, 0.03), s.yaw);
        if overlaps_any(&footprint, occupied) {
            continue;
        }
        let item_seed = rng.next_u64() | 1;
        occupied.push(footprint);
        out.push(PlacedClutter {
            kind,
            category: ClutterCategory::Art,
            surface_index: sidx,
            transform: Transform {
                position: pos,
                rotation: Quat::from_axis_angle(Vec3::Y, s.yaw),
                ..Transform::IDENTITY
            },
            footprint,
            seed: item_seed,
        });
    }
}

#[inline(never)]
pub(super) fn dress_floor(
    sidx: usize,
    s: &PlacementSurface,
    allowed: CategoryMask,
    density: f64,
    rng: &mut Rng,
    occupied: &mut Vec<Aabb>,
    out: &mut Vec<PlacedClutter>,
) {
    if !allowed.contains(ClutterCategory::Textiles) || s.size[0] < 0.8 || s.size[1] < 0.8 {
        return;
    }
    if rng.next_f64() > (0.5 + 0.5 * density) {
        return;
    }
    let w = float::clamp_f64(s.size[0] * 0.82, 0.7, 2.4);
    let d = float::clamp_f64(s.size[1] * 0.82, 0.6, 1.9);
    let item_seed = rng.next_u64() | 1;
    let imp = Imperfection::from_seed(item_seed, 0.03, 0.02, 0.0);
    let kind = PlacedItemKind::Rug { width: w, depth: d };
    try_place_horizontal(
        s,
        sidx,
        imp.offset_xz[0],
        imp.offset_xz[1],
        imp.yaw,
        kind,
        item_seed,
        occupied,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn try_place_horizontal(
    s: &PlacementSurface,
    sidx: usize,
    lx: f64,
    lz: f64,
    local_yaw: f64,
    kind: PlacedItemKind,
    item_seed: u64,
    occupied: &mut Vec<Aabb>,
    out: &mut Vec<PlacedClutter>,
) -> bool {
    let (sy, cy) = float::sin_cos(s.yaw);
    let world_pos = Vec3::new(
        s.centre.x + cy * lx + sy * lz,
        s.centre.y,
        s.centre.z - sy * lx + cy * lz,
    );
    let world_yaw = s.yaw + local_yaw;
    let sz = kind.approx_size();
    let centre = Vec3::new(world_pos.x, world_pos.y + sz[1] * 0.5, world_pos.z);
    let half = Vec3::new(sz[0] * 0.5 + 0.015, sz[1] * 0.5, sz[2] * 0.5 + 0.015);
    let footprint = oriented_aabb(centre, half, world_yaw);
    if overlaps_any(&footprint, occupied) {
        return false;
    }
    occupied.push(footprint);
    out.push(PlacedClutter {
        kind,
        category: kind.category(),
        surface_index: sidx,
        transform: Transform {
            position: world_pos,
            rotation: Quat::from_axis_angle(Vec3::Y, world_yaw),
            ..Transform::IDENTITY
        },
        footprint,
        seed: item_seed,
    });
    true
}

#[inline(never)]
fn oriented_aabb(centre: Vec3, half: Vec3, yaw: f64) -> Aabb {
    let (s, c) = float::sin_cos(yaw);
    let (sa, ca) = (s.abs(), c.abs());
    let ex = ca * half.x + sa * half.z;
    let ez = sa * half.x + ca * half.z;
    Aabb {
        min: Vec3::new(centre.x - ex, centre.y - half.y, centre.z - ez),
        max: Vec3::new(centre.x + ex, centre.y + half.y, centre.z + ez),
    }
}

pub(super) fn overlaps_any(candidate: &Aabb, occupied: &[Aabb]) -> bool {
    occupied.iter().any(|b| {
        candidate.min.x < b.max.x
            && candidate.max.x > b.min.x
            && candidate.min.y < b.max.y
            && candidate.max.y > b.min.y
            && candidate.min.z < b.max.z
            && candidate.max.z > b.min.z
    })
}
