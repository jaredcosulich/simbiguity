//! Turning a puzzle level and the player's board edits into a simulator
//! [`Circuit`].

use crate::level_format::{CellSpec, Level, LevelFixedPart, LevelSolutionPart, LevelSolutionWire};
use crate::PartKind;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use simbiguity_circuits::{Circuit, Component, NodeId};

/// Everything the player has added to the board: the wires they drew and the
/// parts they placed. This is what undo/redo saves and restores.
#[derive(Debug, Clone, PartialEq)]
pub struct BoardEdits {
    /// The wires the player drew.
    pub wires: Vec<LevelSolutionWire>,
    /// The parts the player placed.
    pub parts: Vec<LevelSolutionPart>,
}

/// True when a fixed battery has been swapped out by a player-placed battery
/// sitting on the same grid cell `(x, y)`.
pub fn is_fixed_part_replaced(fixed: &LevelFixedPart, edits: &BoardEdits) -> bool {
    fixed.kind == PartKind::Battery
        && edits
            .parts
            .iter()
            .any(|e| e.kind == PartKind::Battery && e.x == fixed.x && e.y == fixed.y)
}

/// Builds a simulator [`Circuit`] from a level's fixed parts plus the player's edits.
///
/// Every grid point touched becomes one circuit node, so anything that meets at
/// the same point is connected. Each part runs from its `(x, y)` point to the
/// neighbouring point its rotation faces. Components are added in this order:
/// wire segments, then fixed parts (excluding any fixed battery swapped out by
/// a placed battery at the same grid cell), then placed parts.
pub fn build_circuit(level: &Level, edits: &BoardEdits) -> Circuit {
    let mut c = Circuit::new();
    let mut nodes = BTreeMap::new();

    // Explicit return types needed for mut borrow closures.
    fn get_node(
        x: i32,
        y: i32,
        c: &mut Circuit,
        nodes: &mut BTreeMap<(i32, i32), NodeId>,
    ) -> NodeId {
        if let Some(&n) = nodes.get(&(x, y)) {
            n
        } else {
            let n = c.node();
            nodes.insert((x, y), n);
            n
        }
    }

    for w in &edits.wires {
        for i in 0..w.points.len().saturating_sub(1) {
            let (x1, y1) = w.points[i];
            let (x2, y2) = w.points[i + 1];
            let n1 = get_node(x1, y1, &mut c, &mut nodes);
            let n2 = get_node(x2, y2, &mut c, &mut nodes);
            c.connect(n1, n2);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_part(
        c: &mut Circuit,
        kind: PartKind,
        x: i32,
        y: i32,
        rot: i32,
        v1: f64,
        v2: f64,
        cell: Option<CellSpec>,
        nodes: &mut BTreeMap<(i32, i32), NodeId>,
    ) {
        let (dx, dy) = match rot {
            0 => (1, 0),
            90 => (0, 1),
            180 => (-1, 0),
            270 => (0, -1),
            _ => (1, 0),
        };
        let n1 = get_node(x, y, c, nodes);
        let n2 = get_node(x + dx, y + dy, c, nodes);
        match kind {
            PartKind::Battery => {
                if let Some(spec) = cell {
                    if (spec.soc - 1.0).abs() == 0.0 {
                        c.add_cell(n1, n2, spec.chemistry, spec.capacity_ah);
                    } else {
                        c.add(
                            Component::cell(spec.chemistry, spec.capacity_ah, spec.soc),
                            n1,
                            n2,
                        );
                    }
                } else {
                    c.add_battery(n1, n2, v1);
                }
            }
            PartKind::Resistor => {
                c.add_resistor(n1, n2, v1);
            }
            PartKind::Bulb => {
                c.add_bulb(n1, n2, v1, if v2 <= 0.0 { 3.0 } else { v2 });
            }
            PartKind::Switch => {
                c.add_switch(n1, n2, v1 > 0.5);
            }
            PartKind::Capacitor => {
                c.add_capacitor(n1, n2, v1);
            }
            PartKind::Inductor => {
                c.add_inductor(n1, n2, v1);
            }
            PartKind::Wire => {
                c.connect(n1, n2);
            }
        }
    }

    for p in &level.fixed_parts {
        if is_fixed_part_replaced(p, edits) {
            continue;
        }
        add_part(
            &mut c, p.kind, p.x, p.y, p.rot, p.v1, p.v2, p.cell, &mut nodes,
        );
    }
    for p in &edits.parts {
        add_part(
            &mut c, p.kind, p.x, p.y, p.rot, p.v1, 0.0, p.cell, &mut nodes,
        );
    }

    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_circuits::Chemistry;

    /// `is_fixed_part_replaced` returns true only when a fixed battery shares
    /// its grid cell with a player-placed battery.
    #[test]
    fn is_fixed_part_replaced_matches_same_cell_battery_only() {
        let fixed_bat = LevelFixedPart {
            kind: PartKind::Battery,
            x: 0,
            y: 0,
            rot: 0,
            v1: 1.5,
            v2: 0.0,
            cell: Some(CellSpec {
                chemistry: Chemistry::AlkalineAa,
                capacity_ah: 1.2,
                soc: 0.0,
            }),
        };
        let fixed_bulb = LevelFixedPart {
            kind: PartKind::Bulb,
            x: 0,
            y: 0,
            rot: 0,
            v1: 1.5,
            v2: 0.75,
            cell: None,
        };

        let empty = BoardEdits {
            wires: Vec::new(),
            parts: Vec::new(),
        };
        assert!(!is_fixed_part_replaced(&fixed_bat, &empty));

        let other_cell = BoardEdits {
            wires: Vec::new(),
            parts: alloc::vec![LevelSolutionPart {
                kind: PartKind::Battery,
                x: 2,
                y: 0,
                rot: 0,
                v1: 1.5,
                cell: None,
            }],
        };
        assert!(!is_fixed_part_replaced(&fixed_bat, &other_cell));

        let non_battery_edit = BoardEdits {
            wires: Vec::new(),
            parts: alloc::vec![LevelSolutionPart {
                kind: PartKind::Switch,
                x: 0,
                y: 0,
                rot: 0,
                v1: 1.0,
                cell: None,
            }],
        };
        assert!(!is_fixed_part_replaced(&fixed_bat, &non_battery_edit));

        let same_cell_battery = BoardEdits {
            wires: Vec::new(),
            parts: alloc::vec![LevelSolutionPart {
                kind: PartKind::Battery,
                x: 0,
                y: 0,
                rot: 0,
                v1: 1.5,
                cell: Some(CellSpec {
                    chemistry: Chemistry::AlkalineAa,
                    capacity_ah: 1.2,
                    soc: 1.0,
                }),
            }],
        };
        assert!(is_fixed_part_replaced(&fixed_bat, &same_cell_battery));
        assert!(!is_fixed_part_replaced(&fixed_bulb, &same_cell_battery));
    }
}
