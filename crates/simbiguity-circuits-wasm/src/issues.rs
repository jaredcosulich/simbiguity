//! How a [`CircuitIssue`] crosses the bridge: a kind code and a part id.

use simbiguity_circuits::CircuitIssue;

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

#[cfg(test)]
mod tests {
    extern crate alloc;
    use super::*;
    use alloc::string::String;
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
}
