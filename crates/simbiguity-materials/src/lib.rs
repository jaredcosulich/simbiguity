#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-materials
//!
//! One shared catalog of real materials, so every engine reads the same oak.
//!
//! A real material is more than its look. Oak has a colour and a sheen, but
//! also a density, a grip against other surfaces, a way of holding heat and
//! a way of soaking up sound. If each engine kept its own table, a program
//! using several of them would get several slightly different oaks, and a
//! floor could look polished but slide and sound like carpet. This crate is
//! that one table. It is data, not simulation: engines and programs read it
//! and pass the plain numbers on.
//!
//! ## What the numbers mean
//!
//! **Look** ([`Look`]):
//! - **Albedo** (base colour) is the fraction of light of each colour, red,
//!   green and blue, that a surface sends back, as *linear* values `0..=1`
//!   (not the gamma-encoded sRGB numbers a paint program shows). For a metal
//!   it is the colour of its mirror reflection instead.
//! - **Roughness** `0..=1` is how blurred reflections are: 0 is a mirror,
//!   1 is chalk.
//! - **Index of refraction** `n` is how much the material slows light
//!   (light is `n` times slower inside). It sets how strongly a surface
//!   reflects when seen head on; see [`fresnel_f0`].
//!
//! **Mechanics** ([`Mechanics`]):
//! - **Density** ρ in kg/m³: the mass of one cubic metre.
//! - **Friction coefficients** μs (static) and μk (kinetic): the sideways
//!   force needed to start a block sliding (μs) and to keep it sliding (μk),
//!   divided by the weight pressing it down. See [`friction_between`] and
//!   [`kinetic_friction_between`].
//! - **Elastic** constants ([`Elastic`]): Young's modulus `E`, Poisson's
//!   ratio `ν` and the loss factor `η`, which together set the pitch and
//!   ring of a struck object and how long a contact lasts.
//!
//! **Heat** ([`Heat`]):
//! - **Thermal conductivity** k in W/(m·K): how fast heat flows through it.
//!   Copper (≈400) feels cold to the touch; wool (≈0.05) feels warm.
//! - **Specific heat** c in J/(kg·K): energy to warm one kilogram by one
//!   degree. Water's huge 4182 is why the sea warms slowly.
//! - **Emissivity** ε `0..=1`: how well a surface radiates heat compared with
//!   a perfect black body. Polished metal (≈0.03) is a poor radiator.
//!
//! **Sound** ([`Sound`]):
//! - **Absorption coefficient** α `0..=1` in six octave bands from 125 Hz to
//!   4 kHz: the fraction of sound energy a surface soaks up instead of
//!   reflecting. Carpet swallows high notes; brick reflects nearly all.
//! - **Typical thickness** of a wall, pane or door made of it, from which
//!   [`transmission_loss_db`] estimates how much sound gets through.
//!
//! ## Every number names its source
//!
//! Each value is a [`Cited`]: the number plus the key of a [`Source`] in
//! [`SOURCES`]. Values copied from a handbook cite the handbook; values that
//! are judged rather than measured (most roughnesses, most per-material
//! friction values) cite [`ESTIMATE`] so a learner can see which numbers to
//! trust least. Where a source gives a range, the catalog uses a typical
//! value inside it.
//!
//! ## Finishes and conditions
//!
//! Polished, raw and worn ([`Finish`]) and wet ([`Material::surface`]) are
//! documented modifiers, not separate entries: a wet garden path is the
//! same slate, darker, glossier and more slippery.
//!
//! `#![no_std]`; enable the `std` feature for `std::error::Error` impls.
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod catalog;
mod catalog_granular;
mod catalog_layers;
mod catalog_strength;
mod catalog_subsurface;
mod compact;
pub mod derived;
mod error;
mod geology;
pub mod modifiers;

