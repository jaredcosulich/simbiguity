//! The physics world: everything that exists in one simulation, and the
//! fixed-timestep loop that moves it forward.

use crate::constraints::{Ground, Rod};
use crate::energy::Energy;
use crate::error::PhysicsError;
use crate::forces::{Attractor, Gravity, Spring};
use crate::integrate::Integrator;
use simbiguity_math::vec::Vec3;

/// A point mass: the simplest physical object, with mass and position but no
/// size or rotation (unless given a radius so it can collide as a ball).
#[derive(Debug, Clone)]
pub struct Particle {
    /// Mass, in kilograms.
    pub mass: f64,
    /// Position, in metres.
    pub position: Vec3,
    /// Velocity, in m/s.
    pub velocity: Vec3,
    /// Net force accumulated for the current step, in newtons.
    pub force: Vec3,
    /// A pinned particle is nailed in place: forces do not move it.
    pub pinned: bool,
    /// Collision radius, in metres. 0 means a pure point that never collides.
    pub radius: f64,
    /// Bounciness (0 to 1) used when this ball hits another ball or the
    /// ground; the smaller of the two values wins.
    pub restitution: f64,
}

/// A request to change the world, queued with [`World::apply`] and handled at
/// the start of the next [`World::step`] so inputs land on exact steps (which
/// keeps replays deterministic).
#[derive(Debug, Clone)]
pub enum PhysicsInput {
    /// Pushes one particle with an extra force for the next step.
    Push {
        /// Index of the particle in [`World::particles`].
        index: usize,
        /// The push, in newtons.
        force: Vec3,
    },
    /// Pushes rigid body `index` ([`World::bodies`]) with `force` newtons
    /// at world point `at`, for one step. Off-centre, it also turns the
    /// body by the torque `(at − centre) × force`: a hand on a door handle.
    PushBody {
        /// Index of the body in [`World::bodies`].
        index: usize,
        /// The push, in newtons.
        force: Vec3,
        /// Where the push lands, a point in world coordinates (metres).
        at: Vec3,
    },
    /// Pins a particle in place or releases it.
    SetPinned {
        /// Index of the particle in [`World::particles`].
        index: usize,
        /// `true` to pin, `false` to let it move.
        pinned: bool,
    },
    /// Changes uniform gravity.
    SetGravity {
        /// New gravitational acceleration, in m/s².
        acceleration: Vec3,
    },
    /// Sets the wind blowing on cloth `cloth` ([`World::cloths`]), m/s.
    #[cfg(feature = "cloth")]
    SetWind {
        /// Index of the cloth in [`World::cloths`].
        cloth: usize,
        /// Wind velocity, in m/s.
        velocity: Vec3,
    },
    /// Hand `hand` ([`World::hands`]) takes hold of body `body` at world
    /// point `at` (usually where a [`World::pick`] ray hit it).
    Grab {
        /// Index of the hand.
        hand: usize,
        /// Index of the body in [`World::bodies`].
        body: usize,
        /// The point taken hold of, world metres.
        at: Vec3,
    },
    /// Moves hand `hand` toward `wanted`, as seen from `eye`, and turns it
    /// to `turn` (see [`crate::hands::Hand::move_to`]).
    MoveHand {
        /// Index of the hand.
        hand: usize,
        /// The player's eye, world metres: the hand stays within reach.
        eye: Vec3,
        /// Where the player wants the hand, world metres.
        wanted: Vec3,
        /// How the hand is turned; a firm grip tilts the body with it.
        turn: simbiguity_math::Quat,
    },
    /// Switches precision mode for fine work on or off, with the player
    /// pointing at `wanted`.
    SetPrecision {
        /// Index of the hand.
        hand: usize,
        /// On or off.
        on: bool,
        /// Where the player is pointing now, world metres.
        wanted: Vec3,
    },
    /// Hand `hand` lets go of whatever it holds.
    Release {
        /// Index of the hand.
        hand: usize,
    },
}

