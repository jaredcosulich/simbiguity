//! Circuit puzzles: levels, goals, undo and share codes, built on top of the
//! `simbiguity-circuits` simulator.
//!
//! A [`level_format::Level`] sets up a board with some fixed parts and a
//! palette of parts the player may add. The player's changes live in
//! [`BoardEdits`]; [`build_circuit`] turns level + edits into a real
//! [`Circuit`], and each [`CircuitGoal`] checks the simulated result (is the
//! bulb lit? is there a short circuit?). [`PuzzleSession`] and
//! [`SandboxSession`] add undo/redo, and [`share`] packs a board into a link.

#![no_std]
#![deny(missing_docs)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

mod board;
mod cell_spec;
pub mod level_format;
mod session;
pub mod share;

pub use board::{build_circuit, is_fixed_part_replaced, BoardEdits};
pub use session::{PuzzleSession, SandboxSession};

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;
use simbiguity_circuits::sim::CircuitSim;
use simbiguity_circuits::{Circuit, CircuitIssue, Component, ComponentId};
use simbiguity_core::Simulation;
use simbiguity_puzzle::Goal;

/// The kind of a [`CircuitIssue`], without its details, so a goal can say
/// "no short circuits" without naming a particular battery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    /// The solver hit an internal problem.
    SolverFailure,
    /// A part has a value that cannot exist (for example zero or negative ohms).
    InvalidValue,
    /// A battery's terminals are joined by wire alone, so a huge current flows.
    ShortCircuit,
    /// Ideal batteries form a closed loop on their own, so the voltages contradict.
    VoltageSourceLoop,
    /// Part of the circuit is not connected to any battery, so its voltages are undefined.
    FloatingNode,
    /// A battery has no complete loop, so no current flows from it.
    OpenCircuit,
    /// A bulb got too much power and its filament broke.
    BulbBlown,
    /// A capacitor sits straight across an ideal battery and would charge instantly.
    Inrush,
    /// The simulation was asked to step by a zero, negative or non-number time.
    InvalidTimeStep,
    /// A battery that runs down has used up all its charge and pushes no current.
    BatteryDrained,
}

impl IssueKind {
    /// True if `issue` is of this kind.
    pub fn matches(&self, issue: &CircuitIssue) -> bool {
        matches!(
            (self, issue),
            (IssueKind::SolverFailure, CircuitIssue::SolverFailure { .. })
                | (IssueKind::InvalidValue, CircuitIssue::InvalidValue { .. })
                | (IssueKind::ShortCircuit, CircuitIssue::ShortCircuit { .. })
                | (
                    IssueKind::VoltageSourceLoop,
                    CircuitIssue::VoltageSourceLoop { .. }
                )
                | (IssueKind::FloatingNode, CircuitIssue::FloatingNode { .. })
                | (IssueKind::OpenCircuit, CircuitIssue::OpenCircuit { .. })
                | (IssueKind::BulbBlown, CircuitIssue::BulbBlown { .. })
                | (IssueKind::Inrush, CircuitIssue::Inrush { .. })
                | (IssueKind::InvalidTimeStep, CircuitIssue::InvalidTimeStep)
                | (
                    IssueKind::BatteryDrained,
                    CircuitIssue::BatteryDrained { .. }
                )
        )
    }
}

/// The kinds of part a player can see or place on a puzzle board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    /// A source of voltage (volts) that pushes current around a loop.
    Battery,
    /// A part that resists current; its value is in ohms.
    Resistor,
    /// A light bulb, rated in volts and watts; it glows when enough power flows through it.
    Bulb,
    /// A switch that either joins its two terminals (closed) or breaks the loop (open).
    Switch,
    /// A capacitor, which stores charge; its value is in farads.
    Capacitor,
    /// An inductor, a coil that resists changes in current; its value is in henries.
    Inductor,
    /// A plain wire joining two grid points.
    Wire,
}

impl PartKind {
    /// True if the simulator component `comp` is this kind of part.
    pub fn matches_component(&self, comp: &Component) -> bool {
        matches!(
            (self, comp),
            (PartKind::Battery, Component::Battery { .. })
                | (PartKind::Resistor, Component::Resistor { .. })
                | (PartKind::Bulb, Component::Bulb { .. })
                | (PartKind::Switch, Component::Switch { .. })
                | (PartKind::Capacitor, Component::Capacitor { .. })
                | (PartKind::Inductor, Component::Inductor { .. })
                | (PartKind::Wire, Component::Wire)
        )
    }
}