pub use catalog::{all, find, source, ESTIMATE, SOURCES};
pub use compact::{
    catalog_id, catalog_index, catalog_len, find_elastic_mechanics, find_geology, find_optical,
    OpticalLayers, OpticalMaterial, OpticalPorous, OpticalSubsurface, OpticalTransmission,
};
pub use derived::{
    absorption_area, attenuation_coefficients, beverloo_mass_flow_rate, effective_modulus,
    fresnel_f0, griffith_strength, hertz_contact_time, hertz_max_indentation, hertz_peak_force,
    hertz_peak_pressure, hertz_ring_tensile_stress, irwin_strength, mass, metal_albedo,
    reverberation_time, thermal_diffusivity, transmission_loss_db,
};
pub(crate) use error::in_range;
pub use error::MaterialError;
pub use geology::Geology;
pub use modifiers::{
    friction_between, kinetic_friction_between, measured_pair, measured_pair_kinetic, Finish,
    FrictionPair, Surface, DEFAULT_KINETIC_RATIO, MEASURED_PAIRS, VARNISHED_CLEARCOAT,
    VARNISHED_CLEARCOAT_ROUGHNESS, VARNISHED_FRICTION,
};

/// The six octave-band centre frequencies, in hertz, that [`Sound`]
/// absorption coefficients are given at. These are the bands acoustic
/// handbooks tabulate.
pub const OCTAVE_BANDS_HZ: [f64; 6] = [125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0];

/// Where a number came from: a handbook table, a database or a paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    /// Short stable key the catalog cites, e.g. `"incropera"`.
    pub key: &'static str,
    /// Author, title and the table or page the numbers came from.
    pub title: &'static str,
    /// Where to read it: an `https://` link, or an ISBN for a print book.
    pub locator: &'static str,
}

/// A value together with the key of the [`Source`] it came from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cited<T> {
    /// The number (or numbers) themselves, in the units the field documents.
    pub value: T,
    /// Key into [`SOURCES`].
    pub source: &'static str,
}

/// Shorthand the catalog uses to write `Cited { value, source }`.
pub(crate) const fn cite<T>(value: T, source: &'static str) -> Cited<T> {
    Cited { value, source }
}

/// Whether a material is a solid, a liquid or a gas at room temperature.
/// Finishes and wetness only make sense on solids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Keeps its shape: wood, stone, metal, cloth.
    Solid,
    /// Flows and takes the shape of its container: water.
    Liquid,
    /// Fills whatever holds it: air.
    Gas,
}

/// Optical transmission, volumetric Beer–Lambert absorption and dispersion
/// for see-through dielectrics (glass, water, ice, gems).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transmission {
    /// Fraction of refracted light transmitted through the surface (`0..=1`).
    pub factor: Cited<f64>,
    /// Linear RGB transmittance remaining after travelling
    /// [`Self::attenuation_distance`] metres through the bulk (glTF
    /// `KHR_materials_volume` `attenuationColor`).
    pub attenuation_color: Cited<[f64; 3]>,
    /// Reference path length in metres at which [`Self::attenuation_color`] is
    /// measured (glTF `KHR_materials_volume` `attenuationDistance`).
    pub attenuation_distance: Cited<f64>,
    /// Cauchy dispersion coefficient `B` in square micrometres (`µm²`,
    /// `n(λ) = A + B / λ²`), if tabulated.
    pub dispersion: Option<Cited<f64>>,
}

/// Optional dielectric clearcoat layer (IOR 1.5, `F₀ = 0.04`) such as
/// varnish, lacquer or glaze riding over a base surface (Filament §4.9).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClearcoatLayer {
    /// Coat strength `0..=1` (`0` = absent, `1` = full dielectric coat).
    pub strength: Cited<f64>,
    /// Coat perceptual roughness `0..=1`.
    pub roughness: Cited<f64>,
}

/// Optional microfibre sheen layer (Charlie / Neubelt, Estevez & Kulla 2017)
/// for grazing rim reflections on cloth, velvet and wool pile.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheenLayer {
    /// Linear RGB sheen tint (`0..=1` per channel).
    pub color: Cited<[f64; 3]>,
    /// Sheen perceptual roughness `0..=1`.
    pub roughness: Cited<f64>,
}

