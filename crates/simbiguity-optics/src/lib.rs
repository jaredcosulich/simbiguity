//! # simbiguity-optics
//!
//! Geometric optics: where lenses, pinholes and mirrors form images, how
//! big the images are, how bright, and how sharp.
//!
//! # Quickstart
//!
//! See `examples/optics_quickstart.rs` for the full 2f thin-lens example
//! (`cargo run -p simbiguity-optics --example optics_quickstart`).
//!
//! ```
//! use simbiguity_optics::ThinLens;
//!
//! let img = ThinLens::new(0.05).unwrap().image(0.10).unwrap();
//! assert!((img.distance - 0.10).abs() < 1e-12);
//! assert!((img.magnification + 1.0).abs() < 1e-12);
//! ```
//!
//! ## The models, simplest first
//!
//! - **Thin lenses** ([`lens::ThinLens`]): `1/u + 1/v = 1/f`. Enough for
//!   a magnifying glass, spectacles, a camera and a telescope's layout.
//! - **Ray-transfer matrices** ([`ray_matrix::RayMatrix`]): any chain of lenses,
//!   gaps and curved glass surfaces for rays near the axis (the *paraxial*
//!   approximation), multiplied together into one 2 × 2 matrix.
//! - **Exact ray tracing** ([`trace::trace`], [`droplet`]): Snell's law at real
//!   spherical surfaces, for spherical aberration in lenses and Descartes'
//!   rainbow in a raindrop.
//! - **Apertures and pinholes** ([`aperture`]): brightness as photometry
//!   (`E = L·A/f²`, with `cos⁴` fall-off) and a pinhole's blur from
//!   geometry and diffraction, with Lord Rayleigh's best hole.
//! - **Mirrors** ([`mirror`]): flat, spherical, and the cylinders and
//!   cones that un-stretch anamorphic pictures.
//! - **The camera obscura** ([`obscura::CameraObscura`]): all of the
//!   above for a dark room with a hole in the wall.
//! - **Pool-floor caustics** ([`caustics`]): sunlight refracted through a wavy
//!   water surface with Fresnel transmission loss, conserving energy across the
//!   floor light map.
//!
//! ## Units and conventions
//!
//! Lengths are metres, angles radians, luminance cd/m², illuminance lux,
//! lens power dioptres (1/m). Lens and mirror formulas use the
//! real-is-positive convention described in [`lens`].
//!
//! Every function is pure and uses only the deterministic float functions
//! in `simbiguity-math`, so the same inputs give bit-identical answers
//! natively and in WASM. Optics is a calculator: there is nothing to step
//! through time.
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

pub mod aberration;
pub mod aperture;
#[cfg(test)]
mod aplanatic_tests;
pub mod caustics;
mod caustics_refract;
mod caustics_splat;
mod caustics_splat_fallback;
pub mod droplet;
pub mod error;
pub mod lens;
pub mod mirror;
pub mod obscura;
pub mod ray_matrix;
mod spectral;
pub mod trace;

pub use aberration::{
    best_form_radii, best_form_shape_q, longitudinal_spherical_aberration,
    seidel_spherical_coefficient,
};
pub use aperture::{f_number, image_illuminance, rayleigh_optimum, Pinhole, GREEN};
pub use caustics::{
    caustic_irradiance, caustic_irradiance_grid, caustic_irradiance_grid_rgb,
    caustic_irradiance_grid_rgb_into, caustic_irradiance_rgb, fresnel_transmittance,
    water_dispersion_indices, water_lens_focal_depth, water_lens_heights, CausticMap,
    SpectralCausticMap, WATER_DISPERSION_RGB, WATER_REFRACTIVE_INDEX,
};
pub use droplet::{
    antisolar_angle_deg, descartes_deviation, rainbow_angle, rainbow_histogram, rainbow_impact,
    trace_droplet, trace_droplet_ray, DropletRay,
};
pub use error::OpticsError;
pub use lens::{lensmaker, Image, ThinLens};
pub use mirror::{reflect, ConeMirror, CylinderMirror, PlaneMirror, SphericalMirror};
pub use obscura::{CameraObscura, ObscuraImage};
pub use ray_matrix::{Ray, RayMatrix};
pub use trace::{trace, ExactRay, Surface};
