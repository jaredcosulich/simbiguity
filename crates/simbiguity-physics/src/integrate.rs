//! Integrators: the recipes that turn forces into motion, one time step at a
//! time. Comparing them shows why the order of updates matters.

/// Which numerical method [`crate::World::step`] uses to advance particles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Integrator {
    /// Move with the old velocity, then update velocity. Simple, but it adds
    /// energy every step, so orbits spiral outward.
    ExplicitEuler,
    /// Update velocity first, then move with the new one. Same cost as
    /// explicit Euler but keeps energy bounded: a good default for games.
    SymplecticEuler,
    /// Half-kick, drift, recompute forces, half-kick. Second-order accurate
    /// and energy-friendly; the world's default.
    VelocityVerlet,
}

use crate::world::Particle;

/// Explicit (forward) Euler: x += v·dt, then v += (F/m)·dt, for every
/// unpinned particle. `dt` is in seconds.
pub fn step_explicit_euler(particles: &mut [Particle], dt: f64) {
    for p in particles {
        if !p.pinned {
            p.position += p.velocity * dt;
            p.velocity += (p.force / p.mass) * dt;
        }
    }
}

/// Symplectic (semi-implicit) Euler: v += (F/m)·dt, then x += v·dt using the
/// new velocity, for every unpinned particle. `dt` is in seconds.
pub fn step_symplectic_euler(particles: &mut [Particle], dt: f64) {
    for p in particles {
        if !p.pinned {
            p.velocity += (p.force / p.mass) * dt;
            p.position += p.velocity * dt;
        }
    }
}

/// First half of velocity Verlet: a half-step velocity kick
/// v += (F/m)·dt/2, then a full position drift x += v·dt, for every unpinned
/// particle. Forces must be recomputed before finishing the step.
pub fn step_velocity_verlet_part1(particles: &mut [Particle], dt: f64) {
    for p in particles {
        if !p.pinned {
            p.velocity += (p.force / p.mass) * (dt * 0.5);
            p.position += p.velocity * dt;
        }
    }
}

/// Records every particle's current velocity (the half-step velocity after
/// [`step_velocity_verlet_part1`]) and returns them, in m/s. It also kicks
/// unpinned particles by (F/m)·dt/2 provisionally;
/// [`velocity_verlet_step_v_final`] overwrites that from the saved values.
pub fn velocity_verlet_step_v_half(
    particles: &mut [Particle],
    dt: f64,
) -> alloc::vec::Vec<simbiguity_math::vec::Vec3> {
    let mut v_half = alloc::vec::Vec::with_capacity(particles.len());
    for p in particles {
        v_half.push(p.velocity);
        if !p.pinned {
            p.velocity += (p.force / p.mass) * (dt * 0.5);
        }
    }
    v_half
}

/// Second half-kick of velocity Verlet: sets v = v_half + (F/m)·dt/2 using
/// the freshly recomputed forces, for every unpinned particle.
pub fn velocity_verlet_step_v_final(
    particles: &mut [Particle],
    v_half: &[simbiguity_math::vec::Vec3],
    dt: f64,
) {
    for (i, p) in particles.iter_mut().enumerate() {
        if !p.pinned {
            p.velocity = v_half[i] + (p.force / p.mass) * (dt * 0.5);
        }
    }
}

use crate::rigid::RigidBody;