/// Optional directional specular anisotropy (Burley 2012; Filament §4.11) for
/// brushed metals and satin weaves whose highlights stretch along or across
/// the mesh tangent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnisotropyLayer {
    /// Anisotropy strength `-1..=1` (`0` = isotropic).
    pub strength: Cited<f64>,
    /// Direction from the mesh tangent, radians.
    pub direction: Cited<f64>,
}

/// Optional layered-surface parameters on [`Look`]: clearcoat, microfibre
/// sheen and directional anisotropy, each cited to its source.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layers {
    /// Clear dielectric top coat (varnish, lacquer, wax), if any.
    pub clearcoat: Option<ClearcoatLayer>,
    /// Grazing microfibre sheen (velvet, wool, cotton, linen, satin), if any.
    pub sheen: Option<SheenLayer>,
    /// Directional highlight stretching (brushed metal, satin, steel), if any.
    pub anisotropy: Option<AnisotropyLayer>,
}

/// Measured subsurface scattering data for translucent dielectrics (marble,
/// porcelain, candle wax, skin, milk, jade, soap).
///
/// Stores physical diffusion mean free path `ℓ_d = 1 / σ_tr` (metres) and
/// reduced single-scattering albedo `α' = σ_s' / (σ_s' + σ_a)` per linear RGB
/// channel plus Henyey–Greenstein phase asymmetry `g`. Artistic "SSS radius"
/// and Burley profile parameters are derived from these, never stored.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Subsurface {
    /// Diffusion mean free path `ℓ_d = 1 / σ_tr` per linear RGB channel, metres.
    pub mean_free_path: Cited<[f64; 3]>,
    /// Reduced single-scattering albedo `α' = σ_s' / (σ_s' + σ_a)` per channel (`0..=1`).
    pub single_scatter_albedo: Cited<[f64; 3]>,
    /// Henyey–Greenstein phase asymmetry `g ∈ (-1, 1)`.
    pub g: Cited<f64>,
}

/// How a material looks to a renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Linear base colour `[r, g, b]`, each `0..=1`. For a metal, the colour
    /// of its reflection.
    pub albedo: Cited<[f64; 3]>,
    /// Roughness `0..=1`: 0 a mirror, 1 fully matte.
    pub roughness: Cited<f64>,
    /// Index of refraction, for materials where it is well defined. `None`
    /// means "an ordinary dielectric": use [`DEFAULT_DIELECTRIC_IOR`].
    pub ior: Option<Cited<f64>>,
    /// The procedural texture recipe in `simbiguity-texture` that paints
    /// this material (its `Preset` name, such as `"oak"`), if one exists.
    pub texture: Option<&'static str>,
    /// Optical transmission and volumetric absorption for see-through
    /// dielectrics; `None` for opaque materials.
    pub transmission: Option<Transmission>,
    /// Optional layered-surface extensions (clearcoat, sheen, anisotropy).
    pub layers: Option<&'static Layers>,
    /// Optional key into `simbiguity_colour::metals::METALS` (e.g. `"gold"`,
    /// `"copper"`, `"iron"`) naming the measured complex refractive index table
    /// `n + i·k` for exact conductor Fresnel shading.
    pub optical_constants: Option<&'static str>,
    /// Optional measured subsurface scattering parameters (marble, wax, skin,
    /// milk, jade, porcelain, soap).
    pub subsurface: Option<&'static Subsurface>,
}

/// The index of refraction renderers assume for a non-metal with no
/// measured value. With [`fresnel_f0`] it gives the familiar 4% head-on
/// reflection of plastic, paint and varnish.
pub const DEFAULT_DIELECTRIC_IOR: f64 = 1.5;

