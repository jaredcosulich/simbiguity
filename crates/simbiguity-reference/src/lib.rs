//! # simbiguity-reference
//!
//! Perceptual image comparison and deterministic reference rendering for
//! `simbiguity-render` scenes, with zero external dependencies and `#![no_std]`
//! support (`alloc` required; parallel path-tracing and disk caching enabled
//! under the `std` feature).
//!
//! - [`mod@flip`] — the **FLIP** perceptual colour-and-feature difference metric
//!   (Andersson et al. 2020), computing a mean error in `[0, 1]` and a
//!   per-pixel error map from two sRGB [`RgbImage`]s.
//! - [`image`] — [`RgbImage`] sRGB image buffers, RGBA8 conversion,
//!   zero-dependency uncompressed PNG encoding, and Magma-palette heatmap
//!   colourisation ([`colorize_heatmap`]).
//! - [`render`] — [`render_live`] (CPU shading matching `simbiguity-render`'s
//!   BRDF, shadows, probes, and filmic tonemap, returning both [`RgbImage`]
//!   and [`GBuffer`]), [`render_reference_with_seed`] (deterministic
//!   path-traced reference via `PhotoRenderer`), [`scene_cache_hash`], and
//!   (under `std`) [`render_reference_cached`].
//!
//! ## Architecture layer
//!
//! `simbiguity-reference` sits in **Layer 4 (Presentation)** alongside
//! `simbiguity-render`: it depends only on `simbiguity-math`,
//! `simbiguity-geometry`, and `simbiguity-render`, never on any simulation
//! engine, and stays opt-in so WASM bridges keep their minimal binary budgets.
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

pub mod flip;
pub mod image;
pub mod render;

pub use flip::{
    flip, flip_with_ppd, srgb_to_linear, DEFAULT_HEIGHT, DEFAULT_PPD, DEFAULT_SAMPLES,
    DEFAULT_WIDTH,
};
pub use image::{colorize_heatmap, RgbImage};
#[cfg(feature = "std")]
pub use render::render_reference_cached;
pub use render::{
    render_live, render_reference_with_seed, scene_cache_hash, GBuffer, GBufferPixel,
};
