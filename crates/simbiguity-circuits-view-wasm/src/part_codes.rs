//! The small numbers JavaScript uses for parts and rotations.
//!
//! Across the `extern "C"` boundary there are no enums, only integers. This
//! module is the one dictionary for both directions, so the puzzle board,
//! the sandbox board and the 3D view all agree on what `3` means:
//!
//! | code | part      |
//! |------|-----------|
//! | 1    | battery   |
//! | 2    | switch    |
//! | 3    | bulb      |
//! | 4    | wire      |
//! | 5    | resistor  |
//! | 6    | capacitor |
//! | 7    | inductor  |
//!
//! `0` always means "nothing" (no such part, or a kind JS has no code for).

use simbiguity_circuits::Component;
use simbiguity_circuits_puzzle::PartKind;
use simbiguity_circuits_view::board_layout::Rotation;

/// The part kind JS means by `code`, or `None` for a code outside 1–7.
pub fn part_kind_from_code(code: i32) -> Option<PartKind> {
    match code {
        1 => Some(PartKind::Battery),
        2 => Some(PartKind::Switch),
        3 => Some(PartKind::Bulb),
        4 => Some(PartKind::Wire),
        5 => Some(PartKind::Resistor),
        6 => Some(PartKind::Capacitor),
        7 => Some(PartKind::Inductor),
        _ => None,
    }
}

/// The code JS uses for `kind`: the inverse of [`part_kind_from_code`].
pub fn part_kind_code(kind: PartKind) -> i32 {
    match kind {
        PartKind::Battery => 1,
        PartKind::Switch => 2,
        PartKind::Bulb => 3,
        PartKind::Wire => 4,
        PartKind::Resistor => 5,
        PartKind::Capacitor => 6,
        PartKind::Inductor => 7,
    }
}

/// Whether a puzzle board accepts `kind`. Puzzles are built from the four
/// parts of the first lessons (battery, switch, bulb, wire); resistors,
/// capacitors and inductors are for the open sandbox.
pub fn puzzle_allows(kind: PartKind) -> bool {
    matches!(
        kind,
        PartKind::Battery | PartKind::Switch | PartKind::Bulb | PartKind::Wire
    )
}

/// The code a 3D view reports for an engine `component`: `1` battery,
/// `2` switch, `3` bulb, `4` wire, `0` for anything the 3D view does not
/// name yet.
pub fn component_kind_code(component: &Component) -> i32 {
    match component {
        Component::Battery { .. } => 1,
        Component::Switch { .. } => 2,
        Component::Bulb { .. } => 3,
        Component::Wire => 4,
        _ => 0,
    }
}

/// The 3D rotation for a board rotation in degrees.
///
/// The 2D board measures `0°` along +x, while a 3D part model faces +z at
/// rest, so the two frames are a quarter turn apart: board `0°` is model
/// `90°`, board `90°` is model `0°`, and so on. Anything that is not a
/// multiple of 90 falls back to the model's rest pose.
pub fn rotation_from_degrees(degrees: i32) -> Rotation {
    match degrees {
        0 => Rotation::Deg90,
        90 => Rotation::Deg0,
        180 => Rotation::Deg270,
        270 => Rotation::Deg180,
        _ => Rotation::Deg0,
    }
}

/// The one-cell step a wire takes from its start cell when placed at
/// `degrees`: `0°` east `(1, 0)`, `90°` south `(0, 1)`, `180°` west,
/// `270°` north. Other angles fall back to east.
pub fn wire_step(degrees: i32) -> (i32, i32) {
    match degrees {
        0 => (1, 0),
        90 => (0, 1),
        180 => (-1, 0),
        270 => (0, -1),
        _ => (1, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_KINDS: [PartKind; 7] = [
        PartKind::Battery,
        PartKind::Switch,
        PartKind::Bulb,
        PartKind::Wire,
        PartKind::Resistor,
        PartKind::Capacitor,
        PartKind::Inductor,
    ];

    /// The dictionary is fixed: JS hard-codes these numbers, so code `3`
    /// must stay a bulb and code `5` a resistor or every saved board breaks.
    #[test]
    fn codes_name_the_documented_parts() {
        assert_eq!(part_kind_from_code(1), Some(PartKind::Battery));
        assert_eq!(part_kind_from_code(3), Some(PartKind::Bulb));
        assert_eq!(part_kind_from_code(4), Some(PartKind::Wire));
        assert_eq!(part_kind_from_code(5), Some(PartKind::Resistor));
        assert_eq!(part_kind_from_code(7), Some(PartKind::Inductor));
    }

    /// Codes outside 1–7 (including the "nothing" code `0` and negatives)
    /// are refused rather than guessed, so a JS typo cannot place a part.
    #[test]
    fn unknown_codes_are_refused() {
        assert_eq!(part_kind_from_code(0), None);
        assert_eq!(part_kind_from_code(8), None);
        assert_eq!(part_kind_from_code(-1), None);
    }

    /// Reading a code and writing it back gives the same number for every
    /// kind: the two directions are one dictionary, not two that can drift.
    #[test]
    fn codes_round_trip_for_every_kind() {
        for kind in ALL_KINDS {
            assert_eq!(part_kind_from_code(part_kind_code(kind)), Some(kind));
        }
    }

    /// Puzzle boards take only the first lessons' four parts; the sandbox
    /// extras are turned away so a level cannot be solved with a resistor.
    #[test]
    fn puzzles_allow_only_the_four_basic_parts() {
        let allowed: std::vec::Vec<_> = ALL_KINDS
            .into_iter()
            .filter(|k| puzzle_allows(*k))
            .collect();
        assert_eq!(
            allowed,
            [
                PartKind::Battery,
                PartKind::Switch,
                PartKind::Bulb,
                PartKind::Wire
            ]
        );
    }

    /// The 3D view names engine components with the same codes as the
    /// boards, and a component it has no code for reports `0`.
    #[test]
    fn components_use_the_same_codes() {
        assert_eq!(component_kind_code(&Component::Wire), 4);
        assert_eq!(component_kind_code(&Component::Resistor { r: 100.0 }), 0);
    }

    /// Board and model frames are a quarter turn apart: board 0° (east)
    /// shows the model turned 90°, and an odd angle falls back to rest.
    #[test]
    fn board_degrees_map_a_quarter_turn_over() {
        assert_eq!(rotation_from_degrees(0), Rotation::Deg90);
        assert_eq!(rotation_from_degrees(90), Rotation::Deg0);
        assert_eq!(rotation_from_degrees(180), Rotation::Deg270);
        assert_eq!(rotation_from_degrees(270), Rotation::Deg180);
        assert_eq!(rotation_from_degrees(45), Rotation::Deg0);
    }

    /// A wire placed at an angle reaches the neighbouring cell in that
    /// direction (screen y grows downward, so 90° is south).
    #[test]
    fn wires_step_one_cell_in_their_direction() {
        assert_eq!(wire_step(0), (1, 0));
        assert_eq!(wire_step(90), (0, 1));
        assert_eq!(wire_step(180), (-1, 0));
        assert_eq!(wire_step(270), (0, -1));
        assert_eq!(wire_step(30), (1, 0));
    }
}
