//! Plaster: a hand-trowelled lime wall.
//!
//! A plasterer's float leaves broad, shallow undulations; the lime itself
//! has a fine sandy tooth; and the colour drifts a little where the mix was
//! wetter or drier. Each is one layer of noise at its own scale: warped fBm
//! for the trowel, fine fBm for the sand, very low frequency for the
//! colour.

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{scale3, TextureError};

/// Warm off-white lime, linear RGB.
pub const LIME: [f64; 3] = [0.78, 0.74, 0.66];

/// A `size × size` tile of plaster covering one metre.
pub fn plaster(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    MaterialMaps::bake(size, 1.0, |u, v| {
        let trowel = noise.warped(u, v, 3, 3, 4, 0.5, 0.35);
        let sand = noise.fbm(u, v, 64, 64, 2, 0.5);
        let tone = noise.fbm(u + 0.5, v, 2, 2, 3, 0.5);
        Sample {
            albedo: scale3(LIME, 1.0 + 0.05 * tone + 0.03 * sand - 0.02 * trowel),
            roughness: 0.88 - 0.06 * trowel,
            metallic: 0.0,
            height: 0.004 * trowel + 0.0002 * sand,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Plaster is a matte non-metal: no texel is metallic and every texel's
    /// roughness is between 0.75 and 1.
    #[test]
    fn plaster_is_matte_and_not_metal() {
        let Ok(m) = plaster(2, 32) else {
            panic!("bake failed")
        };
        for p in m.metal_rough.pixels.chunks(4) {
            assert_eq!(p[2], 0);
            assert!(p[1] >= 191, "roughness byte {}", p[1]);
        }
        assert_eq!(m.tile_metres, 1.0);
    }

    /// The trowel marks are real relief: the normal map is not flat
    /// everywhere.
    #[test]
    fn plaster_has_relief() {
        let Ok(m) = plaster(2, 32) else {
            panic!("bake failed")
        };
        assert!(m
            .normal
            .pixels
            .chunks(4)
            .any(|p| p[0] != 128 || p[1] != 128));
    }
}
