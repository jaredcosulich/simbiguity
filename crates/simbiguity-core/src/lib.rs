#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-core
//!
//! The shared contracts that let simbiguity engines compose:
//!
//! - [`Simulation`] — state, `step(dt)`, `apply(input)`; deterministic by contract.
//! - [`Snapshot`] — exact save/restore, the basis of undo, rewind and replay.
//! - [`FixedClock`] — turns uneven frame times into whole fixed steps.
//! - [`Rng`] — a seeded PCG32; there is no global randomness anywhere.
//! - [`Lockstep`] — steps several simulations together on one clock.
//! - [`field`] — shared 2D scalar/vector field sampling (`ScalarField2`,
//!   `VectorField2`, `GridField2`, `VectorGrid2`, `rasterize`) so engines
//!   compose without depending on each other.
//!
//! `#![no_std]` with `alloc`, zero external dependencies (only `simbiguity-math`).
#![no_std]
#![deny(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(feature = "std", test))]
extern crate std;

/// Allocation counting support for tests.
pub mod alloc_count;
pub mod clock;
pub mod determinism;
pub mod field;
pub mod lockstep;
pub mod parallel;
pub mod rng;
pub mod simulation;
pub mod sort;
#[cfg(all(any(feature = "std", test), not(target_arch = "wasm32")))]
pub mod timing;

pub use clock::{lerp, FixedClock, StepCount};
pub use determinism::Fingerprint;
pub use field::{FieldError, GridField2, ScalarField2, VectorField2, VectorGrid2};
pub use lockstep::{Lockstep, Steppable};
pub use rng::Rng;
pub use simulation::{Seconds, Simulation, Snapshot};
