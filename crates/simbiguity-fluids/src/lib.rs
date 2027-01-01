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
//! **Liquids with a free surface** (a tap filling a basin, a leaking tank,
//! ripples from a pebble) use the same grid and the same pressure solve,
//! with the water carried by particles:
//!
//! * [`flip`]: the FLIP/PIC liquid solver. Air cells are held at zero
//!   pressure, which is the whole free-surface condition.
//! * [`emitters`]: taps, drains and splashes.
//! * [`surface`]: a smooth surface from the particles, for drawing.
//!
//! # Quickstart
//!
//! See `examples/fluids_quickstart.rs` for the full stirred incompressible box
//! and `Snapshot` replay example (`cargo run -p simbiguity-fluids --example fluids_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_fluids::{Fluid, FluidInput, FluidParams};
//!
//! let mut params = FluidParams::air(24, 24, 1, 0.05, 0.02);
//! params.pressure_tolerance = 1e-10;
//! let mut fluid = Fluid::new(params).unwrap();
//! fluid.apply(FluidInput::Push {
//!     centre: [0.6, 0.6, 0.025],
//!     radius: 0.4,
//!     velocity: [1.0, 0.5, 0.0],
//! });
//! fluid.step(Seconds(0.02));
//! assert!(fluid.state().last_solve.converged);
//! assert!(fluid.max_divergence() <= 1e-8);
//! assert!(fluid.kinetic_energy() > 0.0);
//! ```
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
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod advect;
pub mod diffuse;
pub mod emitters;
pub mod error;
pub mod flip;
pub mod grid;
pub mod multigrid;
pub mod params;
pub mod poisson;
pub mod stable;
pub mod surface;
pub mod wake;

pub use emitters::{Drain, Splash, Tap};
pub use error::FluidError;
pub use flip::{Liquid, LiquidInput, LiquidParams, LiquidState, Particle, WATER_DENSITY};
pub use grid::{Boundaries, Boundary, Face, Grid};
pub use multigrid::{CellKind, MultigridHierarchy, MultigridScratch};
pub use poisson::{
    conjugate_gradient, project, project_on, project_with_preconditioner,
    project_with_preconditioner_on, project_with_sources, Preconditioner, PressureSystem,
    SolveStats,
};
pub use stable::{
    Advection, Emitter, Fluid, FluidInput, FluidParams, FluidState, AIR_VISCOSITY, GRAVITY,
};
pub use surface::{
    extract_surface, marching_tetrahedra, particle_density, particle_density_narrow_band,
    ScalarField, SurfaceMesh,
};
