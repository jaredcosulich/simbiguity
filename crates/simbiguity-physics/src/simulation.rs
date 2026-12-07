//! The physics [`World`] speaks the shared [`Simulation`] contract.
//!
//! That is what lets an outside program step physics alongside a circuit,
//! a heat network or the weather on one [`simbiguity_core::FixedClock`] (or
//! with [`simbiguity_core::Lockstep`]) without learning a physics-only API.
//!
//! The contract's `step` cannot return an error, but [`World::step`] can (a
//! zero or negative `dt` is refused). The trait version therefore *ignores*
//! a step it cannot take: the world is left exactly as it was, because
//! [`World::step`] checks `dt` before touching anything. A fixed clock only
//! ever hands out positive steps, so in practice nothing is lost; call
//! [`World::step`] directly when you want to see the error.

use simbiguity_core::{Seconds, Simulation, Snapshot};

use crate::world::{PhysicsInput, World};

impl Simulation for World {
    /// A world's state is the world itself: particles, bodies, springs,
    /// rods and cloth, all readable through its public fields.
    type State = World;
    /// A push, a pin, a change of gravity or wind (see [`PhysicsInput`]).
    type Input = PhysicsInput;

    fn step(&mut self, dt: Seconds) {
        // An invalid dt is refused before anything moves, so ignoring the
        // error leaves the world untouched (see the module docs).
        let _ = World::step(self, dt.get());
    }

    fn apply(&mut self, input: PhysicsInput) {
        World::apply(self, input);
    }

    fn state(&self) -> &World {
        self
    }
}

impl Snapshot for World {
    /// A full copy of the world. Physics keeps no hidden state outside its
    /// fields, so a clone restores it bit for bit.
    type Snapshot = World;

    fn snapshot(&self) -> World {
        World::snapshot(self)
    }

    fn restore(&mut self, snapshot: &World) {
        World::restore(self, snapshot);
    }
}

#[cfg(test)]
mod tests {
    use simbiguity_core::{Seconds, Simulation, Snapshot};
    use simbiguity_math::Vec3;

    use crate::world::World;

    /// A world with one 1 kg ball dropped from 10 m.
    fn ball() -> World {
        let mut w = World::new();
        w.add_particle(1.0, Vec3::new(0.0, 10.0, 0.0), false)
            .expect("1 kg is a valid mass");
        w
    }

    /// The ball's height and fall speed as exact bit patterns, so "the
    /// same" means bit-identical, not merely close.
    fn bits(w: &World) -> (u64, u64) {
        let p = &w.particles[0];
        (p.position.y.to_bits(), p.velocity.y.to_bits())
    }

    /// Stepping through the shared `Simulation` contract moves the world
    /// exactly as `World::step` does, so a program running physics on a
    /// shared clock sees the same fall as one calling physics directly.
    #[test]
    fn simulation_step_matches_world_step() {
        let (mut direct, mut shared) = (ball(), ball());
        for _ in 0..30 {
            direct.step(1.0 / 60.0).expect("a positive dt is valid");
            Simulation::step(&mut shared, Seconds(1.0 / 60.0));
        }
        assert_eq!(bits(&direct), bits(&shared));
        assert!(shared.particles[0].position.y < 10.0, "the ball fell");
    }

    /// The contract's `step` cannot report an error, so a zero `dt` is
    /// ignored and the world is left exactly as it was.
    #[test]
    fn simulation_step_ignores_an_invalid_dt() {
        let mut w = ball();
        let before = bits(&w);
        Simulation::step(&mut w, Seconds(0.0));
        Simulation::step(&mut w, Seconds(-1.0));
        assert_eq!(bits(&w), before);
    }

    /// Snapshot, run on, restore, run on again: the second run lands on
    /// the same bits as the first. This is what undo and replay rely on.
    #[test]
    fn snapshot_restore_replays_bit_identically() {
        let mut w = ball();
        Simulation::step(&mut w, Seconds(1.0 / 60.0));
        let saved = Snapshot::snapshot(&w);
        for _ in 0..20 {
            Simulation::step(&mut w, Seconds(1.0 / 60.0));
        }
        let first = bits(&w);
        Snapshot::restore(&mut w, &saved);
        assert_eq!(bits(&w), bits(&saved));
        for _ in 0..20 {
            Simulation::step(&mut w, Seconds(1.0 / 60.0));
        }
        assert_eq!(bits(&w), first);
        assert_eq!(bits(Simulation::state(&w)), first);
    }
}
