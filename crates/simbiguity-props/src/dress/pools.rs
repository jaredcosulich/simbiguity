//! Curated item pools by room use and surface kind for [`super::dress_room`].

use alloc::vec::Vec;

use super::types::{CategoryMask, ClutterCategory, PlacedClutter, PlacedItemKind, RoomUse};

const SCANNED_CERAMIC_VASE: PlacedItemKind = PlacedItemKind::ScannedAsset {
    id: "ceramic_vase",
    size: [0.14, 0.26, 0.14],
};
const SCANNED_BRASS_VASE: PlacedItemKind = PlacedItemKind::ScannedAsset {
    id: "brass_vase",
    size: [0.10, 0.25, 0.10],
};
const SCANNED_ALARM_CLOCK: PlacedItemKind = PlacedItemKind::ScannedAsset {
    id: "alarm_clock",
    size: [0.14, 0.18, 0.08],
};
const SCANNED_LANTERN: PlacedItemKind = PlacedItemKind::ScannedAsset {
    id: "brass_lantern",
    size: [0.16, 0.28, 0.16],
};

pub(super) fn pick_varied_item(
    pool: &[PlacedItemKind],
    start: u64,
    placed: &[PlacedClutter],
) -> PlacedItemKind {
    let n = pool.len();
    let base = (start % (n as u64)) as usize;
    for step in 0..n {
        let candidate = pool[(base + step) % n];
        if let PlacedItemKind::ScannedAsset { id, .. } = candidate {
            let already_used = placed.iter().any(|p| {
                matches!(p.kind, PlacedItemKind::ScannedAsset { id: existing, .. } if existing == id)
            });
            if already_used {
                continue;
            }
        }
        return candidate;
    }
    pool[base]
}

pub(super) fn shelf_pool(
    room_use: RoomUse,
    allowed: CategoryMask,
    allow_scanned: bool,
) -> Vec<PlacedItemKind> {
    let mut pool = Vec::new();
    if allowed.contains(ClutterCategory::Books) {
        pool.push(PlacedItemKind::BookStack { count: 3 });
        pool.push(PlacedItemKind::BookStack { count: 2 });
    }
    if allowed.contains(ClutterCategory::Tableware) {
        pool.push(PlacedItemKind::Bottle);
        pool.push(PlacedItemKind::Cup);
    }
    if allowed.contains(ClutterCategory::Keepsakes) {
        if allow_scanned {
            pool.push(SCANNED_CERAMIC_VASE);
            pool.push(SCANNED_BRASS_VASE);
            if matches!(
                room_use,
                RoomUse::Study | RoomUse::Bedroom | RoomUse::Library
            ) {
                pool.push(SCANNED_ALARM_CLOCK);
            }
        } else {
            pool.push(PlacedItemKind::PocketWatch);
        }
    }
    pool
}

pub(super) fn table_pool(
    room_use: RoomUse,
    allowed: CategoryMask,
    allow_scanned: bool,
    lit: bool,
) -> Vec<PlacedItemKind> {
    let mut pool = Vec::new();
    if allowed.contains(ClutterCategory::Tableware) {
        pool.push(PlacedItemKind::Cup);
        pool.push(PlacedItemKind::Bottle);
        if matches!(room_use, RoomUse::Dining | RoomUse::Studio) {
            pool.push(PlacedItemKind::Bottle);
        }
    }
    if allowed.contains(ClutterCategory::Books) {
        pool.push(PlacedItemKind::BookStack { count: 3 });
        if matches!(room_use, RoomUse::Study | RoomUse::Library) {
            pool.push(PlacedItemKind::BookStack { count: 2 });
        }
    }
    if allowed.contains(ClutterCategory::Lighting) {
        pool.push(PlacedItemKind::Candlestick { lit });
        if allow_scanned {
            pool.push(SCANNED_LANTERN);
        }
    }
    if allowed.contains(ClutterCategory::Keepsakes) {
        if allow_scanned {
            pool.push(SCANNED_CERAMIC_VASE);
            pool.push(SCANNED_BRASS_VASE);
            if matches!(room_use, RoomUse::Study | RoomUse::Bedroom) {
                pool.push(SCANNED_ALARM_CLOCK);
            }
        }
        if matches!(room_use, RoomUse::Study | RoomUse::Studio) {
            pool.push(PlacedItemKind::WritingBox);
        }
        pool.push(PlacedItemKind::PocketWatch);
    }
    pool
}

pub(super) fn mantel_pool(
    room_use: RoomUse,
    allowed: CategoryMask,
    allow_scanned: bool,
    lit: bool,
) -> Vec<PlacedItemKind> {
    let mut pool = Vec::new();
    if allowed.contains(ClutterCategory::Lighting) {
        if allow_scanned {
            pool.push(SCANNED_LANTERN);
        }
        pool.push(PlacedItemKind::Candlestick { lit });
    }
    if allowed.contains(ClutterCategory::Keepsakes) {
        if allow_scanned {
            pool.push(SCANNED_ALARM_CLOCK);
            pool.push(SCANNED_BRASS_VASE);
            pool.push(SCANNED_CERAMIC_VASE);
        }
        pool.push(PlacedItemKind::PocketWatch);
    }
    if allowed.contains(ClutterCategory::Books)
        && matches!(
            room_use,
            RoomUse::Study | RoomUse::Library | RoomUse::Parlour
        )
    {
        pool.push(PlacedItemKind::BookStack { count: 2 });
    }
    pool
}
