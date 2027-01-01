//! N-body gravitational [`System`] implementing [`simbiguity_core::Simulation`]
//! and [`simbiguity_core::Snapshot`].

use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds};
use simbiguity_math::Vec3;

use crate::constants::G_NEWTON;
use crate::error::OrbitsError;
use crate::integrate::{step_system, Integrator};
use crate::kepler::{propagate_universal, state_to_elements, Elements};
pub use crate::presets::{
    circular_speed, kozai_constant, kozai_max_eccentricity, KOZAI_CRITICAL_INCLINATION_RAD,
};
pub use crate::system_sim::{SystemInput, SystemSnapshot, SystemState};

/// Newtype identifier for a massive body inside a [`System`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BodyId(pub usize);

impl BodyId {
    /// The zero-based index into [`System::bodies`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// Newtype identifier for a massless test particle inside a [`System`],
/// returned by [`System::add_test_particle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TestParticleId(pub usize);

impl TestParticleId {
    /// The zero-based index into [`System::particles`].
    pub const fn index(self) -> usize {
        self.0
    }
}

/// A gravitating body carrying its gravitational parameter `GM` (`m³/s²`),
/// position (`m`), and velocity (`m/s`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    /// Standard gravitational parameter `GM` in `m³/s²`.
    pub gm: f64,
    /// Ecliptic Cartesian position in metres.
    pub pos: Vec3,
    /// Ecliptic Cartesian velocity in metres per second.
    pub vel: Vec3,
}

/// A massless test particle (spacecraft, asteroid, or Trojan) feeling gravity
/// from every massive [`Body`] without perturbing them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TestParticle {
    /// Ecliptic Cartesian position in metres.
    pub pos: Vec3,
    /// Ecliptic Cartesian velocity in metres per second.
    pub vel: Vec3,
}

/// Deterministic `f64` gravitational n-body simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct System {
    pub(crate) state: SystemState,
    pub(crate) integrator: Integrator,
    pub(crate) rng: Rng,
    acc_scratch: Vec<Vec3>,
}

impl System {
    /// Creates an empty n-body system using `integrator` and default seed `1`.
    pub fn new(integrator: Integrator) -> Self {
        Self::with_seed(integrator, 1)
    }

    /// Creates an empty n-body system using `integrator` and explicit `seed`.
    pub fn with_seed(integrator: Integrator, seed: u64) -> Self {
        Self {
            state: SystemState {
                bodies: Vec::new(),
                particles: Vec::new(),
                time_s: 0.0,
                steps: 0,
            },
            integrator,
            rng: Rng::new(seed),
            acc_scratch: Vec::new(),
        }
    }

    /// Adds a massive gravitating body to the system and returns its [`BodyId`].
    pub fn add_body(&mut self, gm: f64, pos: Vec3, vel: Vec3) -> Result<BodyId, OrbitsError> {
        if !gm.is_finite() || gm <= 0.0 {
            return Err(OrbitsError::InvalidParameter {
                name: "gm",
                value: gm,
            });
        }
        if !pos.is_finite() || !vel.is_finite() {
            return Err(OrbitsError::InvalidParameter {
                name: "state",
                value: f64::NAN,
            });
        }
        let id = BodyId(self.state.bodies.len());
        self.state.bodies.push(Body { gm, pos, vel });
        Ok(id)
    }

    /// Adds a massless test particle and returns its [`TestParticleId`].
    pub fn add_test_particle(
        &mut self,
        pos: Vec3,
        vel: Vec3,
    ) -> Result<TestParticleId, OrbitsError> {
        if !pos.is_finite() || !vel.is_finite() {
            return Err(OrbitsError::InvalidParameter {
                name: "particle_state",
                value: f64::NAN,
            });
        }
        let id = TestParticleId(self.state.particles.len());
        self.state.particles.push(TestParticle { pos, vel });
        Ok(id)
    }

