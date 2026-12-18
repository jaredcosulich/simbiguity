//! How a [`CircuitIssue`] crosses the bridge: a kind code and a part id.

use crate::slot;
use simbiguity_circuits::CircuitIssue;
use std::string::String;

/// The number JS reads back for an issue's kind: 1 invalid value, 2 short
/// circuit, 3 battery loop, 4 floating node, 5 open circuit, 6 blown bulb,
/// 7 solver failure, 8 inrush, 9 invalid time step, 10 flat battery,
/// 11 charge refused. `site/js/simbiguity.js` maps these to names in
/// `IssueKind`.
pub fn issue_kind_code(issue: &CircuitIssue) -> i32 {
    match issue {
        CircuitIssue::InvalidValue { .. } => 1,
        CircuitIssue::ShortCircuit { .. } => 2,
        CircuitIssue::VoltageSourceLoop { .. } => 3,
        CircuitIssue::FloatingNode { .. } => 4,
        CircuitIssue::OpenCircuit { .. } => 5,
        CircuitIssue::BulbBlown { .. } => 6,
        CircuitIssue::SolverFailure { .. } => 7,
        CircuitIssue::Inrush { .. } => 8,
        CircuitIssue::InvalidTimeStep => 9,
        CircuitIssue::BatteryDrained { .. } => 10,
        CircuitIssue::ChargeRefused { .. } => 11,
    }
}

/// The id of the part an issue points at: a component id, or a node id for
/// a floating node.
pub fn issue_part_index(issue: &CircuitIssue) -> u32 {
    (match issue {
        CircuitIssue::SolverFailure { .. } => 0,
        CircuitIssue::InvalidValue { component } => component.index(),
        CircuitIssue::ShortCircuit { battery, .. }
        | CircuitIssue::VoltageSourceLoop { battery }
        | CircuitIssue::OpenCircuit { battery }
        | CircuitIssue::BatteryDrained { battery }
        | CircuitIssue::ChargeRefused { battery } => battery.index(),
        CircuitIssue::FloatingNode { node } => node.index(),
        CircuitIssue::BulbBlown { bulb } => bulb.index(),
        CircuitIssue::Inrush { capacitor } => capacitor.index(),
        CircuitIssue::InvalidTimeStep => 0,
    }) as u32
}

