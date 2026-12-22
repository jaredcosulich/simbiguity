//! Geometric luminaire model: deriving IES intensity profiles and real shade
//! luminance from a fixture's bulb, shade dimensions and fabric optics.
//!
//! Instead of hand-drawing photometric curves or picking arbitrary emissive
//! numbers, a [`Luminaire`] combines a physical [`Bulb`] (luminous flux in
//! lumens plus a spectral family in [`BulbSpectrum`]) with a geometric
//! [`Shade`] (`Bare`, `Drum`, or `CasedGlassHood`) and derives:
//!
//! - the rotationally symmetric luminous intensity profile
//!   ([`Luminaire::profile`]) via [`IesProfile::symmetric`];
//! - the shade's self-luminous surface brightness in cd/m²
//!   ([`Luminaire::shade_luminance_cd_m2`]);
//! - the lamp's [`Spectrum`] ([`Luminaire::light_spectrum`]) and the glowing
//!   shade's linear-sRGB chromatic tint ([`Luminaire::shade_emissive_tint`]).
//!
//! ## Physical model and assumptions
//!
//! 1. **Isotropic bulb inside the shade**: the bare source radiates
//!    `I_bulb = Φ_bulb / (4π)` cd uniformly in all directions (except near the
//!    screw base for [`Shade::Bare`]).
//! 2. **Open-end cutoff**: for a straight or tapered drum of radii `r_top`,
//!    `r_bottom`, height `h` and bulb vertical offset `bulb_y` from mid-height,
//!    direct bulb light leaves unobstructed through the bottom aperture up to
//!    `θ_bot = atan(r_bottom / (h/2 + bulb_y))` from nadir (`θ = 0°`) and
//!    through the top aperture within `θ_top = atan(r_top / (h/2 − bulb_y))`
//!    of zenith (`θ = 180°`). The open solid-angle fractions are
//!    `f_bot = (1 − cos θ_bot)/2` and `f_top = (1 − cos θ_top)/2`, with side
//!    fraction `f_side = 1 − f_open`.
//! 3. **Lambertian side transmission**: direct flux `Φ_side = Φ_bulb · f_side`
//!    strikes the inner wall of area `A_side = π (r_top + r_bottom) √(h² + (r_bottom − r_top)²)`.
//!    With diffuse transmittance `τ`, the transmitted side exitance is
//!    `M = τ · Φ_side / A_side` and the outer shade luminance is
//!    `L = τ · Φ_side / (π · A_side)` cd/m². Viewed at polar angle `θ`, a
//!    Lambertian cylindrical/frustum wall has projected intensity proportional
//!    to `sin θ`, integrating over the sphere to its transmitted flux.
//! 4. **Internal interreflection**: light reflected by the inner lining
//!    (`ρ`, with `τ + ρ ≤ 1`) bounces inside the cavity, summing the geometric
//!    series `1 / (1 − ρ · (1 − f_open))`. Escaping interreflected flux exits
//!    through the open apertures as a Lambertian cosine distribution and
//!    through the side wall as `sin θ`, conserving total energy exactly when
//!    `τ + ρ = 1` and matching `Φ_out = Φ_bulb · [f_open + (τ + ρ·f_open)·f_side / (1 − ρ·f_side)]`.
//! 5. **Banker's cased-glass hood**: [`Shade::CasedGlassHood`] models a
//!    downward-facing hood open up to `lip_angle_deg` from nadir with a white
//!    reflective inner lining (`ρ`) and low-transmittance tinted cased glass
//!    (`τ`), concentrating flux onto the desk below while holding uplight
//!    (`θ > 90°`) under 2% of total flux.
//! 6. **Rotational symmetry**: all profiles here are Type C axially symmetric
//!    (`φ`-averaged) so they pack into one 1D LUT row per fixture across
//!    WebGL2, WebGPU, ReSTIR GI and CPU/GPU path tracers.

mod optics;
mod presets;
#[cfg(test)]
mod tests;

use simbiguity_colour::{Bands, Spectrum};
use simbiguity_math::float;

use crate::brdf::PI;
use crate::photometry::IesProfile;

pub use presets::cc0_sample_profiles;