/// Advances rigid bodies by `dt` seconds with symplectic Euler: linear
/// velocity from force, position from velocity, then angular velocity from
/// torque (Euler's equations) and orientation from angular velocity.
pub fn step_rigid_bodies(bodies: &mut [RigidBody], dt: f64) {
    for b in bodies {
        b.linear_velocity += (b.force * b.inv_mass) * dt;
        b.position += b.linear_velocity * dt;

        let w_new = b.integrate_angular_velocity(dt);
        b.integrate_orientation(dt, w_new);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_math::vec::Vec3;

    /// Verifies Explicit Euler advances position using old velocity.
    #[test]
    fn test_explicit_euler() {
        let mut particles = [Particle {
            mass: 1.0,
            position: Vec3::ZERO,
            velocity: Vec3::new(1.0, 0.0, 0.0),
            force: Vec3::new(1.0, 0.0, 0.0),
            pinned: false,
            radius: 0.0,
            restitution: 0.0,
        }];
        step_explicit_euler(&mut particles, 1.0);
        assert_eq!(particles[0].position.x, 1.0);
        assert_eq!(particles[0].velocity.x, 2.0);
    }

    /// Verifies Symplectic Euler advances position using new velocity.
    #[test]
    fn test_symplectic_euler() {
        let mut particles = [Particle {
            mass: 1.0,
            position: Vec3::ZERO,
            velocity: Vec3::new(1.0, 0.0, 0.0),
            force: Vec3::new(1.0, 0.0, 0.0),
            pinned: false,
            radius: 0.0,
            restitution: 0.0,
        }];
        step_symplectic_euler(&mut particles, 1.0);
        assert_eq!(particles[0].velocity.x, 2.0);
        assert_eq!(particles[0].position.x, 2.0);
    }

    /// Verifies Velocity Verlet provisional velocity correctly advances and saves v_half.
    #[test]
    fn test_velocity_verlet_v_half_normal() {
        let mut particles = [Particle {
            mass: 1.0,
            position: Vec3::ZERO,
            velocity: Vec3::new(1.5, 0.0, 0.0),
            force: Vec3::new(1.0, 0.0, 0.0),
            pinned: false,
            radius: 0.0,
            restitution: 0.0,
        }];
        let v_half = velocity_verlet_step_v_half(&mut particles, 1.0);
        assert_eq!(v_half.len(), 1);
        assert_eq!(v_half[0].x, 1.5);
        assert_eq!(particles[0].velocity.x, 2.0);
    }

    /// Verifies Velocity Verlet v_half correctly ignores pinned particles.
    #[test]
    fn test_velocity_verlet_v_half_pinned() {
        let mut particles = [Particle {
            mass: 1.0,
            position: Vec3::ZERO,
            velocity: Vec3::new(1.5, 0.0, 0.0),
            force: Vec3::new(1.0, 0.0, 0.0),
            pinned: true,
            radius: 0.0,
            restitution: 0.0,
        }];
        let v_half = velocity_verlet_step_v_half(&mut particles, 1.0);
        assert_eq!(v_half.len(), 1);
        assert_eq!(v_half[0].x, 1.5);
        assert_eq!(particles[0].velocity.x, 1.5); // Unchanged
    }

    /// Verifies Velocity Verlet v_half handles empty particles array.
    #[test]
    fn test_velocity_verlet_v_half_empty() {
        let mut particles: [Particle; 0] = [];
        let v_half = velocity_verlet_step_v_half(&mut particles, 1.0);
        assert_eq!(v_half.len(), 0);
    }

    /// Verifies Velocity Verlet final velocity combines v_half with updated force.
    #[test]
    fn test_velocity_verlet_v_final_normal() {
        let mut particles = [Particle {
            mass: 1.0,
            position: Vec3::ZERO,
            velocity: Vec3::new(2.0, 0.0, 0.0), // Provisional velocity
            force: Vec3::new(2.0, 0.0, 0.0),    // New force F(t+dt)
            pinned: false,
            radius: 0.0,
            restitution: 0.0,
        }];
        let v_half = [Vec3::new(1.5, 0.0, 0.0)];
        velocity_verlet_step_v_final(&mut particles, &v_half, 1.0);
        assert_eq!(particles[0].velocity.x, 2.5);
    }

    /// Verifies Velocity Verlet final velocity ignores pinned particles.
    #[test]
    fn test_velocity_verlet_v_final_pinned() {
        let mut particles = [Particle {
            mass: 1.0,
            position: Vec3::ZERO,
            velocity: Vec3::new(2.0, 0.0, 0.0),
            force: Vec3::new(2.0, 0.0, 0.0),
            pinned: true,
            radius: 0.0,
            restitution: 0.0,
        }];
        let v_half = [Vec3::new(1.5, 0.0, 0.0)];
        velocity_verlet_step_v_final(&mut particles, &v_half, 1.0);
        assert_eq!(particles[0].velocity.x, 2.0); // Remains unchanged
    }

    /// Verifies Velocity Verlet final velocity handles empty array.
    #[test]
    fn test_velocity_verlet_v_final_empty() {
        let mut particles: [Particle; 0] = [];
        let v_half: [Vec3; 0] = [];
        velocity_verlet_step_v_final(&mut particles, &v_half, 1.0);
        assert_eq!(particles.len(), 0);
    }
}
