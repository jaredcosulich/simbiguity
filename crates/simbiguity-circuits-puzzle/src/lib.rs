#![no_std]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]

pub mod level_format;
pub mod share;

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;
use simbiguity_circuits::sim::CircuitSim;
use simbiguity_circuits::{Circuit, CircuitIssue, Component, ComponentId};
use simbiguity_core::Simulation;
use simbiguity_puzzle::Goal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueKind {
    SolverFailure,
    InvalidValue,
    ShortCircuit,
    VoltageSourceLoop,
    FloatingNode,
    OpenCircuit,
    BulbBlown,
    Inrush,
    InvalidTimeStep,
}

impl IssueKind {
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
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Battery,
    Resistor,
    Bulb,
    Switch,
    Capacitor,
    Inductor,
    Wire,
}

impl PartKind {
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

#[derive(Debug, Clone, PartialEq)]
pub enum CircuitGoal {
    LitBulbs(usize),
    BulbBrightness {
        bulb: usize,
        min: f64,
        max: f64,
    },
    SwitchStates {
        switch_index: usize,
        open_lit: usize,
        closed_lit: usize,
    },
    NoIssue(IssueKind),
    PartBudget {
        kind: PartKind,
        max: usize,
    },
    CurrentThrough {
        component: ComponentId,
        amps: f64,
        tolerance: f64,
    },
    All(Vec<CircuitGoal>),
    Any(Vec<CircuitGoal>),
    Not(Box<CircuitGoal>),
}

impl CircuitGoal {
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

pub fn calculate_brightness(watts: f64, rated_power: f64) -> f64 {
    watts.abs() / rated_power
}

pub fn count_parts_by_kind(circuit: &Circuit, kind: PartKind) -> usize {
    circuit
        .parts()
        .iter()
        .filter(|p| kind.matches_component(&p.component))
        .count()
}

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
                            let cid = unsafe { core::mem::transmute::<usize, ComponentId>(i) };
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
                                let cid = unsafe { core::mem::transmute::<usize, ComponentId>(i) };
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
                            target_cid =
                                Some(unsafe { core::mem::transmute::<usize, ComponentId>(i) });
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
                                    let bcid =
                                        unsafe { core::mem::transmute::<usize, ComponentId>(j) };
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

use crate::level_format::{Level, LevelSolutionWire};
use simbiguity_core::Snapshot;
use simbiguity_puzzle::UndoStack;

#[derive(Debug, Clone, PartialEq)]
pub struct BoardEdits {
    pub wires: Vec<LevelSolutionWire>,
    pub parts: Vec<crate::level_format::LevelSolutionPart>,
}

use alloc::collections::BTreeMap;
use simbiguity_circuits::NodeId;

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
                c.add_battery(n1, n2, v1);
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
        add_part(&mut c, p.kind, p.x, p.y, p.rot, p.v1, p.v2, &mut nodes);
    }
    for p in &edits.parts {
        add_part(&mut c, p.kind, p.x, p.y, p.rot, p.v1, 0.0, &mut nodes);
    }

    c
}

pub struct PuzzleSession {
    pub level: Level,
    pub edits: BoardEdits,
    pub stack: UndoStack<PuzzleSession>,
}

impl Simulation for PuzzleSession {
    type State = BoardEdits;
    type Input = ();
    fn step(&mut self, _dt: simbiguity_core::Seconds) {}
    fn apply(&mut self, _input: Self::Input) {}
    fn state(&self) -> &Self::State {
        &self.edits
    }
}

impl Snapshot for PuzzleSession {
    type Snapshot = BoardEdits;
    fn snapshot(&self) -> Self::Snapshot {
        self.edits.clone()
    }
    fn restore(&mut self, snap: &Self::Snapshot) {
        self.edits = snap.clone();
    }
}

