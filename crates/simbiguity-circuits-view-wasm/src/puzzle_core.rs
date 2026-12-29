//! Pure puzzle board helpers: 3D view building, goal parsing and formatting,
//! share-wire decoding, error-message mapping, edit removal, and cell lookup.
//! Kept separate from [`crate::puzzle`] so the `extern "C"` bridge stays thin
//! and every calculation is directly unit-testable.

use crate::board_core;
use simbiguity_circuits::sim::CircuitSim;
use simbiguity_circuits_puzzle::level_format::LevelSolutionWire;
use simbiguity_circuits_puzzle::share::ShareError;
use simbiguity_circuits_puzzle::{CircuitGoal, IssueKind, PartKind, PuzzleSession};
use simbiguity_circuits_view::CircuitView;
use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_puzzle::Goal;
use std::string::String;
use std::vec::Vec;

/// Builds the 3D [`CircuitView`] for a puzzle session's level and edits.
pub(crate) fn build_puzzle_view(session: &PuzzleSession) -> CircuitView {
    board_core::build_board_view(&session.level, &session.edits)
}

/// Evaluates the puzzle board's first circuit diagnostic message, if any.
pub(crate) fn puzzle_issue_message(session: &PuzzleSession) -> Option<&'static str> {
    board_core::first_issue_message(&session.level, &session.edits)
}

/// Finds the board grid cell `(x, z)` for 0-based component index `target_cid`.
pub(crate) fn puzzle_part_cell(session: &PuzzleSession, target_cid: usize) -> Option<(i32, i32)> {
    board_core::board_part_cell(&session.level.fixed_parts, &session.edits, target_cid)
}

/// Maps a 0-based built-in level index (`0..9`) to its level id string (`"1"`..`"9"`).
pub(crate) fn level_id_from_index(i: u32) -> Option<&'static str> {
    match i {
        0 => Some("1"),
        1 => Some("2"),
        2 => Some("3"),
        3 => Some("4"),
        4 => Some("5"),
        5 => Some("6"),
        6 => Some("7"),
        7 => Some("8"),
        8 => Some("9"),
        _ => None,
    }
}

/// Removes the player's part at `(x, z)`, or else a wire touching it, pushing
/// an undo snapshot if anything was removed. Returns `true` when modified.
pub(crate) fn remove_at(session: &mut PuzzleSession, x: i32, z: i32) -> bool {
    let snap = session.snapshot();
    let mut changed = false;

    if let Some(pos) = session
        .edits
        .parts
        .iter()
        .position(|p| p.x == x && p.y == z)
    {
        session.edits.parts.remove(pos);
        changed = true;
    } else if let Some(pos) = session.edits.wires.iter().position(|w| {
        w.points.contains(&(x, z))
            || w.points.contains(&(x - 1, z))
            || w.points.contains(&(x, z - 1))
    }) {
        session.edits.wires.remove(pos);
        changed = true;
    }

    if changed {
        session.stack.push(snap);
    }
    changed
}

/// Parses a level goal line (such as `"lit_bulbs 1"` or `"no_issue short_circuit"`).
pub(crate) fn parse_goal(s: &str) -> Option<CircuitGoal> {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.is_empty() {
        return None;
    }
    match parts[0] {
        "lit_bulbs" => {
            let n = parts.get(1)?.parse().ok()?;
            Some(CircuitGoal::LitBulbs(n))
        }
        "no_issue" => {
            let kind = match *parts.get(1)? {
                "short_circuit" => IssueKind::ShortCircuit,
                "bulb_blown" => IssueKind::BulbBlown,
                "invalid_value" => IssueKind::InvalidValue,
                "battery_loop" => IssueKind::VoltageSourceLoop,
                "battery_drained" => IssueKind::BatteryDrained,
                _ => return None,
            };
            Some(CircuitGoal::NoIssue(kind))
        }
        "part_budget" => {
            let kind = match *parts.get(1)? {
                "wire" => PartKind::Wire,
                _ => return None,
            };
            let n = parts.get(2)?.parse().ok()?;
            Some(CircuitGoal::PartBudget { kind, max: n })
        }
        _ => None,
    }
}

/// Formats a level goal line as a human-friendly sentence for the UI.
pub(crate) fn format_goal(s: &str) -> String {
    let parts: Vec<&str> = s.split_whitespace().collect();
    if parts.is_empty() {
        return String::new();
    }
    match parts[0] {
        "lit_bulbs" => {
            let count = *parts.get(1).unwrap_or(&"0");
            let mut out = String::from("Light ");
            out.push_str(count);
            out.push_str(if count == "1" { " bulb" } else { " bulbs" });
            out
        }
        "no_issue" => match *parts.get(1).unwrap_or(&"") {
            "short_circuit" => "No short circuits".into(),
            "bulb_blown" => "No blown bulbs".into(),
            "battery_drained" => "No drained battery".into(),
            other => {
                let mut out = String::from("No ");
                out.push_str(if other.is_empty() { "issue" } else { other });
                out
            }
        },
        "part_budget" => {
            let mut out = String::from("Use at most ");
            out.push_str(parts.get(2).unwrap_or(&"0"));
            out.push(' ');
            out.push_str(parts.get(1).unwrap_or(&"parts"));
            out
        }
        _ => s.into(),
    }
}

