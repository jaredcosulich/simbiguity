//! [`Simulation`] and [`Snapshot`] trait types and implementations for [`System`].

use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::Vec3;

use crate::integrate::Integrator;
use crate::system::{Body, BodyId, System, TestParticle};

/// Observable state of an n-body [`System`].
#[derive(Debug, Clone, PartialEq)]
pub struct SystemState {
    /// Massive gravitating bodies (body `0` is conventionally the central star).
    pub bodies: Vec<Body>,
    /// Massless test particles stepped in the same kernel.
    pub particles: Vec<TestParticle>,
    /// Elapsed simulation time in seconds.
    pub time_s: f64,
    /// Completed fixed time steps.
    pub steps: u64,
}

/// External inputs accepted by [`System`] via [`Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SystemInput {
    /// Switches the active time-stepping integrator.
    SetIntegrator(Integrator),
    /// Applies an instantaneous impulse `dv` (`m/s`) to a massive body.
    ApplyBodyImpulse {
        /// Target body.
        body: BodyId,
        /// Velocity change `Δv` in `m/s`.
        dv: Vec3,
    },
    /// Applies an instantaneous impulse `dv` (`m/s`) to test particle `index`.
    ApplyParticleImpulse {
        /// Target test-particle index.
        index: usize,
        /// Velocity change `Δv` in `m/s`.
        dv: Vec3,
    },
    /// Appends a new massless test particle at `(pos, vel)`.
    AddParticle {
        /// Initial position in metres.
        pos: Vec3,
        /// Initial velocity in `m/s`.
        vel: Vec3,
    },
}

/// Flat `Vec<f64>` snapshot of a [`System`] for bit-exact save and restore.
#[derive(Debug, Clone, PartialEq)]
pub struct SystemSnapshot {
    body_count: usize,
    particle_count: usize,
    /// Flat packed floats: for each body `[gm, px, py, pz, vx, vy, vz]` (7 floats),
    /// followed by each particle `[px, py, pz, vx, vy, vz]` (6 floats).
    data: Vec<f64>,
    time_s: f64,
    steps: u64,
    integrator: Integrator,
    rng: Rng,
}

impl SystemSnapshot {
    /// Direct view of the flat `f64` state buffer (`7 * bodies + 6 * particles`).
    pub fn as_slice(&self) -> &[f64] {
        &self.data
    }
}

impl Simulation for System {
    type State = SystemState;
    type Input = SystemInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.try_step(dt);
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            SystemInput::SetIntegrator(integrator) => {
                self.integrator = integrator;
            }
            SystemInput::ApplyBodyImpulse { body, dv } => {
                if dv.is_finite() {
                    if let Some(b) = self.state.bodies.get_mut(body.0) {
                        b.vel += dv;
                    }
                }
            }
            SystemInput::ApplyParticleImpulse { index, dv } => {
                if dv.is_finite() {
                    if let Some(p) = self.state.particles.get_mut(index) {
                        p.vel += dv;
                    }
                }
            }
            SystemInput::AddParticle { pos, vel } => {
                let _ = self.add_test_particle(pos, vel);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for System {
    type Snapshot = SystemSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        let body_count = self.state.bodies.len();
        let particle_count = self.state.particles.len();
        let mut data = Vec::with_capacity(body_count * 7 + particle_count * 6);
        for b in &self.state.bodies {
            data.push(b.gm);
            data.push(b.pos.x);
            data.push(b.pos.y);
            data.push(b.pos.z);
            data.push(b.vel.x);
            data.push(b.vel.y);
            data.push(b.vel.z);
        }
        for p in &self.state.particles {
            data.push(p.pos.x);
            data.push(p.pos.y);
            data.push(p.pos.z);
            data.push(p.vel.x);
            data.push(p.vel.y);
            data.push(p.vel.z);
        }
        SystemSnapshot {
            body_count,
            particle_count,
            data,
            time_s: self.state.time_s,
            steps: self.state.steps,
            integrator: self.integrator,
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state.bodies.clear();
        self.state.bodies.reserve(snapshot.body_count);
        let mut off = 0usize;
        for _ in 0..snapshot.body_count {
            let chunk = &snapshot.data[off..off + 7];
            self.state.bodies.push(Body {
                gm: chunk[0],
                pos: Vec3::new(chunk[1], chunk[2], chunk[3]),
                vel: Vec3::new(chunk[4], chunk[5], chunk[6]),
            });
            off += 7;
        }
        self.state.particles.clear();
        self.state.particles.reserve(snapshot.particle_count);
        for _ in 0..snapshot.particle_count {
            let chunk = &snapshot.data[off..off + 6];
            self.state.particles.push(TestParticle {
                pos: Vec3::new(chunk[0], chunk[1], chunk[2]),
                vel: Vec3::new(chunk[3], chunk[4], chunk[5]),
            });
            off += 6;
        }
        self.state.time_s = snapshot.time_s;
        self.state.steps = snapshot.steps;
        self.integrator = snapshot.integrator;
        self.rng = snapshot.rng.clone();
    }
}