impl PuzzleSession {
    pub fn new(level: Level) -> Self {
        Self {
            level,
            edits: BoardEdits {
                wires: Vec::new(),
                parts: Vec::new(),
            },
            stack: UndoStack::new(),
        }
    }
    pub fn place(&mut self, wire: LevelSolutionWire) {
        let snap = self.snapshot();
        self.edits.wires.push(wire);
        self.stack.push(snap);
    }
    pub fn remove(&mut self, index: usize) {
        if index < self.edits.wires.len() {
            let snap = self.snapshot();
            self.edits.wires.remove(index);
            self.stack.push(snap);
        }
    }
    pub fn undo(&mut self) {
        let curr = self.snapshot();
        if let Some(prev) = self.stack.undo(curr) {
            self.restore(&prev);
        }
    }
    pub fn redo(&mut self) {
        let curr = self.snapshot();
        if let Some(next) = self.stack.redo(curr) {
            self.restore(&next);
        }
    }
    pub fn reset(&mut self) {
        let snap = self.snapshot();
        self.edits.wires.clear();
        self.edits.parts.clear();
        self.stack.push(snap);
    }
}

pub struct SandboxSession {
    pub edits: BoardEdits,
    pub stack: UndoStack<SandboxSession>,
    pub sim: CircuitSim,
    pub last_edits: BoardEdits,
}

impl Simulation for SandboxSession {
    type State = BoardEdits;
    type Input = ();
    fn step(&mut self, dt: simbiguity_core::Seconds) {
        self.sim.step(dt);
    }
    fn apply(&mut self, _input: Self::Input) {}
    fn state(&self) -> &Self::State {
        &self.edits
    }
}

impl Snapshot for SandboxSession {
    type Snapshot = BoardEdits;
    fn snapshot(&self) -> Self::Snapshot {
        self.edits.clone()
    }
    fn restore(&mut self, snap: &Self::Snapshot) {
        self.edits = snap.clone();
    }
}

impl Default for SandboxSession {
    fn default() -> Self {
        Self::new()
    }
}

impl SandboxSession {
    pub fn new() -> Self {
        let edits = BoardEdits {
            wires: Vec::new(),
            parts: Vec::new(),
        };
        let level = crate::level_format::Level {
            id: "sandbox".into(),
            title: "Sandbox".into(),
            hint: "".into(),
            grid: (16, 12),
            fixed_parts: Vec::new(),
            palette: Vec::new(),
            goals: Vec::new(),
            solution_wires: Vec::new(),
            solution_parts: Vec::new(),
        };
        let circuit = build_circuit(&level, &edits);
        Self {
            edits: edits.clone(),
            stack: UndoStack::new(),
            sim: CircuitSim::new(circuit),
            last_edits: edits,
        }
    }
    pub fn place(&mut self, wire: LevelSolutionWire) {
        let snap = self.snapshot();
        self.edits.wires.push(wire);
        self.stack.push(snap);
    }
    pub fn place_part(&mut self, part: crate::level_format::LevelSolutionPart) {
        let snap = self.snapshot();
        self.edits.parts.push(part);
        self.stack.push(snap);
        self.update_sim();
    }
    pub fn remove(&mut self, x: i32, z: i32) -> bool {
        let snap = self.snapshot();
        let mut changed = false;
        if let Some(pos) = self.edits.parts.iter().position(|p| p.x == x && p.y == z) {
            self.edits.parts.remove(pos);
            changed = true;
        } else if let Some(pos) = self.edits.wires.iter().position(|w| {
            w.points.contains(&(x, z))
                || w.points.contains(&(x - 1, z))
                || w.points.contains(&(x, z - 1))
        }) {
            self.edits.wires.remove(pos);
            changed = true;
        }
        if changed {
            self.stack.push(snap);
            self.update_sim();
        }
        changed
    }
    pub fn set_value(&mut self, x: i32, z: i32, v1: f64) -> bool {
        let snap = self.snapshot();
        let mut changed = false;
        for p in &mut self.edits.parts {
            if p.x == x && p.y == z {
                p.v1 = v1;
                changed = true;
                break;
            }
        }
        if changed {
            self.stack.push(snap);
            self.update_sim();
        }
        changed
    }
    pub fn undo(&mut self) {
        let curr = self.snapshot();
        if let Some(prev) = self.stack.undo(curr) {
            self.restore(&prev);
            self.update_sim();
        }
    }
    pub fn redo(&mut self) {
        let curr = self.snapshot();
        if let Some(next) = self.stack.redo(curr) {
            self.restore(&next);
            self.update_sim();
        }
    }
    pub fn reset(&mut self) {
        let snap = self.snapshot();
        self.edits.wires.clear();
        self.edits.parts.clear();
        self.stack.push(snap);
        self.update_sim();
    }

