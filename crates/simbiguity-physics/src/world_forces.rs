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
            if let Some(particle) = self.particles.get_mut(p.index()) {
                if !particle.pinned {
                    particle.force -= particle.velocity * c;
                }
            }
        }
    }

    /// Adds quadratic (Newton) air drag F = −c·|v|·v to a particle, with
    /// drag coefficient `c` in kg/m. Errors if the particle does not exist
    /// or `c` is negative, infinite, or NaN.
    pub fn add_quadratic_drag(&mut self, particle: ParticleId, c: f64) -> Result<(), PhysicsError> {
        if particle.index() >= self.particles.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if !c.is_finite() || c < 0.0 {
            return Err(PhysicsError::InvalidParameter);
        }
        self.quadratic_drags.push((particle, c));
        Ok(())
    }

    /// Adds each quadratic drag force −c·|v|·v to its (unpinned) particle's
    /// force.
    pub fn apply_quadratic_drags(&mut self) {
        for &(p, c) in &self.quadratic_drags {
            if let Some(particle) = self.particles.get_mut(p.index()) {
                if !particle.pinned {
                    let v = particle.velocity;
                    particle.force -= v * (c * v.length());
                }
            }
        }
    }

    /// Adds each drive's force at simulated time `time` (seconds) to its
    /// (unpinned) particle's force.
    pub fn apply_drives(&mut self, time: f64) {
        for (p, drive) in &self.drives {
            if let Some(particle) = self.particles.get_mut(p.index()) {
                if !particle.pinned {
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
                    particle.force += drive.axis * mag;
                }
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
            let (Some(a), Some(b)) = (self.particles.get(i1), self.particles.get(i2)) else {
                continue;
            };
            let (p1, v1) = (a.position, a.velocity);
            let (p2, v2) = (b.position, b.velocity);

            let diff = p2 - p1;
            let dist = diff.length();
            if dist > 1e-9 {
                let dir = diff / dist;
                let stretch = dist - s.rest_length;
                let force_mag = s.k * stretch;

                let rel_v = v2 - v1;
                let damp_force_mag = s.damping * rel_v.dot(dir);

                let total_force = dir * (force_mag + damp_force_mag);
                if let Some(a) = self.particles.get_mut(i1) {
                    a.force += total_force;
                }
                if let Some(b) = self.particles.get_mut(i2) {
                    b.force -= total_force;
                }
            }
        }
    }

    /// Adds the softened inverse-square pull G·M·m / (r² + ε²) of every
    /// attractor to each unpinned particle.
    pub fn apply_attractors(&mut self) {
        for p in &mut self.particles {
            if p.pinned {
                continue;
            }
            let pos = p.position;
            let m = p.mass;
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

            p.force += force;
        }
    }

    /// If [`World::mutual_gravity`] is set, adds Newton's G·m₁·m₂ / r² pull
    /// between every pair of particles (skipping pinned ones).
    pub fn apply_mutual_gravity(&mut self) {
        if let Some(g) = self.mutual_gravity {
            let mut slice = self.particles.as_mut_slice();
            while let Some((p1, rest)) = slice.split_first_mut() {
                for p2 in rest.iter_mut() {
                    let diff = p2.position - p1.position;
                    let r2 = diff.length_squared();
                    let denom = r2 * simbiguity_math::float::sqrt(r2);
                    if denom > 1e-12 {
                        let force = diff * (g * p1.mass * p2.mass / denom);
                        if !p1.pinned {
                            p1.force += force;
                        }
                        if !p2.pinned {
                            p2.force -= force;
                        }
                    }
                }
                slice = rest;
            }
        }
    }

    /// Recomputes every particle's net force from scratch at time `time`
    /// (seconds): gravity, attractors, mutual gravity, pushes, springs,
    /// linear and quadratic drag, and drives.
    #[inline(never)]
    pub fn apply_forces(&mut self, active_pushes: &[(ParticleId, Vec3)], time: f64) {
        self.apply_gravity();
        self.apply_attractors();
        self.apply_mutual_gravity();
        self.apply_external_pushes(active_pushes);
        self.apply_spring_forces();
        self.apply_drags();
        self.apply_quadratic_drags();
        self.apply_drives(time);
    }
}