/// Spectral family of a luminaire's light source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BulbSpectrum {
    /// Incandescent tungsten filament at colour temperature `kelvin` (e.g. 2700 K).
    Incandescent(f64),
    /// Phosphor-converted white LED solved to `cct` kelvin on the Planckian locus.
    WhiteLed(f64),
    /// Luminous wax candle flame (1850 K soot with Hottel–Broughton emissivity).
    Candle,
}

impl BulbSpectrum {
    /// Builds the 81-sample [`Spectrum`] for this bulb type.
    #[inline(always)]
    pub fn spectrum(self) -> Spectrum {
        match self {
            BulbSpectrum::Incandescent(kelvin) => {
                Spectrum::incandescent(kelvin).unwrap_or_else(|_| Spectrum::constant(100.0))
            }
            BulbSpectrum::WhiteLed(cct) => {
                Spectrum::white_led(cct).unwrap_or_else(|_| Spectrum::constant(100.0))
            }
            BulbSpectrum::Candle => Spectrum::candle(),
        }
    }
}

/// A lamp bulb or flame defined by its luminous output and spectrum.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bulb {
    /// Total bare luminous flux of the source, lumens.
    pub lumens: f64,
    /// Spectral distribution family of the source.
    pub spectrum: BulbSpectrum,
}

/// Optical properties of a shade material (fabric, opal glass, or cased glass).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fabric {
    /// Diffuse transmittance `τ ∈ [0, 1]` through the shade wall.
    pub transmittance: f64,
    /// Inner-wall diffuse reflectance `ρ ∈ [0, 1 − τ]` driving interreflection.
    pub reflectance: f64,
    /// 8-band spectral colour tint of the shade material (`0..=1` per band).
    pub tint_bands: Bands,
}

impl Fabric {
    /// Natural unbleached woven linen (`τ = 0.30`, `ρ = 0.45`, warm cream tint).
    pub const fn linen() -> Fabric {
        Fabric {
            transmittance: 0.30,
            reflectance: 0.45,
            tint_bands: Bands([0.80, 0.84, 0.88, 0.91, 0.94, 0.96, 0.97, 0.97]),
        }
    }

    /// Milk-white acid-etched opal glass (`τ = 0.55`, `ρ = 0.35`, neutral tint).
    pub const fn opal_glass() -> Fabric {
        Fabric {
            transmittance: 0.55,
            reflectance: 0.35,
            tint_bands: Bands([0.95, 0.96, 0.97, 0.97, 0.97, 0.97, 0.96, 0.95]),
        }
    }

    /// Emerald green cased glass with white inner lining (`τ = 0.012`,
    /// `ρ = 0.72`) as used on a classic banker's reading lamp.
    pub const fn green_cased_glass() -> Fabric {
        Fabric {
            transmittance: 0.012,
            reflectance: 0.72,
            tint_bands: Bands([0.08, 0.14, 0.58, 0.82, 0.54, 0.18, 0.10, 0.08]),
        }
    }

    /// Clamped `(transmittance, reflectance)` satisfying `τ ≥ 0`, `ρ ≥ 0`,
    /// and `τ + ρ ≤ 1`.
    pub(crate) fn clamped_optics(&self) -> (f64, f64) {
        let tau = if self.transmittance.is_finite() {
            float::clamp_f64(self.transmittance, 0.0, 1.0)
        } else {
            0.0
        };
        let rho = if self.reflectance.is_finite() {
            let max_rho = (1.0 - tau).max(0.0);
            float::clamp_f64(self.reflectance, 0.0, max_rho)
        } else {
            0.0
        };
        (tau, rho)
    }
}

/// Shade geometry surrounding a [`Bulb`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shade {
    /// Bare A19 bulb with only a small E26 screw-base occlusion near zenith.
    Bare,
    /// Open-ended straight or tapered cylindrical drum shade.
    Drum {
        /// Top rim radius, metres.
        r_top: f64,
        /// Bottom rim radius, metres.
        r_bottom: f64,
        /// Vertical shade height, metres.
        height: f64,
        /// Bulb vertical offset from mid-height, metres (`0` = centred,
        /// negative = closer to bottom opening).
        bulb_y: f64,
        /// Optical properties of the drum fabric or glass.
        fabric: Fabric,
    },
    /// Downward-facing banker's cased-glass hood with white reflective lining.
    CasedGlassHood {
        /// Half-width / effective radius of the hood opening, metres.
        half_width: f64,
        /// Vertical depth of the curved hood, metres.
        depth: f64,
        /// Cutoff angle from nadir (`0°` = straight down) where the opaque
        /// hood lip blocks direct view of the bulb, degrees.
        lip_angle_deg: f64,
        /// Optical properties of the cased glass and inner lining.
        fabric: Fabric,
    },
}