/// Something the player's circuit must achieve to solve a level.
///
/// "Brightness" here is a bulb's power divided by its rated power, so 1.0 is
/// full brightness; a bulb counts as lit at 0.05 (5%) or more.
#[derive(Debug, Clone, PartialEq)]
pub enum CircuitGoal {
    /// At least this many bulbs are lit.
    LitBulbs(usize),
    /// One bulb's brightness lies between `min` and `max` (inclusive).
    BulbBrightness {
        /// Which bulb, counting only bulbs, from 0 in the order they were added.
        bulb: usize,
        /// The lowest allowed brightness (power / rated power).
        min: f64,
        /// The highest allowed brightness (power / rated power).
        max: f64,
    },
    /// A switch controls the lights: with it open exactly `open_lit` bulbs are lit,
    /// and with it closed exactly `closed_lit` are.
    SwitchStates {
        /// Which switch, counting only switches, from 0 in the order they were added.
        switch_index: usize,
        /// How many bulbs must be lit when the switch is open.
        open_lit: usize,
        /// How many bulbs must be lit when the switch is closed.
        closed_lit: usize,
    },
    /// The circuit must not have any issue of this kind (for example a short circuit).
    NoIssue(IssueKind),
    /// Use no more than `max` parts of one kind, to reward a tidy solution.
    PartBudget {
        /// The kind of part being counted.
        kind: PartKind,
        /// The most of that part allowed.
        max: usize,
    },
    /// The current through one component is `amps`, give or take `tolerance`.
    /// Direction is ignored: only the size of the current counts.
    CurrentThrough {
        /// The component whose current is measured.
        component: ComponentId,
        /// The wanted current, in amps.
        amps: f64,
        /// How far off (in amps) the current may be and still pass.
        tolerance: f64,
    },
    /// Every goal in the list must pass.
    All(Vec<CircuitGoal>),
    /// At least one goal in the list must pass.
    Any(Vec<CircuitGoal>),
    /// The inner goal must fail.
    Not(Box<CircuitGoal>),
}

impl CircuitGoal {
    /// Reads a goal from a level file's `goal` text, such as `lit_bulbs 1`,
    /// `no_issue short_circuit`, `part_budget wire 6`, `brightness 0 0.5 1.0`
    /// or `switch_states 0 open:0 closed:1`. Returns `None` if it is not understood.
    pub fn parse(s: &str) -> Option<CircuitGoal> {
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
            "brightness" => {
                let bulb = parts.get(1)?.parse().ok()?;
                let min = parts.get(2)?.parse().ok()?;
                let max = parts.get(3)?.parse().ok()?;
                Some(CircuitGoal::BulbBrightness { bulb, min, max })
            }
            "switch_states" => {
                let switch_index = parts.get(1)?.parse().ok()?;
                let open_str = parts.get(2)?;
                let closed_str = parts.get(3)?;
                if !open_str.starts_with("open:") || !closed_str.starts_with("closed:") {
                    return None;
                }
                let open_lit = open_str[5..].parse().ok()?;
                let closed_lit = closed_str[7..].parse().ok()?;
                Some(CircuitGoal::SwitchStates {
                    switch_index,
                    open_lit,
                    closed_lit,
                })
            }
            _ => None,
        }
    }
}

/// A bulb's brightness: the power it is using (watts) divided by its rated
/// power (watts). 1.0 means as bright as it was designed to be; a 3 W bulb
/// using 0.75 W has brightness 0.25.
pub fn calculate_brightness(watts: f64, rated_power: f64) -> f64 {
    watts.abs() / rated_power
}

/// How many parts of `kind` the circuit contains.
pub fn count_parts_by_kind(circuit: &Circuit, kind: PartKind) -> usize {
    circuit
        .parts()
        .iter()
        .filter(|p| kind.matches_component(&p.component))
        .count()
}

