#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-avalanche
//!
//! Depth-averaged **Voellmy-Salm** and **Savage-Hutter** shallow granular flow
//! over 3D terrain: snow slab fracture release, Coulomb basal friction `μ`,
//! turbulent collisional drag `ξ`, Rankine active/passive earth-pressure
//! spreading `K_act/pass`, basal snowpack entrainment, exact stick-stop runout
//! arrest, and a coupled suspended powder-snow cloud.
//!
//! # Quickstart
//!
//! See `examples/avalanche_quickstart.rs` for the full Voellmy-Salm terminal
//! velocity, stick-stop arrest, and stepped `AvalancheField` example
//! (`cargo run -p simbiguity-avalanche --example avalanche_quickstart`).
//!
//! ```
//! use simbiguity_avalanche::{voellmy_terminal_velocity, VoellmyParams, DEG_TO_RAD};
//!
//! let mut params = VoellmyParams::dry_snow();
//! params.mu = 0.20;
//! params.xi = 1500.0;
//! let v_inf = voellmy_terminal_velocity(params.mu, params.xi, 2.0, 30.0 * DEG_TO_RAD);
//! assert!((v_inf - 31.3095).abs() < 0.05);
//! ```
//!
//! - [`voellmy`] — Voellmy-Salm basal shear stress, analytical steady terminal
//!   velocity `v_∞ = sqrt(ξ h (sin θ − μ cos θ))`, slab factor of safety `F_s`,
//!   dynamic impact pressure `½ ρ v²`, and exact stick-stop friction clamping.
//! - [`savage_hutter`] — Rankine active/passive earth-pressure coefficient
//!   `K_act/pass`, terrain slope geometry, positivity-preserving HLL finite-volume
//!   shallow granular solver, and basal snowpack entrainment.
//! - [`powder`] — coupled suspended powder-snow plume entrainment, buoyant
//!   expansion, advection, settling, and Beer-Lambert optical density.
//! - [`sim`] — [`AvalancheField`] implementing `simbiguity_core::Simulation`
//!   and `Snapshot`, bilinear point queries, slab triggers, and deflection berms.
//!
//! `#![no_std]` with `alloc`; depends only on `simbiguity-math` and
//! `simbiguity-core`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

mod earth_pressure;
pub mod error;
mod field_ops;
mod flux;
mod flux_hll;
mod flux_limit;
pub mod powder;
pub mod savage_hutter;
pub mod sim;
pub mod state;
pub mod voellmy;

pub use error::AvalancheError;
pub use powder::{optical_density, PowderParams};
pub use savage_hutter::{
    compute_bed_geometry, hll_flux_1d, rankine_earth_pressure, BedGeometry, Boundary,
};
pub use sim::{AvalancheField, AvalancheInput, AvalancheSample, AvalancheSnapshot, AvalancheState};
pub use voellmy::{
    apply_voellmy_friction, impact_pressure_pa, slab_factor_of_safety, voellmy_basal_stress,
    voellmy_terminal_velocity, will_arrest, VoellmyParams, DEG_TO_RAD, DRY_DEPTH_EPS, GRAVITY,
};
