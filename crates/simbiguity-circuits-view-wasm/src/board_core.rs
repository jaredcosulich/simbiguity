//! Shared board helpers used by both the puzzle and sandbox 3D bridges:
//! building a [`CircuitView`] from a level and edits, evaluating the first
//! diagnostic message, and mapping 0-based component ids back to grid cells.

use crate::part_codes::rotation_from_degrees;
use simbiguity_circuits::sim::CircuitSim;
use simbiguity_circuits::{CircuitIssue, ComponentId};
use simbiguity_circuits_puzzle::level_format::{Level, LevelFixedPart};
use simbiguity_circuits_puzzle::BoardEdits;
use simbiguity_circuits_view::board_layout::{BoardLayout, PartPlacement, WireRoute};
use simbiguity_circuits_view::CircuitView;
use simbiguity_core::{Seconds, Simulation};
use std::vec::Vec;

/// Builds the 3D [`CircuitView`] for `level` + `edits`, falling back to the
/// default hello view if layout validation refuses it.
pub(crate) fn build_board_view(level: &Level, edits: &BoardEdits) -> CircuitView {
    let circuit = simbiguity_circuits_puzzle::build_circuit(level, edits);
    let mut parts = Vec::new();
    let mut wires = Vec::new();
    let mut cid = 0usize;

    for w in &edits.wires {
        for i in 0..w.points.len().saturating_sub(1) {
            let (x1, y1) = w.points[i];
            let (x2, y2) = w.points[i + 1];
            wires.push(WireRoute {
                component: ComponentId::from_index(cid),
                points: vec![(x1, y1), (x2, y2)],
            });
            cid += 1;
        }
    }

    for p in &level.fixed_parts {
        if simbiguity_circuits_puzzle::is_fixed_part_replaced(p, edits) {
            continue;
        }
        parts.push(PartPlacement {
            component: ComponentId::from_index(cid),
            cell: (p.x, p.y),
            rotation: rotation_from_degrees(p.rot),
        });
        cid += 1;
    }

    for p in &edits.parts {
        parts.push(PartPlacement {
            component: ComponentId::from_index(cid),
            cell: (p.x, p.y),
            rotation: rotation_from_degrees(p.rot),
        });
        cid += 1;
    }

    let layout = BoardLayout { parts, wires };
    CircuitView::from_layout(circuit, layout).unwrap_or_else(|_| CircuitView::new(12.0, false))
}

/// Simulates `level` + `edits` for 0.01 s and returns the first human-readable
/// circuit diagnostic message, or `None` when the board has no issues.
pub(crate) fn first_issue_message(level: &Level, edits: &BoardEdits) -> Option<&'static str> {
    let circuit = simbiguity_circuits_puzzle::build_circuit(level, edits);
    let mut sim = CircuitSim::new(circuit);
    sim.step(Seconds(0.01));
    let state = sim.state();
    if state
        .issues()
        .iter()
        .any(|i| matches!(i, CircuitIssue::BatteryDrained { .. }))
    {
        return Some(
            "Battery drained: the cell is flat and has used up all its charge, so it pushes no current.",
        );
    }
    state.issues().first().map(|issue| match issue {
        CircuitIssue::ShortCircuit { .. } => {
            "Short Circuit! The battery is connected directly to itself."
        }
        CircuitIssue::BulbBlown { .. } => "Bulb Blown! Too much voltage.",
        CircuitIssue::OpenCircuit { .. } => "Open circuit.",
        CircuitIssue::FloatingNode { .. } => "Floating node.",
        _ => "Circuit Issue",
    })
}