/// True if the size of `current` is within `tolerance` amps of the size of `amps`.
/// Signs are ignored, so current flowing either way counts.
pub fn check_current_tolerance(current: f64, amps: f64, tolerance: f64) -> bool {
    (current.abs() - amps.abs()).abs() <= tolerance
}

impl Goal<CircuitSim> for CircuitGoal {
    fn check(&self, sim: &CircuitSim) -> bool {
        let analysis = sim.state();
        let circuit = sim.circuit();
        match self {
            CircuitGoal::LitBulbs(n) => {
                if let Some(sol) = analysis.solution() {
                    let mut lit = 0;
                    for (i, p) in circuit.parts().iter().enumerate() {
                        if let Component::Bulb { rated_power, .. } = p.component {
                            let cid = ComponentId::from_index(i);
                            let watts = sol.power(cid);
                            let brightness = calculate_brightness(watts, rated_power);
                            if brightness >= 0.05 {
                                lit += 1;
                            }
                        }
                    }
                    lit >= *n
                } else {
                    false
                }
            }
            CircuitGoal::BulbBrightness { bulb, min, max } => {
                if let Some(sol) = analysis.solution() {
                    let mut b_count = 0;
                    for (i, p) in circuit.parts().iter().enumerate() {
                        if let Component::Bulb { rated_power, .. } = p.component {
                            if b_count == *bulb {
                                let cid = ComponentId::from_index(i);
                                let watts = sol.power(cid);
                                let brightness = calculate_brightness(watts, rated_power);
                                return brightness >= *min && brightness <= *max;
                            }
                            b_count += 1;
                        }
                    }
                }
                false
            }
            CircuitGoal::SwitchStates {
                switch_index,
                open_lit,
                closed_lit,
            } => {
                let mut switch_count = 0;
                let mut target_cid = None;
                for (i, p) in circuit.parts().iter().enumerate() {
                    if matches!(p.component, Component::Switch { .. }) {
                        if switch_count == *switch_index {
                            target_cid = Some(ComponentId::from_index(i));
                            break;
                        }
                        switch_count += 1;
                    }
                }
                if let Some(cid) = target_cid {
                    let count_lit = |closed_state: bool| -> usize {
                        let mut c_mod = circuit.clone();
                        if let Component::Switch { closed } = c_mod.component_mut(cid) {
                            *closed = closed_state;
                        }
                        let mut sim_mod = CircuitSim::new(c_mod);
                        for _ in 0..10 {
                            sim_mod.step(simbiguity_core::Seconds(0.01));
                        }
                        let mut lit = 0;
                        if let Some(sol) = sim_mod.state().solution() {
                            for (j, p) in sim_mod.circuit().parts().iter().enumerate() {
                                if let Component::Bulb { rated_power, .. } = p.component {
                                    let bcid = ComponentId::from_index(j);
                                    let watts = sol.power(bcid);
                                    if calculate_brightness(watts, rated_power) >= 0.05 {
                                        lit += 1;
                                    }
                                }
                            }
                        }
                        lit
                    };
                    count_lit(false) == *open_lit && count_lit(true) == *closed_lit
                } else {
                    false
                }
            }
            CircuitGoal::NoIssue(kind) => !analysis.issues().iter().any(|i| kind.matches(i)),
            CircuitGoal::PartBudget { kind, max } => count_parts_by_kind(circuit, *kind) <= *max,
            CircuitGoal::CurrentThrough {
                component,
                amps,
                tolerance,
            } => {
                if let Some(sol) = analysis.solution() {
                    check_current_tolerance(sol.current(*component), *amps, *tolerance)
                } else {
                    false
                }
            }
            CircuitGoal::All(goals) => goals.iter().all(|g| g.check(sim)),
            CircuitGoal::Any(goals) => goals.iter().any(|g| g.check(sim)),
            CircuitGoal::Not(goal) => !goal.check(sim),
        }
    }
}

