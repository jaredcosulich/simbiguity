#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-films
//!
//! Physics of soap films and bubbles:
//!
//! - **Thin-film interference ([`interference`])**: Airy reflectance spectra
//!   and Newton's colour sequence for free-standing soap films via
//!   `simbiguity-colour`.
//! - **Young–Laplace capillary pressure ([`laplace`])**: bubble excess
//!   pressure `Δp = 4 γ / r`, single-interface drop pressure `2 γ / r`, and
//!   general principal-curvature pressure jumps.
//! - **Film drainage ([`drainage`])**: 1-D finite-volume lubrication drainage
//!   along a vertical film or spherical bubble meridian down to a
//!   disjoining-pressure black-film floor and seeded rupture.
//! - **Minimal surfaces ([`minimal`])**: discrete triangle-mesh area-gradient
//!   flow for catenoids between coaxial rings, pinch-off past `h / R ≈ 1.3255`,
//!   and the Goldschmidt switch to two flat discs.
//! - **Plateau's laws ([`plateau`])**: six films spanning a regular tetrahedral
//!   wire frame relaxing to `120°` dihedral film angles and `arccos(−1/3) ≈
//!   109.47°` central border angles.
//! - **2D foam coarsening ([`foam2d`])**: periodic circular-arc vertex foam
//!   obeying von Neumann's law `dA/dt = (π / 3) κ (n − 6)` with T1 neighbour
//!   swaps and T2 cell disappearances.
//!
//! `#![no_std]` with `alloc`; enable the `std` feature for `std::error::Error`.
//!
//! # Quickstart
//!
//! See `examples/films_quickstart.rs` (`cargo run -p simbiguity-films --example films_quickstart`).
//!
//! ```
//! use simbiguity_films::{bubble_pressure, first_order_peak_thickness, SOAP_FILM_IOR};
//!
//! let peak_nm = first_order_peak_thickness(550.0, SOAP_FILM_IOR);
//! assert!((peak_nm - 103.383).abs() < 0.01);
//!
//! let dp = bubble_pressure(0.025, 0.02).expect("valid bubble");
//! assert!((dp - 5.0).abs() < 1e-9);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;

#[cfg(any(test, feature = "std"))]
extern crate std;

mod catenoid;
pub mod drainage;
mod drainage_types;
pub mod error;
pub mod foam2d;
mod foam2d_topology;
mod foam2d_types;
mod foam2d_voronoi;
pub mod interference;
pub mod laplace;
pub mod minimal;
mod minimal_remesh;
pub mod plateau;

pub use drainage::{
    gravity_similarity_thickness, DrainageInput, DrainageParams, DrainingFilm,
    DrainingFilmSnapshot, DrainingFilmState, FilmGeometry,
};
pub use error::FilmsError;
pub use foam2d::{
    von_neumann_rate, Foam2d, Foam2dInput, Foam2dParams, Foam2dSnapshot, Foam2dState, FoamCell,
    FoamEdge,
};
pub use interference::{
    film_colour_d65, film_colour_srgb, film_colour_srgb_with_ior, film_reflectance,
    film_reflectance_nm, first_order_peak_thickness, is_black, newton_sequence,
    COMMON_BLACK_FILM_NM, NEWTON_BLACK_FILM_NM, SOAP_FILM_IOR,
};
pub use laplace::{
    bubble_pressure, drop_pressure, young_laplace, young_laplace_film, SOAP_SURFACE_TENSION,
};
pub use minimal::{
    catenoid_area, catenoid_neck_radius, critical_separation_ratio, goldschmidt_ratio,
    two_discs_area, SoapMesh, SoapMeshInput, SoapMeshSnapshot, SoapMeshState,
};
pub use plateau::{
    regular_tetrahedron_corners, PlateauAngles, PLATEAU_BORDER_ANGLE_DEG, PLATEAU_FILM_ANGLE_DEG,
};

#[cfg(test)]
mod tests;