/// A complete physical luminaire: [`Bulb`] plus [`Shade`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Luminaire {
    /// Light source inside the fixture.
    pub bulb: Bulb,
    /// Shade geometry and material surrounding the bulb.
    pub shade: Shade,
}

impl Luminaire {
    /// Returns the lower-rim direct-light cutoff angle in degrees from nadir
    /// (`0°` = straight down) for drum and hood shades, or `180°` for a bare
    /// bulb.
    pub fn cutoff_angle_deg(&self) -> f64 {
        match self.shade {
            Shade::Bare => 180.0,
            Shade::Drum {
                r_top,
                r_bottom,
                height,
                bulb_y,
                ..
            } => optics::drum_metrics(r_top, r_bottom, height, bulb_y)
                .theta_bot
                .to_degrees(),
            Shade::CasedGlassHood { lip_angle_deg, .. } => {
                float::clamp_f64(lip_angle_deg, 1.0, 89.0)
            }
        }
    }

    /// Total luminous flux leaving the luminaire (lumens):
    /// `bulb × (open fraction + τ · side fraction + interreflection escape)`.
    #[inline(always)]
    pub fn output_lumens(&self) -> f64 {
        let phi = self.bulb.lumens.max(0.0);
        if phi <= 0.0 {
            return 0.0;
        }
        match &self.shade {
            Shade::Bare => optics::bare_output_lumens(phi),
            Shade::Drum {
                r_top,
                r_bottom,
                height,
                bulb_y,
                fabric,
            } => optics::drum_output_lumens(phi, *r_top, *r_bottom, *height, *bulb_y, fabric),
            Shade::CasedGlassHood {
                lip_angle_deg,
                fabric,
                ..
            } => optics::hood_output_lumens(phi, *lip_angle_deg, fabric),
        }
    }

    /// Physical surface luminance of the glowing shade outer wall, in cd/m².
    #[inline(always)]
    pub fn shade_luminance_cd_m2(&self) -> f64 {
        let phi = self.bulb.lumens.max(0.0);
        if phi <= 0.0 {
            return 0.0;
        }
        match &self.shade {
            Shade::Bare => 0.0,
            Shade::Drum {
                r_top,
                r_bottom,
                height,
                bulb_y,
                fabric,
            } => optics::drum_shade_luminance(phi, *r_top, *r_bottom, *height, *bulb_y, fabric),
            Shade::CasedGlassHood {
                half_width,
                depth,
                lip_angle_deg,
                fabric,
            } => optics::hood_shade_luminance(phi, *half_width, *depth, *lip_angle_deg, fabric),
        }
    }

    /// Returns the lamp's [`Spectrum`] (380–780 nm, 5 nm steps).
    #[inline(always)]
    pub fn light_spectrum(&self) -> Spectrum {
        self.bulb.spectrum.spectrum()
    }

    /// Linear-sRGB chromatic tint of the glowing shade, peak-normalised into
    /// `[0, 1]` so it is safe as a PBR material albedo while preserving the
    /// exact chromaticity of `bulb spectrum × fabric tint`.
    #[inline(always)]
    pub fn shade_emissive_tint(&self) -> [f32; 3] {
        let spec = self.light_spectrum();
        let tint_bands = match &self.shade {
            Shade::Bare => None,
            Shade::Drum { fabric, .. } | Shade::CasedGlassHood { fabric, .. } => {
                Some(&fabric.tint_bands)
            }
        };
        optics::emissive_tint_from_spectrum(&spec, tint_bands)
    }

    /// Scene-exposed `Material::emissive` multiplier that makes a surface with
    /// colour [`Luminaire::shade_emissive_tint`] radiate exactly
    /// [`Luminaire::shade_luminance_cd_m2`] cd/m² at camera exposure `ev100`.
    #[inline(always)]
    pub fn shade_emissive_strength(&self, ev100: f64) -> f32 {
        self.shade_emissive_pair(ev100).1
    }

