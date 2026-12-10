//! # simbiguity-physics
//!
//! A small, deterministic physics engine for learning how simulations work.
//! A [`World`] holds point-mass [`Particle`]s joined by [`Spring`]s and
//! [`Rod`]s, rigid bodies that spin and tumble, and cloth stepped by an XPBD
//! solver. Each call to [`World::step`] advances time by a fixed `dt` in
//! seconds, so the same inputs always give bit-identical results.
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
pub mod cloth;
pub mod cloth_collider;
pub mod cloth_scenes;
pub mod collide;
pub mod constraints;
pub mod contacts;
pub mod energy;
pub mod error;
pub mod escapement;
pub mod forces;
pub mod fracture;
pub mod gjk;
pub mod granular;
pub mod ground_field;
pub mod hands;
mod impulse;
pub mod integrate;
mod joint_rows;
pub mod joints;
pub mod locks;
mod mechanism_rows;
pub mod mechanism_scenes;
pub mod mechanisms;
pub mod mesh_collider;
mod pairs;
pub mod rigid;
pub mod rope;
mod simulation;
mod sleep;
pub mod softbody;
pub mod solver;
pub mod surface;
pub mod world;
mod world_hands;
mod world_joints;
pub mod xpbd;
mod xpbd_grid;
mod xpbd_packed;

pub use character::{CharacterController, CharacterInput, CharacterSettings};
pub use cloth::{Cloth, ClothMaterial, Collider};
pub use constraints::{Ground, Rod};
pub use energy::Energy;
pub use error::PhysicsError;
pub use escapement::{ClockDesign, ClockMovement, Escapement, Pallet};
pub use forces::{Gravity, Spring};
pub use fracture::{
    fracture_body, fracture_check, sample_voronoi_seeds, sample_weibull_strength, total_momentum,
    voronoi_cells, voronoi_fragments, Breakable, ConvexPolyhedron, FractureAssessment, Fractured,
};
pub use granular::{GrainContainer, GrainSet, OrificeFlowMeter};
pub use ground_field::{GroundField, Pose};
pub use hands::{Hand, HandSettings, Pick};
pub use integrate::Integrator;
pub use joints::{Joint, JointKind, JointLimit, JointMotor, JointSpring};
pub use locks::{Key, LeverLock, LeverLockDesign, SpringLatch, WardedKey, WardedLock};
pub use mechanisms::{CamProfile, Coupling, CouplingKind};
pub use mesh_collider::{Capsule, Contact, MeshCollider, SweepHit};
pub use rigid::{RigidBody, Shape};
pub use rope::{capstan_ratio, Pulley, Rope, RopeId};
pub use softbody::{SoftBody, SoftBodyMaterial};
pub use solver::{ImpactContact, RigidSettings, RigidStats, StaticBody};
pub use world::{Particle, PhysicsInput, World};

#[cfg(test)]
mod ccd_scene_tests;
#[cfg(test)]
mod ccd_tests;
#[cfg(test)]
mod character_tests;
#[cfg(test)]
mod cloth_tests;
#[cfg(test)]
mod collide_tests;
#[cfg(test)]
mod contact_tests;
#[cfg(test)]
mod contacts_tests;
#[cfg(test)]
mod fracture_tests;
#[cfg(test)]
mod gjk_tests;
#[cfg(test)]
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
mod rigid_tests;
#[cfg(test)]
mod rope_tests;
#[cfg(test)]
mod softbody_tests;
#[cfg(test)]
mod world_tests;