#[cfg(test)]
mod tests {
    /// Every shipped level is solvable, and none is solved by doing nothing.
    /// Each of the 9 levels is built with its reference solution and run for
    /// 0.1 s, and every goal must pass; the same level with an empty board must
    /// fail at least one goal. A level that broke either way would be
    /// impossible or trivial for a player.
    #[test]
    fn every_level_reference_solution_meets_all_its_goals() {
        for level_id in 1..=9 {
            let level_id_str = i32::to_string(&level_id);
            let level = crate::level_format::load_level(&level_id_str)
                .unwrap_or_else(|_| panic!("Failed to load level {}", level_id_str));

            let edits = BoardEdits {
                wires: level.solution_wires.clone(),
                parts: level.solution_parts.clone(),
            };

            let c = build_circuit(&level, &edits);
            let mut sim = CircuitSim::new(c);

            for _ in 0..10 {
                sim.step(simbiguity_core::Seconds(0.01));
            }

            for goal_str in &level.goals {
                let goal = CircuitGoal::parse(goal_str).expect("Failed to parse goal");
                assert!(
                    goal.check(&sim),
                    "Level {} failed goal {:?}",
                    level_id,
                    goal
                );
            }

            let empty_edits = BoardEdits {
                wires: Vec::new(),
                parts: Vec::new(),
            };
            let c_empty = build_circuit(&level, &empty_edits);
            let mut sim_empty = CircuitSim::new(c_empty);
            for _ in 0..10 {
                sim_empty.step(simbiguity_core::Seconds(0.01));
            }
            let any_failed = level.goals.iter().any(|g_str| {
                let goal = CircuitGoal::parse(g_str).unwrap();
                !goal.check(&sim_empty)
            });
            assert!(
                any_failed,
                "Level {} empty board should fail at least one goal",
                level_id
            );
        }
    }

    /// The board becomes a real circuit: a level's fixed parts plus the
    /// player's edits are both turned into components. One fixed 9 V battery
    /// and one placed wire give a circuit with exactly one battery and one
    /// wire, so nothing the player drew is lost or duplicated.
    #[test]
    fn test_build_circuit() {
        use crate::level_format::{Level, LevelFixedPart};
        let level = Level {
            id: "test".into(),
            title: "".into(),
            hint: "".into(),
            grid: (10, 10),
            fixed_parts: alloc::vec![LevelFixedPart {
                kind: PartKind::Battery,
                x: 0,
                y: 0,
                rot: 0,
                v1: 9.0,
                v2: 0.0,
                cell: None,
            }],
            palette: alloc::vec![],
            palette_cells: alloc::vec![],
            goals: alloc::vec![],
            solution_wires: alloc::vec![],
            solution_parts: alloc::vec![],
        };
        let edits = BoardEdits {
            wires: alloc::vec![crate::level_format::LevelSolutionWire {
                points: alloc::vec![(0, 0), (1, 0)],
            }],
            parts: alloc::vec![],
        };
        let c = build_circuit(&level, &edits);
        assert_eq!(count_parts_by_kind(&c, PartKind::Battery), 1);
        assert_eq!(count_parts_by_kind(&c, PartKind::Wire), 1);
    }

    use super::*;
    use alloc::string::ToString;
    use simbiguity_circuits::Circuit;

    /// Level 7 ("Dimmer") wants the bulb at 40-60% brightness, and the wrong
    /// resistor misses it. The 9 V / 3 W bulb is 9^2 / 3 = 27 ohms. The 10 ohm
    /// reference resistor gives I = 9 / 37 A, P = I^2 * 27 = 1.6 W, about 53%.
    /// Swapping in 27 ohms drops the current to 9 / 54 = 1/6 A, so
    /// P = 0.75 W, only 25%, and the brightness goal must fail.
    #[test]
    fn level_7_rejects_27_ohm_resistor() {
        let level_id_str = "7";
        let level = crate::level_format::load_level(level_id_str).unwrap();
        let mut edits = BoardEdits {
            wires: level.solution_wires.clone(),
            parts: level.solution_parts.clone(),
        };
        for p in &mut edits.parts {
            if p.kind == crate::PartKind::Resistor {
                p.v1 = 27.0;
            }
        }
        let c = build_circuit(&level, &edits);
        let mut sim = CircuitSim::new(c);
        for _ in 0..10 {
            sim.step(simbiguity_core::Seconds(0.01));
        }
        let goal = CircuitGoal::BulbBrightness {
            bulb: 0,
            min: 0.40,
            max: 0.60,
        };
        assert!(!goal.check(&sim));
    }

