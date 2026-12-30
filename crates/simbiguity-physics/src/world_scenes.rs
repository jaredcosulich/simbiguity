//! Preset simulation scenes built directly on [`World`]: orbits, multi-body
//! choreography, rigid-body drops, and a deterministic ball pit.

use simbiguity_math::vec::Vec3;

use crate::constraints::Ground;
use crate::error::PhysicsError;
use crate::world::World;

impl World {
    /// Scene: one 1 kg planet in a circular orbit around an attractor with
    /// G·M = 1, starting at r = 1 m with speed 1 m/s; uniform gravity off.
    pub fn setup_orbit(&mut self) -> Result<(), PhysicsError> {
        self.gravity.acceleration = Vec3::ZERO;
        self.add_attractor(Vec3::ZERO, 1.0, 0.0);
        let p = self.add_particle(1.0, Vec3::new(1.0, 0.0, 0.0), false)?;
        self.particles[p.index()].velocity = Vec3::new(0.0, 1.0, 0.0);
        Ok(())
    }

    /// Scene: a binary star, two equal 1 kg masses 2 m apart orbiting their
    /// common centre under mutual gravity with G = 1; uniform gravity off.
    pub fn setup_binary(&mut self) -> Result<(), PhysicsError> {
        self.gravity.acceleration = Vec3::ZERO;
        self.mutual_gravity = Some(1.0);
        let p1 = self.add_particle(1.0, Vec3::new(1.0, 0.0, 0.0), false)?;
        self.particles[p1.index()].velocity = Vec3::new(0.0, 0.5, 0.0);
        let p2 = self.add_particle(1.0, Vec3::new(-1.0, 0.0, 0.0), false)?;
        self.particles[p2.index()].velocity = Vec3::new(0.0, -0.5, 0.0);
        Ok(())
    }

    /// Scene: the famous figure-eight three-body orbit (Chenciner and
    /// Montgomery), three equal masses chasing each other along one figure
    /// eight under mutual gravity with G = 1.
    pub fn setup_figure_eight(&mut self) -> Result<(), PhysicsError> {
        self.gravity.acceleration = Vec3::ZERO;
        self.mutual_gravity = Some(1.0);
        let p1 = Vec3::new(0.97000436, -0.24308753, 0.0);
        let p2 = Vec3::new(-0.97000436, 0.24308753, 0.0);
        let p3 = Vec3::new(0.0, 0.0, 0.0);
        let v1 = Vec3::new(0.466203685, 0.43236573, 0.0);
        let v2 = Vec3::new(0.466203685, 0.43236573, 0.0);
        let v3 = Vec3::new(-0.93240737, -0.86473146, 0.0);

        let idx1 = self.add_particle(1.0, p1, false)?;
        self.particles[idx1.index()].velocity = v1;
        let idx2 = self.add_particle(1.0, p2, false)?;
        self.particles[idx2.index()].velocity = v2;
        let idx3 = self.add_particle(1.0, p3, false)?;
        self.particles[idx3.index()].velocity = v3;
        Ok(())
    }

    /// Scene: the tennis-racket (Dzhanibekov) effect. A box spun mostly about
    /// its intermediate axis in zero gravity periodically flips over.
    pub fn setup_tennis_racket(&mut self) -> Result<(), PhysicsError> {
        let b = crate::rigid::RigidBody::new_box(
            1.0,
            Vec3::new(1.0, 3.0, 0.2),
            Vec3::new(0.0, 5.0, 0.0),
        )?;
        self.bodies.push(b);
        // Box 2×6×0.4 m has I_z (3.33) > I_x (3.01) > I_y (0.35), so X is the
        // intermediate axis; spinning mostly about X with a small nudge triggers
        // the Dzhanibekov flip.
        self.bodies[0].angular_velocity = Vec3::new(10.0, 0.1, 0.1);
        self.gravity.acceleration = Vec3::ZERO;
        self.ground = None;
        Ok(())
    }

    /// Scene: a 1 kg, 0.5 m sphere dropped onto the ground under Earth
    /// gravity, where friction turns its fall into bouncing and rolling.
    pub fn setup_rolling_ramp(&mut self) -> Result<(), PhysicsError> {
        let mut b = crate::rigid::RigidBody::new_sphere(1.0, 0.5, Vec3::new(-4.0, 3.0, 0.0))?;
        b.linear_velocity = Vec3::new(2.0, 0.0, 0.0);
        b.restitution = 0.5;
        b.friction = 0.5;
        self.bodies.push(b);
        self.ground = Some(crate::constraints::Ground {
            y: 0.0,
            restitution: 0.5,
            friction: 0.5,
        });
        self.gravity.acceleration = Vec3::new(0.0, -9.81, 0.0);
        Ok(())
    }

    /// Scene: a tilted 1 kg cube (1 m sides) dropped from 5 m onto the
    /// ground, so it lands on a corner and tumbles.
    pub fn setup_box_drop(&mut self) -> Result<(), PhysicsError> {
        let mut b = crate::rigid::RigidBody::new_box(
            1.0,
            Vec3::new(0.5, 0.5, 0.5),
            Vec3::new(0.0, 5.0, 0.0),
        )?;
        b.orientation = simbiguity_math::Quat::from_axis_angle(
            Vec3::new(1.0, 1.0, 1.0).normalize().unwrap_or(Vec3::Y),
            0.5,
        );
        b.restitution = 0.5;
        b.friction = 0.5;
        self.bodies.push(b);
        self.ground = Some(crate::constraints::Ground {
            y: 0.0,
            restitution: 0.5,
            friction: 0.5,
        });
        self.gravity.acceleration = Vec3::new(0.0, -9.81, 0.0);
        Ok(())
    }

    /// Scene: a square pen walled by pinned balls, filled with `count` 0.1 m
    /// balls dropped from pseudo-random heights. The positions come from a
    /// fixed-seed generator, so every run is identical.
    pub fn setup_deterministic_ball_pit(&mut self, count: u32) {
        self.gravity.acceleration = Vec3::new(0.0, -9.81, 0.0);
        self.ground = Some(Ground {
            y: 0.0,
            restitution: 0.2,
            friction: 0.5,
        });

        for x in -10..=10 {
            if let Ok(p) = self.add_ball(1.0, Vec3::new(x as f64 * 0.2, 0.1, 10.2), 0.1, 0.2) {
                self.particles[p.index()].pinned = true;
            }
            if let Ok(p) = self.add_ball(1.0, Vec3::new(x as f64 * 0.2, 0.1, -10.2), 0.1, 0.2) {
                self.particles[p.index()].pinned = true;
            }
        }
        for z in -10..=10 {
            if let Ok(p) = self.add_ball(1.0, Vec3::new(10.2, 0.1, z as f64 * 0.2), 0.1, 0.2) {
                self.particles[p.index()].pinned = true;
            }
            if let Ok(p) = self.add_ball(1.0, Vec3::new(-10.2, 0.1, z as f64 * 0.2), 0.1, 0.2) {
                self.particles[p.index()].pinned = true;
            }
        }

        let mut seed = 42u32;
        for _ in 0..count {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = ((seed as f64 / u32::MAX as f64) - 0.5) * 18.0;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let y = (seed as f64 / u32::MAX as f64) * 10.0 + 1.0;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let z = ((seed as f64 / u32::MAX as f64) - 0.5) * 18.0;
            let _ = self.add_ball(1.0, Vec3::new(x, y, z), 0.1, 0.2);
        }
    }
}