/// One complete simulation: all particles, bodies, springs, rods, cloth and
/// force fields, plus the clock. Build it, then call [`World::step`] with a
/// fixed `dt` to advance it.
#[derive(Debug, Clone)]
pub struct World {
    /// The point masses (and balls) in the world.
    pub particles: alloc::vec::Vec<Particle>,
    /// The rigid bodies (spheres and boxes) in the world.
    pub bodies: alloc::vec::Vec<crate::rigid::RigidBody>,
    /// Damped Hooke's-law springs between particles.
    pub springs: alloc::vec::Vec<Spring>,
    /// Fixed-length rods between particles.
    pub rods: alloc::vec::Vec<Rod>,
    /// Uniform gravity acting on every particle and body.
    pub gravity: Gravity,
    /// The floor, if there is one.
    pub ground: Option<Ground>,
    /// Optional catalog material id for the infinite [`World::ground`] plane
    /// (e.g. `"granite"`, `"oak"`, `"wool-carpet"`), used for Hertzian impact
    /// stress and brittle fracture. Defaults to `"concrete"` when `None`.
    pub ground_material: Option<&'static str>,
    /// The method used to advance particles each step.
    pub integrator: Integrator,
    /// Inputs waiting to be applied at the start of the next step.
    pub input_queue: alloc::vec::Vec<PhysicsInput>,
    /// Fixed inverse-square attractors (suns) pulling on particles.
    pub attractors: alloc::vec::Vec<Attractor>,
    /// If set, every pair of particles attracts with this gravitational
    /// constant G (N·m²/kg²), as in an n-body problem.
    pub mutual_gravity: Option<f64>,
    /// Simulated time elapsed, in seconds.
    pub time: f64,
    /// Linear drag on particles as `(particle index, c)`: force −c·v, with c
    /// in kg/s.
    pub drags: alloc::vec::Vec<(usize, f64)>,
    /// Time-varying driving forces as `(particle index, drive)`.
    pub drives: alloc::vec::Vec<(usize, crate::forces::Drive)>,
    /// Ropes and sheets, stepped by their own XPBD solver alongside the
    /// particles and rigid bodies ([`crate::cloth`]).
    #[cfg(feature = "cloth")]
    pub cloths: alloc::vec::Vec<crate::cloth::Cloth>,
    /// Volumetric deformable soft bodies solved with stable neo-Hookean XPBD
    /// and optional von Mises plasticity ([`crate::softbody`]).
    #[cfg(feature = "softbody")]
    pub soft_bodies: alloc::vec::Vec<crate::softbody::SoftBody>,
    /// Granular particle sets (sand, gravel, soil, sugar) stepped with XPBD
    /// Coulomb friction and capillary cohesion ([`crate::granular`]).
    #[cfg(feature = "granular")]
    pub grain_sets: alloc::vec::Vec<crate::granular::GrainSet>,
    /// Deformable granular height-field patches that hold footprints and ruts
    /// ([`crate::ground_field`]).
    #[cfg(feature = "granular")]
    pub ground_fields: alloc::vec::Vec<crate::ground_field::GroundField>,
    /// Room geometry (triangle meshes) the rigid bodies collide with.
    pub statics: alloc::vec::Vec<crate::solver::StaticBody>,
    /// How rigid-body contacts are solved.
    pub rigid: crate::solver::RigidSettings,
    /// Last step's contact impulses (warm starting) and statistics.
    pub contacts: crate::solver::ContactCache,
    /// Hinges, sliders, ball joints and welds between rigid bodies
    /// ([`crate::joints`]).
    pub joints: alloc::vec::Vec<crate::joints::Joint>,
    /// The player's hands, holding bodies with human strength
    /// ([`crate::hands`]).
    pub hands: alloc::vec::Vec<crate::hands::Hand>,
    /// Gears, racks, ratchets, cams, lock stumps and escapements: rules
    /// that tie joints together into mechanisms ([`crate::mechanisms`]).
    pub couplings: alloc::vec::Vec<crate::mechanisms::Coupling>,
    /// Ropes over pulleys: tension-only cords with optional capstan friction
    /// and breaking tension ([`crate::rope`]).
    pub ropes: alloc::vec::Vec<crate::rope::Rope>,
    /// Brittle fracture events emitted during the most recent [`World::step`].
    #[cfg(feature = "fracture")]
    pub fracture_events: alloc::vec::Vec<crate::fracture::Fractured>,
}

impl World {
    /// Adds a rope or sheet of cloth and returns its index in
    /// [`World::cloths`].
    #[cfg(feature = "cloth")]
    pub fn add_cloth(&mut self, cloth: crate::cloth::Cloth) -> usize {
        self.cloths.push(cloth);
        self.cloths.len() - 1
    }

    /// Adds a volumetric deformable soft body and returns its index in
    /// [`World::soft_bodies`].
    #[cfg(feature = "softbody")]
    pub fn add_soft_body(&mut self, body: crate::softbody::SoftBody) -> usize {
        self.soft_bodies.push(body);
        self.soft_bodies.len() - 1
    }

    /// Adds a granular particle set and returns its index in
    /// [`World::grain_sets`].
    #[cfg(feature = "granular")]
    pub fn add_grain_set(&mut self, grains: crate::granular::GrainSet) -> usize {
        self.grain_sets.push(grains);
        self.grain_sets.len() - 1
    }

    /// Adds a deformable ground height-field patch and returns its index in
    /// [`World::ground_fields`].
    #[cfg(feature = "granular")]
    pub fn add_ground_field(&mut self, field: crate::ground_field::GroundField) -> usize {
        self.ground_fields.push(field);
        self.ground_fields.len() - 1
    }

    /// Simulated time elapsed since the world was created, in seconds.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Attaches a driving force to a particle (for example to shake a
    /// mass-spring system at a chosen frequency). Returns
    /// [`PhysicsError::IndexOutOfBounds`] if the particle does not exist.
    pub fn add_drive(
        &mut self,
        particle: usize,
        drive: crate::forces::Drive,
    ) -> Result<(), PhysicsError> {
        if particle >= self.particles.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        self.drives.push((particle, drive));
        Ok(())
    }

    /// Adds linear air drag F = −c·v to a particle, with `c` in kg/s. Errors
    /// if the particle does not exist or `c` is negative or NaN.
    pub fn add_drag(&mut self, particle: usize, c: f64) -> Result<(), PhysicsError> {
        if particle >= self.particles.len() {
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
            if !self.particles[p].pinned {
                let v = self.particles[p].velocity;
                self.particles[p].force -= v * c;
            }
        }
    }

    /// Adds each drive's force at simulated time `time` (seconds) to its
    /// (unpinned) particle's force.
    pub fn apply_drives(&mut self, time: f64) {
        for (p, drive) in &self.drives {
            if !self.particles[*p].pinned {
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
                self.particles[*p].force += drive.axis * mag;
            }
        }
    }

