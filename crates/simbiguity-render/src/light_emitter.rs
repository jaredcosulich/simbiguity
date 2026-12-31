//! Geometric emitter payload and spectral helpers for [`crate::scene::LightSource`].
//!
//! [`LightEmitter`] mirrors the five geometric [`LightSource`] variants so
//! [`LightSource::Spectral`] stays `Copy` and adds optional 8-band emission
//! spectra without breaking existing struct-variant constructions.

use simbiguity_math::Vec3;

use crate::photometry::IesId;
use crate::scene::{LightShape, LightSource, TextureId};

/// Geometric emitter payload carried inside [`LightSource::Spectral`].
///
/// Mirrors the five non-spectral [`LightSource`] variants so [`LightSource`]
/// stays `Copy` while allowing any light kind to carry an optional 8-band
/// spectrum without breaking existing struct-variant constructions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LightEmitter {
    /// Parallel directional emitter (see [`LightSource::Sun`]).
    Sun {
        /// Direction *toward* the light, unit length.
        direction: Vec3,
        /// Illuminance on a surface facing it, lux.
        lux: f64,
        /// Linear RGB tint; brightness comes from `lux`.
        color: [f32; 3],
    },
    /// Isotropic point emitter (see [`LightSource::Point`]).
    Point {
        /// Where the light is, metres.
        position: Vec3,
        /// Total luminous flux, lumens.
        lumens: f64,
        /// Smooth cut-off distance; `f64::INFINITY` (or `0`) means never.
        range: f64,
        /// Linear RGB tint; brightness comes from `lumens`.
        color: [f32; 3],
    },
    /// Conical spotlight emitter (see [`LightSource::Spot`]).
    Spot {
        /// Where the light is, metres.
        position: Vec3,
        /// Cone axis pointing *away from* the lamp, unit length.
        direction: Vec3,
        /// Total luminous flux, lumens.
        lumens: f64,
        /// Inner half-angle, radians.
        inner: f64,
        /// Outer half-angle, radians.
        outer: f64,
        /// Smooth cut-off distance; `f64::INFINITY` (or `0`) means never.
        range: f64,
        /// Linear RGB tint.
        color: [f32; 3],
    },
    /// Image-projecting frustum emitter (see [`LightSource::Projector`]).
    Projector {
        /// Where the light leaves, metres.
        position: Vec3,
        /// Axis pointing *away from* the light, unit length.
        direction: Vec3,
        /// Illuminance at the picture's centre `throw` metres away, lux.
        lux: f64,
        /// Throw distance, metres.
        throw: f64,
        /// `tan` of the horizontal half-angle.
        half_width: f64,
        /// `tan` of the vertical half-angle.
        half_height: f64,
        /// Projected picture texture id.
        image: TextureId,
        /// Blur radius as a fraction of picture width.
        blur: f64,
        /// Smooth cut-off distance; `f64::INFINITY` (or `0`) means never.
        range: f64,
        /// Linear RGB tint.
        color: [f32; 3],
    },
    /// Physically shaped area / IES emitter (see [`LightSource::Area`]).
    Area {
        /// Emitter centre in world space, metres.
        position: Vec3,
        /// Emitter geometry ([`LightShape`]).
        shape: LightShape,
        /// Total luminous flux, lumens.
        lumens: f64,
        /// Smooth cut-off distance; `f64::INFINITY` (or `0`) means never.
        range: f64,
        /// Linear RGB tint.
        color: [f32; 3],
        /// Photometric nadir aim direction.
        axis: Vec3,
        /// Optional photometric distribution.
        ies: Option<IesId>,
    },
}

impl LightEmitter {
    /// Converts this geometric emitter into its corresponding plain [`LightSource`].
    #[inline(never)]
    pub const fn into_light(self) -> LightSource {
        match self {
            LightEmitter::Sun {
                direction,
                lux,
                color,
            } => LightSource::Sun {
                direction,
                lux,
                color,
            },
            LightEmitter::Point {
                position,
                lumens,
                range,
                color,
            } => LightSource::Point {
                position,
                lumens,
                range,
                color,
            },
            LightEmitter::Spot {
                position,
                direction,
                lumens,
                inner,
                outer,
                range,
                color,
            } => LightSource::Spot {
                position,
                direction,
                lumens,
                inner,
                outer,
                range,
                color,
            },
            LightEmitter::Projector {
                position,
                direction,
                lux,
                throw,
                half_width,
                half_height,
                image,
                blur,
                range,
                color,
            } => LightSource::Projector {
                position,
                direction,
                lux,
                throw,
                half_width,
                half_height,
                image,
                blur,
                range,
                color,
            },
            LightEmitter::Area {
                position,
                shape,
                lumens,
                range,
                color,
                axis,
                ies,
            } => LightSource::Area {
                position,
                shape,
                lumens,
                range,
                color,
                axis,
                ies,
            },
        }
    }