/// Finds the board grid cell `(x, z)` for 0-based component index `target_cid`,
/// walking wire segments first, then `fixed_parts`, then `edits.parts`.
pub(crate) fn board_part_cell(
    fixed_parts: &[LevelFixedPart],
    edits: &BoardEdits,
    target_cid: usize,
) -> Option<(i32, i32)> {
    let mut cid = 0usize;
    for w in &edits.wires {
        for i in 0..w.points.len().saturating_sub(1) {
            if cid == target_cid {
                return Some((w.points[i].0, w.points[i].1));
            }
            cid += 1;
        }
    }
    for p in fixed_parts {
        if simbiguity_circuits_puzzle::is_fixed_part_replaced(p, edits) {
            continue;
        }
        if cid == target_cid {
            return Some((p.x, p.y));
        }
        cid += 1;
    }
    for p in &edits.parts {
        if cid == target_cid {
            return Some((p.x, p.y));
        }
        cid += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_circuits_puzzle::level_format::{LevelSolutionPart, LevelSolutionWire};
    use simbiguity_circuits_puzzle::PartKind;

    fn empty_level() -> Level {
        Level {
            id: "test".into(),
            title: "Test".into(),
            hint: "".into(),
            grid: (8, 8),
            fixed_parts: Vec::new(),
            palette: Vec::new(),
            palette_cells: Vec::new(),
            goals: Vec::new(),
            solution_wires: Vec::new(),
            solution_parts: Vec::new(),
        }
    }

    /// `board_part_cell` indexes wire segments, fixed parts, and placed parts
    /// in the exact component order `build_board_view` uses, returning `None`
    /// past the end.
    #[test]
    fn board_part_cell_walks_wires_fixed_and_edited_parts() {
        let fixed = vec![LevelFixedPart {
            kind: PartKind::Battery,
            x: 2,
            y: 3,
            rot: 90,
            v1: 9.0,
            v2: 0.0,
            cell: None,
        }];
        let edits = BoardEdits {
            wires: vec![LevelSolutionWire {
                points: vec![(0, 0), (1, 0), (1, 1)],
            }],
            parts: vec![LevelSolutionPart {
                kind: PartKind::Bulb,
                x: 4,
                y: 5,
                rot: 0,
                v1: 9.0,
                cell: None,
            }],
        };

        assert_eq!(board_part_cell(&fixed, &edits, 0), Some((0, 0)));
        assert_eq!(board_part_cell(&fixed, &edits, 1), Some((1, 0)));
        assert_eq!(board_part_cell(&fixed, &edits, 2), Some((2, 3)));
        assert_eq!(board_part_cell(&fixed, &edits, 3), Some((4, 5)));
        assert_eq!(board_part_cell(&fixed, &edits, 4), None);
        assert_eq!(
            board_part_cell(
                &[],
                &BoardEdits {
                    wires: Vec::new(),
                    parts: Vec::new(),
                },
                0
            ),
            None
        );
    }

    /// `first_issue_message` returns `None` for an empty or valid closed loop,
    /// `"Open circuit."` for an unconnected battery, and a short-circuit message
    /// when a battery is wired directly across itself.
    #[test]
    fn first_issue_message_reports_none_open_and_short() {
        let mut level = empty_level();
        let mut edits = BoardEdits {
            wires: Vec::new(),
            parts: Vec::new(),
        };
        assert_eq!(first_issue_message(&level, &edits), None);

        level.fixed_parts.push(LevelFixedPart {
            kind: PartKind::Battery,
            x: 0,
            y: 0,
            rot: 90,
            v1: 9.0,
            v2: 0.0,
            cell: None,
        });
        assert_eq!(first_issue_message(&level, &edits), Some("Open circuit."));

        // Connect a 9 V bulb in a clean closed loop -> no issue.
        edits.parts.push(LevelSolutionPart {
            kind: PartKind::Bulb,
            x: 1,
            y: 0,
            rot: 90,
            v1: 9.0,
            cell: None,
        });
        edits.wires.push(LevelSolutionWire {
            points: vec![(0, 0), (1, 0)],
        });
        edits.wires.push(LevelSolutionWire {
            points: vec![(0, 1), (1, 1)],
        });
        assert_eq!(first_issue_message(&level, &edits), None);

        // Short the battery directly -> short circuit diagnostic.
        edits.wires.push(LevelSolutionWire {
            points: vec![(0, 0), (0, 1)],
        });
        let msg = first_issue_message(&level, &edits).expect("short circuit issue");
        assert!(msg.contains("Short Circuit"), "unexpected msg: {msg}");
    }

    /// `build_board_view` constructs a 3D view with one circuit part per wire
    /// segment, fixed part, and placed part.
    #[test]
    fn build_board_view_includes_wires_fixed_and_edits() {
        let mut level = empty_level();
        level.fixed_parts.push(LevelFixedPart {
            kind: PartKind::Battery,
            x: 0,
            y: 0,
            rot: 90,
            v1: 9.0,
            v2: 0.0,
            cell: None,
        });
        let edits = BoardEdits {
            wires: vec![LevelSolutionWire {
                points: vec![(0, 0), (1, 0)],
            }],
            parts: vec![LevelSolutionPart {
                kind: PartKind::Bulb,
                x: 1,
                y: 0,
                rot: 90,
                v1: 9.0,
                cell: None,
            }],
        };

        let view = build_board_view(&level, &edits);
        assert_eq!(view.circuit().parts().len(), 3);
    }

    /// `first_issue_message` prioritizes `BatteryDrained` ahead of secondary
    /// `FloatingNode` diagnostics when a flat cell sits in a closed loop, and
    /// clears the issue once a fresh cell replaces the fixed flat cell.
    #[test]
    fn first_issue_message_prioritizes_battery_drained_and_clears_after_swap() {
        let level = simbiguity_circuits_puzzle::level_format::load_level("9").expect("level 9");
        let empty = BoardEdits {
            wires: Vec::new(),
            parts: Vec::new(),
        };
        let msg = first_issue_message(&level, &empty).expect("drained issue expected");
        assert!(
            msg.contains("Battery drained"),
            "expected Battery drained message, got: {msg}"
        );

        let solved = BoardEdits {
            wires: level.solution_wires.clone(),
            parts: level.solution_parts.clone(),
        };
        assert_eq!(first_issue_message(&level, &solved), None);
    }

    /// Replacing a fixed battery at `(0, 0)` keeps `build_board_view` and
    /// `board_part_cell` component indices aligned without duplicating the
    /// fixed battery.
    #[test]
    fn board_part_cell_and_build_board_view_skip_replaced_fixed_battery() {
        let level = simbiguity_circuits_puzzle::level_format::load_level("9").expect("level 9");
        let edits = BoardEdits {
            wires: level.solution_wires.clone(),
            parts: level.solution_parts.clone(),
        };
        let view = build_board_view(&level, &edits);
        // Level 9 has 4 fixed parts; replacing the fixed battery at (0, 0) keeps 4 total parts.
        assert_eq!(view.circuit().parts().len(), 4);
        // The replaced fixed battery is skipped, so the placed battery at (0, 0) lands at index 3.
        assert_eq!(board_part_cell(&level.fixed_parts, &edits, 3), Some((0, 0)));
        assert_eq!(board_part_cell(&level.fixed_parts, &edits, 4), None);
    }
}
