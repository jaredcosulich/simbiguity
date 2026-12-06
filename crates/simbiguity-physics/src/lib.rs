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

extern crate alloc;

pub mod character;
pub mod cloth;
pub mod cloth_collider;
pub mod cloth_scenes;
pub mod collide;
pub mod constraints;
pub mod energy;
pub mod error;
pub mod forces;
pub mod integrate;
pub mod mesh_collider;
pub mod rigid;
pub mod world;
pub mod xpbd;

pub use character::{CharacterController, CharacterInput, CharacterSettings};
pub use cloth::{Cloth, ClothMaterial, Collider};
pub use constraints::{Ground, Rod};
pub use energy::Energy;
pub use error::PhysicsError;
pub use forces::{Gravity, Spring};
pub use integrate::Integrator;
pub use mesh_collider::{Capsule, Contact, MeshCollider, SweepHit};
pub use world::{Particle, PhysicsInput, World};

#[cfg(test)]
mod character_tests;
#[cfg(test)]
mod cloth_tests;
#[cfg(test)]
mod collide_tests;
#[cfg(test)]
mod gravity_tests;
#[cfg(test)]
mod mesh_collider_tests;
#[cfg(test)]
mod oscillator_tests;
#[cfg(test)]
mod rigid_tests;
#[cfg(test)]
mod world_tests;