    /// Mutable access to the emitter's linear RGB tint.
    pub fn color_mut(&mut self) -> &mut [f32; 3] {
        match self {
            LightEmitter::Sun { color, .. }
            | LightEmitter::Point { color, .. }
            | LightEmitter::Spot { color, .. }
            | LightEmitter::Projector { color, .. }
            | LightEmitter::Area { color, .. } => color,
        }
    }
}

impl LightSource {
    /// Attaches an 8-band emission spectrum (`bands`) to this light source
    /// and updates its RGB tint to match ([`crate::spectral::light_tint`]) so
    /// plain-RGB surfaces see the same colour of light.
    #[inline(never)]
    pub fn with_bands(self, bands: simbiguity_colour::Bands) -> LightSource {
        let tint = crate::spectral::light_tint(&bands).map(|c| c as f32);
        let mut emitter = self.into_emitter();
        *emitter.color_mut() = tint;
        LightSource::Spectral {
            emitter,
            spectrum: bands,
        }
    }

    /// Attaches an 8-band emission spectrum derived from `spectrum` to this
    /// light source and sets its RGB tint to match.
    #[inline(never)]
    pub fn with_spectrum(self, spectrum: &simbiguity_colour::Spectrum) -> LightSource {
        self.with_bands(simbiguity_colour::Bands::from_spectrum(spectrum))
    }

    /// Optional 8-band emission spectrum carried by this light source.
    pub const fn spectrum(&self) -> Option<simbiguity_colour::Bands> {
        match *self {
            LightSource::Spectral { spectrum, .. } => Some(spectrum),
            _ => None,
        }
    }

    /// Returns the underlying geometric [`LightSource`] with any spectral
    /// wrapper stripped (the variant is always one of `Sun`, `Point`, `Spot`,
    /// `Projector` or `Area`).
    #[inline(never)]
    pub const fn without_spectrum(&self) -> LightSource {
        match *self {
            LightSource::Spectral { emitter, .. } => emitter.into_light(),
            other => other,
        }
    }

    /// The light's linear RGB tint.
    pub const fn color(&self) -> [f32; 3] {
        match self.without_spectrum() {
            LightSource::Sun { color, .. }
            | LightSource::Point { color, .. }
            | LightSource::Spot { color, .. }
            | LightSource::Projector { color, .. }
            | LightSource::Area { color, .. } => color,
            LightSource::Spectral { .. } => [0.0; 3],
        }
    }