    /// Returns the massless test particle with identifier `id`, if it exists.
    pub fn test_particle(&self, id: TestParticleId) -> Option<&TestParticle> {
        self.state.particles.get(id.index())
    }

    /// Clears all test particles.
    pub fn clear_test_particles(&mut self) {
        self.state.particles.clear();
    }

    /// Returns the currently selected [`Integrator`].
    pub fn integrator(&self) -> Integrator {
        self.integrator
    }

    /// Replaces the active [`Integrator`].
    pub fn set_integrator(&mut self, integrator: Integrator) {
        self.integrator = integrator;
    }

    /// Returns all massive bodies.
    pub fn bodies(&self) -> &[Body] {
        &self.state.bodies
    }

    /// Returns mutable access to massive bodies.
    pub fn bodies_mut(&mut self) -> &mut [Body] {
        &mut self.state.bodies
    }

    /// Returns all massless test particles.
    pub fn particles(&self) -> &[TestParticle] {
        &self.state.particles
    }

    /// Elapsed simulation time in seconds.
    pub fn time_s(&self) -> f64 {
        self.state.time_s
    }

    /// Completed fixed steps.
    pub fn steps(&self) -> u64 {
        self.state.steps
    }

    /// Returns the centre-of-mass `(position_m, velocity_m_s)` of all massive bodies.
    pub fn barycentre(&self) -> (Vec3, Vec3) {
        let mut gm_tot = 0.0;
        let mut r = Vec3::ZERO;
        let mut v = Vec3::ZERO;
        for b in &self.state.bodies {
            gm_tot += b.gm;
            r += b.pos * b.gm;
            v += b.vel * b.gm;
        }
        if gm_tot <= 0.0 {
            (Vec3::ZERO, Vec3::ZERO)
        } else {
            (r / gm_tot, v / gm_tot)
        }
    }

    /// Translates all bodies and test particles into the barycentric rest frame
    /// so total linear momentum and centre-of-mass position are zero.
    pub fn shift_to_barycentre(&mut self) {
        let (r_cm, v_cm) = self.barycentre();
        for b in &mut self.state.bodies {
            b.pos -= r_cm;
            b.vel -= v_cm;
        }
        for p in &mut self.state.particles {
            p.pos -= r_cm;
            p.vel -= v_cm;
        }
    }

    /// Total mechanical energy of the massive bodies in Joules (`J`), computed
    /// via exact `GM` sums scaled by `1 / G`.
    pub fn energy(&self) -> f64 {
        let bodies = &self.state.bodies;
        let n = bodies.len();
        let mut ke_gm = 0.0;
        let mut pe_gm = 0.0;
        for i in 0..n {
            ke_gm += 0.5 * bodies[i].gm * bodies[i].vel.length_squared();
            for j in (i + 1)..n {
                let r = (bodies[j].pos - bodies[i].pos).length();
                if r > 0.0 {
                    pe_gm -= bodies[i].gm * bodies[j].gm / r;
                }
            }
        }
        (ke_gm + pe_gm) / G_NEWTON
    }

    /// Total angular momentum vector `L = Σ m_i (r_i × v_i)` in `kg·m²/s`.
    pub fn angular_momentum(&self) -> Vec3 {
        let mut l_gm = Vec3::ZERO;
        for b in &self.state.bodies {
            l_gm += b.pos.cross(b.vel) * b.gm;
        }
        l_gm / G_NEWTON
    }

