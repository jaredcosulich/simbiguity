//! Unit and acceptance tests for [`super::RoomPreset`] and [`super::BuiltRoom`].

use alloc::vec::Vec;

use simbiguity_geometry::Aabb;
use simbiguity_math::Vec3;

use super::{RoomKind, RoomPalette, RoomPreset};

/// Same room preset and seed always produce bit-identical mesh hashes
/// across all eight archetypes, while distinct seeds vary deterministically.
#[test]
fn room_preset_is_deterministic() {
    for (idx, kind) in RoomKind::ALL.into_iter().enumerate() {
        let seed = 100 + idx as u64 * 37;
        let a = RoomPreset::new(kind, seed).build().expect("first build");
        let b = RoomPreset::new(kind, seed).build().expect("second build");
        let diff = a.mesh_hash() ^ b.mesh_hash();
        assert_eq!(diff, 0, "hash drift for {:?}", kind);
        assert!(a.prop_count >= 4, "expected furnished room for {:?}", kind);
        assert!(!a.prop.parts.is_empty());
        assert!(a.prop.triangle_count() > 0);
        assert_eq!(a.prop.triangle_count(), b.prop.triangle_count());
        let bounds = a.prop.bounds();
        assert!(bounds.min.x < bounds.max.x && bounds.min.y < bounds.max.y);

        let other = RoomPreset::new(kind, seed + 999)
            .build()
            .expect("alternate seed build");
        assert_ne!(a.mesh_hash(), other.mesh_hash());
    }
}

/// No kit geometry intrudes into any configured simulation keep-out volume
/// across all eight room archetypes, and `intrusions` detects a real overlap.
#[test]
fn room_preset_keeps_collider_bounds() {
    let demo_presets = [
        RoomPreset::study(101)
            .with_keep_out(Aabb {
                min: Vec3::new(-0.95, 0.02, -0.55),
                max: Vec3::new(0.95, 1.30, 0.85),
            })
            .with_keep_out(Aabb {
                min: Vec3::new(1.15, 0.02, -0.75),
                max: Vec3::new(2.05, 1.90, 0.25),
            })
            .with_keep_out(Aabb {
                min: Vec3::new(-2.25, 0.02, -0.98),
                max: Vec3::new(-1.05, 2.10, 0.15),
            }),
        RoomPreset::workshop(202).with_keep_out(Aabb {
            min: Vec3::new(-2.75, 0.02, -2.50),
            max: Vec3::new(2.85, 2.85, 1.05),
        }),
        RoomPreset::playroom(303).with_keep_out(Aabb {
            min: Vec3::new(-0.85, 0.02, -0.75),
            max: Vec3::new(0.85, 1.35, 0.75),
        }),
        RoomPreset::kitchen(404).with_keep_out(Aabb {
            min: Vec3::new(-1.05, 0.02, -0.75),
            max: Vec3::new(1.05, 2.65, 0.75),
        }),
        RoomPreset::courtyard(301)
            .with_include_shell(false)
            .with_keep_out(Aabb {
                min: Vec3::new(-7.4, 0.02, -6.4),
                max: Vec3::new(-2.8, 2.8, 2.4),
            })
            .with_keep_out(Aabb {
                min: Vec3::new(4.6, 0.02, -3.4),
                max: Vec3::new(7.4, 2.4, 3.4),
            })
            .with_keep_out(Aabb {
                min: Vec3::new(-2.6, 0.02, -5.8),
                max: Vec3::new(4.4, 2.4, 3.8),
            })
            .with_keep_out(Aabb {
                min: Vec3::new(-4.0, 0.02, 4.2),
                max: Vec3::new(5.6, 2.2, 7.2),
            }),
        RoomPreset::bedroom(606)
            .with_keep_out(Aabb {
                min: Vec3::new(-0.85, 0.85, -1.96),
                max: Vec3::new(0.85, 1.95, -1.15),
            })
            .with_keep_out(Aabb {
                min: Vec3::new(-0.85, 0.60, -1.15),
                max: Vec3::new(0.85, 2.00, 2.40),
            }),
        RoomPreset::sitting_room(216)
            .with_keep_out(Aabb {
                min: Vec3::new(1.15, 0.02, -1.15),
                max: Vec3::new(1.80, 2.45, -0.15),
            })
            .with_keep_out(Aabb {
                min: Vec3::new(-0.95, 0.90, 0.25),
                max: Vec3::new(0.25, 2.00, 1.35),
            }),
        RoomPreset::stairwell_hall(505).with_keep_out(Aabb {
            min: Vec3::new(-2.25, 0.02, -0.74),
            max: Vec3::new(3.05, 2.75, 1.75),
        }),
    ];
    for preset in &demo_presets {
        let built = preset.build().expect("demo preset builds");
        assert_eq!(
            built.intrusions(&preset.keep_out),
            0,
            "kit geometry intruded into keep_out for {:?}",
            preset.kind
        );
        assert!(!built.prop.parts.is_empty());
    }

    // Verify `intrusions` reports > 0 when queried with a box enclosing the room.
    let study = RoomPreset::study(1).build().expect("study");
    let whole_room = Aabb {
        min: Vec3::new(-10.0, -1.0, -10.0),
        max: Vec3::new(10.0, 10.0, 10.0),
    };
    assert!(study.intrusions(&[whole_room]) > 0);
}

/// Invalid dimensions and unknown catalog materials fail validation cleanly.
#[test]
fn room_preset_validates_dimensions_and_materials() {
    assert!(RoomPreset::study(1)
        .with_size(Vec3::new(0.0, 3.0, 4.0))
        .build()
        .is_err());
    assert!(RoomPreset::study(1)
        .with_size(Vec3::new(5.0, -1.0, 4.0))
        .build()
        .is_err());

    let mut bad_palette = RoomPalette::for_kind(RoomKind::Kitchen);
    bad_palette.floor = "unobtainium";
    assert!(RoomPreset::kitchen(1)
        .with_palette(bad_palette)
        .build()
        .is_err());
}

/// Builder overrides (`with_offset`, `with_openings`, `with_shell_surfaces`,
/// `with_dressing_density`) and `RoomKind` metadata behave consistently.
#[test]
fn room_preset_builder_options_and_kind_metadata() {
    for kind in RoomKind::ALL {
        assert!(!kind.label().is_empty());
        let _ = kind.room_use();
    }
    let bare = RoomPreset::playroom(7)
        .with_offset(Vec3::new(1.0, 0.5, -1.0))
        .with_openings(Vec::new())
        .with_shell_surfaces(false, false, false)
        .with_dressing_density(0.0)
        .build()
        .expect("bare playroom");
    let full = RoomPreset::playroom(7)
        .with_shell_surfaces(true, true, true)
        .build()
        .expect("full playroom");
    assert!(full.shell_parts > bare.shell_parts);
}
