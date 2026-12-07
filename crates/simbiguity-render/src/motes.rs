//! Dust motes: the specks you only see where a sunbeam catches them.
//!
//! A room is full of dust all the time, yet you only notice it inside a
//! shaft of light. Each speck is tiny, so it reflects very little; against
//! a dim room it vanishes, but in direct sun it throws light, mostly
//! *forward* (like the dusty air around it, see [`crate::media`]), and
//! sparkles when you look toward the light through it.
//!
//! Here the motes are a small, seeded simulation. Each speck's velocity
//! wanders as an **Ornstein–Uhlenbeck** process: a pull back toward still
//! air (drag, time constant [`DRIFT_TIME`]) plus random nudges from the
//! air's own eddies, so motes drift in slow, smooth curves rather than
//! jitter. They also settle very slowly ([`SETTLING_SPEED`]). A speck that
//! drifts out of its box comes back in at the opposite face, so the room
//! never runs out of dust.
//!
//! Every random number comes from one explicitly seeded [`Rng`], so the
//! same seed and the same steps give bit-identical motes: a snapshot taken
//! and replayed reproduces them exactly.
//!
//! Drawing is one instanced draw ([`crate::Program::Motes`]): the shader
//! lights each speck from the scene's lights *through the shadow maps*,
//! so motes outside the beam receive only the faint ambient light and
//! disappear.

use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::{float, Vec3};

use crate::scene::MeshId;

/// How long a mote's drift takes to forget its direction, seconds.
pub const DRIFT_TIME: f64 = 2.0;
/// The typical speed of the air's eddies that carry the motes, m/s.
pub const DRIFT_SPEED: f64 = 0.03;
/// How fast dust settles in still air, m/s (a 10 µm speck: about
/// 3 mm per second, by Stokes' law).
pub const SETTLING_SPEED: f64 = 0.003;

/// A cloud of dust motes drifting inside a box.
#[derive(Debug, Clone, PartialEq)]
pub struct Motes {
    /// The mesh each mote is drawn with (a small sphere).
    pub mesh: MeshId,
    /// Drawn radius of each mote, metres. Real dust is far smaller than a
    /// pixel; motes are drawn at a visible size with the brightness the
    /// real speck would have per unit of area.
    pub radius: f64,
    /// How much of the light hitting a mote it scatters back out (`0..1`).
    pub albedo: [f32; 3],
    /// The motes' Henyey–Greenstein asymmetry: how strongly they throw
    /// light forward ([`crate::media::henyey_greenstein`]).
    pub g: f64,
    /// Lowest corner of the box the motes live in, metres.
    pub min: Vec3,
    /// Highest corner of the box, metres.
    pub max: Vec3,
    state: MotesState,
}

/// Everything about a cloud of motes that changes as it steps: a snapshot
/// to replay from.
#[derive(Debug, Clone, PartialEq)]
pub struct MotesState {
    /// Each mote's position, metres.
    pub positions: Vec<Vec3>,
    /// Each mote's velocity, m/s.
    pub velocities: Vec<Vec3>,
    /// The random stream that nudges them.
    pub rng: Rng,
    /// How many steps have been taken.
    pub steps: u64,
}

impl Motes {
    /// `count` motes scattered evenly through the box `min..max`, drawn with
    /// `mesh` at `radius`, all from `seed`.
    pub fn new(mesh: MeshId, count: usize, min: Vec3, max: Vec3, radius: f64, seed: u64) -> Motes {
        let mut rng = Rng::new(seed);
        let mut positions = Vec::with_capacity(count);
        let mut velocities = Vec::with_capacity(count);
        for _ in 0..count {
            positions.push(Vec3::new(
                rng.range(min.x, max.x),
                rng.range(min.y, max.y),
                rng.range(min.z, max.z),
            ));
            velocities.push(Vec3::new(
                rng.normal_with(0.0, DRIFT_SPEED),
                rng.normal_with(0.0, DRIFT_SPEED),
                rng.normal_with(0.0, DRIFT_SPEED),
            ));
        }
        Motes {
            mesh,
            radius,
            albedo: [0.8, 0.78, 0.72],
            g: 0.6,
            min,
            max,
            state: MotesState {
                positions,
                velocities,
                rng,
                steps: 0,
            },
        }
    }

    /// Where every mote is now.
    pub fn positions(&self) -> &[Vec3] {
        &self.state.positions
    }

    /// How many steps the cloud has taken.
    pub fn steps(&self) -> u64 {
        self.state.steps
    }

    /// A copy of the changing state, to [`Motes::restore`] later.
    pub fn snapshot(&self) -> MotesState {
        self.state.clone()
    }

    /// Puts the cloud back exactly as it was at `snapshot`.
    pub fn restore(&mut self, snapshot: &MotesState) {
        self.state.clone_from(snapshot);
    }