    /// A goal must be able to say "no". A bulb across an open switch carries no
    /// current and stays dark, so "light this bulb" has to fail. A goal that
    /// always passes would let every learner "solve" every level.
    #[test]
    fn lit_bulb_goal_fails_when_the_bulb_is_dark() {
        let mut c = Circuit::new();
        let (p, mid, m) = (c.node(), c.node(), c.node());
        c.add_battery(p, m, 6.0);
        c.add_switch(p, mid, false);
        let _bulb = c.add_bulb(mid, m, 6.0, 3.0);
        let sim = CircuitSim::new(c);
        let goal = CircuitGoal::BulbBrightness {
            bulb: 0,
            min: 0.5,
            max: 1.0,
        };
        assert!(!goal.check(&sim));
    }

    /// Brightness is the power a bulb draws divided by its rated power: 10 W
    /// into a 5 W bulb is 2.0, twice its rated glow. The sign of the power
    /// (which way current flows) does not matter, so -10 W is also 2.0.
    #[test]
    fn test_calculate_brightness() {
        assert_eq!(calculate_brightness(10.0, 5.0), 2.0);
        assert_eq!(calculate_brightness(-10.0, 5.0), 2.0);
    }

    /// Parts are counted by kind, which is how goals like "use at most two
    /// resistors" are checked. A circuit with one battery and one switch has
    /// one battery and zero bulbs.
    #[test]
    fn test_count_parts_by_kind() {
        let mut c = Circuit::new();
        let p = c.node();
        let m = c.node();
        c.add_battery(p, m, 6.0);
        c.add_switch(p, m, false);
        assert_eq!(count_parts_by_kind(&c, PartKind::Battery), 1);
        assert_eq!(count_parts_by_kind(&c, PartKind::Bulb), 0);
    }

    /// A current goal passes within a tolerance, ignoring direction. Aiming
    /// for 1 A with +/-0.1 A: 1.0 A and -1.0 A pass, 1.05 A passes, and 1.2 A
    /// (0.2 A off) fails. Real meters and solvers are never exact, so goals
    /// compare with a margin instead of `==`.
    #[test]
    fn test_check_current_tolerance() {
        assert!(check_current_tolerance(1.0, 1.0, 0.1));
        assert!(check_current_tolerance(-1.0, 1.0, 0.1));
        assert!(check_current_tolerance(1.05, 1.0, 0.1));
        assert!(!check_current_tolerance(1.2, 1.0, 0.1));
    }

