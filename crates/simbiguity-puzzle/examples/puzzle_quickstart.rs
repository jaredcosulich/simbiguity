//! # Puzzle quickstart: `Level`, `Goal`, and `UndoStack` on a counter `Simulation`
//!
//! Defines a minimal counter `Simulation` + `Snapshot` using only
//! `simbiguity-core` and `simbiguity-puzzle`, wraps a `ReachCount(5)` goal in a
//! `Level`, verifies the puzzle transitions from unsolved at step 0 to solved
//! after 5 steps, and exercises `UndoStack` rewind and redo (matching the core
//! behaviors tested in `tests::check_all_goals` and `tests::test_undo_redo`).
//!
//! Run it with:
//!
//! ```text
//! cargo run -p simbiguity-puzzle --example puzzle_quickstart
//! ```

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_puzzle::{check, Goal, Level, UndoStack};

struct Counter(u32);

impl Simulation for Counter {
    type State = u32;
    type Input = ();

    fn step(&mut self, _dt: Seconds) {
        self.0 += 1;
    }

    fn apply(&mut self, (): ()) {}

    fn state(&self) -> &u32 {
        &self.0
    }
}

impl Snapshot for Counter {
    type Snapshot = u32;

    fn snapshot(&self) -> u32 {
        self.0
    }

    fn restore(&mut self, snapshot: &u32) {
        self.0 = *snapshot;
    }
}

struct ReachCount(u32);

impl Goal<Counter> for ReachCount {
    fn check(&self, sim: &Counter) -> bool {
        *sim.state() >= self.0
    }
}

struct Quickstart {
    solved_at_start: bool,
    count_after_steps: u32,
    solved_after_steps: bool,
    solved_after_undo: bool,
    solved_after_redo: bool,
}

fn run() -> Quickstart {
    let level = Level {
        id: String::from("reach-five"),
        hint: String::from("Step the counter five times."),
        goals: vec![ReachCount(5)],
    };

    let mut sim = Counter(0);
    let mut undo: UndoStack<Counter> = UndoStack::new();
    let solved_at_start = check(&level, &sim);

    undo.push(sim.snapshot());
    for _ in 0..5 {
        sim.step(Seconds(1.0));
    }
    let count_after_steps = *sim.state();
    let solved_after_steps = check(&level, &sim);

    if let Some(prev) = undo.undo(sim.snapshot()) {
        sim.restore(&prev);
    }
    let solved_after_undo = check(&level, &sim);

    if let Some(next) = undo.redo(sim.snapshot()) {
        sim.restore(&next);
    }
    let solved_after_redo = check(&level, &sim);

    Quickstart {
        solved_at_start,
        count_after_steps,
        solved_after_steps,
        solved_after_undo,
        solved_after_redo,
    }
}

fn main() {
    let q = run();
    println!("Puzzle level `reach-five` (goal: counter >= 5)");
    println!(
        "  at step 0:      solved = {} (expected false)",
        q.solved_at_start
    );
    println!(
        "  after 5 steps:  count = {}, solved = {} (expected 5, true)",
        q.count_after_steps, q.solved_after_steps
    );
    println!(
        "  after undo:     solved = {} (expected false)",
        q.solved_after_undo
    );
    println!(
        "  after redo:     solved = {} (expected true)",
        q.solved_after_redo
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A level requiring 5 steps is unsolved at step 0, solved after 5 steps,
    /// rewound to unsolved via UndoStack::undo, and restored to solved via redo.
    #[test]
    fn counter_level_solves_after_five_steps_and_undoes() {
        let q = run();
        assert!(!q.solved_at_start);
        assert_eq!(q.count_after_steps, 5);
        assert!(q.solved_after_steps);
        assert!(!q.solved_after_undo);
        assert!(q.solved_after_redo);
    }
}
