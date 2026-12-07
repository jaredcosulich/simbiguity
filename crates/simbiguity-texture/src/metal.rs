//! Brass, new and tarnished.
//!
//! Polished brass is a metal: no diffuse colour, a yellow reflection, low
//! roughness, with fine **brushing** lines left by the polishing cloth
//! (roughness varying in streaks along one direction).
//!
//! Left alone, brass **tarnishes**: copper in the alloy oxidises to a dull
//! brown film, and in damp corners green **verdigris** (copper carbonate)
//! grows. Verdigris is a mineral crust, not a metal: it is rough, has a
//! diffuse colour and stands slightly proud of the surface. The patches
//! come from domain-warped noise, thresholded higher the less tarnished
//! the piece is.

use crate::maps::{MaterialMaps, Sample};
use crate::noise::Noise;
use crate::{mix3, scale3, smoothstep, TextureError};

/// Reflectance of polished brass at normal incidence, linear RGB.
pub const BRASS: [f64; 3] = [0.91, 0.78, 0.42];
/// The dull brown oxide film, linear RGB (still metallic).
pub const OXIDE: [f64; 3] = [0.30, 0.20, 0.09];
/// Verdigris, linear RGB (a diffuse mineral).
pub const VERDIGRIS: [f64; 3] = [0.16, 0.36, 0.27];

/// A `size × size` tile of brass covering 25 cm. `tarnish` runs from `0`
/// (fresh from the polisher) to `1` (a century in a damp hallway).
pub fn brass(seed: u64, size: u32, tarnish: f64) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    let t = tarnish.clamp(0.0, 1.0);
    MaterialMaps::bake(size, 0.25, |u, v| {
        let brushed = noise.fbm(u, v, 1, 180, 2, 0.5);
        let film = noise.warped(u, v, 3, 3, 4, 0.55, 0.4);
        let spots = noise.warped(u + 0.5, v + 0.5, 5, 5, 4, 0.5, 0.5);
        // Oxide spreads first; verdigris only where it is thick.
        let oxide = t * smoothstep(0.35 - 0.7 * t, 0.65 - 0.5 * t, film);
        let green = smoothstep(0.75 - 0.55 * t, 0.9 - 0.5 * t, spots) * smoothstep(0.2, 0.5, t);
        let metal = mix3(BRASS, OXIDE, oxide);
        Sample {
            albedo: mix3(scale3(metal, 1.0 + 0.02 * brushed), VERDIGRIS, green),
            roughness: (0.16 + 0.05 * brushed + 0.35 * oxide) * (1.0 - green) + 0.9 * green,
            metallic: 1.0 - green,
            height: 0.000_02 * brushed + 0.0004 * green,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::Image;

    fn mean(img: &Image, channel: usize) -> f64 {
        let sum: u64 = img.pixels.chunks(4).map(|p| u64::from(p[channel])).sum();
        sum as f64 / f64::from(img.width * img.height)
    }

    /// Freshly polished brass is metal everywhere: every texel's metalness
    /// byte is 255, and it is glossy (mean roughness under 0.25).
    #[test]
    fn new_brass_is_all_metal() {
        let Ok(m) = brass(4, 32, 0.0) else {
            panic!("bake failed")
        };
        assert!(m.metal_rough.pixels.chunks(4).all(|p| p[2] == 255));
        assert!(mean(&m.metal_rough, 1) < 0.25 * 255.0);
    }

    /// Tarnish makes brass rougher and darker, and grows verdigris: patches
    /// that are not metal at all.
    #[test]
    fn tarnish_dulls_and_greens_brass() {
        let (Ok(new), Ok(old)) = (brass(4, 64, 0.0), brass(4, 64, 0.85)) else {
            panic!("bake failed")
        };
        assert!(mean(&old.metal_rough, 1) > mean(&new.metal_rough, 1));
        assert!(mean(&old.albedo, 0) < mean(&new.albedo, 0));
        assert!(old.metal_rough.pixels.chunks(4).any(|p| p[2] < 128));
    }
}