    /// Creates an empty world with Earth gravity (0, −9.81, 0) m/s², no
    /// ground, time 0 and the velocity Verlet integrator.
    pub fn new() -> Self {
        World {
            particles: alloc::vec::Vec::new(),
            bodies: alloc::vec::Vec::new(),
            springs: alloc::vec::Vec::new(),
            rods: alloc::vec::Vec::new(),
            gravity: Gravity {
                acceleration: Vec3::new(0.0, -9.81, 0.0),
            },
            ground: None,
            ground_material: None,
            integrator: Integrator::VelocityVerlet,
            input_queue: alloc::vec::Vec::new(),
            attractors: alloc::vec::Vec::new(),
            mutual_gravity: None,
            time: 0.0,
            drags: alloc::vec::Vec::new(),
            drives: alloc::vec::Vec::new(),
            #[cfg(feature = "cloth")]
            cloths: alloc::vec::Vec::new(),
            #[cfg(feature = "softbody")]
            soft_bodies: alloc::vec::Vec::new(),
            #[cfg(feature = "granular")]
            grain_sets: alloc::vec::Vec::new(),
            #[cfg(feature = "granular")]
            ground_fields: alloc::vec::Vec::new(),
            statics: alloc::vec::Vec::new(),
            rigid: crate::solver::RigidSettings::default(),
            contacts: crate::solver::ContactCache::default(),
            joints: alloc::vec::Vec::new(),
            hands: alloc::vec::Vec::new(),
            couplings: alloc::vec::Vec::new(),
            ropes: alloc::vec::Vec::new(),
            #[cfg(feature = "fracture")]
            fracture_events: alloc::vec::Vec::new(),
        }
    }

    /// Adds a point mass of `mass` kg at `position` (m), at rest, and returns
    /// its index. A pinned particle with no valid mass is given 1 kg; an
    /// unpinned one returns [`PhysicsError::NonPositiveMass`].
    pub fn add_particle(
        &mut self,
        mass: f64,
        position: Vec3,
        pinned: bool,
    ) -> Result<usize, PhysicsError> {
        let mass = if pinned && (mass.is_nan() || mass <= 0.0) {
            1.0
        } else {
            mass
        };
        if mass.is_nan() || mass <= 0.0 {
            return Err(PhysicsError::NonPositiveMass);
        }
        let index = self.particles.len();
        self.particles.push(Particle {
            mass,
            position,
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned,
            radius: 0.0,
            restitution: 0.0,
        });
        Ok(index)
    }

    /// Adds a colliding ball of `mass` kg, `radius` m and bounciness
    /// `restitution` (0 to 1) at `position`, at rest, and returns its index.
    pub fn add_ball(
        &mut self,
        mass: f64,
        position: Vec3,
        radius: f64,
        restitution: f64,
    ) -> Result<usize, PhysicsError> {
        let mass = if mass.is_nan() || mass <= 0.0 {
            return Err(PhysicsError::NonPositiveMass);
        } else {
            mass
        };
        let index = self.particles.len();
        self.particles.push(Particle {
            mass,
            position,
            velocity: Vec3::ZERO,
            force: Vec3::ZERO,
            pinned: false,
            radius,
            restitution,
        });
        Ok(index)
    }

    /// Joins particles `p1` and `p2` with a spring of natural length
    /// `rest_length` (m), stiffness `k` (N/m) and `damping` (N·s/m). Errors
    /// on a bad index, a negative or NaN parameter, or `p1 == p2`.
    pub fn add_spring(
        &mut self,
        p1: usize,
        p2: usize,
        rest_length: f64,
        k: f64,
        damping: f64,
    ) -> Result<(), PhysicsError> {
        if p1 >= self.particles.len() || p2 >= self.particles.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if rest_length.is_nan()
            || rest_length < 0.0
            || k.is_nan()
            || k < 0.0
            || damping.is_nan()
            || damping < 0.0
        {
            return Err(PhysicsError::InvalidParameter);
        }
        if p1 == p2 {
            return Err(PhysicsError::SelfConnectedSpring);
        }
        self.springs.push(Spring {
            p1,
            p2,
            rest_length,
            k,
            damping,
        });
        Ok(())
    }

    /// Joins particles `p1` and `p2` with a rigid rod of `length` metres.
    /// Errors on a bad index, a non-positive length, or `p1 == p2`.
    pub fn add_rod(&mut self, p1: usize, p2: usize, length: f64) -> Result<(), PhysicsError> {
        if p1 >= self.particles.len() || p2 >= self.particles.len() {
            return Err(PhysicsError::IndexOutOfBounds);
        }
        if length.is_nan() || length <= 0.0 {
            return Err(PhysicsError::InvalidParameter);
        }
        if p1 == p2 {
            return Err(PhysicsError::SelfConnectedRod);
        }
        self.rods.push(Rod { p1, p2, length });
        Ok(())
    }

    /// Adds a fixed attractor at `position` (m) with gravitational parameter
    /// `gm` (G·M, m³/s²) and `softening` length (m).
    pub fn add_attractor(&mut self, position: Vec3, gm: f64, softening: f64) {
        self.attractors.push(Attractor {
            position,
            gm,
            softening,
        });
    }

    fn compute_kinetic_energy(&self) -> f64 {
        let mut k = 0.0;
        for p in &self.particles {
            if !p.pinned {
                k += 0.5 * p.mass * p.velocity.length_squared();
            }
        }
        k
    }

    fn compute_uniform_gravity_potential(&self) -> f64 {
        let mut u = 0.0;
        for p in &self.particles {
            u += p.mass * -self.gravity.acceleration.y * p.position.y;
        }
        u
    }

    fn compute_attractors_potential(&self) -> f64 {
        let mut u = 0.0;
        for p in &self.particles {
            for a in &self.attractors {
                let diff = a.position - p.position;
                let r2 = diff.length_squared();
                let r = simbiguity_math::float::sqrt(r2);
                if r > 1e-12 {
                    u -= a.gm * p.mass / r;
                }
            }
        }
        u
    }

    fn compute_mutual_gravity_potential(&self) -> f64 {
        let mut u = 0.0;
        if let Some(g) = self.mutual_gravity {
            for i in 0..self.particles.len() {
                for j in (i + 1)..self.particles.len() {
                    let diff = self.particles[i].position - self.particles[j].position;
                    let r = diff.length();
                    if r > 1e-12 {
                        u -= g * self.particles[i].mass * self.particles[j].mass / r;
                    }
                }
            }
        }
        u
    }

