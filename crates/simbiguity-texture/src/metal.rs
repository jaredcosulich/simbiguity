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
use crate::{apply_albedo_gain, mix3, scale3, smoothstep, TextureError};

/// Reflectance of polished brass at normal incidence, linear RGB (anchored to
/// `simbiguity-materials`' `"brass"`).
pub const BRASS: [f64; 3] = [0.910, 0.778, 0.423];
/// The dull brown oxide film, linear RGB (still metallic).
pub const OXIDE: [f64; 3] = [0.30, 0.20, 0.09];
/// Verdigris, linear RGB (a diffuse mineral).
pub const VERDIGRIS: [f64; 3] = [0.16, 0.36, 0.27];

/// Calibrated parameters for polished or aged brass, adding photograph-fitted
/// patina spread, corrosion micro-pitting and brushing strength while keeping
/// bare-metal reflectance anchored to `simbiguity-materials`' `"brass"`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BrassParams {
    /// Bare brass linear RGB reflectance (`simbiguity-materials` `"brass"`).
    pub base_albedo: [f64; 3],
    /// Brown oxide tarnish linear RGB.
    pub oxide: [f64; 3],
    /// Verdigris mineral patina linear RGB.
    pub verdigris: [f64; 3],
    /// Overall tarnish level (`0` freshly polished ..= `1` heavily aged).
    pub tarnish: f64,
    /// Depth of brown oxide darkening relative to bare brass (`0.2..=1.0`).
    pub oxide_strength: f64,
    /// Patina transition spread (`0.1` sharp islands ..= `0.8` diffuse haze).
    pub patina_spread: f64,
    /// Base spatial frequency of patina blotches across 25 cm.
    pub patina_freq: u32,
    /// Polishing brush-line tonal/roughness contrast.
    pub brushed_amp: f64,
    /// High-frequency corrosion micro-pitting amplitude.
    pub fine_pitting: f64,
    /// Bare polished brass base roughness.
    pub base_roughness: f64,
    /// Additional roughness added by the oxide film.
    pub oxide_roughness: f64,
    /// Roughness modulation amplitude across brushing and micro-pitting.
    pub roughness_spread: f64,
    /// Multiplier on physical surface height relief.
    pub height_scale: f64,
    /// Per-channel calibration gain.
    pub albedo_gain: [f64; 3],
}

impl Default for BrassParams {
    fn default() -> BrassParams {
        BrassParams {
            base_albedo: BRASS,
            oxide: OXIDE,
            verdigris: VERDIGRIS,
            tarnish: 0.85,
            oxide_strength: 1.0,
            patina_spread: 0.30,
            patina_freq: 3,
            brushed_amp: 0.02,
            fine_pitting: 0.05,
            base_roughness: 0.16,
            oxide_roughness: 0.35,
            roughness_spread: 0.05,
            height_scale: 1.0,
            albedo_gain: [1.0, 1.0, 1.0],
        }
    }
}

/// Evaluates one texel of brass at `(u, v)`.
fn brass_sample(noise: &Noise, params: &BrassParams, u: f64, v: f64) -> Sample {
    let t = params.tarnish.clamp(0.0, 1.0);
    let pf = params.patina_freq.max(1);
    let pf2 = (pf + 2).min(24);
    let spread = params.patina_spread.clamp(0.08, 0.85);
    let brushed = noise.fbm(u, v, 1, 180, 2, 0.5);
    let film = noise.warped(u, v, pf, pf, 4, 0.55, 0.4);
    let spots = noise.warped(u + 0.5, v + 0.5, pf2, pf2, 4, 0.5, 0.5);
    let pit = noise.fbm(u + 0.17, v + 0.39, 32, 32, 3, 0.55);
    // Oxide spreads first; patina_spread widens/sharpens the transition band.
    let center_ox = 0.50 - 0.60 * t;
    let oxide = t * smoothstep(center_ox - 0.5 * spread, center_ox + 0.5 * spread, film);
    let center_gr = 0.82 - 0.52 * t;
    let green = smoothstep(center_gr - 0.35 * spread, center_gr + 0.35 * spread, spots)
        * smoothstep(0.2, 0.5, t);
    let oxide_col = mix3(
        params.base_albedo,
        params.oxide,
        params.oxide_strength.clamp(0.15, 1.0),
    );
    let metal = mix3(params.base_albedo, oxide_col, oxide);
    let mod_factor = (1.0 + params.brushed_amp * brushed + params.fine_pitting * t * pit).max(0.15);
    let mixed = mix3(scale3(metal, mod_factor), params.verdigris, green);
    let roughness = ((params.base_roughness
        + params.roughness_spread * (brushed + 0.8 * t * pit)
        + params.oxide_roughness * oxide)
        * (1.0 - green)
        + 0.9 * green)
        .clamp(0.06, 0.98);
    let height = params.height_scale
        * (0.000_02 * brushed + 0.0004 * green + 0.000_09 * params.fine_pitting * t * pit);
    Sample {
        albedo: apply_albedo_gain(mixed, params.albedo_gain),
        roughness,
        metallic: 1.0 - green,
        height,
    }
}

/// A `size × size` tile of brass covering 25 cm baked from `params`.
pub fn brass_with(
    params: &BrassParams,
    seed: u64,
    size: u32,
) -> Result<MaterialMaps, TextureError> {
    let noise = Noise::new(seed);
    MaterialMaps::bake(size, 0.25, |u, v| brass_sample(&noise, params, u, v))
}

/// A `size × size` tile of brass covering 25 cm. `tarnish` runs from `0`
/// (fresh from the polisher) to `1` (a century in a damp hallway), using
/// photograph-fitted patina spread and micro-pitting.
pub fn brass(seed: u64, size: u32, tarnish: f64) -> Result<MaterialMaps, TextureError> {
    let mut params = crate::calibrated::AGED_BRASS_PARAMS;
    params.tarnish = tarnish.clamp(0.0, 1.0);
    if params.tarnish <= 1e-6 {
        params.albedo_gain = [1.0, 1.0, 1.0];
    }
    brass_with(&params, seed, size)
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

    /// `oxide_strength`, `patina_spread` and `fine_pitting` control tarnish
    /// darkening, transition softness and corrosion micro-relief independently.
    #[test]
    fn brass_patina_controls_modify_tarnish_and_pitting() {
        let light = BrassParams {
            oxide_strength: 0.25,
            patina_spread: 0.15,
            fine_pitting: 0.0,
            ..BrassParams::default()
        };
        let heavy = BrassParams {
            oxide_strength: 0.95,
            patina_spread: 0.75,
            fine_pitting: 0.40,
            ..light
        };
        let (Ok(a), Ok(b)) = (brass_with(&light, 7, 64), brass_with(&heavy, 7, 64)) else {
            panic!("brass_with failed")
        };
        assert!(mean(&b.albedo, 0) < mean(&a.albedo, 0));
        assert_ne!(a.normal.pixels, b.normal.pixels);
    }
}