    /// Undo and redo walk back and forth through the player's edits. Place
    /// three wires, undo twice (one left), redo once (two). A new edit after
    /// an undo throws away the redo history, so a later redo does nothing.
    /// Reset clears the board.
    #[test]
    fn test_puzzle_session_undo_redo() {
        use crate::level_format::Level;
        let mut session = PuzzleSession::new(Level {
            id: "test".into(),
            title: "".into(),
            hint: "".into(),
            grid: (10, 10),
            fixed_parts: alloc::vec![],
            palette: alloc::vec![],
            palette_cells: alloc::vec![],
            goals: alloc::vec![],
            solution_wires: alloc::vec![],
            solution_parts: alloc::vec![],
        });

        session.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(0, 0), (1, 0)],
        });
        session.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(1, 0), (2, 0)],
        });
        session.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(2, 0), (3, 0)],
        });
        assert_eq!(session.edits.wires.len(), 3);

        session.undo();
        session.undo();
        assert_eq!(session.edits.wires.len(), 1);

        session.redo();
        assert_eq!(session.edits.wires.len(), 2);

        session.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(2, 0), (2, 1)],
        });
        assert_eq!(session.edits.wires.len(), 3);
        session.redo(); // Should be no-op since redo is empty
        assert_eq!(session.edits.wires.len(), 3);

        session.reset();
        assert_eq!(session.edits.wires.len(), 0);
    }

    /// Ohm's law for a bulb: a 6 V / 3 W bulb has R = 6^2 / 3 = 12 ohms, so on
    /// a 1.5 V battery it draws I = 1.5 / 12 = 0.125 A. A bulb run below its
    /// rated voltage draws proportionally less current.
    #[test]
    fn bare_circuit_1_5v_battery_and_6v_bulb_reads_0_125_amp() {
        let mut c = Circuit::new();
        let p = c.node();
        let m = c.node();
        let _bat = c.add_battery(p, m, 1.5);
        let bulb = c.add_bulb(p, m, 6.0, 3.0);
        let mut sim = CircuitSim::new(c);
        sim.step(simbiguity_core::Seconds(0.01));
        // I = V/R = 1.5 / (6.0^2 / 3.0) = 1.5 / 12 = 0.125A
        assert!(check_current_tolerance(
            sim.state().solution().unwrap().current(bulb),
            0.125,
            0.01
        ));
    }

    /// Verifies that a sandbox session battery and bulb circuit reads 1/3 amp.
    #[test]
    fn sandbox_build_battery_and_bulb_reads_one_third_amp() {
        let mut session = SandboxSession::new();
        // place a 9 V battery, a 9 V/3 W bulb and 2 wires
        session.place_part(crate::level_format::LevelSolutionPart {
            kind: crate::PartKind::Battery,
            x: 0,
            y: 0,
            rot: 90,
            v1: 9.0,
            cell: None,
        });
        session.place_part(crate::level_format::LevelSolutionPart {
            kind: crate::PartKind::Bulb,
            x: 1,
            y: 0,
            rot: 90,
            v1: 9.0,
            cell: None,
        });
        session.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(0, 0), (1, 0)],
        });
        session.place(crate::level_format::LevelSolutionWire {
            points: alloc::vec![(0, 1), (1, 1)],
        });
        session.update_sim();
        session.step(simbiguity_core::Seconds(0.01));
        let sol = session.sim.state().solution().unwrap();
        // The bulb is cid=1
        let bulb = simbiguity_circuits::ComponentId::from_index(1);
        assert!(check_current_tolerance(sol.current(bulb), 0.33333, 1e-5));
    }

    /// Rebuilding the simulation of an empty sandbox is safe and changes
    /// nothing: no wires appear out of thin air, and there is no crash on a
    /// board with no parts.
    #[test]
    fn test_update_sim_is_called() {
        let mut session = SandboxSession::new();
        session.update_sim();
        assert!(session.edits.wires.is_empty());
    }

    /// Verify part kind matches component correctly.
    #[test]
    fn test_part_kind_matches() {
        let _cid = simbiguity_circuits::ComponentId::from_index(1);
        assert!(PartKind::Battery.matches_component(&Component::Battery {
            emf: 0.0,
            internal_r: 0.0,
            charge: None,
        }));
        assert!(PartKind::Resistor.matches_component(&Component::Resistor { r: 0.0 }));
        assert!(PartKind::Bulb.matches_component(&Component::Bulb {
            rated_voltage: 0.0,
            rated_power: 0.0,
            blown: false
        }));
        assert!(PartKind::Switch.matches_component(&Component::Switch { closed: false }));
        assert!(
            PartKind::Capacitor.matches_component(&Component::Capacitor {
                farads: 0.0,
                volts: 0.0,
                amps: 0.0
            })
        );
        assert!(PartKind::Inductor.matches_component(&Component::Inductor {
            henries: 0.0,
            amps: 0.0,
            volts: 0.0
        }));
        assert!(PartKind::Wire.matches_component(&Component::Wire));

        assert!(!PartKind::Battery.matches_component(&Component::Wire));
    }

    /// Verifies that `IssueKind::matches` matches every corresponding
    /// `CircuitIssue` variant, including `InvalidValue`, and rejects mismatches.
    #[test]
    fn test_issue_kind_invalid_value() {
        use simbiguity_circuits::diagnostics::CircuitIssue;
        use simbiguity_circuits::NodeId;

        let comp = ComponentId::from_index(1);
        let node = NodeId::from_index(0);

        let invalid_val = CircuitIssue::InvalidValue { component: comp };
        assert!(IssueKind::InvalidValue.matches(&invalid_val));
        assert!(!IssueKind::ShortCircuit.matches(&invalid_val));

        assert!(
            IssueKind::SolverFailure.matches(&CircuitIssue::SolverFailure {
                message: alloc::string::String::from("singular"),
            })
        );
        assert!(
            IssueKind::ShortCircuit.matches(&CircuitIssue::ShortCircuit {
                battery: comp,
                current: Some(100.0),
            })
        );
        assert!(IssueKind::VoltageSourceLoop
            .matches(&CircuitIssue::VoltageSourceLoop { battery: comp }));
        assert!(IssueKind::FloatingNode.matches(&CircuitIssue::FloatingNode { node }));
        assert!(IssueKind::OpenCircuit.matches(&CircuitIssue::OpenCircuit { battery: comp }));
        assert!(IssueKind::BulbBlown.matches(&CircuitIssue::BulbBlown { bulb: comp }));
        assert!(IssueKind::Inrush.matches(&CircuitIssue::Inrush { capacitor: comp }));
        assert!(IssueKind::InvalidTimeStep.matches(&CircuitIssue::InvalidTimeStep));
        assert!(IssueKind::BatteryDrained.matches(&CircuitIssue::BatteryDrained { battery: comp }));

        // Goal parser covers valid and invalid goal directives.
        assert_eq!(
            CircuitGoal::parse("no_issue invalid_value"),
            Some(CircuitGoal::NoIssue(IssueKind::InvalidValue))
        );
        assert_eq!(
            CircuitGoal::parse("no_issue battery_loop"),
            Some(CircuitGoal::NoIssue(IssueKind::VoltageSourceLoop))
        );
        assert_eq!(
            CircuitGoal::parse("no_issue battery_drained"),
            Some(CircuitGoal::NoIssue(IssueKind::BatteryDrained))
        );
        assert_eq!(CircuitGoal::parse(""), None);
        assert_eq!(CircuitGoal::parse("no_issue unknown"), None);
        assert_eq!(CircuitGoal::parse("part_budget resistor 2"), None);
        assert_eq!(CircuitGoal::parse("switch_states 0 bad:0 closed:1"), None);
        assert_eq!(CircuitGoal::parse("unknown_goal 1"), None);
    }

    /// Level 9 ("The torch is dead") starts with a flat alkaline cell that
    /// reports `BatteryDrained` and 0 lit bulbs; applying the reference
    /// solution swaps in a fresh cell, lighting 1 bulb and clearing the
    /// drained-battery issue.
    #[test]
    fn level_9_flat_cell_reports_drained_until_swapped() {
        let level = crate::level_format::load_level("9").expect("level 9 loads");

        let count_lit = |sim: &CircuitSim| -> usize {
            let Some(sol) = sim.state().solution() else {
                return 0;
            };
            sim.circuit()
                .parts()
                .iter()
                .enumerate()
                .filter(|(i, p)| {
                    if let Component::Bulb { rated_power, .. } = p.component {
                        calculate_brightness(sol.power(ComponentId::from_index(*i)), rated_power)
                            >= 0.05
                    } else {
                        false
                    }
                })
                .count()
        };

        // Before swap: 0 lit bulbs and BatteryDrained is reported.
        let empty = BoardEdits {
            wires: Vec::new(),
            parts: Vec::new(),
        };
        let mut sim_before = CircuitSim::new(build_circuit(&level, &empty));
        for _ in 0..10 {
            sim_before.step(simbiguity_core::Seconds(0.01));
        }
        assert_eq!(count_lit(&sim_before), 0);
        assert!(sim_before
            .state()
            .issues()
            .iter()
            .any(|i| IssueKind::BatteryDrained.matches(i)));
        assert!(!CircuitGoal::NoIssue(IssueKind::BatteryDrained).check(&sim_before));

        // After reference swap: 1 lit bulb and no BatteryDrained issue.
        let solved = BoardEdits {
            wires: level.solution_wires.clone(),
            parts: level.solution_parts.clone(),
        };
        let mut sim_after = CircuitSim::new(build_circuit(&level, &solved));
        for _ in 0..10 {
            sim_after.step(simbiguity_core::Seconds(0.01));
        }
        assert_eq!(count_lit(&sim_after), 1);
        assert!(!sim_after
            .state()
            .issues()
            .iter()
            .any(|i| IssueKind::BatteryDrained.matches(i)));
        for goal_str in &level.goals {
            let goal = CircuitGoal::parse(goal_str).expect("goal parses");
            assert!(goal.check(&sim_after), "goal failed: {goal_str}");
        }
    }
}
