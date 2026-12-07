//! # simbiguity-fluids
//!
//! Moving air you can see: candle smoke curling upward, steam from a
//! kettle, a draught through an open window, a tank you can stir.
//!
//! The solver is Jos Stam's **stable fluids** (SIGGRAPH 1999) on a
//! staggered grid, the standard teaching method for smoke and air:
//!
//! * [`grid`]: where each number lives. Smoke, heat and pressure sit in cell
//!   centres; velocity sits on the faces between cells (the MAC grid).
//! * [`params`]: what you hand the solver: the box, the air, its sources.
//! * [`advect`]: carrying smoke, heat and velocity along the flow.
//! * [`stable`]: one time step as five stages (advect, forces, diffuse,
//!   project, cool), each one impossible to blow up.
//! * [`poisson`]: the pressure solve that makes the flow
//!   **incompressible**: whatever flows into a cell flows out again.
//! * [`diffuse`]: viscosity and smoke spreading, solved implicitly.
//!
//! **Incompressibility** is the idea that ties it together. Air at room
//! speeds barely compresses, so the net flow out of any small region is
//! zero: `∇·u = 0`. Advection and forces break that; the pressure
//! projection restores it, to a tolerance the tests pin to 10⁻⁸ per second.
//! That one constraint is why stirred fluid swirls instead of piling up,
//! and why rising hot air pulls fresh air in behind it.
//!
//! **Hot air rises** through the Boussinesq approximation: a cell `ΔT`
//! warmer than the room is pushed up with `g·β·ΔT`.
//!
//! A grid one cell deep in z is a 2D simulation, using the same code.
//!
//! [`Fluid`] implements [`simbiguity_core::Simulation`] and
//! [`simbiguity_core::Snapshot`]. It reads no clock, its only randomness is
//! a seeded [`simbiguity_core::Rng`], and its float maths comes from
//! [`simbiguity_math::float`], so the same inputs give bit-identical states
//! natively and in the browser.
//!
//! Liquids with a free surface (pouring, splashing) are out of scope: they
//! need a surface tracker (level sets or particles) on top of this.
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
#![warn(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod advect;
pub mod diffuse;
pub mod error;
pub mod grid;
pub mod params;
pub mod poisson;
pub mod stable;

pub use error::FluidError;
pub use grid::{Boundaries, Boundary, Face, Grid};
pub use poisson::{conjugate_gradient, PressureSystem, SolveStats};
pub use stable::{Emitter, Fluid, FluidInput, FluidParams, FluidState, AIR_VISCOSITY, GRAVITY};
