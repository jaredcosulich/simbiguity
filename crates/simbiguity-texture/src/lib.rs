#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-texture
//!
//! Procedural textures: pictures computed from a formula and a seed instead
//! of loaded from image files. They suit simbiguity's rules: no image
//! libraries, every pixel is deterministic, and a whole material library
//! ships as a few kilobytes of code.
//!
//! - [`noise`] — tileable value and gradient noise, fractal sums (fBm) and
//!   domain warping, seeded with [`simbiguity_core::Rng`].
//! - [`image`] — an RGBA8 image, sRGB encoding and a pixel hash.
//! - [`normal`] — normal maps from height maps with a Sobel filter.
//! - [`maps`] — baking a per-texel [`Sample`] into the three maps a
//!   physically based material reads: colour, metal/roughness and normals.
//! - [`wood`], [`plaster`], [`wallpaper`], [`metal`] — the material library:
//!   oak, walnut, worn floorboards, plaster, damask wallpaper, new and
//!   tarnished brass.
//!
//! Every texture is **tileable by construction**: each noise function is
//! periodic over the tile, so the right edge flows into the left edge and
//! the top into the bottom, and a floor can repeat a tile with no seams.
//!
//! All arithmetic is `f64` through `simbiguity_math::float`, so the same
//! seed gives bit-identical pixels natively and in WebAssembly.
//!
//! `#![no_std]` with `alloc`.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod calibrated;
pub mod cloth;
pub mod image;
pub mod leather;
pub mod library;
pub mod lived_in;
pub mod maps;
pub mod metal;
pub mod noise;
pub mod normal;
pub mod plaster;
pub mod stats;
pub mod stone;
pub mod wallpaper;
pub mod weathering;
pub mod wood;
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
mod wood_fast;
mod wood_rings;

pub use calibrated::{CalibratedMaterial, Citation};
pub use image::Image;
pub use library::Preset;
pub use maps::{MaterialMaps, Sample};
pub use noise::Noise;
pub use stats::{MaterialDistance, MaterialStats};
pub use weathering::{
    blue_wool_jnf_mlux_h, light_dose_mlux_h, sun_fade, tarnish, traffic_suppression, vertex_wear,
    Environment, LivedIn, VertexWearGeometry, WearFamily, WearMasks, WearState,
};

/// Why a texture could not be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureError {
    /// Width or height is zero, or larger than [`MAX_SIZE`].
    BadSize {
        /// Requested width.
        width: u32,
        /// Requested height.
        height: u32,
    },
}

/// The largest texture side this crate makes: 4096 texels (64 MiB of RGBA).
pub const MAX_SIZE: u32 = 4096;

/// Checks a requested size against [`MAX_SIZE`].
pub fn check_size(width: u32, height: u32) -> Result<(), TextureError> {
    if width == 0 || height == 0 || width > MAX_SIZE || height > MAX_SIZE {
        Err(TextureError::BadSize { width, height })
    } else {
        Ok(())
    }
}

/// Smooth Hermite step from 0 at `e0` to 1 at `e1` (GLSL's `smoothstep`).
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = simbiguity_math::clamp_f64((x - e0) / (e1 - e0), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Linear blend of two colours: `a` at `t = 0`, `b` at `t = 1`.
pub fn mix3(a: [f64; 3], b: [f64; 3], t: f64) -> [f64; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

/// A colour scaled by `k`.
pub fn scale3(a: [f64; 3], k: f64) -> [f64; 3] {
    [a[0] * k, a[1] * k, a[2] * k]
}

/// Applies a per-channel calibration gain to linear RGB `color` and clamps
/// each channel to `[0, 1]`.
pub(crate) fn apply_albedo_gain(color: [f64; 3], gain: [f64; 3]) -> [f64; 3] {
    [
        (color[0] * gain[0]).clamp(0.0, 1.0),
        (color[1] * gain[1]).clamp(0.0, 1.0),
        (color[2] * gain[2]).clamp(0.0, 1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sizes from 1 to 4096 are fine; 0 or anything past 4096 is refused
    /// with the size that was asked for, instead of allocating gigabytes.
    #[test]
    fn check_size_refuses_empty_and_huge() {
        assert_eq!(check_size(1, 4096), Ok(()));
        assert_eq!(
            check_size(0, 8),
            Err(TextureError::BadSize {
                width: 0,
                height: 8
            })
        );
        assert!(check_size(8, MAX_SIZE + 1).is_err());
    }

    /// GLSL's smoothstep: 0 below the first edge, 1 above the second, ½
    /// halfway, and 3t² − 2t³ in between (t = ¼ gives 0.15625).
    #[test]
    fn smoothstep_worked_values() {
        assert_eq!(smoothstep(0.0, 1.0, -1.0), 0.0);
        assert_eq!(smoothstep(0.0, 1.0, 2.0), 1.0);
        assert_eq!(smoothstep(0.0, 1.0, 0.5), 0.5);
        assert_eq!(smoothstep(0.0, 1.0, 0.25), 0.15625);
        assert_eq!(smoothstep(2.0, 4.0, 3.0), 0.5);
    }

    /// Mixing black and white a quarter of the way gives 0.25 grey; scaling
    /// multiplies each channel.
    #[test]
    fn mix_and_scale_colours() {
        assert_eq!(mix3([0.0; 3], [1.0; 3], 0.25), [0.25; 3]);
        assert_eq!(mix3([0.2, 0.4, 0.6], [0.2, 0.4, 0.6], 0.7), [0.2, 0.4, 0.6]);
        assert_eq!(scale3([0.5, 1.0, 2.0], 0.5), [0.25, 0.5, 1.0]);
    }

    /// Per-channel albedo calibration gain scales RGB independently and clamps
    /// out-of-range values into `[0, 1]`.
    #[test]
    fn apply_albedo_gain_scales_and_clamps() {
        assert_eq!(
            apply_albedo_gain([0.5, 0.4, 0.2], [1.0, 2.0, 0.5]),
            [0.5, 0.8, 0.1]
        );
        assert_eq!(
            apply_albedo_gain([0.8, -0.1, 0.5], [2.0, 1.0, 0.0]),
            [1.0, 0.0, 0.0]
        );
    }
}