    /// Returns `(shade_emissive_tint, shade_emissive_strength)` at `ev100` in
    /// one spectral evaluation.
    #[inline(always)]
    pub fn shade_emissive_pair(&self, ev100: f64) -> ([f32; 3], f32) {
        let spec = self.light_spectrum();
        let tint_bands = match &self.shade {
            Shade::Bare => None,
            Shade::Drum { fabric, .. } | Shade::CasedGlassHood { fabric, .. } => {
                Some(&fabric.tint_bands)
            }
        };
        optics::emissive_pair_from_spectrum(
            &spec,
            tint_bands,
            self.shade_luminance_cd_m2(),
            ev100,
            f64::INFINITY,
        )
    }

    /// Peak-normalised linear-sRGB chromatic tint of the bare bulb spectrum.
    #[inline(always)]
    pub fn bulb_emissive_tint(&self) -> [f32; 3] {
        optics::emissive_tint_from_spectrum(&self.light_spectrum(), None)
    }

    /// Physical surface luminance of a spherical frosted bulb envelope of
    /// `radius_m` metres radiating `self.bulb.lumens`: `L = Φ / (4π² r²)` cd/m².
    #[inline(always)]
    pub fn bulb_luminance_cd_m2(&self, radius_m: f64) -> f64 {
        let phi = self.bulb.lumens.max(0.0);
        let r = radius_m.max(1e-3);
        phi / (4.0 * PI * PI * r * r)
    }

    /// Scene-exposed `Material::emissive` multiplier for a frosted bulb sphere
    /// of `radius_m` metres at camera exposure `ev100`, capped below the
    /// half-float HDR ceiling so bloom stays well-behaved.
    #[inline(always)]
    pub fn bulb_emissive_strength(&self, radius_m: f64, ev100: f64) -> f32 {
        self.bulb_emissive_pair(radius_m, ev100).1
    }

    /// Returns `(bulb_emissive_tint, bulb_emissive_strength)` at `ev100` in
    /// one spectral evaluation.
    #[inline(always)]
    pub fn bulb_emissive_pair(&self, radius_m: f64, ev100: f64) -> ([f32; 3], f32) {
        optics::emissive_pair_from_spectrum(
            &self.light_spectrum(),
            None,
            self.bulb_luminance_cd_m2(radius_m),
            ev100,
            64.0,
        )
    }

    /// Derives the luminaire's axially symmetric photometric [`IesProfile`]
    /// via [`IesProfile::symmetric`], conserving total luminous flux to
    /// [`Luminaire::output_lumens`].
    #[inline(always)]
    pub fn profile(&self) -> IesProfile {
        self.profile_named(self.default_name())
    }

    /// Like [`Luminaire::profile`], tagging the resulting [`IesProfile`] with
    /// an explicit luminaire name.
    #[inline(always)]
    pub fn profile_named(&self, name: &str) -> IesProfile {
        let phi = self.bulb.lumens.max(0.0);
        if phi <= 0.0 {
            return IesProfile::symmetric(name, &[(0.0, 0.0), (180.0, 0.0)], 0.0);
        }
        match &self.shade {
            Shade::Bare => optics::bare_profile(name, phi),
            Shade::Drum {
                r_top,
                r_bottom,
                height,
                bulb_y,
                fabric,
            } => optics::drum_profile(name, phi, *r_top, *r_bottom, *height, *bulb_y, fabric),
            Shade::CasedGlassHood {
                lip_angle_deg,
                fabric,
                ..
            } => optics::hood_profile(name, phi, *lip_angle_deg, fabric),
        }
    }

    #[inline(always)]
    fn default_name(&self) -> &'static str {
        match self.shade {
            Shade::Bare => "Derived Bare A19 Bulb",
            Shade::Drum {
                r_top, r_bottom, ..
            } => {
                if float::abs(r_top - r_bottom) < 1e-4 {
                    "Derived Linen Drum Shade"
                } else {
                    "Derived Tapered Linen Pendant"
                }
            }
            Shade::CasedGlassHood { .. } => "Derived Cased-Glass Bankers Lamp",
        }
    }
}