/// Simulates `session` for 0.1 s (ten 0.01 s steps) and returns whether
/// `goal_text` is satisfied.
pub(crate) fn goal_met(session: &PuzzleSession, goal_text: &str) -> bool {
    let Some(goal) = parse_goal(goal_text) else {
        return false;
    };
    let circuit = simbiguity_circuits_puzzle::build_circuit(&session.level, &session.edits);
    let mut sim = CircuitSim::new(circuit);
    for _ in 0..10 {
        sim.step(Seconds(0.01));
    }
    goal.check(&sim)
}

/// Decodes raw share-attempt bytes (`[x, y, ..., 255]` wire sequences) into
/// [`LevelSolutionWire`] entries.
pub(crate) fn decode_attempt_wires(data: &[u8]) -> Vec<LevelSolutionWire> {
    let mut wires = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let mut w = LevelSolutionWire { points: Vec::new() };
        while i < data.len() && data[i] != 255 {
            if i + 1 < data.len() {
                w.points.push((data[i] as i32, data[i + 1] as i32));
            }
            i += 2;
        }
        if !w.points.is_empty() {
            wires.push(w);
        }
        i += 1; // skip 255
    }
    wires
}

/// Translates a [`ShareError`] into a user-facing diagnostic message.
pub(crate) fn share_error_message(err: ShareError) -> &'static str {
    match err {
        ShareError::BadCharacter => "Bad character in share link.",
        ShareError::TooShort => "Share link is too short.",
        ShareError::UnknownVersion => "Unknown share link version.",
        ShareError::CrcMismatch => "Share link is corrupted.",
        ShareError::LevelMismatch => "Share link is for a different level.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_circuits_puzzle::level_format::{load_level, LevelSolutionPart};

    /// `parse_goal` parses every supported goal variant and rejects empty,
    /// malformed, or unknown goal strings.
    #[test]
    fn parse_goal_handles_valid_and_invalid_strings() {
        assert_eq!(parse_goal("lit_bulbs 2"), Some(CircuitGoal::LitBulbs(2)));
        assert_eq!(
            parse_goal("no_issue short_circuit"),
            Some(CircuitGoal::NoIssue(IssueKind::ShortCircuit))
        );
        assert_eq!(
            parse_goal("no_issue bulb_blown"),
            Some(CircuitGoal::NoIssue(IssueKind::BulbBlown))
        );
        assert_eq!(
            parse_goal("no_issue invalid_value"),
            Some(CircuitGoal::NoIssue(IssueKind::InvalidValue))
        );
        assert_eq!(
            parse_goal("no_issue battery_loop"),
            Some(CircuitGoal::NoIssue(IssueKind::VoltageSourceLoop))
        );
        assert_eq!(
            parse_goal("no_issue battery_drained"),
            Some(CircuitGoal::NoIssue(IssueKind::BatteryDrained))
        );
        assert_eq!(
            parse_goal("part_budget wire 4"),
            Some(CircuitGoal::PartBudget {
                kind: PartKind::Wire,
                max: 4,
            })
        );

        assert_eq!(parse_goal(""), None);
        assert_eq!(parse_goal("lit_bulbs nope"), None);
        assert_eq!(parse_goal("no_issue unknown"), None);
        assert_eq!(parse_goal("part_budget resistor 2"), None);
        assert_eq!(parse_goal("unknown_goal 1"), None);
    }

    /// `format_goal` produces singular/plural sentences for bulb counts,
    /// friendly labels for issue/budget goals, and preserves unknown text.
    #[test]
    fn format_goal_produces_friendly_copy() {
        assert_eq!(format_goal("lit_bulbs 1"), "Light 1 bulb");
        assert_eq!(format_goal("lit_bulbs 3"), "Light 3 bulbs");
        assert_eq!(format_goal("no_issue short_circuit"), "No short circuits");
        assert_eq!(format_goal("no_issue bulb_blown"), "No blown bulbs");
        assert_eq!(
            format_goal("no_issue battery_drained"),
            "No drained battery"
        );
        assert_eq!(format_goal("no_issue battery_loop"), "No battery_loop");
        assert_eq!(format_goal("no_issue"), "No issue");
        assert_eq!(format_goal("part_budget wire 5"), "Use at most 5 wire");
        assert_eq!(format_goal(""), "");
        assert_eq!(format_goal("custom goal"), "custom goal");
    }

    /// `decode_attempt_wires` unpacks 255-delimited coordinate pairs into wire
    /// paths and safely ignores empty segments or trailing odd bytes.
    #[test]
    fn decode_attempt_wires_parses_polylines_and_handles_edge_bytes() {
        assert!(decode_attempt_wires(&[]).is_empty());
        assert!(decode_attempt_wires(&[255, 255]).is_empty());
        assert!(decode_attempt_wires(&[7]).is_empty());

        let decoded = decode_attempt_wires(&[1, 2, 3, 2, 255, 4, 5, 4, 6, 255]);
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded[0].points, vec![(1, 2), (3, 2)]);
        assert_eq!(decoded[1].points, vec![(4, 5), (4, 6)]);
    }

    /// `share_error_message` maps every `ShareError` variant to a distinct,
    /// non-empty user-facing message.
    #[test]
    fn share_error_message_covers_all_variants() {
        let msgs = [
            share_error_message(ShareError::BadCharacter),
            share_error_message(ShareError::TooShort),
            share_error_message(ShareError::UnknownVersion),
            share_error_message(ShareError::CrcMismatch),
            share_error_message(ShareError::LevelMismatch),
        ];
        for msg in msgs {
            assert!(!msg.is_empty());
        }
        assert!(msgs[0].contains("Bad character"));
        assert!(msgs[1].contains("too short"));
        assert!(msgs[2].contains("version"));
        assert!(msgs[3].contains("corrupted"));
        assert!(msgs[4].contains("different level"));
    }

    /// `level_id_from_index` maps indices 0..9 to `"1"`..`"9"` and returns
    /// `None` for out-of-range indices.
    #[test]
    fn level_id_from_index_maps_eight_levels() {
        for i in 0..9 {
            assert_eq!(level_id_from_index(i), Some(format!("{}", i + 1).as_str()));
        }
        assert_eq!(level_id_from_index(9), None);
        assert_eq!(level_id_from_index(99), None);
    }

    /// `remove_at`, `build_puzzle_view`, `puzzle_issue_message`,
    /// `puzzle_part_cell`, and `goal_met` operate accurately on a loaded
    /// built-in puzzle session.
    #[test]
    fn puzzle_session_helpers_work_on_level_one() {
        let level = load_level("1").expect("level 1 exists");
        let mut session = PuzzleSession::new(level);

        // Unfinished level 1 has an issue and does not meet its first goal.
        assert!(puzzle_issue_message(&session).is_some());
        assert!(!goal_met(&session, "lit_bulbs 1"));
        assert!(!goal_met(&session, "unparseable_goal"));
        let base_view = build_puzzle_view(&session);
        assert!(!base_view.circuit().parts().is_empty());
        assert!(puzzle_part_cell(&session, 0).is_some());
        assert_eq!(puzzle_part_cell(&session, 999), None);

        // Removing at an empty cell returns false; placing and removing a part
        // or wire returns true and records undo history.
        assert!(!remove_at(&mut session, 15, 15));
        session.edits.parts.push(LevelSolutionPart {
            kind: PartKind::Switch,
            x: 3,
            y: 3,
            rot: 0,
            v1: 0.0,
            cell: None,
        });
        assert!(remove_at(&mut session, 3, 3));
        assert!(session.edits.parts.is_empty());

        session.place(LevelSolutionWire {
            points: vec![(2, 2), (3, 2)],
        });
        assert!(remove_at(&mut session, 2, 2));
        assert!(session.edits.wires.is_empty());

        // Apply reference solution wires -> level 1 goal is met!
        session.edits.wires = session.level.solution_wires.clone();
        assert!(goal_met(&session, &session.level.goals[0]));
    }

    /// Level 9 fails both `lit_bulbs 1` and `no_issue battery_drained` until
    /// a fresh battery cell replaces the fixed flat cell at `(0, 0)`.
    #[test]
    fn level_nine_goals_fail_until_fresh_cell_is_swapped() {
        let level = load_level("9").expect("level 9 exists");
        let mut session = PuzzleSession::new(level);

        assert!(!goal_met(&session, "lit_bulbs 1"));
        assert!(!goal_met(&session, "no_issue battery_drained"));
        let msg = puzzle_issue_message(&session).expect("drained diagnostic");
        assert!(msg.contains("Battery drained"));

        let fresh = session.level.palette_battery_cell().expect("palette cell");
        session.edits.parts.push(LevelSolutionPart {
            kind: PartKind::Battery,
            x: 0,
            y: 0,
            rot: 0,
            v1: 1.5,
            cell: Some(fresh),
        });

        assert!(goal_met(&session, "lit_bulbs 1"));
        assert!(goal_met(&session, "no_issue battery_drained"));
        assert_eq!(puzzle_issue_message(&session), None);
    }
}
