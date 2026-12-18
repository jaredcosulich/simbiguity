use alloc::vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::Vec3;

use super::*;

fn sample_spec(room_use: RoomUse, seed: u64) -> RoomDressingSpec {
    RoomDressingSpec {
        room_use,
        density: 0.8,
        seed,
        surfaces: vec![
            PlacementSurface::table_top(Vec3::new(0.0, 0.75, 0.0), 1.30, 0.72, 0.0),
            PlacementSurface::shelf_tier(Vec3::new(-1.5, 0.85, -1.5), 1.10, 0.28, 0.0),
            PlacementSurface::mantel(Vec3::new(1.5, 1.10, -1.5), 1.20, 0.30, 0.0),
            PlacementSurface::wall_segment(Vec3::new(0.0, 0.0, -2.0), 3.0, 2.6, 0.0),
            PlacementSurface::floor_zone(Vec3::new(0.0, 0.0, 0.8), 2.0, 1.4, 0.0),
        ],
        keep_out: vec![Aabb {
            min: Vec3::new(-0.12, 0.75, -0.12),
            max: Vec3::new(0.12, 1.15, 0.12),
        }],
        allow_scanned: true,
        lit_candles: true,
    }
}

/// Unit test verifying `dress_room` produces bit-for-bit identical items,
/// transforms, footprints and seeds across two runs for every room use.
#[test]
fn dress_room_placement_is_deterministic() {
    let mut differences = 0usize;
    for idx in 0..7 {
        let room_use = RoomUse::from_index(idx);
        let spec = sample_spec(room_use, 101 + idx as u64 * 17);
        let run_a = dress_room(&spec);
        let run_b = dress_room(&spec);
        if run_a != run_b {
            differences += 1;
        }
        assert!(
            !run_a.items.is_empty(),
            "{:?} should place clutter items",
            room_use
        );
    }
    assert_eq!(differences, 0);
}

/// Different seeds change the generated room dressing layout, while density 0
/// or empty surfaces yield an empty layout cleanly.
#[test]
fn dress_room_varies_by_seed_and_respects_empty_or_zero_density() {
    let a = dress_room(&sample_spec(RoomUse::Study, 101));
    let b = dress_room(&sample_spec(RoomUse::Study, 202));
    assert_ne!(a.items, b.items);

    let zero = dress_room(&RoomDressingSpec {
        density: 0.0,
        ..sample_spec(RoomUse::Study, 101)
    });
    assert!(zero.items.is_empty());

    let empty = dress_room(&RoomDressingSpec {
        surfaces: vec![],
        ..sample_spec(RoomUse::Study, 101)
    });
    assert!(empty.items.is_empty());
}

/// Placed items never overlap each other or any caller-provided keep-out box,
/// and all procedural items materialize cleanly via `build_all_procedural_props`.
#[test]
fn dress_room_never_overlaps_keep_out_or_siblings_and_materializes_props() {
    let spec = sample_spec(RoomUse::Parlour, 303);
    let dressing = dress_room(&spec);
    assert!(!dressing.items.is_empty());
    let overlaps = |a: &Aabb, b: &Aabb| {
        a.min.x < b.max.x
            && a.max.x > b.min.x
            && a.min.y < b.max.y
            && a.max.y > b.min.y
            && a.min.z < b.max.z
            && a.max.z > b.min.z
    };
    for (i, item) in dressing.items.iter().enumerate() {
        for ko in &spec.keep_out {
            assert!(
                !overlaps(&item.footprint, ko),
                "item {i} ({:?}) overlapped keep_out",
                item.kind
            );
        }
        for (j, other) in dressing.items.iter().enumerate() {
            if i != j {
                assert!(
                    !overlaps(&item.footprint, &other.footprint),
                    "items {i} and {j} overlapped"
                );
            }
        }
    }
    let props = dressing.build_all_procedural_props();
    assert!(!props.is_empty());
    for (_, prop) in &props {
        assert!(!prop.parts.is_empty());
    }
}

/// `RoomUse` helpers and `CategoryMask` set operations cover all room uses and
/// clutter categories consistently.
#[test]
fn room_use_and_category_mask_helpers_cover_all_variants() {
    for i in 0..7 {
        let u = RoomUse::from_index(i);
        assert!(!u.label().is_empty());
        assert_ne!(u.preferred_categories(), CategoryMask::NONE);
    }
    let u = CategoryMask::BOOKS.union(CategoryMask::ART);
    assert!(u.contains(ClutterCategory::Books));
    assert!(u.contains(ClutterCategory::Art));
    assert!(!u.contains(ClutterCategory::Tableware));
    assert_eq!(u.intersect(CategoryMask::ART), CategoryMask::ART);
}

/// `RoomDressing::build_procedural_prop` materializes procedural items while
/// returning `None` for scanned `.sbmesh` assets, and `PlacedItemKind::approx_size`
/// reports positive local bounds for every item kind.
#[test]
fn build_procedural_prop_and_approx_size_cover_procedural_and_scanned_items() {
    let spec = sample_spec(RoomUse::Study, 314);
    let dressing = dress_room(&spec);
    let mut built_any = false;
    let mut skipped_scanned = false;
    for item in &dressing.items {
        let sz = item.kind.approx_size();
        assert!(
            sz[0] > 0.0 && sz[1] > 0.0 && sz[2] > 0.0,
            "non-positive size {sz:?}"
        );
        match item.kind {
            PlacedItemKind::ScannedAsset { .. } => {
                assert!(RoomDressing::build_procedural_prop(item).is_none());
                skipped_scanned = true;
            }
            _ => {
                let prop = RoomDressing::build_procedural_prop(item)
                    .expect("procedural dressing item must build a prop");
                assert!(!prop.parts.is_empty());
                built_any = true;
            }
        }
    }
    assert!(built_any, "expected at least one procedural item");
    assert!(skipped_scanned, "expected at least one scanned asset slot");
}