    pub fn update_sim(&mut self) {
        let level = crate::level_format::Level {
            id: "sandbox".into(),
            title: "Sandbox".into(),
            hint: "".into(),
            grid: (16, 12),
            fixed_parts: Vec::new(),
            palette: Vec::new(),
            goals: Vec::new(),
            solution_wires: Vec::new(),
            solution_parts: Vec::new(),
        };
        let mut circuit = build_circuit(&level, &self.edits);

        let old_wire_comps: usize = self
            .last_edits
            .wires
            .iter()
            .map(|w| w.points.len().saturating_sub(1))
            .sum();
        let new_wire_comps: usize = self
            .edits
            .wires
            .iter()
            .map(|w| w.points.len().saturating_sub(1))
            .sum();

        let old_circuit = self.sim.circuit();

        for (new_idx, new_part) in self.edits.parts.iter().enumerate() {
            if matches!(new_part.kind, PartKind::Capacitor | PartKind::Inductor) {
                if let Some(old_idx) =
                    self.last_edits.parts.iter().position(|p| {
                        p.x == new_part.x && p.y == new_part.y && p.kind == new_part.kind
                    })
                {
                    let old_id =
                        simbiguity_circuits::ComponentId::from_index(old_wire_comps + old_idx);
                    let new_id =
                        simbiguity_circuits::ComponentId::from_index(new_wire_comps + new_idx);

                    let old_comp = old_circuit.component(old_id);
                    let new_comp = circuit.component_mut(new_id);

                    match (old_comp, new_comp) {
                        (
                            simbiguity_circuits::Component::Capacitor {
                                volts: old_v,
                                amps: old_a,
                                ..
                            },
                            simbiguity_circuits::Component::Capacitor {
                                volts: new_v,
                                amps: new_a,
                                ..
                            },
                        ) => {
                            *new_v = *old_v;
                            *new_a = *old_a;
                        }
                        (
                            simbiguity_circuits::Component::Inductor {
                                amps: old_a,
                                volts: old_v,
                                ..
                            },
                            simbiguity_circuits::Component::Inductor {
                                amps: new_a,
                                volts: new_v,
                                ..
                            },
                        ) => {
                            *new_a = *old_a;
                            *new_v = *old_v;
                        }
                        _ => {}
                    }
                }
            }
        }

        let new_sim = CircuitSim::new(circuit);
        self.sim = new_sim;
        self.last_edits = self.edits.clone();
    }
}

#[cfg(test)]
mod tests {
    /// Every shipped level is solvable, and none is solved by doing nothing.
    /// Each of the 8 levels is built with its reference solution and run for
    /// 0.1 s, and every goal must pass; the same level with an empty board must
    /// fail at least one goal. A level that broke either way would be
    /// impossible or trivial for a player.
    #[test]
    fn every_level_reference_solution_meets_all_its_goals() {
        for level_id in 1..=8 {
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
                v2: 0.0
            }],
            palette: alloc::vec![],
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
        });
        session.place_part(crate::level_format::LevelSolutionPart {
            kind: crate::PartKind::Bulb,
            x: 1,
            y: 0,
            rot: 90,
            v1: 9.0,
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
}
