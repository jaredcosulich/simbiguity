use alloc::vec;

use super::{
    material_id, material_index, Absorber, AcousticLayout, Emitter, EmitterKind, FloorPatch,
    LayoutPortal, LayoutRoom, OUTSIDE_ROOM,
};
use crate::GeometryError;

fn sample_layout() -> AcousticLayout {
    let oak = material_index("oak").expect("oak in catalog");
    let plaster = material_index("lime-plaster").expect("lime-plaster in catalog");
    let rug = material_index("wool-carpet").expect("wool-carpet in catalog");
    let glass = material_index("glass").expect("glass in catalog");
    let linen = material_index("linen").expect("linen in catalog");
    AcousticLayout {
        rooms: vec![LayoutRoom {
            min: [-2.4, 0.0, -2.2],
            max: [2.4, 3.0, 2.2],
            floor: oak,
            walls: plaster,
            ceiling: plaster,
        }],
        patches: vec![FloorPatch {
            room: 0,
            min: [-0.9, -1.0],
            max: [1.55, 0.85],
            material: rug,
        }],
        portals: vec![LayoutPortal {
            rooms: [0, OUTSIDE_ROOM],
            centre: [2.4, 1.6, -0.15],
            width: 1.5,
            height: 1.6,
            leaf: glass,
            open: 0.0,
        }],
        absorbers: vec![Absorber {
            room: 0,
            material: linen,
            area: 6.5,
        }],
        emitters: vec![
            Emitter {
                kind: EmitterKind::Clock,
                room: 0,
                position: [1.22, 0.82, -0.15],
            },
            Emitter {
                kind: EmitterKind::Curtain,
                room: 0,
                position: [2.24, 1.55, 0.55],
            },
        ],
    }
}

/// Encoding and decoding a complete `AcousticLayout` preserves every room,
/// patch, portal, absorber, and emitter without loss (1 room, 1 patch, 1 portal,
/// 1 absorber, 2 emitters) and matches `encode_parts` word-for-word.
#[test]
fn layout_round_trip_is_lossless() {
    let original = sample_layout();
    let encoded = original.encode();
    let by_parts = AcousticLayout::encode_parts(
        &original.rooms,
        &original.patches,
        &original.portals,
        &original.absorbers,
        &original.emitters,
    );
    assert_eq!(by_parts, encoded);
    let decoded = AcousticLayout::decode(&encoded).expect("valid encoded layout");
    assert_eq!(decoded.rooms.len(), 1);
    assert_eq!(decoded.patches.len(), 1);
    assert_eq!(decoded.portals.len(), 1);
    assert_eq!(decoded.absorbers.len(), 1);
    assert_eq!(decoded.emitters.len(), 2);
    assert_eq!(decoded, original);
}

/// Truncated or version-mismatched buffers are rejected with an error rather
/// than panicking or reading past the end.
#[test]
fn truncated_buffer_is_refused() {
    let encoded = sample_layout().encode();
    for len in [0, 1, 5, 6, encoded.len() - 1] {
        let err = AcousticLayout::decode(&encoded[..len]).expect_err("truncated must fail");
        assert!(matches!(err, GeometryError::InvalidAcousticLayout(_)));
    }
    let mut bad_version = encoded.clone();
    bad_version[0] = 99.0;
    assert!(matches!(
        AcousticLayout::decode(&bad_version),
        Err(GeometryError::InvalidAcousticLayout(_))
    ));
}

/// A `FloorPatch` extending outside its owning room's horizontal bounds is
/// rejected by both `validate` and `decode`.
#[test]
fn floor_patch_outside_room_is_refused() {
    let mut layout = sample_layout();
    layout.patches[0].max[0] = 2.6;
    assert!(matches!(
        layout.validate(),
        Err(GeometryError::InvalidAcousticLayout(_))
    ));
    let encoded = layout.encode();
    assert!(matches!(
        AcousticLayout::decode(&encoded),
        Err(GeometryError::InvalidAcousticLayout(_))
    ));
}

/// `material_index` and `material_id` form an inverse pair for catalog entries
/// and return `None` for unknown inputs.
#[test]
fn material_index_and_id_round_trip() {
    let idx = material_index("oak").expect("oak exists");
    assert_eq!(material_id(idx), Some("oak"));
    assert_eq!(material_index("unobtainium-999"), None);
    assert_eq!(material_id(u16::MAX), None);
}

/// `LayoutRoom::size`, `FloorPatch::area`, and `FloorPatch::contains_xz`
/// match exact rectangular geometry.
#[test]
fn room_size_and_patch_containment_match_geometry() {
    let layout = sample_layout();
    assert_eq!(layout.rooms[0].size(), [4.8, 3.0, 4.4]);
    let patch = layout.patches[0];
    assert!((patch.area() - 2.45 * 1.85).abs() < 1e-12);
    assert!(patch.contains_xz(0.0, 0.0));
    assert!(!patch.contains_xz(-2.0, 0.0));
}
