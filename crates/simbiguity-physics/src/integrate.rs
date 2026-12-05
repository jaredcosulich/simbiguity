#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Integrator {
    ExplicitEuler,
    SymplecticEuler,
    VelocityVerlet,
}

use crate::world::Particle;

pub fn step_explicit_euler(particles: &mut [Particle], dt: f64) {
    for p in particles {
        if !p.pinned {
            p.position += p.velocity * dt;
            p.velocity += (p.force / p.mass) * dt;
        }
    }
}

pub fn step_symplectic_euler(particles: &mut [Particle], dt: f64) {
    for p in particles {
        if !p.pinned {
            p.velocity += (p.force / p.mass) * dt;
            p.position += p.velocity * dt;
        }
    }
}

pub fn step_velocity_verlet_part1(particles: &mut [Particle], dt: f64) {
    for p in particles {
        if !p.pinned {
            p.velocity += (p.force / p.mass) * (dt * 0.5);
            p.position += p.velocity * dt;
        }
    }
}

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
