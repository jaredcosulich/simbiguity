//! # simbiguity-morphogenesis
//!
//! Turing reaction–diffusion pattern formation on flat planes, cylinders,
//! tapering animal tails, and uniformly growing domains, paired with exact
//! linear-stability dispersion analysis.
//!
//! # Quickstart
//!
//! See `examples/morphogenesis_quickstart.rs` for the full Turing dispersion
//! and stepped `Pattern` example
//! (`cargo run -p simbiguity-morphogenesis --example morphogenesis_quickstart`).
//!
//! ```
//! use simbiguity_morphogenesis::{
//!     critical_diffusion_ratio, fastest_wavelength, presets, turing_unstable,
//! };
//!
//! let model = presets::leopard_model();
//! assert!(turing_unstable(&model));
//! let d_c = critical_diffusion_ratio(&model).unwrap();
//! let lambda_star = fastest_wavelength(&model).unwrap();
//! assert!((d_c - 8.5676).abs() < 1e-3);
//! assert!((lambda_star - 12.911).abs() < 1e-2);
//! ```
//!
//! ## Biological and mathematical foundation
//!
//! - **Turing instability** ([`stability`]): Alan Turing (1952) proved that a
//!   two-chemical system stable when well-mixed can spontaneously break
//!   symmetry into periodic spots and stripes when the inhibitor diffuses
//!   sufficiently faster than the activator. [`dispersion`],
//!   [`turing_unstable`], [`unstable_band`], [`fastest_wavelength`], and
//!   [`critical_diffusion_ratio`] compute the exact linearised eigenvalues
//!   `λ(k)` before a single step is run.
//! - **Reaction–diffusion models** ([`models`]): [`GrayScott`] (Pearson 1993),
//!   [`Schnakenberg`] (Schnakenberg 1979; Murray 2003), and
//!   [`GiererMeinhardt`] (Gierer & Meinhardt 1972).
//! - **Geometry and tail stripes** ([`domain`]): James Murray (1981) showed
//!   that when a tapering tail's circumference drops below the pattern's
//!   characteristic wavelength, circumferential modes fall outside the
//!   unstable band so spots automatically transition into transverse rings —
//!   explaining why a leopard can have a spotted body and a striped tail,
//!   never the reverse.
//! - **Composition**: [`Pattern`] implements [`simbiguity_core::Simulation`]
//!   and [`simbiguity_core::Snapshot`] for lockstep stepping and bit-exact
//!   save/restore, uses [`simbiguity_core::Rng`] for deterministic seeding,
//!   and exposes cheap bilinear point queries ([`Pattern::concentration_at`],
//!   [`Pattern::activator_at`]) without copying grids.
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

mod analysis;
pub mod domain;
pub mod error;
pub mod models;
pub mod pattern;
pub mod presets;
mod seeding;
pub mod stability;
mod stepper;
mod stepper_scalar;
mod tridiag;

pub use domain::{Domain, DomainKind};
pub use error::MorphogenesisError;
pub use models::{GiererMeinhardt, GrayScott, Jacobian, Model, Schnakenberg};
pub use pattern::{Pattern, PatternInput, PatternSnapshot, PatternState};
pub use presets::Preset;
pub use stability::{
    critical_diffusion_ratio, dispersion, fastest_wavelength, fastest_wavenumber, growth_rate_at,
    turing_unstable, unstable_band, DispersionPoint,
};
