//! Stateful puzzle and sandbox sessions with undo/redo history.

use crate::board::{build_circuit, BoardEdits};
use crate::level_format::{Level, LevelSolutionPart, LevelSolutionWire};
use crate::PartKind;
use alloc::vec::Vec;
use simbiguity_circuits::sim::CircuitSim;
use simbiguity_core::{Simulation, Snapshot};
use simbiguity_puzzle::UndoStack;

/// One player's attempt at a level: the level, their edits, and an undo history.
pub struct PuzzleSession {
    /// The level being played.
    pub level: Level,
    /// What the player has added so far.
    pub edits: BoardEdits,
    /// Earlier and undone versions of `edits`, for undo and redo.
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
    /// Starts a fresh attempt at `level` with an empty board and no history.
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
    /// Draws a wire on the board (undoable).
    pub fn place(&mut self, wire: LevelSolutionWire) {
        let snap = self.snapshot();
        self.edits.wires.push(wire);
        self.stack.push(snap);
    }
    /// Removes the wire at position `index` in the wire list (undoable).
    /// An out-of-range index does nothing.
    pub fn remove(&mut self, index: usize) {
        if index < self.edits.wires.len() {
            let snap = self.snapshot();
            self.edits.wires.remove(index);
            self.stack.push(snap);
        }
    }
    /// Steps back to the board as it was before the last change, if there is one.
    pub fn undo(&mut self) {
        let curr = self.snapshot();
        if let Some(prev) = self.stack.undo(curr) {
            self.restore(&prev);
        }
    }
    /// Re-applies the change most recently undone, if there is one.
    pub fn redo(&mut self) {
        let curr = self.snapshot();
        if let Some(next) = self.stack.redo(curr) {
            self.restore(&next);
        }
    }
    /// Clears every wire and part the player added (undoable).
    pub fn reset(&mut self) {
        let snap = self.snapshot();
        self.edits.wires.clear();
        self.edits.parts.clear();
        self.stack.push(snap);
    }
}

/// A free-build board with no level or goals: place any parts and watch the
/// circuit simulate live. Keeps an undo history like [`PuzzleSession`].
pub struct SandboxSession {
    /// The wires and parts on the board.
    pub edits: BoardEdits,
    /// Earlier and undone versions of `edits`, for undo and redo.
    pub stack: UndoStack<SandboxSession>,
    /// The running simulation of the current board.
    pub sim: CircuitSim,
    /// The edits `sim` was last built from, used to carry capacitor and
    /// inductor state across a rebuild.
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
    /// Starts an empty 16 x 12 sandbox board.
    pub fn new() -> Self {
        let edits = BoardEdits {
            wires: Vec::new(),
            parts: Vec::new(),
        };
        let level = Level {
            id: "sandbox".into(),
            title: "Sandbox".into(),
            hint: "".into(),
            grid: (16, 12),
            fixed_parts: Vec::new(),
            palette: Vec::new(),
            palette_cells: Vec::new(),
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
    /// Draws a wire on the board (undoable). The simulation is not rebuilt
    /// until the next call to [`SandboxSession::update_sim`].
    pub fn place(&mut self, wire: LevelSolutionWire) {
        let snap = self.snapshot();
        self.edits.wires.push(wire);
        self.stack.push(snap);
    }
    /// Places a part on the board (undoable) and rebuilds the simulation.
    pub fn place_part(&mut self, part: LevelSolutionPart) {
        let snap = self.snapshot();
        self.edits.parts.push(part);
        self.stack.push(snap);
        self.update_sim();
    }
    /// Removes whatever is at grid point `(x, z)`: a part there if there is one,
    /// otherwise a wire through that point (or the point just left of or above it).
    /// Returns true if something was removed; the change is undoable.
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
    /// Changes the value (volts, ohms, farads, ...) of the part at `(x, z)`.
    /// Returns true if a part was there; the change is undoable.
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
    /// Steps back to the board as it was before the last change, if there is one.
    pub fn undo(&mut self) {
        let curr = self.snapshot();
        if let Some(prev) = self.stack.undo(curr) {
            self.restore(&prev);
            self.update_sim();
        }
    }
    /// Re-applies the change most recently undone, if there is one.
    pub fn redo(&mut self) {
        let curr = self.snapshot();
        if let Some(next) = self.stack.redo(curr) {
            self.restore(&next);
            self.update_sim();
        }
    }
    /// Clears the whole board (undoable).
    pub fn reset(&mut self) {
        let snap = self.snapshot();
        self.edits.wires.clear();
        self.edits.parts.clear();
        self.stack.push(snap);
        self.update_sim();
    }

    /// Rebuilds the simulation from the current board.
    ///
    /// A capacitor or inductor that is still in the same place keeps its
    /// voltage and current, so editing elsewhere does not suddenly discharge it.
    pub fn update_sim(&mut self) {
        let level = Level {
            id: "sandbox".into(),
            title: "Sandbox".into(),
            hint: "".into(),
            grid: (16, 12),
            fixed_parts: Vec::new(),
            palette: Vec::new(),
            palette_cells: Vec::new(),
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