    /// Advances every mote by `dt` seconds (a fixed step: call it with the
    /// same `dt` every time for a reproducible run).
    ///
    /// Velocity (Ornstein–Uhlenbeck, exact for a step of any size):
    /// `v ← v·a + σ·√(1 − a²)·n`, with `a = e^(−dt/τ)`, `σ` the eddy speed
    /// and `n` a standard normal draw per axis. The vertical velocity
    /// relaxes toward `−settling` instead of 0. Then `x ← x + v·dt`,
    /// wrapped into the box.
    pub fn step(&mut self, dt: f64) {
        let a = float::exp(-dt.max(0.0) / DRIFT_TIME);
        let kick = DRIFT_SPEED * float::sqrt((1.0 - a * a).max(0.0));
        let (min, max) = (self.min, self.max);
        let s = &mut self.state;
        for (p, v) in s.positions.iter_mut().zip(s.velocities.iter_mut()) {
            let n = Vec3::new(s.rng.normal(), s.rng.normal(), s.rng.normal());
            v.x = v.x * a + kick * n.x;
            v.y = (v.y + SETTLING_SPEED) * a - SETTLING_SPEED + kick * n.y;
            v.z = v.z * a + kick * n.z;
            *p = Vec3::new(
                wrap(p.x + v.x * dt, min.x, max.x),
                wrap(p.y + v.y * dt, min.y, max.y),
                wrap(p.z + v.z * dt, min.z, max.z),
            );
        }
        s.steps += 1;
    }
}

/// `x` folded into `lo..hi`: leave through one face, come back through the
/// opposite one.
fn wrap(x: f64, lo: f64, hi: f64) -> f64 {
    let span = hi - lo;
    if span <= 0.0 {
        return lo;
    }
    let t = (x - lo) / span;
    lo + (t - float::floor(t)) * span
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cloud(seed: u64) -> Motes {
        Motes::new(
            MeshId(0),
            200,
            Vec3::new(-1.0, 0.0, -1.0),
            Vec3::new(1.0, 2.0, 1.0),
            0.004,
            seed,
        )
    }

    fn bits(m: &Motes) -> Vec<u64> {
        m.positions()
            .iter()
            .flat_map(|p| [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()])
            .collect()
    }

    /// Determinism: take a snapshot partway through, run on, then restore
    /// the snapshot and run the same steps again. Every coordinate of
    /// every mote matches to the last bit (zero differing bits), because
    /// the random stream is part of the snapshot. Replay and undo rely on
    /// exactly this.
    #[test]
    fn motes_snapshot_replay_is_bit_identical() {
        let dt = 1.0 / 60.0;
        let mut m = cloud(7);
        for _ in 0..30 {
            m.step(dt);
        }
        let snap = m.snapshot();
        for _ in 0..60 {
            m.step(dt);
        }
        let first = bits(&m);
        m.restore(&snap);
        assert_eq!(m.steps(), 30);
        for _ in 0..60 {
            m.step(dt);
        }
        let differing: u32 = first
            .iter()
            .zip(bits(&m))
            .map(|(a, b)| (a ^ b).count_ones())
            .sum();
        assert_eq!(differing, 0);
    }

    /// The seed decides everything: two clouds from the same seed stay
    /// identical step for step, and a different seed gives different dust.
    #[test]
    fn same_seed_same_dust() {
        let (mut a, mut b, mut c) = (cloud(3), cloud(3), cloud(4));
        for _ in 0..50 {
            a.step(0.02);
            b.step(0.02);
            c.step(0.02);
        }
        assert_eq!(bits(&a), bits(&b));
        assert_ne!(bits(&a), bits(&c));
    }

    /// Motes never leave their box: one drifting out of a face comes back
    /// in through the opposite face, so the room keeps its dust.
    #[test]
    fn motes_stay_in_their_box() {
        let mut m = cloud(11);
        for _ in 0..2000 {
            m.step(0.05);
        }
        for p in m.positions() {
            assert!(p.x >= -1.0 && p.x <= 1.0, "{p:?}");
            assert!(p.y >= 0.0 && p.y <= 2.0, "{p:?}");
            assert!(p.z >= -1.0 && p.z <= 1.0, "{p:?}");
        }
        assert_eq!(wrap(1.25, -1.0, 1.0), -0.75);
        assert_eq!(wrap(-1.5, -1.0, 1.0), 0.5);
    }

    /// Motes drift gently: after many steps their average speed is about
    /// the eddy speed (√3 · 3 cm/s for three axes, within a margin), not
    /// growing without bound and not frozen. Dust floats, it does not fly.
    #[test]
    fn motes_drift_at_the_speed_of_the_air() {
        let mut m = cloud(5);
        for _ in 0..600 {
            m.step(1.0 / 60.0);
        }
        let v = &m.snapshot().velocities;
        let rms = float::sqrt(v.iter().map(|v| v.length_squared()).sum::<f64>() / v.len() as f64);
        let want = DRIFT_SPEED * float::sqrt(3.0);
        assert!(rms > want * 0.7 && rms < want * 1.3, "{rms} vs {want}");
    }
}
