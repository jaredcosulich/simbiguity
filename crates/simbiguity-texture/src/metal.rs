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

/// Reflectance of brushed carbon/stainless steel at normal incidence, linear RGB.
pub const STEEL: [f64; 3] = [0.64, 0.65, 0.67];
/// Dark cast/bare iron showing beneath pitted rust, linear RGB.
pub const IRON: [f64; 3] = [0.20, 0.19, 0.18];
/// Deep ferric oxide rust base, linear RGB.
pub const RUST_DARK: [f64; 3] = [0.18, 0.055, 0.02];
/// Warm orange-ochre hydrated ferric oxide (lepidocrocite), linear RGB.
pub const RUST_ORANGE: [f64; 3] = [0.54, 0.20, 0.045];

/// A `size × size` tile of directional brushed steel covering 25 cm: fine
/// abrasive scratches running along `u` modulate both roughness and micro-height.
pub fn brushed_steel(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    MaterialMaps::bake(size, 0.25, |u, v| {
        let coarse = noise.fbm(u, v, 2, 160, 3, 0.55);
        let fine = noise.value(u * 4.0, v * 256.0, 4, 256) * 2.0 - 1.0;
        let grain = 0.65 * coarse + 0.35 * fine;
        let broad = noise.fbm(u, v, 3, 6, 2, 0.5);
        Sample {
            albedo: scale3(STEEL, 1.0 + 0.05 * grain + 0.03 * broad),
            roughness: (0.34 + 0.09 * grain + 0.03 * broad).clamp(0.18, 0.55),
            metallic: 1.0,
            height: 0.000_045 * grain,
        }
    })
}

/// A `size × size` tile of flaking iron rust covering 30 cm: layered
/// ferric-oxide blisters standing proud beside pitted dark iron crevices.
pub fn rust(seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    MaterialMaps::bake(size, 0.30, |u, v| {
        let blister = noise.warped(u, v, 4, 4, 4, 0.55, 0.38) * 0.5 + 0.5;
        let flake = noise.warped(u + 0.43, v + 0.29, 9, 9, 3, 0.55, 0.30) * 0.5 + 0.5;
        let grit = noise.fbm(u, v, 28, 28, 3, 0.5);
        // Deepest pits expose a little dark iron; almost everything else is oxide crust.
        let bare = 1.0 - smoothstep(0.10, 0.26, blister);
        let bright = smoothstep(0.45, 0.82, flake);
        let oxide = mix3(RUST_DARK, RUST_ORANGE, 0.45 + 0.55 * bright);
        let oxide = scale3(oxide, 1.0 + 0.15 * grit);
        Sample {
            albedo: mix3(oxide, IRON, bare),
            roughness: (0.86 + 0.10 * flake + 0.05 * grit - 0.30 * bare).clamp(0.45, 0.98),
            metallic: bare,
            height: 0.00085 * blister + 0.00028 * flake + 0.00008 * grit - 0.0006 * bare,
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

    /// Brushed steel is all metal (`metallic == 255`) with moderate directional
    /// roughness (`0.18..0.55`) and fine abrasive micro-height.
    #[test]
    fn brushed_steel_is_metallic_with_fine_grain() {
        assert!(brushed_steel(1, 0).is_err());
        let Ok(m) = brushed_steel(5, 64) else {
            panic!("brushed_steel bake failed")
        };
        assert!(m.metal_rough.pixels.chunks(4).all(|p| p[2] == 255));
        let r = mean(&m.metal_rough, 1) / 255.0;
        assert!((0.18..=0.55).contains(&r), "mean roughness {r}");
        assert!(m.height_range > 0.0);
    }

    /// Flaking iron rust is predominantly rough non-metallic ferric oxide with
    /// proud blister height relief and occasional exposed dark iron pits.
    #[test]
    fn rust_is_rough_oxide_with_pitted_relief() {
        assert!(rust(1, 0).is_err());
        let Ok(m) = rust(6, 64) else {
            panic!("rust bake failed")
        };
        assert!(mean(&m.metal_rough, 1) > 0.70 * 255.0);
        assert!(mean(&m.metal_rough, 2) < 0.35 * 255.0);
        assert!(m.height_range > 0.0004, "height_range={}", m.height_range);
    }
}