    fn compute_spring_potential(&self) -> f64 {
        let mut u = 0.0;
        for s in &self.springs {
            let p1 = &self.particles[s.p1];
            let p2 = &self.particles[s.p2];
            let diff = p2.position - p1.position;
            let dist = diff.length();
            let stretch = dist - s.rest_length;
            u += 0.5 * s.k * stretch * stretch;
        }
        u
    }

    /// Measures the world's kinetic, gravitational and spring energy in
    /// joules, including any cloth. Useful for checking conservation.
    pub fn compute_energy(&self) -> Energy {
        #[allow(unused_mut)]
        let mut e = Energy {
            kinetic: self.compute_kinetic_energy(),
            potential_gravity: self.compute_uniform_gravity_potential()
                + self.compute_attractors_potential()
                + self.compute_mutual_gravity_potential(),
            potential_spring: self.compute_spring_potential(),
        };
        #[cfg(feature = "cloth")]
        for c in &self.cloths {
            let ce = c.energy(self.gravity.acceleration);
            e.kinetic += ce.kinetic;
            e.potential_gravity += ce.potential_gravity;
            e.potential_spring += ce.potential_spring;
        }
        #[cfg(feature = "softbody")]
        for sb in &self.soft_bodies {
            let se = sb.energy(self.gravity.acceleration);
            e.kinetic += se.kinetic;
            e.potential_gravity += se.potential_gravity;
            e.potential_spring += se.potential_spring;
        }
        #[cfg(feature = "granular")]
        for gs in &self.grain_sets {
            let ge = gs.energy(self.gravity.acceleration);
            e.kinetic += ge.kinetic;
            e.potential_gravity += ge.potential_gravity;
            e.potential_spring += ge.potential_spring;
        }
        e
    }

    /// Scene: one 1 kg planet in a circular orbit around an attractor with
    /// G·M = 1, starting at r = 1 m with speed 1 m/s; uniform gravity off.
    pub fn setup_orbit(&mut self) -> Result<(), PhysicsError> {
        self.gravity.acceleration = Vec3::ZERO;
        self.add_attractor(Vec3::ZERO, 1.0, 0.0);
        let p = self.add_particle(1.0, Vec3::new(1.0, 0.0, 0.0), false)?;
        self.particles[p].velocity = Vec3::new(0.0, 1.0, 0.0);
        Ok(())
    }

    /// Scene: a binary star, two equal 1 kg masses 2 m apart orbiting their
    /// common centre under mutual gravity with G = 1; uniform gravity off.
    pub fn setup_binary(&mut self) -> Result<(), PhysicsError> {
        self.gravity.acceleration = Vec3::ZERO;
        self.mutual_gravity = Some(1.0);
        let p1 = self.add_particle(1.0, Vec3::new(1.0, 0.0, 0.0), false)?;
        self.particles[p1].velocity = Vec3::new(0.0, 0.5, 0.0);
        let p2 = self.add_particle(1.0, Vec3::new(-1.0, 0.0, 0.0), false)?;
        self.particles[p2].velocity = Vec3::new(0.0, -0.5, 0.0);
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
        self.particles[idx1].velocity = v1;
        let idx2 = self.add_particle(1.0, p2, false)?;
        self.particles[idx2].velocity = v2;
        let idx3 = self.add_particle(1.0, p3, false)?;
        self.particles[idx3].velocity = v3;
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
        self.bodies[0].angular_velocity = Vec3::new(0.1, 10.0, 0.1);
        self.gravity.acceleration = Vec3::ZERO;
        self.ground = None;
        Ok(())
    }