/// How a material moves and pushes back.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mechanics {
    /// Density ρ, kg/m³. For cloth, the density of the solid fibre (cloth
    /// itself is mostly air).
    pub density: Cited<f64>,
    /// A representative dry static friction coefficient μs, used when no
    /// measured pair exists (see [`friction_between`]). `None` for fluids.
    pub friction: Option<Cited<f64>>,
    /// A representative dry kinetic (sliding) friction coefficient μk, used
    /// when no measured pair exists (see [`kinetic_friction_between`]).
    /// `None` for fluids.
    pub friction_kinetic: Option<Cited<f64>>,
    /// How stiffly it springs back and how quickly it stops ringing. `None`
    /// for fluids and for cloth, which drapes instead of ringing.
    pub elastic: Option<Elastic>,
    /// Fracture-mechanics strength data (Griffith/Irwin toughness, surface
    /// flaw size, Weibull scatter and whether the solid shatters). `None` for
    /// fluids, cloth and soft polymers without a brittle fracture mode.
    pub strength: Option<&'static Strength>,
    /// Granular bulk-flow and piling properties (angle of repose, bulk
    /// density, grain diameter, Beverloo discharge parameters and default
    /// moisture). `None` for monolithic solids, fabrics and fluids.
    pub granular: Option<&'static Granular>,
}

/// Bulk piling and hopper-flow properties of a granular material (sand,
/// gravel, sugar, garden soil).
///
/// Dry grains pile into cones at [`angle_of_repose`](Self::angle_of_repose)
/// (`θ_r ≈ atan(μ)`), discharge through a circular aperture of diameter `D`
/// according to Beverloo's law `W = C · ρ_b · √g · (D − k·d)^(5/2)`, and
/// damp grains hold steeper walls via capillary cohesion scaled by
/// [`moisture`](Self::moisture).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Granular {
    /// Static angle of repose `θ_r`, radians.
    pub angle_of_repose: Cited<f64>,
    /// Bulk density `ρ_b`, kg/m³ (including pore space between grains).
    pub bulk_density: Cited<f64>,
    /// Representative grain diameter `d`, metres.
    pub grain_diameter: Cited<f64>,
    /// Dimensionless Beverloo discharge coefficient `C` (typically `0.55..0.65`).
    pub beverloo_c: Cited<f64>,
    /// Dimensionless Beverloo empty-annulus shape factor `k` (typically `1.4..1.6`).
    pub beverloo_k: Cited<f64>,
    /// Representative default moisture fraction `0..=1` (`0` = dry, `>0` = damp).
    pub moisture: Cited<f64>,
}

/// Fracture-mechanics strength properties of a solid.
///
/// Brittle materials (`brittle == true`) shatter when impact tensile stress
/// exceeds their Griffith–Irwin fracture strength `σ_f = K_IC / (Y·√(π·a))`,
/// with sample-to-sample scatter described by the Weibull modulus `m`. Ductile
/// metals and fibrous woods set `brittle == false` and do not shatter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strength {
    /// Representative tensile strength `σ_t`, Pa.
    pub tensile_strength: Cited<f64>,
    /// Mode-I fracture toughness `K_IC`, Pa·√m.
    pub fracture_toughness: Cited<f64>,
    /// Representative surface-flaw half-length `a`, m.
    pub flaw_size: Cited<f64>,
    /// Weibull shape modulus `m` (dimensionless; lower means wider scatter).
    pub weibull_modulus: Cited<f64>,
    /// Whether the material fails by brittle shattering (`true`) or resists
    /// shattering via ductility or fibrous toughness (`false`).
    pub brittle: bool,
}

/// How a solid springs back when pushed, and how much of each vibration it
/// turns into heat. These numbers decide what it sounds like when struck.
///
/// - **Young's modulus** `E` in pascals: stress divided by strain, the
///   stiffness of the material itself. Steel (≈200 GPa) is about twenty
///   times stiffer than oak (≈12 GPa); rubber is thousands of times softer.
///   A bar's ringing pitch rises with `√(E/ρ)`, the speed of sound in it.
/// - **Poisson's ratio** `ν`: how much it bulges sideways when squeezed,
///   between 0 (cork) and 0.5 (rubber, which keeps its volume). Plates and
///   contacts need it.
/// - **Loss factor** `η`: the fraction of a vibration's energy lost each
///   cycle, divided by 2π. A mode at frequency `f` dies away 60 dB in
///   `T60 = 6.908/(π·f·η)`: steel (η ≈ 0.0002) rings for seconds, oak
///   (η ≈ 0.01) knocks, rubber (η ≈ 0.1) thuds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Elastic {
    /// Young's modulus `E`, Pa. For wood, along the grain.
    pub youngs_modulus: Cited<f64>,
    /// Poisson's ratio `ν`, `0..0.5`.
    pub poisson_ratio: Cited<f64>,
    /// Loss factor `η`, a small positive fraction.
    pub loss_factor: Cited<f64>,
    /// Von Mises yield strength `σ_y`, Pa: stress past which the solid
    /// deforms permanently instead of springing back. `None` for elastomers
    /// (rubber) and brittle solids without a ductile yield plateau.
    pub yield_strength: Option<Cited<f64>>,
}

