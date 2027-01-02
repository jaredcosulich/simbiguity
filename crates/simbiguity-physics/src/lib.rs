//! # simbiguity-physics
//!
//! A small, deterministic physics engine for learning how simulations work.
//! A [`World`] holds point-mass [`Particle`]s joined by [`Spring`]s and
//! [`Rod`]s, rigid bodies that spin and tumble, and cloth stepped by an XPBD
//! solver. Each call to [`World::step`] advances time by a fixed `dt` in
//! seconds, so the same inputs always give bit-identical results.
//!
//! # Quickstart
//!
//! See `examples/physics_quickstart.rs` for the full free-fall example
//! (`cargo run -p simbiguity-physics --example physics_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_math::Vec3;
//! use simbiguity_physics::World;
//!
//! let mut world = World::new();
//! let ball = world.add_particle(1.0, Vec3::new(0.0, 10.0, 0.0), false).unwrap();
//! for _ in 0..60 {
//!     Simulation::step(&mut world, Seconds(1.0 / 60.0));
//! }
//! let fallen = 10.0 - world.particle(ball).unwrap().position.y;
//! assert!((fallen - 4.905).abs() < 1e-9);
//! ```
//!
//! Units are SI throughout: metres, seconds, kilograms, newtons and joules.
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

pub mod balance;
mod cam;
pub mod ccd;
pub mod ccd_scenes;
pub mod character;
#[cfg(feature = "granular")]
mod character_ground_field;
#[cfg(feature = "cloth")]
pub mod cloth;
#[cfg(any(feature = "cloth", feature = "softbody", feature = "granular"))]
pub mod cloth_collider;
#[cfg(feature = "cloth")]
pub mod cloth_scenes;
pub mod collide;
pub mod constraints;
pub mod contacts;
pub mod energy;
pub mod error;
pub mod escapement;
pub mod forces;
#[cfg(feature = "fracture")]
pub mod fracture;
pub mod gjk;
#[cfg(feature = "granular")]
pub mod granular;
#[cfg(feature = "granular")]
pub mod ground_field;
pub mod hands;
pub mod id;
pub mod impact;
mod impulse;
#[cfg(not(target_arch = "wasm32"))]
mod impulse_fixed;
#[cfg(not(target_arch = "wasm32"))]
mod impulse_fixed_x2;
#[cfg(not(target_arch = "wasm32"))]
mod impulse_fixed_x2_pack;
mod impulse_prepare;
pub mod integrate;
mod joint_rows;
pub mod joints;
pub mod locks;
mod mechanism_rows;
pub mod mechanism_scenes;
pub mod mechanisms;
pub mod mesh_collider;
mod mesh_geometry;
mod pairs;
pub mod rigid;
pub mod rope;
mod simulation;
mod sleep;
#[cfg(feature = "softbody")]
pub mod softbody;
pub mod solver;
mod solver_cache;
#[cfg(not(target_arch = "wasm32"))]
mod solver_substeps;
pub mod surface;
mod vec_inline;
pub mod world;
mod world_builders;
mod world_energy;
mod world_forces;
mod world_hands;
mod world_integrate;
mod world_joints;
mod world_scenes;
mod world_step;
#[cfg(any(feature = "cloth", feature = "softbody", feature = "granular"))]
pub mod xpbd;
#[cfg(feature = "cloth")]
mod xpbd_grid;
#[cfg(all(
    feature = "cloth",
    any(
        test,
        not(all(target_arch = "wasm32", not(target_feature = "simd128")))
    )
))]
mod xpbd_packed;

pub use character::{CharacterController, CharacterInput, CharacterSettings};
#[cfg(feature = "cloth")]
pub use cloth::{Cloth, ClothMaterial, Collider};
pub use collide::{Impact, ImpactKind, IMPACT_THRESHOLD, MAX_IMPACTS};
pub use constraints::{Ground, Rod};
pub use energy::Energy;
pub use error::PhysicsError;
pub use escapement::{ClockDesign, ClockMovement, Escapement, Pallet};
pub use forces::{Gravity, Spring};
#[cfg(feature = "fracture")]
pub use fracture::{
    fracture_body, fracture_check, sample_voronoi_seeds, sample_weibull_strength, total_momentum,
    voronoi_cells, voronoi_fragments, Breakable, ConvexPolyhedron, FractureAssessment, Fractured,
};
#[cfg(feature = "granular")]
pub use granular::{GrainContainer, GrainSet, OrificeFlowMeter};
#[cfg(feature = "granular")]
pub use ground_field::{GroundField, Pose};
pub use hands::{Hand, HandSettings, Pick};
pub use id::{
    BodyId, ClothId, CouplingId, GrainId, GrainSetId, GroundFieldId, HandId, JointId, ParticleId,
    SoftBodyId, StaticBodyId,
};
pub use integrate::Integrator;
pub use joints::{Joint, JointKind, JointLimit, JointMotor, JointSpring};
pub use locks::{Key, LeverLock, LeverLockDesign, SpringLatch, WardedKey, WardedLock};
pub use mechanisms::{CamProfile, Coupling, CouplingKind};
pub use mesh_collider::{Capsule, Contact, MeshCollider, SweepHit};
pub use rigid::{RigidBody, Shape};
pub use rope::{capstan_ratio, Pulley, Rope, RopeId};
#[cfg(feature = "softbody")]
pub use softbody::{SoftBody, SoftBodyMaterial};
pub use solver::{ImpactContact, RigidSettings, RigidStats, StaticBody};
pub use world::{Particle, PhysicsInput, Substeps, World};

#[cfg(test)]
mod ccd_scene_tests;
#[cfg(test)]
mod ccd_tests;
#[cfg(test)]
mod character_tests;
#[cfg(all(test, feature = "cloth"))]
mod cloth_chain_tests;
#[cfg(all(test, feature = "cloth"))]
mod cloth_tests;
#[cfg(test)]
mod collide_tests;
#[cfg(test)]
mod contact_tests;
#[cfg(test)]
mod contacts_tests;
#[cfg(test)]
mod double_pendulum_tests;
#[cfg(test)]
mod drag_tests;
#[cfg(all(test, feature = "fracture"))]
mod fracture_tests;
#[cfg(test)]
mod gjk_tests;
#[cfg(all(test, feature = "granular"))]
mod granular_tests;
#[cfg(test)]
mod gravity_tests;
#[cfg(test)]
mod hands_tests;
#[cfg(test)]
mod joints_tests;
#[cfg(test)]
mod mechanism_tests;
#[cfg(test)]
mod mesh_collider_tests;
#[cfg(test)]
mod oscillator_tests;
#[cfg(test)]
mod pendulum_tests;
#[cfg(test)]
mod phase_fit;
#[cfg(test)]
mod quadratic_drag_tests;
#[cfg(test)]
mod rigid_body_tests;
#[cfg(test)]
mod rigid_tests;
#[cfg(test)]
mod rope_tests;
#[cfg(all(test, feature = "softbody"))]
mod softbody_cantilever_tests;
#[cfg(all(test, feature = "softbody"))]
mod softbody_plasticity_tests;
#[cfg(all(test, feature = "softbody"))]
mod softbody_simd_tests;
#[cfg(all(test, feature = "softbody"))]
mod softbody_tests;
#[cfg(test)]
mod world_tests;
#[cfg(test)]
mod world_unit_tests;