    /// Scene: a 1 kg, 0.5 m sphere dropped onto the ground under Earth
    /// gravity, where friction turns its fall into bouncing and rolling.
    pub fn setup_rolling_ramp(&mut self) -> Result<(), PhysicsError> {
        let mut b = crate::rigid::RigidBody::new_sphere(1.0, 0.5, Vec3::new(-4.0, 3.0, 0.0))?;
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
                self.particles[p].pinned = true;
            }
            if let Ok(p) = self.add_ball(1.0, Vec3::new(x as f64 * 0.2, 0.1, -10.2), 0.1, 0.2) {
                self.particles[p].pinned = true;
            }
        }
        for z in -10..=10 {
            if let Ok(p) = self.add_ball(1.0, Vec3::new(10.2, 0.1, z as f64 * 0.2), 0.1, 0.2) {
                self.particles[p].pinned = true;
            }
            if let Ok(p) = self.add_ball(1.0, Vec3::new(-10.2, 0.1, z as f64 * 0.2), 0.1, 0.2) {
                self.particles[p].pinned = true;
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

    /// Adds user pushes, given as `(particle index, force in N)`, to the
    /// particles' forces. Out-of-range indices are ignored.
    pub fn apply_external_pushes(&mut self, active_pushes: &[(usize, Vec3)]) {
        for &(index, force) in active_pushes {
            if index < self.particles.len() {
                self.particles[index].force += force;
            }
        }
    }

    /// Adds every spring's Hooke's-law pull k·(stretch) plus its damping force
    /// to both ends, equal and opposite (Newton's third law).
    pub fn apply_spring_forces(&mut self) {
        for s in &self.springs {
            let p1 = self.particles[s.p1].position;
            let p2 = self.particles[s.p2].position;
            let v1 = self.particles[s.p1].velocity;
            let v2 = self.particles[s.p2].velocity;

            let diff = p2 - p1;
            let dist = diff.length();
            if dist > 1e-9 {
                let dir = diff / dist;
                let stretch = dist - s.rest_length;
                let force_mag = s.k * stretch;

                let rel_v = v2 - v1;
                let damp_force_mag = s.damping * rel_v.dot(dir);

                let total_force = dir * (force_mag + damp_force_mag);
                self.particles[s.p1].force += total_force;
                self.particles[s.p2].force -= total_force;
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
    pub fn apply_forces(&mut self, active_pushes: &[(usize, Vec3)], time: f64) {
        self.apply_gravity();
        self.apply_attractors();
        self.apply_mutual_gravity();
        self.apply_external_pushes(active_pushes);
        self.apply_spring_forces();
        self.apply_drags();
        self.apply_drives(time);
    }

    fn satisfy_position_constraints(&mut self, dt: f64, old_diffs: &[Vec3]) {
        for _ in 0..10 {
            for (i, r) in self.rods.iter().enumerate() {
                let n0 = if old_diffs[i].length_squared() > 1e-9 {
                    old_diffs[i].normalize().unwrap_or(Vec3::new(1.0, 0.0, 0.0))
                } else {
                    Vec3::new(1.0, 0.0, 0.0)
                };
                let diff = self.particles[r.p2].position - self.particles[r.p1].position;
                let m1 = if self.particles[r.p1].pinned {
                    0.0
                } else {
                    self.particles[r.p1].mass
                };
                let m2 = if self.particles[r.p2].pinned {
                    0.0
                } else {
                    self.particles[r.p2].mass
                };
                let w1 = if m1 > 0.0 { 1.0 / m1 } else { 0.0 };
                let w2 = if m2 > 0.0 { 1.0 / m2 } else { 0.0 };
                let w = w1 + w2;
                if w > 0.0 {
                    let dot = diff.dot(n0);
                    if dot.abs() > 1e-6 {
                        let lambda =
                            (r.length * r.length - diff.length_squared()) / (2.0 * w * dot);
                        let delta1 = n0 * (-lambda * w1);
                        let delta2 = n0 * (lambda * w2);
                        self.particles[r.p1].position += delta1;
                        self.particles[r.p1].velocity += delta1 / dt;
                        self.particles[r.p2].position += delta2;
                        self.particles[r.p2].velocity += delta2 / dt;
                    }
                }
            }
        }
    }

    fn satisfy_velocity_constraints(&mut self) {
        for _ in 0..10 {
            for r in &self.rods {
                let diff = self.particles[r.p2].position - self.particles[r.p1].position;
                let dist = diff.length();
                if dist > 1e-9 {
                    let dir = diff / dist;
                    let v1 = self.particles[r.p1].velocity;
                    let v2 = self.particles[r.p2].velocity;
                    let rel_v = v2 - v1;
                    let v_corr = dir * rel_v.dot(dir);
                    let m1 = if self.particles[r.p1].pinned {
                        0.0
                    } else {
                        self.particles[r.p1].mass
                    };
                    let m2 = if self.particles[r.p2].pinned {
                        0.0
                    } else {
                        self.particles[r.p2].mass
                    };
                    let w1 = if m1 > 0.0 { 1.0 / m1 } else { 0.0 };
                    let w2 = if m2 > 0.0 { 1.0 / m2 } else { 0.0 };
                    let w = w1 + w2;
                    if w > 0.0 {
                        if w1 > 0.0 {
                            self.particles[r.p1].velocity += v_corr * (w1 / w);
                        }
                        if w2 > 0.0 {
                            self.particles[r.p2].velocity -= v_corr * (w2 / w);
                        }
                    }
                }
            }
        }
    }

    /// Drains the input queue, applying pin, gravity and wind changes at once
    /// and returning the pushes as `(particle index, force in N)` for this
    /// step's force tally.
    pub fn process_inputs(&mut self) -> alloc::vec::Vec<(usize, Vec3)> {
        let mut active_pushes = alloc::vec::Vec::new();
        for input in core::mem::take(&mut self.input_queue) {
            match input {
                PhysicsInput::Push { index, force } => {
                    active_pushes.push((index, force));
                }
                // Body pushes are taken out in `step` before this runs,
                // because the forces they add must outlive `apply_forces`.
                PhysicsInput::PushBody { .. } => {}
                PhysicsInput::SetPinned { index, pinned } => {
                    if index < self.particles.len() {
                        self.particles[index].pinned = pinned;
                    }
                }
                PhysicsInput::SetGravity { acceleration } => {
                    self.gravity.acceleration = acceleration;
                }
                #[cfg(feature = "cloth")]
                PhysicsInput::SetWind { cloth, velocity } => {
                    if let Some(c) = self.cloths.get_mut(cloth) {
                        c.wind = velocity;
                    }
                }
                hand @ (PhysicsInput::Grab { .. }
                | PhysicsInput::MoveHand { .. }
                | PhysicsInput::SetPrecision { .. }
                | PhysicsInput::Release { .. }) => self.apply_hand_input(hand),
            }
        }
        active_pushes
    }

    /// Advances particles by `dt` seconds with the chosen [`Integrator`], then
    /// enforces the rods. `old_diffs` are each rod's end-to-end vectors from
    /// before the move; `active_pushes` are reused when velocity Verlet
    /// recomputes forces mid-step.
    pub fn integrate_particles(
        &mut self,
        dt: f64,
        old_diffs: &[Vec3],
        active_pushes: &[(usize, Vec3)],
    ) {
        match self.integrator {
            Integrator::ExplicitEuler => {
                crate::integrate::step_explicit_euler(&mut self.particles, dt);
                self.satisfy_position_constraints(dt, old_diffs);
                self.satisfy_velocity_constraints();
            }
            Integrator::SymplecticEuler => {
                crate::integrate::step_symplectic_euler(&mut self.particles, dt);
                self.satisfy_position_constraints(dt, old_diffs);
                self.satisfy_velocity_constraints();
            }
            Integrator::VelocityVerlet => {
                crate::integrate::step_velocity_verlet_part1(&mut self.particles, dt);
                self.satisfy_position_constraints(dt, old_diffs);

                let v_half = crate::integrate::velocity_verlet_step_v_half(&mut self.particles, dt);

                self.apply_forces(active_pushes, self.time + dt);

                crate::integrate::velocity_verlet_step_v_final(&mut self.particles, &v_half, dt);

                self.satisfy_velocity_constraints();
            }
        }
    }

    /// Evaluates last step's contact impulses against any [`crate::Breakable`]
    /// rigid bodies, replacing shattered bodies with convex Voronoi fragments
    /// and recording [`crate::Fractured`] events in [`World::fracture_events`].
    #[cfg(feature = "fracture")]
    fn process_fractures(&mut self) {
        let mut best: alloc::vec::Vec<crate::fracture::FractureAssessment> = alloc::vec::Vec::new();
        for contact in &self.contacts.last_impacts {
            for assessment in crate::fracture::fracture_check(
                contact,
                &self.bodies,
                &self.statics,
                self.ground_material,
            ) {
                if let Some(existing) = best.iter_mut().find(|a| a.body == assessment.body) {
                    if assessment.peak_stress > existing.peak_stress {
                        *existing = assessment;
                    }
                } else {
                    best.push(assessment);
                }
            }
        }
        if best.is_empty() {
            return;
        }
        simbiguity_core::sort::insertion_sort_by(&mut best, |a, b| a.body.cmp(&b.body));

        for assessment in best {
            let body_idx = assessment.body;
            let (mut frags, _polys) =
                crate::fracture::fracture_body(&self.bodies[body_idx], &assessment);
            if frags.len() < 2 {
                continue;
            }
            let first = frags.remove(0);
            self.bodies[body_idx] = first;
            let mut frag_indices = alloc::vec::Vec::with_capacity(frags.len() + 1);
            frag_indices.push(body_idx);
            for f in frags {
                let idx = self.bodies.len();
                self.bodies.push(f);
                frag_indices.push(idx);
            }
            // Clear warm-start entries referencing the replaced body index so
            // the old intact body's impulse is not applied to fragment 0.
            let b_u32 = body_idx as u32;
            self.contacts
                .entries
                .retain(|e| e.key.0 != b_u32 && e.key.1 != b_u32);
            self.fracture_events.push(crate::fracture::Fractured {
                body: body_idx,
                fragments: frag_indices,
                point: assessment.point,
                energy: assessment.impact_energy,
                peak_stress: assessment.peak_stress,
                strength: assessment.strength,
            });
        }
    }

    /// Validates `dt` and executes one integration step.
    pub fn step(&mut self, dt: f64) -> Result<(), PhysicsError> {
        if dt.is_nan() || dt <= 0.0 {
            return Err(PhysicsError::InvalidTimeStep);
        }
        #[cfg(feature = "fracture")]
        self.fracture_events.clear();

        let body_pushes = self.queued_body_pushes();
        let active_pushes = self.process_inputs();

        let t = self.time;
        self.apply_forces(&active_pushes, t);

        let mut old_diffs = alloc::vec::Vec::with_capacity(self.rods.len());
        for r in &self.rods {
            old_diffs.push(self.particles[r.p2].position - self.particles[r.p1].position);
        }

        self.integrate_particles(dt, &old_diffs, &active_pushes);

        crate::collide::resolve_collisions(
            &mut self.particles,
            &self.ground,
            dt,
            self.gravity.acceleration.length(),
        );

        #[cfg(feature = "cloth")]
        for c in &mut self.cloths {
            c.step(dt, self.gravity.acceleration)?;
        }

        // Pushes on rigid bodies land after every force pass (Verlet runs
        // `apply_forces` twice, and each pass resets the bodies' loads).
        self.apply_body_pushes(&body_pushes);

        crate::solver::step_with_ropes(
            &mut self.bodies,
            &self.statics,
            self.ground.as_ref(),
            dt,
            &self.rigid,
            &mut self.contacts,
            &mut self.joints,
            &mut self.hands,
            &mut self.couplings,
            &mut self.ropes,
        );

        #[cfg(feature = "fracture")]
        self.process_fractures();

        #[cfg(any(feature = "softbody", feature = "granular"))]
        {
            let gravity = self.gravity.acceleration;
            let ground = self.ground.as_ref();
            let statics = &self.statics;
            let bodies = &mut self.bodies;
            #[cfg(feature = "softbody")]
            for sb in &mut self.soft_bodies {
                sb.step_in_world(dt, gravity, ground, statics, bodies)?;
            }
            #[cfg(feature = "granular")]
            {
                for gs in &mut self.grain_sets {
                    gs.step_in_world(dt, gravity, ground, statics, bodies)?;
                }
                for gf in &mut self.ground_fields {
                    gf.collide_rigid_bodies(bodies);
                }
            }
        }

        self.time += dt;

        Ok(())
    }

    /// Queues an input to take effect at the start of the next step.
    pub fn apply(&mut self, input: PhysicsInput) {
        self.input_queue.push(input);
    }

    /// Returns a full copy of the world's state, for undo or replay.
    pub fn snapshot(&self) -> Self {
        self.clone()
    }

    /// Replaces the world's state with a copy of an earlier snapshot.
    /// Because stepping is deterministic, stepping again repeats history
    /// exactly.
    pub fn restore(&mut self, snapshot: &Self) {
        *self = snapshot.clone();
    }
}

impl Default for World {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Energy is split into kinetic, spring and gravitational parts, each
    /// worked by hand. A 1 kg ball moving at 2 m/s has KE = 1/2 m v^2 = 2 J.
    /// The spring sits exactly at its 5 m rest length, so it stores 0 J. With
    /// g = 10 m/s^2, balls at heights 10 m and 5 m store m g h = 100 + 50 =
    /// 150 J, and a unit attractor at the origin adds -1/10 - 1/5 = -0.3 J.
    #[test]
    fn test_compute_energy_partitions() {
        let mut world = World::new();
        world.gravity.acceleration = Vec3::new(0.0, -10.0, 0.0);
        let p = world
            .add_particle(1.0, Vec3::new(0.0, 10.0, 0.0), false)
            .unwrap();
        world.particles[p].velocity = Vec3::new(2.0, 0.0, 0.0);

        let p2 = world
            .add_particle(1.0, Vec3::new(0.0, 5.0, 0.0), false)
            .unwrap();
        world.add_spring(p, p2, 5.0, 10.0, 0.0).unwrap(); // Rest length is 5, distance is 5 => no stretch

        world.add_attractor(Vec3::ZERO, 1.0, 0.0);

        let e = world.compute_energy();
        assert_eq!(e.kinetic, 2.0);
        assert_eq!(e.potential_spring, 0.0);
        assert!((e.potential_gravity - (150.0 - 0.3)).abs() < 1e-6);
    }

    /// Newton's law of gravitation between two bodies: two 1 kg balls 2 m
    /// apart (G = 1) pull toward each other, equal and opposite, and their
    /// potential energy is -G m1 m2 / r = -1 * 1 * 1 / 2 = -0.5 J. Negative,
    /// because work would be needed to pull them apart.
    #[test]
    fn test_mutual_gravity() {
        let mut world = World::new();
        world.gravity.acceleration = Vec3::ZERO;
        world.mutual_gravity = Some(1.0);
        world
            .add_particle(1.0, Vec3::new(1.0, 0.0, 0.0), false)
            .unwrap();
        world
            .add_particle(1.0, Vec3::new(-1.0, 0.0, 0.0), false)
            .unwrap();

        world.apply_mutual_gravity();
        assert!(world.particles[0].force.x < 0.0); // Pulled towards origin
        assert!(world.particles[1].force.x > 0.0);

        let e = world.compute_energy();
        assert_eq!(e.potential_gravity, -0.5); // -G*m1*m2/r = -1.0*1.0*1.0/2.0
    }

    /// A fixed attractor pulls with an inverse-square force, like a sun on a
    /// planet. A 1 kg ball 2 m from a unit attractor at the origin feels
    /// F = G m M / r^2 = 1 / 4 = 0.25 N, pointing back toward the origin (-x).
    #[test]
    fn test_apply_attractors() {
        let mut world = World::new();
        world.add_attractor(Vec3::ZERO, 1.0, 0.0);
        world
            .add_particle(1.0, Vec3::new(2.0, 0.0, 0.0), false)
            .unwrap();
        world.apply_attractors();
        // Force = -GmM/r^2 = -1.0 * 1.0 * 1.0 / 4.0 = -0.25
        assert_eq!(world.particles[0].force, Vec3::new(-0.25, 0.0, 0.0));
    }

    /// The orbit preset is the smallest possible solar system: one planet
    /// (a particle) and one sun (an attractor), and nothing else.
    #[test]
    fn test_setup_orbit() {
        let mut world = World::new();
        world.setup_orbit().unwrap();
        assert_eq!(world.particles.len(), 1);
        assert_eq!(world.attractors.len(), 1);
    }

    /// A new world starts empty: no particles until you add them, so every
    /// scene is built explicitly and nothing hidden affects the simulation.
    #[test]
    fn test_world_new() {
        let world = World::new();
        assert_eq!(world.particles.len(), 0);
    }

    /// Weight is mass times gravity: a 2 kg ball with g = 10 m/s^2 downward
    /// feels F = m g = 20 N down. A pinned ball is held in place, so gravity
    /// gives it no force at all.
    #[test]
    fn test_apply_gravity() {
        let mut world = World::new();
        world.gravity.acceleration = Vec3::new(0.0, -10.0, 0.0);
        world.add_particle(2.0, Vec3::ZERO, false).unwrap();
        world.add_particle(1.0, Vec3::ZERO, true).unwrap();
        world.apply_gravity();
        assert_eq!(world.particles[0].force, Vec3::new(0.0, -20.0, 0.0));
        assert_eq!(world.particles[1].force, Vec3::ZERO);
    }

    /// Pushes from outside (a mouse drag, a wind gust) land on the particle
    /// they name, and forces add up: pushes of (1, 2, 3) and (1, 0, 0) on
    /// ball 0 total (2, 2, 3), while ball 1 is not touched.
    #[test]
    fn test_apply_external_pushes() {
        let mut world = World::new();
        world.add_particle(1.0, Vec3::ZERO, false).unwrap();
        world.add_particle(1.0, Vec3::ZERO, false).unwrap();
        world
            .apply_external_pushes(&[(0, Vec3::new(1.0, 2.0, 3.0)), (0, Vec3::new(1.0, 0.0, 0.0))]);
        assert_eq!(world.particles[0].force, Vec3::new(2.0, 2.0, 3.0));
        assert_eq!(world.particles[1].force, Vec3::ZERO);
    }

    /// Hooke's law, F = k x: a spring with rest length 1 m and stiffness
    /// 10 N/m, stretched to 2 m (x = 1 m), pulls its two ends together with
    /// 10 N each, equal and opposite.
    #[test]
    fn test_apply_spring_forces() {
        let mut world = World::new();
        world
            .add_particle(1.0, Vec3::new(0.0, 0.0, 0.0), false)
            .unwrap();
        world
            .add_particle(1.0, Vec3::new(2.0, 0.0, 0.0), false)
            .unwrap();
        world.add_spring(0, 1, 1.0, 10.0, 0.0).unwrap();
        world.apply_spring_forces();
        assert_eq!(world.particles[0].force, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(world.particles[1].force, Vec3::new(-10.0, 0.0, 0.0));
    }

    /// The ball-pit preset builds a fixed scene: 84 balls form the walls and
    /// the 100 requested balls are dropped inside, 184 in total. Its layout
    /// comes from a seeded generator, so every run starts from the same pit.
    #[test]
    fn test_setup_deterministic_ball_pit() {
        let mut world = World::new();
        world.setup_deterministic_ball_pit(100);
        assert_eq!(world.particles.len(), 184); // 84 boundary balls + 100 random balls
    }

    /// Tests apply_forces to cover branches
    /// Test to cover various force applications
    #[test]
    fn test_apply_forces_coverage() {
        let mut world = World::new();
        let p1 = world
            .add_particle(2.0, Vec3::new(0.0, 0.0, 0.0), false)
            .unwrap();
        let p2 = world
            .add_particle(3.0, Vec3::new(10.0, 0.0, 0.0), true)
            .unwrap();

        world.gravity.acceleration = Vec3::new(0.0, -9.8, 0.0);
        world.apply_gravity();
        assert_eq!(world.particles[p1].force, Vec3::new(0.0, -19.6, 0.0));
        assert_eq!(world.particles[p2].force, Vec3::ZERO);

        world.add_attractor(Vec3::new(5.0, 0.0, 0.0), 10.0, 1.0);
        world.apply_attractors();

        world.mutual_gravity = Some(1.0);
        world.apply_mutual_gravity();

        world.add_drag(p1, 0.5).unwrap();
        world.particles[p1].velocity = Vec3::new(1.0, 0.0, 0.0);
        world.apply_drags();

        use crate::forces::{Drive, DriveKind};
        world
            .add_drive(
                p1,
                Drive {
                    kind: DriveKind::Step,
                    amplitude: 5.0,
                    phase: 0.0,
                    omega: 1.0,
                    axis: Vec3::new(1.0, 0.0, 0.0),
                },
            )
            .unwrap();
        world.apply_drives(1.0);
    }

    /// Verifies that every fallible `World` operation reports the matching
    /// `PhysicsError` variant on invalid inputs instead of panicking.
    #[test]
    fn test_physics_error_variants() {
        let mut world = World::new();

        // IndexOutOfBounds for add_drag, add_spring, and add_rod
        assert_eq!(
            world.add_drag(0, 1.0).unwrap_err(),
            PhysicsError::IndexOutOfBounds
        );
        assert_eq!(
            world.add_spring(0, 1, 1.0, 1.0, 0.0).unwrap_err(),
            PhysicsError::IndexOutOfBounds
        );
        assert_eq!(
            world.add_rod(0, 1, 1.0).unwrap_err(),
            PhysicsError::IndexOutOfBounds
        );

        // NonPositiveMass for add_particle
        assert_eq!(
            world.add_particle(-1.0, Vec3::ZERO, false).unwrap_err(),
            PhysicsError::NonPositiveMass
        );
        assert_eq!(
            world.add_particle(0.0, Vec3::ZERO, false).unwrap_err(),
            PhysicsError::NonPositiveMass
        );

        // Add valid particles for further tests
        world.add_particle(1.0, Vec3::ZERO, false).unwrap();
        world.add_particle(1.0, Vec3::ZERO, false).unwrap();

        // InvalidParameter for add_drag, add_spring, and add_rod
        assert_eq!(
            world.add_drag(0, -1.0).unwrap_err(),
            PhysicsError::InvalidParameter
        );
        assert_eq!(
            world.add_spring(0, 1, -1.0, 1.0, 0.0).unwrap_err(),
            PhysicsError::InvalidParameter
        );
        assert_eq!(
            world.add_rod(0, 1, 0.0).unwrap_err(),
            PhysicsError::InvalidParameter
        );

        // SelfConnectedSpring
        assert_eq!(
            world.add_spring(0, 0, 1.0, 1.0, 1.0).unwrap_err(),
            PhysicsError::SelfConnectedSpring
        );

        // InvalidTimeStep
        assert_eq!(world.step(-1.0).unwrap_err(), PhysicsError::InvalidTimeStep);
        assert_eq!(world.step(0.0).unwrap_err(), PhysicsError::InvalidTimeStep);

        // SelfConnectedRod
        assert_eq!(
            world.add_rod(0, 0, 1.0).unwrap_err(),
            PhysicsError::SelfConnectedRod
        );
    }

    /// Stepping a world with rigid bodies, a ground plane, and particles
    /// advances time, moves falling bodies, and computes finite energy both
    /// with default features and with all optional subsystems disabled.
    #[test]
    fn test_rigid_world_steps_without_optional_subsystems() {
        let mut world = World::new();
        world.setup_box_drop().unwrap();
        let initial_y = world.bodies[0].position.y;
        world
            .add_particle(1.0, Vec3::new(0.0, 2.0, 0.0), false)
            .unwrap();

        for _ in 0..30 {
            world.step(1.0 / 60.0).unwrap();
        }

        assert!(
            (world.time() - 0.5).abs() < 1e-9,
            "30 steps at 60 Hz must advance time to 0.5 s"
        );
        assert!(
            world.bodies[0].position.y < initial_y,
            "falling rigid body must descend under gravity"
        );
        let energy = world.compute_energy();
        assert!(energy.kinetic.is_finite() && energy.potential_gravity.is_finite());
    }
}