/// How a material holds and passes on heat, at room temperature.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Heat {
    /// Thermal conductivity k, W/(m·K).
    pub conductivity: Cited<f64>,
    /// Specific heat capacity c, J/(kg·K).
    pub specific_heat: Cited<f64>,
    /// Emissivity ε `0..=1` of its surface. `None` for air, which has no
    /// surface.
    pub emissivity: Option<Cited<f64>>,
    /// Specific latent heat of fusion `L_f`, J/kg, for phase-changing materials
    /// such as snow, ice and water (`334 kJ/kg`). `None` when not tabulated.
    pub latent_heat_fusion: Option<Cited<f64>>,
}

/// How a material treats sound.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sound {
    /// Absorption coefficients α at [`OCTAVE_BANDS_HZ`]. `None` where no
    /// standard table lists the material; treat the surface underneath.
    pub absorption: Option<Cited<[f64; 6]>>,
    /// Typical thickness in metres of a wall, pane or door made of it, for
    /// [`transmission_loss_db`]. `None` if it is not used as a barrier.
    pub barrier_thickness: Option<Cited<f64>>,
}

/// How a porous solid soaks up and holds liquid water.
///
/// Capillary absorption into a dry porous material follows Hall & Hoff's
/// square-root law `i = S·√t`, where `i` is the cumulative volume of water
/// absorbed per unit surface area (metres) and `S` is the sorptivity
/// (`m / √s`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Porous {
    /// Open porosity `φ`, `0..1`: fraction of bulk volume that is connected
    /// void space.
    pub porosity: Cited<f64>,
    /// Capillary water sorptivity `S` in `m / √s` (`1 mm/√s = 1e-3 m/√s`).
    pub sorptivity: Cited<f64>,
    /// Saturated volumetric moisture content `θ_sat`, `0..=φ` (m³ of water per
    /// m³ of bulk material when all accessible pores are filled).
    pub saturated_moisture: Cited<f64>,
}

/// One material: its stable id and everything every engine needs to know
/// about it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// Stable id programs and imported models refer to it by, e.g. `"oak"`.
    /// A `.glb` material named `oak` maps to this entry. Never renamed.
    pub id: &'static str,
    /// A human name.
    pub name: &'static str,
    /// Solid, liquid or gas at room temperature.
    pub phase: Phase,
    /// Whether it is a metal: metals reflect with their own colour and
    /// do not darken when wet.
    pub metal: bool,
    /// How it looks. `None` for air, which is not a surface.
    pub look: Option<Look>,
    /// Density and friction.
    pub mechanics: Mechanics,
    /// Conductivity, specific heat and emissivity.
    pub heat: Heat,
    /// Absorption and barrier thickness.
    pub sound: Sound,
    /// Porosity, capillary sorptivity and saturated moisture content. `None`
    /// for non-porous materials (glass, metals, glazed porcelain) and fluids.
    pub porous: Option<Porous>,
    /// Stream-power erodibility and talus angle of repose for rocks and soil.
    /// `None` for non-geological materials.
    pub geology: Option<Geology>,
}