    /// Point query: returns the position of `body` at simulation time `t_s`
    /// (metres). When `t_s == self.time_s()`, returns the current integrated
    /// position directly; otherwise propagates the osculating two-body orbit
    /// around body `0` by `t_s - self.time_s()`.
    pub fn position_of(&self, body: BodyId, t_s: f64) -> Result<Vec3, OrbitsError> {
        let count = self.state.bodies.len();
        let b = self
            .state
            .bodies
            .get(body.0)
            .ok_or(OrbitsError::InvalidBodyIndex {
                index: body.0,
                count,
            })?;
        if !t_s.is_finite() {
            return Err(OrbitsError::InvalidParameter {
                name: "t_s",
                value: t_s,
            });
        }
        let dt = t_s - self.state.time_s;
        if dt == 0.0 || body.0 == 0 {
            return Ok(b.pos);
        }
        let central = self.state.bodies[0];
        let rel_r = b.pos - central.pos;
        let rel_v = b.vel - central.vel;
        let (prop_r, _) = propagate_universal(rel_r, rel_v, central.gm + b.gm, dt)?;
        Ok(central.pos + central.vel * dt + prop_r)
    }

    /// Returns the instantaneous osculating Keplerian [`Elements`] of `body`
    /// relative to body `0` (the central star).
    pub fn osculating_elements(&self, body: BodyId) -> Result<Elements, OrbitsError> {
        let count = self.state.bodies.len();
        if count < 2 {
            return Err(OrbitsError::EmptySystem);
        }
        if body.0 == 0 || body.0 >= count {
            return Err(OrbitsError::InvalidBodyIndex {
                index: body.0,
                count,
            });
        }
        let central = self.state.bodies[0];
        let b = self.state.bodies[body.0];
        state_to_elements(b.pos - central.pos, b.vel - central.vel, central.gm + b.gm)
    }

    /// Returns the instantaneous osculating Keplerian [`Elements`] of test
    /// particle `particle` relative to body `0`.
    pub fn particle_osculating_elements(
        &self,
        particle: TestParticleId,
    ) -> Result<Elements, OrbitsError> {
        let central = self.state.bodies.first().ok_or(OrbitsError::EmptySystem)?;
        let index = particle.index();
        let p = self
            .state
            .particles
            .get(index)
            .ok_or(OrbitsError::InvalidBodyIndex {
                index,
                count: self.state.particles.len(),
            })?;
        state_to_elements(p.pos - central.pos, p.vel - central.vel, central.gm)
    }

    /// Advances the system by a strictly positive finite `dt`, returning an
    /// error on invalid `dt` or solver failure.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), OrbitsError> {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return Err(OrbitsError::InvalidParameter {
                name: "dt",
                value: dt_s,
            });
        }
        step_system(
            self.integrator,
            &mut self.state.bodies,
            &mut self.state.particles,
            dt_s,
            &mut self.acc_scratch,
        )?;
        self.state.time_s += dt_s;
        self.state.steps += 1;
        Ok(())
    }

    /// Deterministic 64-bit FNV-1a fingerprint over every body, particle,
    /// elapsed time, and step counter.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix_u64 = |hash: &mut u64, word: u64| {
            for b in word.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        let mix_f64 = |hash: &mut u64, v: f64| {
            let bits = if v == 0.0 { 0u64 } else { v.to_bits() };
            mix_u64(hash, bits);
        };
        mix_u64(&mut h, self.state.bodies.len() as u64);
        mix_u64(&mut h, self.state.particles.len() as u64);
        for b in &self.state.bodies {
            mix_f64(&mut h, b.gm);
            mix_f64(&mut h, b.pos.x);
            mix_f64(&mut h, b.pos.y);
            mix_f64(&mut h, b.pos.z);
            mix_f64(&mut h, b.vel.x);
            mix_f64(&mut h, b.vel.y);
            mix_f64(&mut h, b.vel.z);
        }
        for p in &self.state.particles {
            mix_f64(&mut h, p.pos.x);
            mix_f64(&mut h, p.pos.y);
            mix_f64(&mut h, p.pos.z);
            mix_f64(&mut h, p.vel.x);
            mix_f64(&mut h, p.vel.y);
            mix_f64(&mut h, p.vel.z);
        }
        mix_f64(&mut h, self.state.time_s);
        mix_u64(&mut h, self.state.steps);
        h
    }
}
