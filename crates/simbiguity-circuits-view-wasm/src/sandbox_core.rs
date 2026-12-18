//! Pure sandbox board helpers: empty level construction, 3D view building,
//! default part values, issue diagnostics, cell lookup, and component
//! electrical readouts. Kept separate from [`crate::sandbox`] so the
//! `extern "C"` bridge stays thin and every calculation is directly testable.

use crate::part_codes::rotation_from_degrees;
use simbiguity_circuits::sim::CircuitSim;
use simbiguity_circuits::{CircuitIssue, ComponentId};
use simbiguity_circuits_puzzle::level_format::Level;
use simbiguity_circuits_puzzle::{PartKind, SandboxSession};
use simbiguity_circuits_view::board_layout::{BoardLayout, PartPlacement, WireRoute};
use simbiguity_circuits_view::CircuitView;
use simbiguity_core::{Seconds, Simulation};
use std::vec::Vec;

/// Component inspection data returned for a sandbox board part or wire segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct PartInfo {
    /// Part kind (wire, battery, switch, bulb, resistor, capacitor, inductor).
    pub(crate) kind: PartKind,
    /// User-configurable primary value (`0.0` for wires and switches).
    pub(crate) v1: f64,
    /// Voltage across the component in volts (`power / current`, or `0.0` when idle).
    pub(crate) voltage: f64,
    /// Current through the component in amps (`0.0` when unsolved or idle).
    pub(crate) current: f64,
}

/// Builds the empty 16 × 12 sandbox level shell (no fixed parts, palette, or goals).
pub(crate) fn sandbox_level() -> Level {
    Level {
        id: "sandbox".into(),
        title: "Sandbox".into(),
        hint: "".into(),
        grid: (16, 12),
        fixed_parts: Vec::new(),
        palette: Vec::new(),
        goals: Vec::new(),
        solution_wires: Vec::new(),
        solution_parts: Vec::new(),
    }
}

/// Returns the default primary parameter `v1` for a newly placed sandbox part.
pub(crate) fn default_part_value(kind: PartKind) -> f64 {
    match kind {
        PartKind::Battery | PartKind::Bulb => 9.0,
        PartKind::Resistor => 100.0,
        PartKind::Capacitor | PartKind::Inductor => 0.01,
        PartKind::Switch | PartKind::Wire => 0.0,
    }
}

/// Builds the 3D [`CircuitView`] for a sandbox session's current edits,
/// falling back to the default hello view if layout validation refuses it.
pub(crate) fn build_sandbox_view(session: &SandboxSession) -> CircuitView {
    let level = sandbox_level();
    let circuit = simbiguity_circuits_puzzle::build_circuit(&level, &session.edits);
    let mut parts = Vec::new();
    let mut wires = Vec::new();
    let mut cid = 0usize;

    for w in &session.edits.wires {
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

    for p in &session.edits.parts {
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

/// Evaluates the sandbox board's first circuit diagnostic message, if any.
pub(crate) fn sandbox_issue_message(session: &SandboxSession) -> Option<&'static str> {
    let level = sandbox_level();
    let circuit = simbiguity_circuits_puzzle::build_circuit(&level, &session.edits);
    let mut sim = CircuitSim::new(circuit);
    sim.step(Seconds(0.01));
    let state = sim.state();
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

/// Finds the board grid cell `(x, z)` for 0-based component index `target_cid`.
pub(crate) fn part_cell(session: &SandboxSession, target_cid: usize) -> Option<(i32, i32)> {
    let mut cid = 0usize;
    for w in &session.edits.wires {
        for i in 0..w.points.len().saturating_sub(1) {
            if cid == target_cid {
                return Some((w.points[i].0, w.points[i].1));
            }
            cid += 1;
        }
    }
    for p in &session.edits.parts {
        if cid == target_cid {
            return Some((p.x, p.y));
        }
        cid += 1;
    }
    None
}

/// Looks up `(kind, v1)` for 0-based component index `target_cid` in `session.edits`.
pub(crate) fn part_kind_and_value(
    session: &SandboxSession,
    target_cid: usize,
) -> Option<(PartKind, f64)> {
    let mut cid = 0usize;
    for w in &session.edits.wires {
        for _i in 0..w.points.len().saturating_sub(1) {
            if cid == target_cid {
                return Some((PartKind::Wire, 0.0));
            }
            cid += 1;
        }
    }
    for p in &session.edits.parts {
        if cid == target_cid {
            return Some((p.kind, p.v1));
        }
        cid += 1;
    }
    None
}

/// Reads `(voltage, current)` for 0-based component index `target_cid` from
/// `session.sim`, returning `(0.0, 0.0)` when unsolved, idle, or out of range.
pub(crate) fn part_electrical(session: &SandboxSession, target_cid: usize) -> (f64, f64) {
    if target_cid >= session.sim.circuit().parts().len() {
        return (0.0, 0.0);
    }
    let Some(sol) = session.sim.state().solution() else {
        return (0.0, 0.0);
    };
    let c_id = ComponentId::from_index(target_cid);
    let current = sol.current(c_id);
    let voltage = if current.abs() > 1e-9 {
        sol.power(c_id) / current
    } else {
        0.0
    };
    (voltage, current)
}

/// Combines metadata lookup and live simulation readouts for 0-based
/// component index `target_cid`.
pub(crate) fn part_info(session: &SandboxSession, target_cid: usize) -> Option<PartInfo> {
    let (kind, v1) = part_kind_and_value(session, target_cid)?;
    let (voltage, current) = part_electrical(session, target_cid);
    Some(PartInfo {
        kind,
        v1,
        voltage,
        current,
    })
}