/// Formats a [`CircuitIssue`] as a human-readable explanation for JS.
pub(crate) fn issue_message_text(issue: &CircuitIssue) -> String {
    match issue {
        CircuitIssue::SolverFailure { message } => {
            let mut s = String::from("internal solver error: ");
            s.push_str(message);
            s
        }
        CircuitIssue::InvalidValue { component } => slot::fmt_num(
            "component ",
            component.index(),
            " has a value that cannot exist (it must be positive and finite)",
        ),
        CircuitIssue::ShortCircuit {
            battery,
            current: None,
        } => slot::fmt_num(
            "battery ",
            battery.index(),
            " is short-circuited: a wire joins its terminals with no resistance, so the current would be unlimited",
        ),
        CircuitIssue::ShortCircuit {
            battery,
            current: Some(amps),
        } => {
            let mut s = slot::fmt_num(
                "battery ",
                battery.index(),
                " is short-circuited: only its internal resistance limits the current (",
            );
            simbiguity_plot::json::push_fixed(&mut s, *amps, 2);
            s.push_str(" A)");
            s
        }
        CircuitIssue::VoltageSourceLoop { battery } => slot::fmt_num(
            "battery ",
            battery.index(),
            " closes a loop made only of batteries and wires, so the loop's voltages cannot all be true at once",
        ),
        CircuitIssue::FloatingNode { node } => slot::fmt_num(
            "node ",
            node.index(),
            " is in a part of the circuit with no battery, so nothing sets its voltage",
        ),
        CircuitIssue::OpenCircuit { battery } => slot::fmt_num(
            "battery ",
            battery.index(),
            " has no complete loop, so no current flows",
        ),
        CircuitIssue::BulbBlown { bulb } => slot::fmt_num(
            "bulb ",
            bulb.index(),
            " blew: it drew more than 1.5× its rated power",
        ),
        CircuitIssue::Inrush { capacitor } => slot::fmt_num(
            "capacitor ",
            capacitor.index(),
            " is connected directly across an ideal battery, which would cause an infinite inrush current",
        ),
        CircuitIssue::InvalidTimeStep => String::from("the time step must be a positive number"),
        CircuitIssue::BatteryDrained { battery } => slot::fmt_num(
            "battery ",
            battery.index(),
            " is flat: it has used up all its charge, so it pushes no current",
        ),
        CircuitIssue::ChargeRefused { battery } => slot::fmt_num(
            "battery ",
            battery.index(),
            " cannot be recharged, but current is being pushed into it",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_circuits::CircuitIssue;

    /// Bridge monkey tests for solver failure mappings.
    #[test]
    fn issue_kind_code_solver_failure() {
        let issue = CircuitIssue::SolverFailure {
            message: String::from("boom"),
        };
        assert_eq!(issue_kind_code(&issue), 7);
    }

    /// Ensures every type of CircuitIssue maps to a distinct code.
    #[test]
    fn issue_kind_code_distinct_for_all_variants() {
        let mut c = simbiguity_circuits::Circuit::new();
        let n = c.node();
        let comp = c.add_resistor(n, n, 1.0);
        let issues = vec![
            CircuitIssue::InvalidValue { component: comp },
            CircuitIssue::ShortCircuit {
                battery: comp,
                current: None,
            },
            CircuitIssue::VoltageSourceLoop { battery: comp },
            CircuitIssue::FloatingNode { node: n },
            CircuitIssue::OpenCircuit { battery: comp },
            CircuitIssue::BulbBlown { bulb: comp },
            CircuitIssue::SolverFailure {
                message: String::from(""),
            },
            CircuitIssue::Inrush { capacitor: comp },
            CircuitIssue::InvalidTimeStep,
            CircuitIssue::BatteryDrained { battery: comp },
            CircuitIssue::ChargeRefused { battery: comp },
        ];
        let mut codes = vec![];
        for issue in issues {
            let code = issue_kind_code(&issue);
            assert!(!codes.contains(&code), "duplicate code {}", code);
            codes.push(code);
        }
    }

    /// Verifies that solver failures point to part index 0 since they lack a specific component.
    #[test]
    fn issue_part_index_solver_failure() {
        let issue = CircuitIssue::SolverFailure {
            message: String::from("boom"),
        };
        assert_eq!(issue_part_index(&issue), 0);
    }

    /// Verifies `issue_message_text` produces specific, non-empty explanations
    /// for every `CircuitIssue` variant, including finite short-circuit current.
    #[test]
    fn issue_message_text_covers_all_variants() {
        let mut c = simbiguity_circuits::Circuit::new();
        let n = c.node();
        let comp = c.add_resistor(n, n, 1.0);
        let cases = [
            (
                CircuitIssue::SolverFailure {
                    message: String::from("singular"),
                },
                "singular",
            ),
            (CircuitIssue::InvalidValue { component: comp }, "positive"),
            (
                CircuitIssue::ShortCircuit {
                    battery: comp,
                    current: None,
                },
                "unlimited",
            ),
            (
                CircuitIssue::ShortCircuit {
                    battery: comp,
                    current: Some(12.5),
                },
                "12.50 A",
            ),
            (CircuitIssue::VoltageSourceLoop { battery: comp }, "loop"),
            (CircuitIssue::FloatingNode { node: n }, "node 0"),
            (
                CircuitIssue::OpenCircuit { battery: comp },
                "no complete loop",
            ),
            (CircuitIssue::BulbBlown { bulb: comp }, "blew"),
            (CircuitIssue::Inrush { capacitor: comp }, "inrush"),
            (CircuitIssue::InvalidTimeStep, "time step"),
            (CircuitIssue::BatteryDrained { battery: comp }, "flat"),
            (CircuitIssue::ChargeRefused { battery: comp }, "recharged"),
        ];
        for (issue, expected) in cases {
            let text = issue_message_text(&issue);
            assert!(text.contains(expected), "expected {expected:?} in {text:?}");
        }
    }
}
