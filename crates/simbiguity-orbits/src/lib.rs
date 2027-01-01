#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-orbits
//!
//! Celestial mechanics and symplectic n-body orbital dynamics in SI units:
//!
//! - [`kepler`] — Kepler's three laws, Danby-accelerated Kepler equation
//!   solver (`solve_kepler`), classical elements ↔ state vectors, universal-
//!   variable `f`/`g` propagation with Stumpff `C`/`S`, vis-viva speed, and
//!   areal velocity.
//! - [`constants`] — IAU 2012 exact `AU`, JPL DE440 planetary `GM` values,
//!   and the vendored JPL Table 1 J2000 planetary elements and centennial rates
//!   (Standish & Williams, 1800–2050 AD).
//! - [`system`] & [`integrate`] — deterministic `f64` n-body [`System`]
//!   implementing [`simbiguity_core::Simulation`] and
//!   [`simbiguity_core::Snapshot`], with massless test particles, seeded
//!   Trojan and asteroid swarms, and four fixed-step integrators:
//!   [`Integrator::Leapfrog`], [`Integrator::Yoshida4`],
//!   [`Integrator::WisdomHolman`], and [`Integrator::Rk4`] (teaching contrast).
//! - [`three_body`] — circular restricted three-body problem (CR3BP): the five
//!   Lagrange points `L1`–`L5`, Routh stability criterion, and Jacobi integral.
//! - [`transfer`] — two-impulse Hohmann transfers and synodic launch windows.
//! - [`resonance`] — mean-motion period ratios, resonant arguments
//!   `φ = (p + q)λ' − pλ − qϖ`, and libration/circulation classification.
//!
//! Close encounters are not regularised; fixed time steps are used everywhere
//! so runs remain bit-deterministic across x86, ARM, and WebAssembly.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
//!
//! # Quickstart
//!
//! See `examples/orbits_quickstart.rs` for the standalone example
//! (`cargo run -p simbiguity-orbits --example orbits_quickstart`).
//!
//! ```
//! use simbiguity_core::{Seconds, Simulation};
//! use simbiguity_orbits::{AU, DAY, GM_SUN, System, hohmann, period};
//!
//! let earth_period_days = period(AU, GM_SUN).expect("valid orbit") / DAY;
//! assert!((earth_period_days - 365.2569).abs() < 1e-3);
//!
//! let mars = hohmann(1.000_002_61 * AU, 1.523_710_34 * AU, GM_SUN).expect("transfer");
//! assert!((mars.total / 1000.0 - 5.594).abs() < 0.01);
//!
//! let mut solar = System::solar_system_j2000();
//! solar.step(Seconds(DAY));
//! assert_eq!(solar.steps(), 1);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod constants;
pub mod error;
pub mod integrate;
pub mod kepler;
mod presets;
pub mod resonance;
pub mod system;
mod system_sim;
pub mod three_body;
pub mod transfer;
mod universal;

#[cfg(test)]
mod tests;

pub use constants::{
    Planet, PlanetElementsJ2000, AU, DAY, GM_EARTH, GM_EARTH_MOON, GM_JUPITER, GM_MARS, GM_MERCURY,
    GM_MOON, GM_NEPTUNE, GM_PLUTO, GM_SATURN, GM_SUN, GM_URANUS, GM_VENUS, G_NEWTON, J2000_JD,
    JPL_J2000_PLANETS, JULIAN_CENTURY, JULIAN_YEAR, RADIUS_EARTH, RADIUS_JUPITER, RADIUS_MARS,
    RADIUS_MERCURY, RADIUS_NEPTUNE, RADIUS_PLUTO, RADIUS_SATURN, RADIUS_SUN, RADIUS_URANUS,
    RADIUS_VENUS,
};
pub use error::OrbitsError;
pub use integrate::Integrator;
pub use kepler::{
    areal_velocity, elements_to_state, period, propagate_universal, solve_kepler,
    state_to_elements, stumpff_c, stumpff_s, vis_viva, wrap_two_pi, Elements,
};
pub use resonance::{classify_resonance, period_ratio, resonant_angle, ResonanceBehaviour};
pub use system::{
    circular_speed, kozai_constant, kozai_max_eccentricity, Body, BodyId, System, SystemInput,
    SystemSnapshot, SystemState, TestParticle, TestParticleId, KOZAI_CRITICAL_INCLINATION_RAD,
};
pub use three_body::{
    jacobi_constant, l1_distance_from_secondary, l4_libration_frequencies, lagrange_points,
    routh_stable, LagrangePoints, ROUTH_CRITICAL_MU,
};
pub use transfer::{hohmann, synodic_period, HohmannTransfer};
