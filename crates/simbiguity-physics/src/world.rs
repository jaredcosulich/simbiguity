//! The physics world: everything that exists in one simulation, and the
//! fixed-timestep loop that moves it forward.

use crate::constraints::{Ground, Rod};
use crate::error::PhysicsError;
use crate::forces::{Attractor, Gravity, Spring};
#[cfg(feature = "cloth")]
use crate::id::ClothId;
use crate::id::{BodyId, HandId, ParticleId};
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
        /// Identifier of the particle in [`World::particles`].
        index: ParticleId,
        /// The push, in newtons.
        force: Vec3,
    },
    /// Pushes rigid body `index` ([`World::bodies`]) with `force` newtons
    /// at world point `at`, for one step. Off-centre, it also turns the
    /// body by the torque `(at − centre) × force`: a hand on a door handle.
    PushBody {
        /// Identifier of the body in [`World::bodies`].
        index: BodyId,
        /// The push, in newtons.
        force: Vec3,
        /// Where the push lands, a point in world coordinates (metres).
        at: Vec3,
    },
    /// Pins a particle in place or releases it.
    SetPinned {
        /// Identifier of the particle in [`World::particles`].
        index: ParticleId,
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
        /// Identifier of the cloth in [`World::cloths`].
        cloth: ClothId,
        /// Wind velocity, in m/s.
        velocity: Vec3,
    },
    /// Hand `hand` ([`World::hands`]) takes hold of body `body` at world
    /// point `at` (usually where a [`World::pick`] ray hit it).
    Grab {
        /// Identifier of the hand.
        hand: HandId,
        /// Identifier of the body in [`World::bodies`].
        body: BodyId,
        /// The point taken hold of, world metres.
        at: Vec3,
    },
    /// Moves hand `hand` toward `wanted`, as seen from `eye`, and turns it
    /// to `turn` (see [`crate::hands::Hand::move_to`]).
    MoveHand {
        /// Identifier of the hand.
        hand: HandId,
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
        /// Identifier of the hand.
        hand: HandId,
        /// On or off.
        on: bool,
        /// Where the player is pointing now, world metres.
        wanted: Vec3,
    },
    /// Hand `hand` lets go of whatever it holds.
    Release {
        /// Identifier of the hand.
        hand: HandId,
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
    /// Linear drag on particles as `(particle id, c)`: force −c·v, with c
    /// in kg/s.
    pub drags: alloc::vec::Vec<(ParticleId, f64)>,
    /// Time-varying driving forces as `(particle id, drive)`.
    pub drives: alloc::vec::Vec<(ParticleId, crate::forces::Drive)>,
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
    /// Strongest particle–particle and particle–floor impacts recorded during
    /// the most recent [`World::step`], pre-allocated to [`crate::collide::MAX_IMPACTS`].
    pub impacts: alloc::vec::Vec<crate::collide::Impact>,
}

impl World {
    /// Simulated time elapsed since the world was created, in seconds.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Strongest particle–particle and particle–floor impacts from the most
    /// recent [`World::step`] (at most [`crate::collide::MAX_IMPACTS`]).
    pub fn impacts(&self) -> &[crate::collide::Impact] {
        &self.impacts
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
            impacts: alloc::vec::Vec::with_capacity(crate::collide::MAX_IMPACTS),
        }
    }

    /// Validates `dt` and executes one integration step.
    pub fn step(&mut self, dt: f64) -> Result<(), PhysicsError> {
        if dt.is_nan() || dt <= 0.0 {
            return Err(PhysicsError::InvalidTimeStep);
        }
        #[cfg(feature = "fracture")]
        self.fracture_events.clear();
        self.impacts.clear();

        let body_pushes = self.queued_body_pushes();
        let active_pushes = self.process_inputs();

        let t = self.time;
        self.apply_forces(&active_pushes, t);

        let mut old_diffs = alloc::vec::Vec::with_capacity(self.rods.len());
        for r in &self.rods {
            old_diffs.push(
                self.particles[r.p2.index()].position - self.particles[r.p1.index()].position,
            );
        }

        self.integrate_particles(dt, &old_diffs, &active_pushes);

        crate::collide::resolve_collisions_with_impacts(
            &mut self.particles,
            &self.ground,
            dt,
            self.gravity.acceleration.length(),
            Some(&mut self.impacts),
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
        self.step_continuum_subsystems(dt)?;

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
