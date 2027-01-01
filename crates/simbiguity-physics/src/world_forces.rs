//! Force accumulation and external force configuration on [`World`]:
//! drives, drag, gravity, pushes, springs, attractors, and mutual gravity.

use simbiguity_math::vec::Vec3;

use crate::error::PhysicsError;
use crate::id::ParticleId;
use crate::world::World;

impl World {
    /// Attaches a driving force to a particle (for example to shake a
    /// mass-spring system at a chosen frequency). Returns
    /// [`PhysicsError::IndexOutOfBounds`] if the particle does not exist.
    pub fn add_drive(
        &mut self,
        particle: ParticleId,
        drive: crate::forces::Drive,
    ) -> Result<(), PhysicsError> {
        if particle.index() >= self.particles.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        self.drives.push((particle, drive));
        Ok(())
    }

    /// Adds linear air drag F = −c·v to a particle, with `c` in kg/s. Errors
    /// if the particle does not exist or `c` is negative or NaN.
    pub fn add_drag(&mut self, particle: ParticleId, c: f64) -> Result<(), PhysicsError> {
        if particle.index() >= self.particles.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if c.is_nan() || c < 0.0 {
            return Err(PhysicsError::InvalidParameter);
        }
        self.drags.push((particle, c));
        Ok(())
    }

    /// Adds each drag force −c·v to its (unpinned) particle's force.
    pub fn apply_drags(&mut self) {
        for &(p, c) in &self.drags {
            let idx = p.index();
            if !self.particles[idx].pinned {
                let v = self.particles[idx].velocity;
                self.particles[idx].force -= v * c;
            }
        }
    }

    /// Adds each drive's force at simulated time `time` (seconds) to its
    /// (unpinned) particle's force.
    pub fn apply_drives(&mut self, time: f64) {
        for (p, drive) in &self.drives {
            let idx = p.index();
            if !self.particles[idx].pinned {
                let mag = match drive.kind {
                    crate::forces::DriveKind::Sine => {
                        drive.amplitude
                            * simbiguity_math::float::sin(drive.omega * time + drive.phase)
                    }
                    crate::forces::DriveKind::Step => {
                        if time >= 0.0 {
                            drive.amplitude
                        } else {
                            0.0
                        }
                    }
                };
                self.particles[idx].force += drive.axis * mag;
            }
        }
    }

    /// Starts a new force tally: sets each unpinned particle's force to its
    /// weight m·g (pinned ones to zero) and each body's force to m·g with zero
    /// torque. Must run before the other `apply_*` force functions.
    pub fn apply_gravity(&mut self) {
        for p in &mut self.particles {
            if !p.pinned {
                p.force = p.mass * self.gravity.acceleration;
            } else {
                p.force = Vec3::ZERO;
            }
        }
        for b in &mut self.bodies {
            b.force = if b.kinematic {
                Vec3::ZERO
            } else {
                b.mass * self.gravity.acceleration
            };
            b.torque = Vec3::ZERO; // clear torque
        }
    }

    /// Adds user pushes, given as `(particle id, force in N)`, to the
    /// particles' forces. Out-of-range indices are ignored.
    pub fn apply_external_pushes(&mut self, active_pushes: &[(ParticleId, Vec3)]) {
        for &(index, force) in active_pushes {
            if let Some(p) = self.particles.get_mut(index.index()) {
                p.force += force;
            }
        }
    }

    /// Adds every spring's Hooke's-law pull k·(stretch) plus its damping force
    /// to both ends, equal and opposite (Newton's third law).
    pub fn apply_spring_forces(&mut self) {
        for s in &self.springs {
            let (i1, i2) = (s.p1.index(), s.p2.index());
            let p1 = self.particles[i1].position;
            let p2 = self.particles[i2].position;
            let v1 = self.particles[i1].velocity;
            let v2 = self.particles[i2].velocity;

            let diff = p2 - p1;
            let dist = diff.length();
            if dist > 1e-9 {
                let dir = diff / dist;
                let stretch = dist - s.rest_length;
                let force_mag = s.k * stretch;

                let rel_v = v2 - v1;
                let damp_force_mag = s.damping * rel_v.dot(dir);

                let total_force = dir * (force_mag + damp_force_mag);
                self.particles[i1].force += total_force;
                self.particles[i2].force -= total_force;
            }
        }
    }

    /// Adds the softened inverse-square pull G·M·m / (r² + ε²) of every
    /// attractor to each unpinned particle.
    pub fn apply_attractors(&mut self) {
        for i in 0..self.particles.len() {
            if self.particles[i].pinned {
                continue;
            }
            let pos = self.particles[i].position;
            let m = self.particles[i].mass;
            let mut force = Vec3::ZERO;

            for a in &self.attractors {
                let diff = a.position - pos;
                let r2 = diff.length_squared();
                let soft2 = a.softening * a.softening;
                let base = r2 + soft2;
                let denom = base * simbiguity_math::float::sqrt(base);
                if denom > 1e-12 {
                    force += diff * (a.gm * m / denom);
                }
            }

            self.particles[i].force += force;
        }
    }

    /// If [`World::mutual_gravity`] is set, adds Newton's G·m₁·m₂ / r² pull
    /// between every pair of particles (skipping pinned ones).
    pub fn apply_mutual_gravity(&mut self) {
        if let Some(g) = self.mutual_gravity {
            for i in 0..self.particles.len() {
                for j in (i + 1)..self.particles.len() {
                    let p1 = &self.particles[i];
                    let p2 = &self.particles[j];
                    let diff = p2.position - p1.position;
                    let r2 = diff.length_squared();
                    let denom = r2 * simbiguity_math::float::sqrt(r2);
                    if denom > 1e-12 {
                        let force = diff * (g * p1.mass * p2.mass / denom);
                        if !self.particles[i].pinned {
                            self.particles[i].force += force;
                        }
                        if !self.particles[j].pinned {
                            self.particles[j].force -= force;
                        }
                    }
                }
            }
        }
    }

    /// Recomputes every particle's net force from scratch at time `time`
    /// (seconds): gravity, attractors, mutual gravity, pushes, springs, drag
    /// and drives.
    pub fn apply_forces(&mut self, active_pushes: &[(ParticleId, Vec3)], time: f64) {
        self.apply_gravity();
        self.apply_attractors();
        self.apply_mutual_gravity();
        self.apply_external_pushes(active_pushes);
        self.apply_spring_forces();
        self.apply_drags();
        self.apply_drives(time);
    }
}