impl Material {
    /// Calls `f(property, source_key)` once for every number this material
    /// carries, so a status page (or a test) can list where each came from.
    pub fn for_each_citation(&self, mut f: impl FnMut(&'static str, &'static str)) {
        if let Some(look) = &self.look {
            f("albedo", look.albedo.source);
            f("roughness", look.roughness.source);
            if let Some(ior) = &look.ior {
                f("ior", ior.source);
            }
            if let Some(tr) = &look.transmission {
                f("transmission", tr.factor.source);
                f("attenuation_color", tr.attenuation_color.source);
                f("attenuation_distance", tr.attenuation_distance.source);
                if let Some(disp) = &tr.dispersion {
                    f("dispersion", disp.source);
                }
            }
            if let Some(layers) = look.layers {
                if let Some(coat) = &layers.clearcoat {
                    f("clearcoat_strength", coat.strength.source);
                    f("clearcoat_roughness", coat.roughness.source);
                }
                if let Some(sheen) = &layers.sheen {
                    f("sheen_color", sheen.color.source);
                    f("sheen_roughness", sheen.roughness.source);
                }
                if let Some(aniso) = &layers.anisotropy {
                    f("anisotropy_strength", aniso.strength.source);
                    f("anisotropy_direction", aniso.direction.source);
                }
            }
            if let Some(sss) = look.subsurface {
                f("subsurface_mfp", sss.mean_free_path.source);
                f("subsurface_albedo", sss.single_scatter_albedo.source);
                f("subsurface_g", sss.g.source);
            }
        }
        f("density", self.mechanics.density.source);
        if let Some(mu) = &self.mechanics.friction {
            f("friction", mu.source);
        }
        if let Some(mu_k) = &self.mechanics.friction_kinetic {
            f("friction_kinetic", mu_k.source);
        }
        if let Some(el) = &self.mechanics.elastic {
            f("youngs_modulus", el.youngs_modulus.source);
            f("poisson_ratio", el.poisson_ratio.source);
            f("loss_factor", el.loss_factor.source);
            if let Some(ys) = &el.yield_strength {
                f("yield_strength", ys.source);
            }
        }
        if let Some(st) = self.mechanics.strength {
            f("tensile_strength", st.tensile_strength.source);
            f("fracture_toughness", st.fracture_toughness.source);
            f("flaw_size", st.flaw_size.source);
            f("weibull_modulus", st.weibull_modulus.source);
        }
        if let Some(gr) = self.mechanics.granular {
            f("angle_of_repose", gr.angle_of_repose.source);
            f("bulk_density", gr.bulk_density.source);
            f("grain_diameter", gr.grain_diameter.source);
            f("beverloo_c", gr.beverloo_c.source);
            f("beverloo_k", gr.beverloo_k.source);
            f("granular_moisture", gr.moisture.source);
        }
        f("conductivity", self.heat.conductivity.source);
        f("specific_heat", self.heat.specific_heat.source);
        if let Some(e) = &self.heat.emissivity {
            f("emissivity", e.source);
        }
        if let Some(lf) = &self.heat.latent_heat_fusion {
            f("latent_heat_fusion", lf.source);
        }
        if let Some(a) = &self.sound.absorption {
            f("absorption", a.source);
        }
        if let Some(t) = &self.sound.barrier_thickness {
            f("barrier_thickness", t.source);
        }
        if let Some(p) = &self.porous {
            f("porosity", p.porosity.source);
            f("sorptivity", p.sorptivity.source);
            f("saturated_moisture", p.saturated_moisture.source);
        }
        if let Some(g) = &self.geology {
            f("erodibility", g.erodibility.source);
            f("talus_angle", g.talus_angle.source);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::string::ToString;

    /// Each error reads as a sentence, so a learner who misspells an id or
    /// asks for the look of air is told what went wrong.
    #[test]
    fn errors_explain_themselves() {
        assert_eq!(
            MaterialError::UnknownMaterial.to_string(),
            "no material has that id"
        );
        assert_eq!(
            MaterialError::InvalidParameter("wetness").to_string(),
            "invalid parameter: wetness"
        );
        assert_eq!(
            MaterialError::NoData("look").to_string(),
            "this material has no look data"
        );
    }

    /// The range check accepts both ends and refuses anything outside or
    /// not a number, naming what was wrong.
    #[test]
    fn in_range_accepts_the_ends_and_refuses_the_rest() {
        assert_eq!(in_range(0.0, 0.0, 1.0, "w"), Ok(0.0));
        assert_eq!(in_range(1.0, 0.0, 1.0, "w"), Ok(1.0));
        for bad in [-0.001, 1.001, f64::NAN, f64::INFINITY] {
            assert_eq!(
                in_range(bad, 0.0, 1.0, "w"),
                Err(MaterialError::InvalidParameter("w"))
            );
        }
    }

    /// Air has no look and no surface, so it lists only the numbers it has:
    /// density, conductivity and specific heat.
    #[test]
    fn air_lists_only_the_numbers_it_has() {
        let mut props = std::vec::Vec::new();
        catalog::find("air")
            .unwrap()
            .for_each_citation(|p, _| props.push(p));
        assert_eq!(props, ["density", "conductivity", "specific_heat"]);
    }

    /// Ductile metals carry cited von Mises yield strengths; rubber has none.
    #[test]
    fn ductile_metals_carry_cited_yield_strengths() {
        let expected = [
            ("brass", 200.0e6),
            ("copper", 70.0e6),
            ("steel", 250.0e6),
            ("silver", 55.0e6),
            ("aluminium", 95.0e6),
            ("lead", 12.0e6),
        ];
        for (id, sy) in expected {
            let m = catalog::find(id).unwrap();
            let ys = m.mechanics.elastic.unwrap().yield_strength.unwrap();
            assert_eq!(ys.value, sy);
            assert!(!ys.source.is_empty());
            let mut has_ys_citation = false;
            m.for_each_citation(|k, _| {
                if k == "yield_strength" {
                    has_ys_citation = true;
                }
            });
            assert!(has_ys_citation, "{id} missing yield_strength citation");
        }
        let rubber = catalog::find("rubber").unwrap();
        assert!(rubber.mechanics.elastic.unwrap().yield_strength.is_none());
    }

    /// Porous materials carry valid cited porosity, sorptivity and saturated
    /// moisture; non-porous solids and fluids carry `porous: None`.
    #[test]
    fn porous_catalog_properties_are_valid_and_cited() {
        for id in [
            "paper",
            "cotton",
            "linen",
            "oak",
            "pine",
            "brick",
            "lime-plaster",
            "concrete",
            "soil",
        ] {
            let m = catalog::find(id).unwrap();
            let p = m.porous.unwrap_or_else(|| panic!("{id} should be porous"));
            assert!(p.porosity.value > 0.0 && p.porosity.value <= 1.0);
            assert!(p.sorptivity.value > 0.0);
            assert!(
                p.saturated_moisture.value > 0.0 && p.saturated_moisture.value <= p.porosity.value
            );
            assert!(!p.porosity.source.is_empty());
            assert!(!p.sorptivity.source.is_empty());
            assert!(!p.saturated_moisture.source.is_empty());
        }
        for id in ["glass", "copper", "steel", "water", "air"] {
            let m = catalog::find(id).unwrap();
            assert!(m.porous.is_none(), "{id} should be non-porous");
        }
    }

    /// Brittle solids (glass, porcelain, stone, plaster, ice) carry cited
    /// `Strength` blocks with `brittle == true`; ductile metals and woods set
    /// `brittle == false` so they never shatter.
    #[test]
    fn strength_blocks_are_cited_and_classify_brittle_vs_ductile() {
        for id in [
            "glass",
            "frosted-glass",
            "bottle-glass",
            "crystal",
            "porcelain",
            "brick",
            "lime-plaster",
            "concrete",
            "marble",
            "granite",
            "slate",
            "ice",
            "diamond",
        ] {
            let m = catalog::find(id).unwrap();
            let st = m.mechanics.strength.expect(id);
            assert!(st.brittle, "{id} should be brittle");
            assert!(st.tensile_strength.value > 0.0);
            assert!(st.fracture_toughness.value > 0.0);
            assert!(st.flaw_size.value > 0.0);
            assert!(st.weibull_modulus.value > 1.0);
            let mut cited_keys = std::vec::Vec::new();
            m.for_each_citation(|k, src| {
                assert!(
                    catalog::source(src).is_some(),
                    "{id}.{k} unknown source {src}"
                );
                cited_keys.push(k);
            });
            for req in [
                "tensile_strength",
                "fracture_toughness",
                "flaw_size",
                "weibull_modulus",
            ] {
                assert!(cited_keys.contains(&req), "{id} missing {req} citation");
            }
        }
        for id in ["brass", "copper", "steel", "oak", "pine", "walnut"] {
            let m = catalog::find(id).unwrap();
            let st = m.mechanics.strength.expect(id);
            assert!(!st.brittle, "{id} should not shatter");
        }
    }

    /// Rocks and soil carry cited stream-power erodibility and talus angles
    /// ordered from hard granite to soft soil; sandstone and limestone exist
    /// in the catalog with full citations.
    #[test]
    fn geology_catalog_properties_are_valid_and_cited() {
        let ordered = ["granite", "slate", "limestone", "sandstone", "soil"];
        let mut prev_k = 0.0;
        for id in ordered {
            let m = catalog::find(id).unwrap_or_else(|_| panic!("{id} missing from catalog"));
            let g = m
                .geology
                .unwrap_or_else(|| panic!("{id} should carry geology data"));
            assert!(
                g.erodibility.value > prev_k,
                "{id} erodibility out of order"
            );
            assert!(
                g.talus_angle.value > 0.4 && g.talus_angle.value < 1.2,
                "{id} talus angle out of physical range"
            );
            prev_k = g.erodibility.value;

            let mut cited_keys = std::vec::Vec::new();
            m.for_each_citation(|k, src| {
                assert!(
                    catalog::source(src).is_some(),
                    "{id}.{k} unknown source {src}"
                );
                cited_keys.push(k);
            });
            assert!(
                cited_keys.contains(&"erodibility"),
                "{id} missing erodibility citation"
            );
            assert!(
                cited_keys.contains(&"talus_angle"),
                "{id} missing talus_angle citation"
            );
        }
        assert!(catalog::find("marble").unwrap().geology.is_some());
        assert!(catalog::find("sandstone")
            .unwrap()
            .mechanics
            .strength
            .is_some());
        assert!(catalog::find("limestone")
            .unwrap()
            .mechanics
            .strength
            .is_some());
        assert!(catalog::find("oak").unwrap().geology.is_none());
        assert!(catalog::find("water").unwrap().geology.is_none());
    }

    /// Fresh snow, old snow, ice and water carry cited latent heat of fusion
    /// (`334 kJ/kg`) and snow entries carry cited albedo, density and
    /// thermal conductivity.
    #[test]
    fn snow_and_ice_materials_carry_cited_latent_heat_and_snow_properties() {
        for id in ["fresh-snow", "old-snow", "ice", "water"] {
            let m = catalog::find(id).unwrap();
            let lf = m
                .heat
                .latent_heat_fusion
                .unwrap_or_else(|| panic!("{id} should carry latent_heat_fusion"));
            assert_eq!(lf.value, 334_000.0);
            assert!(catalog::source(lf.source).is_some());
            let mut has_lf = false;
            m.for_each_citation(|k, src| {
                assert!(catalog::source(src).is_some(), "{id}.{k} unknown {src}");
                if k == "latent_heat_fusion" {
                    has_lf = true;
                }
            });
            assert!(has_lf, "{id} missing latent_heat_fusion citation");
        }
        let fresh = catalog::find("fresh-snow").unwrap();
        let old = catalog::find("old-snow").unwrap();
        assert!(fresh.mechanics.density.value < old.mechanics.density.value);
        assert!(fresh.heat.conductivity.value < old.heat.conductivity.value);
        assert!(fresh.look.unwrap().albedo.value[0] > old.look.unwrap().albedo.value[0]);
        assert!(catalog::find("oak")
            .unwrap()
            .heat
            .latent_heat_fusion
            .is_none());
    }
}
