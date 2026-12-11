//! Architectural room assemblies: panelled doors at standard dimensions
//! (`2.04 × 0.82 m`), glazed sash windows with timber sills and mullions,
//! building-regulation stairs, and complete room shells with openings and
//! swept mouldings (skirting, picture rail, cornice).

mod door;
mod fireplace;
mod shell;
mod window;

pub use door::{door, DoorSpec};
pub use fireplace::{fireplace, Fireplace};
pub use shell::{room_shell, stairs, RoomSpec, StairSpec};
pub use window::{window, window_assembly, WindowAssembly, WindowSpec};

#[cfg(test)]
mod tests {
    use alloc::vec;

    use simbiguity_geometry::{Opening, Wall};
    use simbiguity_math::Vec3;

    use super::*;
    use crate::dimensions::{STANDARD_DOOR_HEIGHT, STANDARD_DOOR_WIDTH};

    /// Required acceptance test: the default panelled door leaf stands exactly
    /// 2.04 m tall (BS 4787 internal door height) and 0.82 m wide.
    #[test]
    fn standard_door_dimensions() {
        let d = door(DoorSpec::default(), 7).unwrap();
        let leaf = d
            .parts
            .iter()
            .find(|p| p.material == "oak")
            .expect("door has oak leaf part");
        let b = leaf.mesh.bounds();
        assert!((b.min.y).abs() < 1e-12, "leaf rests on y = 0: {}", b.min.y);
        assert!(
            (b.size().y - STANDARD_DOOR_HEIGHT).abs() < 1e-12,
            "leaf height {} != {}",
            b.size().y,
            STANDARD_DOOR_HEIGHT
        );
        assert!((b.size().y - 2.04).abs() < 1e-12);
        assert!((b.size().x - STANDARD_DOOR_WIDTH).abs() < 1e-12);
        assert!(d.colliders.len() >= 3);
    }

    /// Door, window, stairs and room_shell validate dimensions and emit valid
    /// meshes with catalog materials and convex colliders.
    #[test]
    fn openings_stairs_and_room_shell_build_and_validate() {
        assert!(door(
            DoorSpec {
                leaf_height: 0.0,
                ..DoorSpec::default()
            },
            1
        )
        .is_err());

        let w_glazed = window(WindowSpec::default(), 11).unwrap();
        assert!(w_glazed.parts.iter().any(|p| p.material == "glass"));
        let w_open = window(
            WindowSpec {
                glazed: false,
                ..WindowSpec::default()
            },
            11,
        )
        .unwrap();
        assert!(w_open.parts.iter().all(|p| p.material != "glass"));

        let st = stairs(StairSpec::default(), 13).unwrap();
        assert_eq!(st.colliders.len(), 12);
        assert!(stairs(
            StairSpec {
                rise: 0.30,
                ..StairSpec::default()
            },
            13
        )
        .is_err());

        let spec = RoomSpec {
            openings: vec![
                Opening {
                    wall: Wall::PlusX,
                    centre: 0.0,
                    bottom: 0.8,
                    width: 1.4,
                    height: 1.5,
                },
                Opening {
                    wall: Wall::MinusZ,
                    centre: -1.0,
                    bottom: 0.0,
                    width: 0.88,
                    height: 2.07,
                },
            ],
            ..RoomSpec::default()
        };
        let shell = room_shell(&spec, 42).unwrap();
        assert!(shell.parts.len() > 10);
        // Every part keeps its AABB thin so GI probes inside the room are never trapped.
        let interior_volume = spec.size.x * spec.size.y * spec.size.z;
        for part in &shell.parts {
            assert_eq!(part.mesh.validate(), Ok(()));
            let s = part.mesh.bounds().size();
            assert!(
                s.x * s.y * s.z < interior_volume * 0.25,
                "shell part AABB spans too much interior volume: {s:?}"
            );
        }
        assert!(room_shell(
            &RoomSpec {
                size: Vec3::new(-1.0, 3.0, 4.0),
                ..RoomSpec::default()
            },
            1
        )
        .is_err());
    }

    /// An open interior shutter leaf rests folded beside the left jamb
    /// (`max.x <= -width / 2`) so it never blocks daylight through the
    /// window opening, and has valid non-empty geometry.
    #[test]
    fn window_shutter_folds_beside_jamb_without_blocking_opening() {
        let spec = WindowSpec {
            width: 1.5,
            height: 1.6,
            depth: 0.16,
            shutters: true,
            glazed: false,
            ..WindowSpec::default()
        };
        let prop = window(spec, 19).unwrap();
        let shutter = prop
            .parts
            .iter()
            .find(|p| p.material == "pine" && p.finish == simbiguity_materials::Finish::Varnished)
            .expect("shuttered window must include varnished pine shutter leaf");
        assert_eq!(shutter.mesh.validate(), Ok(()));
        let b = shutter.mesh.bounds();
        assert!(
            b.max.x <= -spec.width * 0.5 + 1e-6,
            "shutter leaf must fold clear of the opening (max.x = {}, jamb = {})",
            b.max.x,
            -spec.width * 0.5
        );
        assert!(
            b.min.x < -spec.width * 0.5,
            "shutter leaf must extend past the left jamb: min.x = {}",
            b.min.x
        );
    }
}
