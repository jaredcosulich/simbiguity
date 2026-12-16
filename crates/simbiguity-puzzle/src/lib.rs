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

//! A generic puzzle engine over any `simbiguity_core` simulation.
//!
//! # Quickstart
//!
//! See `examples/puzzle_quickstart.rs` for the full stepped counter and
//! `UndoStack` example (`cargo run -p simbiguity-puzzle --example puzzle_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_puzzle::{check, Goal, Level};
//! struct Counter(u32);
//! impl Simulation for Counter {
//!     type State = u32; type Input = ();
//!     fn step(&mut self, _: Seconds) { self.0 += 1; }
//!     fn apply(&mut self, (): ()) {}
//!     fn state(&self) -> &u32 { &self.0 }
//! }
//! struct Reach(u32);
//! impl Goal<Counter> for Reach { fn check(&self, s: &Counter) -> bool { *s.state() >= self.0 } }
//! let level = Level { id: "count-3".into(), hint: "Step 3x".into(), goals: vec![Reach(3)] };
//! let mut sim = Counter(0);
//! for _ in 0..3 { sim.step(Seconds(1.0)); }
//! assert!(check(&level, &sim));
//! ```

use simbiguity_core::{Simulation, Snapshot};

extern crate alloc;
use alloc::string::String;
use alloc::vec::Vec;

/// One puzzle: a name, a hint for the player, and the goals that must all hold.
///
/// `G` is the goal type, so each engine (circuits, mechanics, ...) can define
/// its own kinds of goals while sharing this level structure.
pub struct Level<G> {
    /// A short unique name for the level, used to match saved or shared attempts.
    pub id: String,
    /// A nudge shown to the player describing what to aim for.
    pub hint: String,
    /// Every goal the simulation must satisfy for the level to count as solved.
    pub goals: Vec<G>,
}

/// A single condition a simulation must meet, such as "the bulb is lit".
///
/// Implement this for your engine's goal type to make it usable in a [`Level`].
pub trait Goal<S: Simulation> {
    /// Returns `true` if `sim`, in its current state, satisfies this goal.
    fn check(&self, sim: &S) -> bool;
}

/// A player's saved attempt at a level, as opaque bytes, for sharing or replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attempt {
    /// The [`Level::id`] this attempt belongs to.
    pub level_id: String,
    /// The engine-specific encoding of the player's solution (this crate does not interpret it).
    pub data: Vec<u8>,
}

/// Undo/redo history built from simulation snapshots.
///
/// Because the engine is deterministic, restoring a snapshot puts the
/// simulation back exactly as it was, which is all undo needs.
pub struct UndoStack<S: Snapshot> {
    history: Vec<S::Snapshot>,
    redo: Vec<S::Snapshot>,
}

impl<S: Snapshot> UndoStack<S> {
    /// Creates an empty history with nothing to undo or redo.
    pub fn new() -> Self {
        Self {
            history: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// Saves `snapshot` (the state before a change) onto the undo history.
    /// Making a new change clears the redo history, as in most editors.
    pub fn push(&mut self, snapshot: S::Snapshot) {
        self.history.push(snapshot);
        self.redo.clear();
    }

    /// Steps back: takes the `current` state, keeps it for redo, and returns the
    /// previous snapshot to restore. Returns `None` if there is nothing to undo.
    pub fn undo(&mut self, current: S::Snapshot) -> Option<S::Snapshot> {
        let prev = self.history.pop()?;
        self.redo.push(current);
        Some(prev)
    }

    /// Steps forward again after an undo: keeps `current` for undo and returns the
    /// snapshot to restore. Returns `None` if there is nothing to redo.
    pub fn redo(&mut self, current: S::Snapshot) -> Option<S::Snapshot> {
        let next = self.redo.pop()?;
        self.history.push(current);
        Some(next)
    }
}

impl<S: Snapshot> Default for UndoStack<S> {
    fn default() -> Self {
        Self::new()
    }
}

/// Returns `true` if the simulation satisfies every goal of `level`, i.e. the puzzle is solved.
pub fn check<S: Simulation, G: Goal<S>>(level: &Level<G>, sim: &S) -> bool {
    level.goals.iter().all(|g| g.check(sim))
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use simbiguity_core::Seconds;

    struct MockSim;
    impl Simulation for MockSim {
        type State = bool;
        type Input = ();
        fn step(&mut self, _dt: Seconds) {}
        fn apply(&mut self, _input: ()) {}
        fn state(&self) -> &bool {
            &true
        }
    }
    impl Snapshot for MockSim {
        type Snapshot = usize;
        fn snapshot(&self) -> usize {
            1
        }
        fn restore(&mut self, _snapshot: &usize) {}
    }

    struct MockGoal(bool);
    impl Goal<MockSim> for MockGoal {
        fn check(&self, _sim: &MockSim) -> bool {
            self.0
        }
    }

    /// Verifies that check matches all goals
    #[test]
    fn check_all_goals() {
        let l = Level {
            id: "1".into(),
            hint: "".into(),
            goals: vec![MockGoal(true), MockGoal(true)],
        };
        assert!(check(&l, &MockSim));

        let l2 = Level {
            id: "1".into(),
            hint: "".into(),
            goals: vec![MockGoal(true), MockGoal(false)],
        };
        assert!(!check(&l2, &MockSim));
    }

    /// Verifies undo redo behavior
    #[test]
    fn test_undo_redo() {
        let mut stack: UndoStack<MockSim> = UndoStack::new();
        stack.push(1);
        stack.push(2);

        assert_eq!(stack.undo(3), Some(2));
        assert_eq!(stack.undo(2), Some(1));
        assert_eq!(stack.undo(1), None);

        assert_eq!(stack.redo(1), Some(2));
        assert_eq!(stack.redo(2), Some(3));
        assert_eq!(stack.redo(3), None);
    }
}