    /// Extracts this light's geometric [`LightEmitter`].
    const fn into_emitter(self) -> LightEmitter {
        match self {
            LightSource::Spectral { emitter, .. } => emitter,
            LightSource::Sun {
                direction,
                lux,
                color,
            } => LightEmitter::Sun {
                direction,
                lux,
                color,
            },
            LightSource::Point {
                position,
                lumens,
                range,
                color,
            } => LightEmitter::Point {
                position,
                lumens,
                range,
                color,
            },
            LightSource::Spot {
                position,
                direction,
                lumens,
                inner,
                outer,
                range,
                color,
            } => LightEmitter::Spot {
                position,
                direction,
                lumens,
                inner,
                outer,
                range,
                color,
            },
            LightSource::Projector {
                position,
                direction,
                lux,
                throw,
                half_width,
                half_height,
                image,
                blur,
                range,
                color,
            } => LightEmitter::Projector {
                position,
                direction,
                lux,
                throw,
                half_width,
                half_height,
                image,
                blur,
                range,
                color,
            },
            LightSource::Area {
                position,
                shape,
                lumens,
                range,
                color,
                axis,
                ies,
            } => LightEmitter::Area {
                position,
                shape,
                lumens,
                range,
                color,
                axis,
                ies,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Material;
    use simbiguity_colour::{Bands, Spectrum};

    /// Verifies with_spectrum, with_bands, spectrum, without_spectrum, color,
    /// color_mut, pack, and with_ies work across all five LightSource kinds.
    #[test]
    fn light_source_with_spectrum_roundtrips_all_five_emitter_kinds() {
        let candle = Spectrum::blackbody(2000.0).unwrap();
        let candle_bands = Bands::from_spectrum(&candle);
        let expected_tint = crate::spectral::light_tint(&candle_bands).map(|c| c as f32);

        let lights = [
            LightSource::Sun {
                direction: Vec3::Y,
                lux: 100.0,
                color: [1.0; 3],
            },
            LightSource::Point {
                position: Vec3::new(1.0, 2.0, 3.0),
                lumens: 800.0,
                range: 10.0,
                color: [1.0; 3],
            },
            LightSource::Spot {
                position: Vec3::new(0.0, 3.0, 0.0),
                direction: -Vec3::Y,
                lumens: 500.0,
                inner: 0.2,
                outer: 0.5,
                range: 12.0,
                color: [1.0; 3],
            },
            LightSource::Projector {
                position: Vec3::new(0.0, 2.0, 2.0),
                direction: -Vec3::Z,
                lux: 40.0,
                throw: 3.0,
                half_width: 0.5,
                half_height: 0.4,
                image: TextureId(2),
                blur: 0.05,
                range: 10.0,
                color: [1.0; 3],
            },
            LightSource::sphere(Vec3::new(0.0, 2.5, 0.0), 0.2, 1200.0, 15.0, [1.0; 3]),
        ];

        for base in lights {
            assert_eq!(base.spectrum(), None);
            assert_eq!(base.without_spectrum(), base);

            let spec = base.with_spectrum(&candle);
            assert_eq!(spec.spectrum(), Some(candle_bands));
            assert_eq!(spec.color(), expected_tint);
            assert_eq!(spec.position(), base.position());

            let unwrapped = spec.without_spectrum();
            assert_eq!(unwrapped.spectrum(), None);
            assert_eq!(unwrapped.color(), expected_tint);
            assert_eq!(spec.pack(), unwrapped.pack());

            let mut edited = spec;
            *edited.color_mut() = [0.25, 0.5, 0.75];
            assert_eq!(edited.color(), [0.25, 0.5, 0.75]);
        }

        let point_with_ies = LightSource::Point {
            position: Vec3::new(0.0, 2.0, 0.0),
            lumens: 600.0,
            range: 8.0,
            color: [1.0; 3],
        }
        .with_bands(candle_bands)
        .with_ies(IesId(3), -Vec3::Y);
        assert_eq!(point_with_ies.spectrum(), Some(candle_bands));
        assert_eq!(point_with_ies.ies(), Some(IesId(3)));

        let mut raw_emitter = LightEmitter::Sun {
            direction: Vec3::Y,
            lux: 42.0,
            color: [1.0, 0.5, 0.25],
        };
        *raw_emitter.color_mut() = [0.2, 0.4, 0.8];
        assert_eq!(
            raw_emitter.into_light(),
            LightSource::Sun {
                direction: Vec3::Y,
                lux: 42.0,
                color: [0.2, 0.4, 0.8],
            }
        );
    }

    /// Verifies Material::with_bands and Material::with_spectrum attach the 8-band
    /// reflectance and sync Material::color to daylight appearance.
    #[test]
    fn material_with_spectrum_sets_bands_and_daylight_color() {
        let plain = Material::lit([0.3, 0.4, 0.5]);
        assert_eq!(plain.spectrum(), None);

        let bands = Bands([0.1, 0.1, 0.2, 0.3, 0.6, 0.8, 0.9, 0.7]);
        let with_b = plain.with_bands(bands);
        assert_eq!(with_b.spectrum(), Some(bands));
        assert_eq!(with_b.color, [0.3, 0.4, 0.5]);

        let vermilion = simbiguity_colour::pigment_by_id("vermilion")
            .unwrap()
            .reflectance;
        let with_s = plain.with_spectrum(&vermilion);
        assert_eq!(with_s.spectrum(), Some(Bands::from_spectrum(&vermilion)));
        assert!(
            with_s.color[0] > with_s.color[2],
            "vermilion daylight RGB should be red-dominant, got {:?}",
            with_s.color
        );
    }
}
