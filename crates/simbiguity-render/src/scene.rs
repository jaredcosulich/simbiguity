//! What exists in the world: meshes, placed nodes, particles and a light.

use alloc::vec::Vec;

use simbiguity_geometry::Bvh;
use simbiguity_math::{Mat4, Vec3};

use crate::clouds::CloudLayer;
use crate::media::Medium;
use crate::mesh::Mesh;
use crate::motes::Motes;
use crate::pick::{Aabb, Hit, Ray};
use crate::pipeline::Post;
use crate::probes::Probes;
use crate::screen_gi::ScreenGi;
use crate::shadow::Shadow;

/// A mesh registered with a [`Scene`]. Backends upload meshes once, by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MeshId(pub u32);

/// A node in a [`Scene`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub usize);

/// How a surface is shaded. Each maps to one built-in shader program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shading {
    /// Flat colour, no lighting.
    Unlit,
    /// Lambert diffuse + Blinn-Phong highlight, plus `emissive` self-light.
    Lit,
    /// An additive halo, brightest where the surface faces the camera:
    /// light bleeding out of a glowing object.
    Glow,
    /// Physically based: Cook-Torrance GGX specular plus Lambert diffuse,
    /// lit by the scene's [`LightSource`]s in real units (lux, lumens,
    /// candela). The formulas live in [`crate::brdf`]; the shader
    /// `site/js/shaders/pbr.frag` is a line-for-line port.
    Pbr,
}

/// Surface appearance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// Linear RGB base colour, `0..=1`. For [`Shading::Pbr`] this is the
    /// albedo of a non-metal, or the reflectance at normal incidence of a metal.
    pub color: [f32; 3],
    /// Opacity. Below 1 the node is drawn after opaque ones, back to front.
    pub alpha: f32,
    /// How much the surface glows by itself (`Lit`) or the halo's strength (`Glow`).
    pub emissive: f32,
    /// Which shader.
    pub shading: Shading,
    /// Microsurface roughness for [`Shading::Pbr`], `0..=1`: `0` is a
    /// mirror, `1` is chalk. It is *perceptual*: the GGX width is
    /// `α = roughness²`, which makes the slider feel even.
    pub roughness: f32,
    /// How metallic the surface is for [`Shading::Pbr`], `0..=1`. A metal
    /// has no diffuse colour at all; its `color` tints its reflection.
    pub metallic: f32,
    /// Textures for [`Shading::Pbr`] (none by default).
    pub maps: Maps,
    /// Physically based optical transmission (`0..=1`) for [`Shading::Pbr`]:
    /// `0` is opaque, `1` is clear or frosted glass/water/crystal refracting
    /// what lies behind it (glTF `KHR_materials_transmission`).
    pub transmission: f32,
    /// Index of refraction (`n ≥ 1`, default `1.5` for ordinary glass/plastic,
    /// `1.333` for water, `2.417` for diamond; glTF `KHR_materials_ior`).
    pub ior: f32,
    /// Linear RGB transmittance remaining after travelling
    /// [`Self::attenuation_distance`] metres through a transmissive volume
    /// (glTF `KHR_materials_volume` `attenuationColor`).
    pub attenuation_color: [f32; 3],
    /// Reference distance in metres at which [`Self::attenuation_color`] is
    /// measured; `f32::INFINITY` means no volumetric absorption
    /// (glTF `KHR_materials_volume` `attenuationDistance`).
    pub attenuation_distance: f32,
    /// Cauchy dispersion coefficient `B` in square micrometres (`µm²`), for
    /// wavelength-dependent refraction in crystals and prisms (`0` = none).
    pub dispersion: f32,
    /// Clearcoat top-layer strength (`0..=1`, default `0`): a thin,
    /// transparent dielectric coat (IOR 1.5, `F₀ = 0.04`) such as varnish or
    /// lacquer riding over the base surface (Filament §4.9).
    pub clearcoat: f32,
    /// Clearcoat perceptual roughness (`0..=1`, default `0`).
    pub clearcoat_roughness: f32,
    /// Linear RGB microfibre sheen tint (`0..=1`, default `[0; 3]`): soft
    /// grazing rim light for velvet, wool and woven fabrics (Estevez & Kulla
    /// 2017).
    pub sheen_color: [f32; 3],
    /// Sheen perceptual roughness (`0..=1`, default `0`).
    pub sheen_roughness: f32,
    /// Specular anisotropy strength (`-1..=1`, default `0`): stretches
    /// highlights along (`> 0`) or across (`< 0`) the mesh tangent (Burley
    /// 2012). Zero reduces identically to isotropic GGX.
    pub anisotropy: f32,
    /// Rotation of the anisotropy direction in the tangent plane, radians
    /// (default `0`).
    pub anisotropy_rotation: f32,
    /// Enables Kulla & Conty (2017) multiple-scattering energy compensation
    /// on the GGX specular lobe so rough metals keep their brightness
    /// (default `false` so existing scenes stay bit-identical).
    pub multiscatter: bool,
    /// Optional baked spectral conductor or thin-film Fresnel lookup texture
    /// ([`crate::brdf::metal_fresnel_lut`] or [`crate::brdf::thin_film_lut`]).
    /// When `Some`, replaces Schlick Fresnel in [`Shading::Pbr`].
    pub fresnel_lut: Option<TextureId>,
    /// Thin-film thickness in nanometres (`0` = no film / bare substrate).
    pub film_thickness_nm: f32,
    /// Maximum film thickness (nm) represented by the top row of a 2D
    /// [`crate::brdf::thin_film_lut`] (default `640.0`).
    pub film_max_thickness_nm: f32,
    /// Optional spatial thickness variation amplitude in nanometres (`0` =
    /// uniform thickness; positive values add smooth variation across UV for
    /// soap bubbles and oil films).
    pub film_variation_nm: f32,
    /// Thin-film refractive index (`n_film ≥ 1`, e.g. `1.33` soap, `1.47` oil,
    /// `2.40` iron oxide) for direct spectral evaluation in the path tracer.
    pub film_ior: f32,
    /// Optional key into `simbiguity_colour::metals::METALS` (e.g. `"gold"`,
    /// `"copper"`, `"iron"`, `"brass"`) for direct spectral Fresnel evaluation
    /// in the CPU BRDF and reference path tracer.
    pub optical_metal: Option<&'static str>,
    /// Measured subsurface scattering parameters (diffusion mean free path per
    /// RGB channel, scale, single-scattering albedo, phase asymmetry `g`).
    /// Disabled by default (`Subsurface::NONE`).
    pub subsurface: Subsurface,
    /// Constant optical thickness in metres for thin-object back-lit
    /// transmission (`0.0` = compute per pixel from back-face depth pass,
    /// `> 0.0` = explicit constant thickness override).
    pub thickness: f32,
}

/// Measured subsurface scattering parameters for translucent dielectrics
/// (marble, candle wax, skin, milk, jade, porcelain, soap).
///
/// Stores physical diffusion mean free paths (`mfp`, metres) and reduced
/// single-scattering albedos (`single_scatter_albedo`, `0..=1`) per RGB
/// channel plus Henyey–Greenstein phase asymmetry `g`. Artistic "SSS radius"
/// and Burley profile shape `d` are derived via [`crate::subsurface`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Subsurface {
    /// Diffusion mean free path `ℓ_d = 1 / σ_tr` per linear RGB channel,
    /// metres (`[0; 3]` = off).
    pub mfp: [f32; 3],
    /// Scale multiplier applied to [`Self::mfp`] (`0.0` = disabled, `1.0` =
    /// physical scale).
    pub scale: f32,
    /// Reduced single-scattering albedo `α' = σ_s' / (σ_s' + σ_a)` per linear
    /// RGB channel (`[0; 3]` = derive from `Material::color` via
    /// [`crate::subsurface::single_scatter_from_albedo`]).
    pub single_scatter_albedo: [f32; 3],
    /// Henyey–Greenstein phase asymmetry `g ∈ (-1, 1)`.
    pub g: f32,
}

impl Subsurface {
    /// Subsurface scattering disabled.
    pub const NONE: Subsurface = Subsurface {
        mfp: [0.0; 3],
        scale: 0.0,
        single_scatter_albedo: [0.0; 3],
        g: 0.0,
    };

    /// `true` when subsurface scattering is enabled with positive scale and
    /// at least one positive mean free path channel.
    pub fn is_active(&self) -> bool {
        self.scale > 0.0
            && self.scale.is_finite()
            && self.mfp.iter().any(|&m| m.is_finite() && m > 0.0)
    }
}

/// A texture registered with a [`Scene`]. Backends upload textures once, by id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextureId(pub u32);

/// An RGBA8 picture for the GPU, rows from `v = 0` (the bottom).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Texture {
    /// Texels across.
    pub width: u32,
    /// Texels down.
    pub height: u32,
    /// `width × height × 4` bytes.
    pub pixels: Vec<u8>,
    /// `true` for colour stored sRGB-encoded (an albedo map): the GPU
    /// decodes it to linear light when sampling. `false` for data (normals,
    /// roughness), which must not be decoded.
    pub srgb: bool,
}

/// The textures a [`Shading::Pbr`] material samples, and how they repeat.
///
/// Each map *multiplies* the material's own value, so a material with no
/// maps shades exactly as before, and a map can be tinted by the colour:
///
/// - `albedo`: colour × [`Material::color`];
/// - `metal_rough`: G × [`Material::roughness`], B × [`Material::metallic`]
///   (the glTF 2.0 layout);
/// - `normal`: tangent-space normals, byte `b` decoding to `(b − 128) / 127`,
///   tilted by `normal_strength` (`0` = ignore the map, `1` = as baked);
/// - `height`: normalised linear height map (`0` = trough, `1` = crest) used
///   for parallax occlusion mapping at depth `parallax_scale` (in UV units;
///   `0` = parallax off).
///
/// The surface's UVs are multiplied by `uv_scale`, so `[4.0, 4.0]` repeats
/// a tile four times each way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Maps {
    /// Base colour map (sRGB).
    pub albedo: Option<TextureId>,
    /// Ambient occlusion (R), roughness (G) and metalness (B) map.
    pub metal_rough: Option<TextureId>,
    /// Tangent-space normal map.
    pub normal: Option<TextureId>,
    /// Normalised linear height map for parallax occlusion mapping.
    pub height: Option<TextureId>,
    /// Texture repeats per UV unit, along u and v.
    pub uv_scale: [f32; 2],
    /// How strongly the normal map tilts the surface.
    pub normal_strength: f32,
    /// Parallax occlusion mapping depth in UV units (`0` = disabled).
    pub parallax_scale: f32,
}

impl Maps {
    /// No textures: the material's flat values everywhere.
    pub const NONE: Maps = Maps {
        albedo: None,
        metal_rough: None,
        normal: None,
        height: None,
        uv_scale: [1.0, 1.0],
        normal_strength: 1.0,
        parallax_scale: 0.0,
    };

    /// The texture ids as the words of [`crate::Command::BindTextures`]:
    /// albedo, metal/rough, normal, [`NO_TEXTURE`] for a missing map.
    pub fn words(&self) -> [u32; 3] {
        let w = |t: Option<TextureId>| t.map_or(NO_TEXTURE, |t| t.0);
        [w(self.albedo), w(self.metal_rough), w(self.normal)]
    }
}

/// The texture-id word meaning "no texture in this slot".
pub const NO_TEXTURE: u32 = u32::MAX;

impl Material {
    /// An opaque lit material.
    pub const fn lit(color: [f32; 3]) -> Material {
        Material {
            color,
            alpha: 1.0,
            emissive: 0.0,
            shading: Shading::Lit,
            roughness: 0.5,
            metallic: 0.0,
            maps: Maps::NONE,
            transmission: 0.0,
            ior: 1.5,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: f32::INFINITY,
            dispersion: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            sheen_color: [0.0; 3],
            sheen_roughness: 0.0,
            anisotropy: 0.0,
            anisotropy_rotation: 0.0,
            multiscatter: false,
            fresnel_lut: None,
            film_thickness_nm: 0.0,
            film_max_thickness_nm: 640.0,
            film_variation_nm: 0.0,
            film_ior: 1.5,
            optical_metal: None,
            subsurface: Subsurface::NONE,
            thickness: 0.0,
        }
    }

    /// An opaque unlit material.
    pub const fn unlit(color: [f32; 3]) -> Material {
        Material {
            color,
            alpha: 1.0,
            emissive: 0.0,
            shading: Shading::Unlit,
            roughness: 0.5,
            metallic: 0.0,
            maps: Maps::NONE,
            transmission: 0.0,
            ior: 1.5,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: f32::INFINITY,
            dispersion: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            sheen_color: [0.0; 3],
            sheen_roughness: 0.0,
            anisotropy: 0.0,
            anisotropy_rotation: 0.0,
            multiscatter: false,
            fresnel_lut: None,
            film_thickness_nm: 0.0,
            film_max_thickness_nm: 640.0,
            film_variation_nm: 0.0,
            film_ior: 1.5,
            optical_metal: None,
            subsurface: Subsurface::NONE,
            thickness: 0.0,
        }
    }

    /// A glow halo of `color` at `strength`.
    pub const fn glow(color: [f32; 3], strength: f32) -> Material {
        Material {
            color,
            alpha: 1.0,
            emissive: strength,
            shading: Shading::Glow,
            roughness: 0.5,
            metallic: 0.0,
            maps: Maps::NONE,
            transmission: 0.0,
            ior: 1.5,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: f32::INFINITY,
            dispersion: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            sheen_color: [0.0; 3],
            sheen_roughness: 0.0,
            anisotropy: 0.0,
            anisotropy_rotation: 0.0,
            multiscatter: false,
            fresnel_lut: None,
            film_thickness_nm: 0.0,
            film_max_thickness_nm: 640.0,
            film_variation_nm: 0.0,
            film_ior: 1.5,
            optical_metal: None,
            subsurface: Subsurface::NONE,
            thickness: 0.0,
        }
    }

    /// An opaque physically based material. `color` is the albedo of a
    /// non-metal or the reflectance of a metal; `roughness` and `metallic`
    /// are clamped to `0..=1`. Rough wood is about
    /// `pbr([0.45, 0.3, 0.18], 0.75, 0.0)`, polished brass about
    /// `pbr([0.91, 0.78, 0.42], 0.2, 1.0)`.
    pub fn pbr(color: [f32; 3], roughness: f32, metallic: f32) -> Material {
        Material {
            color,
            alpha: 1.0,
            emissive: 0.0,
            shading: Shading::Pbr,
            roughness: roughness.clamp(0.0, 1.0),
            metallic: metallic.clamp(0.0, 1.0),
            maps: Maps::NONE,
            transmission: 0.0,
            ior: 1.5,
            attenuation_color: [1.0, 1.0, 1.0],
            attenuation_distance: f32::INFINITY,
            dispersion: 0.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            sheen_color: [0.0; 3],
            sheen_roughness: 0.0,
            anisotropy: 0.0,
            anisotropy_rotation: 0.0,
            multiscatter: false,
            fresnel_lut: None,
            film_thickness_nm: 0.0,
            film_max_thickness_nm: 640.0,
            film_variation_nm: 0.0,
            film_ior: 1.5,
            optical_metal: None,
            subsurface: Subsurface::NONE,
            thickness: 0.0,
        }
    }

    /// The same material with a dielectric clearcoat of `strength` and
    /// perceptual `roughness` (both clamped to `0..=1`).
    pub fn with_clearcoat(mut self, strength: f32, roughness: f32) -> Material {
        self.clearcoat = strength.clamp(0.0, 1.0);
        self.clearcoat_roughness = roughness.clamp(0.0, 1.0);
        self
    }

    /// The same material with microfibre sheen `color` and perceptual
    /// `roughness` (clamped to `0..=1`).
    pub fn with_sheen(mut self, color: [f32; 3], roughness: f32) -> Material {
        self.sheen_color = color.map(|c| c.clamp(0.0, 1.0));
        self.sheen_roughness = roughness.clamp(0.0, 1.0);
        self
    }

    /// The same material with directional specular `anisotropy` (`-1..=1`)
    /// rotated by `rotation` radians in the tangent plane.
    pub fn with_anisotropy(mut self, anisotropy: f32, rotation: f32) -> Material {
        self.anisotropy = anisotropy.clamp(-1.0, 1.0);
        self.anisotropy_rotation = rotation;
        self
    }

    /// The same material with multiple-scattering energy compensation
    /// toggled (`true` = Kulla–Conty energy conservation on rough metals).
    pub const fn with_multiscatter(mut self, enabled: bool) -> Material {
        self.multiscatter = enabled;
        self
    }

    /// The same material with a baked spectral Fresnel or thin-film LUT.
    pub const fn with_fresnel_lut(mut self, lut: TextureId) -> Material {
        self.fresnel_lut = Some(lut);
        self
    }

    /// The same material backed by measured optical constants `metal_id`
    /// (for direct spectral path tracing) and its baked `lut` (for WebGL2).
    pub const fn with_optical_metal(mut self, metal_id: &'static str, lut: TextureId) -> Material {
        self.optical_metal = Some(metal_id);
        self.fresnel_lut = Some(lut);
        self
    }

    /// The same material coated with an Airy thin film of `thickness_nm` (nm)
    /// and refractive index `film_ior`, using baked `lut` (`max_thickness_nm`
    /// at the top row).
    pub fn with_thin_film(
        mut self,
        lut: TextureId,
        thickness_nm: f32,
        film_ior: f32,
        max_thickness_nm: f32,
    ) -> Material {
        self.fresnel_lut = Some(lut);
        self.film_thickness_nm = if thickness_nm.is_finite() {
            thickness_nm.max(0.0)
        } else {
            0.0
        };
        self.film_ior = if film_ior.is_finite() {
            film_ior.max(1.0)
        } else {
            1.5
        };
        self.film_max_thickness_nm = if max_thickness_nm.is_finite() {
            max_thickness_nm.max(1.0)
        } else {
            640.0
        };
        self
    }

    /// Adds smooth spatial film-thickness variation of `variation_nm` (nm)
    /// across the surface (used for soap bubbles and oil-on-water puddles).
    pub fn with_film_variation(mut self, variation_nm: f32) -> Material {
        self.film_variation_nm = if variation_nm.is_finite() {
            variation_nm.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// The same material with textures `maps`.
    pub const fn with_maps(mut self, maps: Maps) -> Material {
        self.maps = maps;
        self
    }

    /// The same material with opacity `alpha`.
    pub const fn with_alpha(mut self, alpha: f32) -> Material {
        self.alpha = alpha;
        self
    }

    /// The same material with self-illumination `emissive`.
    pub const fn with_emissive(mut self, emissive: f32) -> Material {
        self.emissive = emissive;
        self
    }

    /// The same material with optical transmission factor `transmission` (`0..=1`).
    pub fn with_transmission(mut self, transmission: f32) -> Material {
        self.transmission = transmission.clamp(0.0, 1.0);
        self
    }

    /// The same material with index of refraction `ior` (clamped to `≥ 1.0`).
    pub fn with_ior(mut self, ior: f32) -> Material {
        self.ior = if ior.is_finite() { ior.max(1.0) } else { 1.5 };
        self
    }

    /// The same material with volumetric Beer–Lambert attenuation `color`
    /// measured at `distance` metres.
    pub fn with_attenuation(mut self, color: [f32; 3], distance: f32) -> Material {
        self.attenuation_color = color.map(|c| c.clamp(0.0, 1.0));
        self.attenuation_distance = if distance.is_finite() && distance > 0.0 {
            distance
        } else {
            f32::INFINITY
        };
        self
    }

    /// The same material with Cauchy dispersion coefficient `dispersion` (`µm²`).
    pub fn with_dispersion(mut self, dispersion: f32) -> Material {
        self.dispersion = if dispersion.is_finite() {
            dispersion.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// Beer–Lambert absorption coefficients `σ_a` (`m⁻¹`) derived from
    /// [`Self::attenuation_color`] and [`Self::attenuation_distance`].
    pub fn sigma_a(&self) -> [f64; 3] {
        crate::brdf::attenuation_to_sigma_a(
            self.attenuation_color.map(f64::from),
            f64::from(self.attenuation_distance),
        )
    }

    /// `true` when this material uses physically based transmission
    /// (screen-space refraction live, dielectric BSDF in path tracing).
    pub fn is_transmissive(&self) -> bool {
        self.shading == Shading::Pbr && self.transmission > 0.0
    }

    /// The same material with subsurface scattering diffusion mean free path
    /// `mfp` (metres per RGB channel) and `scale` multiplier.
    pub fn with_subsurface(mut self, mfp: [f32; 3], scale: f32) -> Material {
        self.subsurface.mfp = mfp.map(|m| if m.is_finite() { m.max(0.0) } else { 0.0 });
        self.subsurface.scale = if scale.is_finite() {
            scale.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// The same material with full measured subsurface scattering parameters:
    /// diffusion mean free path `mfp` (m), reduced single-scattering albedo
    /// `single_scatter_albedo` (`0..=1`), Henyey–Greenstein asymmetry `g`,
    /// and `scale`.
    pub fn with_subsurface_params(
        mut self,
        mfp: [f32; 3],
        single_scatter_albedo: [f32; 3],
        g: f32,
        scale: f32,
    ) -> Material {
        self = self.with_subsurface(mfp, scale);
        self.subsurface.single_scatter_albedo = single_scatter_albedo.map(|a| a.clamp(0.0, 1.0));
        self.subsurface.g = if g.is_finite() {
            g.clamp(-0.999, 0.999)
        } else {
            0.0
        };
        self
    }

    /// The same material with an explicit constant optical `thickness` (metres)
    /// for thin-object back-lit transmission (`0.0` = derive from back-face
    /// depth pass).
    pub fn with_thickness(mut self, thickness: f32) -> Material {
        self.thickness = if thickness.is_finite() {
            thickness.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// `true` when this material uses subsurface scattering (screen-space
    /// Burley diffusion live, volumetric random walk in path tracing).
    pub fn has_subsurface(&self) -> bool {
        self.shading == Shading::Pbr && !self.is_transmissive() && self.subsurface.is_active()
    }

    /// Effective Burley diffusion shape parameters `d` (metres per RGB channel)
    /// converted from [`Self::subsurface`] using Christensen & Burley's fit.
    pub fn burley_d_rgb(&self) -> [f32; 3] {
        let mut d = [0.0f32; 3];
        if !self.has_subsurface() {
            return d;
        }
        for (c, out_d) in d.iter_mut().enumerate() {
            let mfp = f64::from(self.subsurface.mfp[c]) * f64::from(self.subsurface.scale);
            let a = if self.subsurface.single_scatter_albedo[c] > 0.0 {
                crate::subsurface::albedo_from_single_scatter(f64::from(
                    self.subsurface.single_scatter_albedo[c],
                ))
            } else {
                f64::from(self.color[c]).clamp(0.0, 1.0)
            };
            *out_d = crate::subsurface::burley_d(a, mfp) as f32;
        }
        d
    }

    /// `true` when this material needs blending (translucent or halo).
    pub fn is_blended(&self) -> bool {
        self.alpha < 1.0 || self.shading == Shading::Glow
    }
}

/// A mesh placed in the world.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    /// Which mesh.
    pub mesh: MeshId,
    /// Model → world transform.
    pub transform: Mat4,
    /// Appearance.
    pub material: Material,
    /// Hidden nodes are neither drawn nor picked.
    pub visible: bool,
    /// A tag returned by [`Scene::pick`] when this node is hit; `None` = not pickable.
    pub pick: Option<u32>,
    /// Coarser stand-ins for `mesh`, for when the node is small on screen
    /// (see [`LodLevel`]). Empty: always draw `mesh`.
    pub lod: Vec<LodLevel>,
}

/// One **level of detail**: a simpler version of a node's mesh, used once
/// the node covers fewer than `below_pixels` pixels of screen height.
///
/// A sofa across the room is a few dozen pixels tall; its thousands of
/// stitched-cushion triangles would land several to a pixel and be wasted.
/// Swapping in a 200-triangle version there looks the same and costs a
/// fraction. Measuring by *screen size*, not distance, means a wider field
/// of view or a smaller window switch sooner, exactly when detail is lost.
///
/// List levels coarsest last, with `below_pixels` falling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LodLevel {
    /// The simpler mesh.
    pub mesh: MeshId,
    /// Use it when the node's projected height is under this many pixels.
    pub below_pixels: f64,
}

impl Node {
    /// The mesh to draw when the node is `pixels` tall on screen: the
    /// coarsest level whose threshold it is under, else the full mesh.
    pub fn mesh_for(&self, pixels: f64) -> MeshId {
        self.lod
            .iter()
            .rev()
            .find(|l| pixels < l.below_pixels)
            .map_or(self.mesh, |l| l.mesh)
    }
}

/// Many copies of one small mesh at different positions, drawn in a single
/// instanced call: the current particles flowing along a wire.
#[derive(Debug, Clone, PartialEq)]
pub struct Instances {
    /// Which mesh each copy uses.
    pub mesh: MeshId,
    /// Appearance shared by every copy (drawn self-lit and additive).
    pub material: Material,
    /// Uniform scale applied to the mesh.
    pub scale: f64,
    /// World positions, one per copy.
    pub offsets: Vec<Vec3>,
}

/// One directional light plus ambient.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    /// Direction *toward* the light, unit length.
    pub direction: Vec3,
    /// Light colour.
    pub color: [f32; 3],
    /// Ambient fraction, `0..=1`.
    pub ambient: f32,
}

impl Default for Light {
    fn default() -> Light {
        Light {
            direction: Vec3::new(0.4, 1.0, 0.6).normalize().unwrap_or(Vec3::Y),
            color: [1.0, 0.97, 0.92],
            ambient: 0.28,
        }
    }
}

/// The most lights one [`Shading::Pbr`] draw takes. The shader loops over a
/// fixed-size uniform array, and the command decoder rejects a ninth.
pub const MAX_LIGHTS: usize = 8;

/// A light measured in real photometric units.
///
/// - **Lux** (lx) is *illuminance*: light arriving on each square metre of
///   a surface. Direct summer sun gives about 100 000 lx, an office ~500 lx.
/// - **Lumens** (lm) is *luminous flux*: all the light a lamp gives off.
///   A 60 W tungsten bulb makes about 800 lm.
/// - **Candela** (cd) is *luminous intensity*: lumens per steradian in one
///   direction. A bulb shining evenly in every direction (4π steradians)
///   has `I = Φ / 4π` candela.
///
/// A small source falls off with the inverse square of distance,
/// `E = I · cos θ / d²` lux, where `θ` is the angle between the light and
/// the surface normal. Scene distances are metres. [`crate::brdf::illuminance`]
/// computes it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LightSource {
    /// A light so far away its rays are parallel: the sun, or a bright window.
    Sun {
        /// Direction *toward* the light, unit length.
        direction: Vec3,
        /// Illuminance on a surface facing it, lux.
        lux: f64,
        /// Linear RGB tint; brightness comes from `lux`.
        color: [f32; 3],
    },
    /// A bare bulb shining equally in every direction.
    Point {
        /// Where the light is, metres.
        position: Vec3,
        /// Total luminous flux, lumens.
        lumens: f64,
        /// Beyond this distance the light is smoothly cut to zero so far-off
        /// surfaces cost nothing; `f64::INFINITY` (or `0`) means never.
        range: f64,
        /// Linear RGB tint; brightness comes from `lumens`.
        color: [f32; 3],
    },
    /// A lamp that shines into a cone: a desk lamp, a torch.
    Spot {
        /// Where the light is, metres.
        position: Vec3,
        /// The cone's axis, pointing *away from* the lamp, unit length.
        direction: Vec3,
        /// Total luminous flux, lumens, all of it inside the cone.
        lumens: f64,
        /// Half-angle (radians) inside which the beam is at full strength.
        inner: f64,
        /// Half-angle (radians) outside which there is no light at all.
        outer: f64,
        /// Smooth cut-off distance; `f64::INFINITY` (or `0`) means never.
        range: f64,
        /// Linear RGB tint.
        color: [f32; 3],
    },
    /// A light that throws a picture: a slide projector, or the hole in a
    /// camera obscura's shutter painting the garden on the wall. It shines
    /// into a rectangular frustum, and each direction inside it carries
    /// the colour of one texel of `image` ([`crate::projector`]).
    ///
    /// Brightness is given the way an optics calculation gives it: `lux`
    /// on a surface facing the light `throw` metres along its axis (the
    /// picture's centre on the wall), falling off with the inverse square
    /// and `cos θ` like any small source. The picture is upright with
    /// respect to world up (+Y), so `direction` must not be vertical; a
    /// camera obscura's upside-down image is simply an upside-down
    /// texture. Only the first projector's image is drawn in a frame.
    Projector {
        /// Where the light leaves (the hole, the lens), metres.
        position: Vec3,
        /// The axis, pointing *away from* the light, unit length.
        direction: Vec3,
        /// Illuminance at the picture's centre on a surface facing the
        /// light `throw` metres away, lux.
        lux: f64,
        /// The distance `lux` is measured at, metres.
        throw: f64,
        /// `tan` of the half-angle across the picture's width.
        half_width: f64,
        /// `tan` of the half-angle across its height.
        half_height: f64,
        /// The picture, a texture the scene registered (linear sRGB).
        image: TextureId,
        /// Blur radius as a fraction of the picture's width: how far each
        /// point of the picture is smeared (`0` for sharp).
        blur: f64,
        /// Smooth cut-off distance; `f64::INFINITY` (or `0`) means never.
        range: f64,
        /// Linear RGB tint, multiplied with the picture.
        color: [f32; 3],
    },
}

impl LightSource {
    /// The light as the 16 floats the PBR shader reads (layout on
    /// [`crate::Command::SetLights`]). Lumens become candela here
    /// ([`crate::brdf::point_candela`], [`crate::brdf::spot_candela`]) so
    /// the shader only has to apply `E = I · cos θ / d²`. A projector
    /// (kind 3) sends its centre intensity `lux · throw²` as candela, its
    /// axis in the spot's place, and in the last vec4 the tangents of its
    /// half-width and half-height, the shadow slot, and its blur.
    pub fn pack(&self) -> [f32; crate::commands::LIGHT_STRIDE] {
        use crate::brdf::{point_candela, spot_candela};
        let range_word = |r: f64| if r.is_finite() && r > 0.0 { r } else { 0.0 };
        let (pos, kind, color, intensity, axis, range, cones) = match *self {
            LightSource::Sun {
                direction,
                lux,
                color,
            } => (direction, 0.0, color, lux, Vec3::ZERO, 0.0, [0.0, 0.0]),
            LightSource::Point {
                position,
                lumens,
                range,
                color,
            } => (
                position,
                1.0,
                color,
                point_candela(lumens),
                Vec3::ZERO,
                range_word(range),
                [0.0, 0.0],
            ),
            LightSource::Spot {
                position,
                direction,
                lumens,
                inner,
                outer,
                range,
                color,
            } => (
                position,
                2.0,
                color,
                spot_candela(lumens, outer),
                direction,
                range_word(range),
                [
                    simbiguity_math::float::cos(outer),
                    simbiguity_math::float::cos(inner.min(outer)),
                ],
            ),
            LightSource::Projector {
                position,
                direction,
                lux,
                throw,
                half_width,
                half_height,
                range,
                color,
                blur,
                ..
            } => {
                let mut p = Self::pack_words(
                    position,
                    3.0,
                    color,
                    lux * throw * throw,
                    direction,
                    range_word(range),
                    [half_width, half_height],
                );
                p[15] = blur.max(0.0) as f32;
                return p;
            }
        };
        Self::pack_words(pos, kind, color, intensity, axis, range, cones)
    }

    /// The light's linear RGB tint, to read or change in place.
    pub fn color_mut(&mut self) -> &mut [f32; 3] {
        match self {
            LightSource::Sun { color, .. }
            | LightSource::Point { color, .. }
            | LightSource::Spot { color, .. }
            | LightSource::Projector { color, .. } => color,
        }
    }

    /// The projector's picture, if this light is a projector.
    pub fn projected_image(&self) -> Option<TextureId> {
        match *self {
            LightSource::Projector { image, .. } => Some(image),
            _ => None,
        }
    }

    /// Where the light is, or `None` for a sun (it is everywhere at once).
    pub fn position(&self) -> Option<Vec3> {
        match *self {
            LightSource::Sun { .. } => None,
            LightSource::Point { position, .. }
            | LightSource::Spot { position, .. }
            | LightSource::Projector { position, .. } => Some(position),
        }
    }

    fn pack_words(
        pos: Vec3,
        kind: f32,
        color: [f32; 3],
        intensity: f64,
        axis: Vec3,
        range: f64,
        cones: [f64; 2],
    ) -> [f32; crate::commands::LIGHT_STRIDE] {
        [
            pos.x as f32,
            pos.y as f32,
            pos.z as f32,
            kind,
            color[0],
            color[1],
            color[2],
            intensity as f32,
            axis.x as f32,
            axis.y as f32,
            axis.z as f32,
            range as f32,
            cones[0] as f32,
            cones[1] as f32,
            0.0,
            0.0,
        ]
    }
}

/// Everything to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Registered meshes, indexed by [`MeshId`].
    pub meshes: Vec<Mesh>,
    /// Registered textures, indexed by [`TextureId`].
    pub textures: Vec<Texture>,
    /// Placed nodes, indexed by [`NodeId`].
    pub nodes: Vec<Node>,
    /// Instanced particle sets.
    pub instances: Vec<Instances>,
    /// The light [`Shading::Lit`] uses.
    pub light: Light,
    /// Lights in real units for [`Shading::Pbr`]. Only the first
    /// [`MAX_LIGHTS`] are drawn.
    pub lights: Vec<LightSource>,
    /// Even, all-around light (bounced off walls and sky) reaching every
    /// [`Shading::Pbr`] surface, lux. Diffuse only.
    pub ambient_lux: f64,
    /// Camera exposure as EV₁₀₀, the photographer's exposure value at ISO
    /// 100. A dim living room is about EV 3–5, an office 7–8, a sunny
    /// street 15. A pixel's value is `luminance / (1.2 · 2^EV₁₀₀)`; see
    /// [`crate::brdf::exposure`].
    pub ev100: f64,
    /// Background colour, RGBA.
    pub clear: [f32; 4],
    /// How the frame's light becomes pixels: the tone curve and the bloom
    /// ([`crate::pipeline`]). The default draws straight to the screen
    /// unless something glows; [`Post::filmic`] is the physical camera.
    pub post: Post,
    /// Which of [`Self::lights`] cast shadows, and how big each one is
    /// (bigger lights cast softer shadows; see [`crate::shadow`]). Only the
    /// first [`crate::MAX_SHADOWS`] are drawn. Every opaque, non-glowing
    /// node casts; a glowing one is the light itself (a bulb's glass), so it
    /// does not block its own light.
    pub shadows: Vec<Shadow>,
    /// Meshes whose vertices change from frame to frame: cloth, rope,
    /// anything simulated. Each frame begins with a
    /// [`crate::commands::Command::UpdateMesh`] for each, carrying its
    /// current vertices, so the backend only has to upload the mesh's
    /// triangles once.
    pub dynamic_meshes: Vec<MeshId>,
    /// The rain rate the scene was last given with [`Scene::set_rain`],
    /// mm/h (0 when dry).
    pub rain_mm_per_h: f64,
    /// Nodes out in the weather, each with its dry material, so
    /// [`Scene::set_rain`] can wet them and dry them again.
    pub outdoor: Vec<(NodeId, Material)>,
    /// The air between the surfaces: fog, haze, smoke or dust that
    /// scatters and absorbs light ([`crate::media`]). Clear by default,
    /// which draws nothing extra. A medium is drawn under the physical
    /// camera ([`Post::filmic`]), where light has real units.
    pub medium: Medium,
    /// Dust motes drifting in the room, lit only where a beam catches them
    /// ([`crate::motes`]). `None` for none.
    pub motes: Option<Motes>,
    /// The lights and surfaces that carry spectra and are shaded band by
    /// band ([`crate::spectral`]). Empty by default: everything is RGB.
    pub spectral: crate::spectral::Spectral,
    /// Irradiance probes carrying the light that has bounced
    /// ([`crate::probes`]). Where they cover a surface, the PBR shader
    /// reads its indirect light from them instead of the even
    /// [`Self::ambient_lux`]. `None` for none. Whoever owns the scene
    /// updates them ([`crate::probes::Probes::update`]); the frame sends
    /// them to the GPU whenever they change.
    pub probes: Option<Probes>,
    /// Screen-space ambient occlusion and reflections
    /// ([`crate::screen_gi`]), drawn under the physical camera. Off by
    /// default.
    pub screen_gi: ScreenGi,
    /// Optional 32×32 GGX directional-albedo lookup texture
    /// ([`crate::brdf::multiscatter_lut`]) bound for PBR materials with
    /// [`Material::multiscatter`] enabled. `None` by default.
    pub energy_lut: Option<TextureId>,
    /// Volumetric cloud layer shaped by weather ([`crate::clouds::CloudLayer`]).
    /// `None` (or `cover = 0`) skips both the cloud shadow and ray-march passes.
    pub clouds: Option<CloudLayer>,
}

impl Default for Scene {
    fn default() -> Scene {
        Scene {
            meshes: Vec::new(),
            textures: Vec::new(),
            nodes: Vec::new(),
            instances: Vec::new(),
            light: Light::default(),
            lights: Vec::new(),
            ambient_lux: 0.0,
            ev100: 4.0,
            clear: [0.09, 0.1, 0.12, 1.0],
            post: Post::default(),
            shadows: Vec::new(),
            dynamic_meshes: Vec::new(),
            rain_mm_per_h: 0.0,
            outdoor: Vec::new(),
            medium: Medium::default(),
            motes: None,
            spectral: crate::spectral::Spectral::default(),
            probes: None,
            screen_gi: ScreenGi::default(),
            energy_lut: None,
            clouds: None,
        }
    }
}

/// Daylight from outside, as plain numbers: where the sun is, how bright
/// and what colour its beam is, and the even light the sky sheds.
///
/// The renderer does not know how these are worked out. A sky model (such
/// as `simbiguity-sky`) computes them from a date, time and place, and the
/// bridge or demo passes them in with [`Scene::set_daylight`]. That keeps
/// rendering a consumer of simulation output, never the other way round.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Daylight {
    /// Unit direction *toward* the sun.
    pub sun_toward: Vec3,
    /// Direct sunlight on a surface facing the sun, lux (0 at night).
    pub sun_lux: f64,
    /// Linear RGB tint of the sunlight.
    pub sun_color: [f32; 3],
    /// Even light from the sky reaching every surface, lux.
    pub ambient_lux: f64,
}

impl Scene {
    /// An empty scene.
    pub fn new() -> Scene {
        Scene::default()
    }

    /// Lights the scene with `daylight`: the first [`LightSource::Sun`] in
    /// [`Self::lights`] becomes the sun (one is added at the end if there is
    /// none) and [`Self::ambient_lux`] becomes the sky's light. Returns the
    /// sun's index in [`Self::lights`], so a [`crate::Shadow`] can name it.
    pub fn set_daylight(&mut self, daylight: &Daylight) -> usize {
        let sun = LightSource::Sun {
            direction: daylight.sun_toward.normalize().unwrap_or(Vec3::Y),
            lux: daylight.sun_lux.max(0.0),
            color: daylight.sun_color,
        };
        self.ambient_lux = daylight.ambient_lux.max(0.0);
        match self
            .lights
            .iter()
            .position(|l| matches!(l, LightSource::Sun { .. }))
        {
            Some(i) => {
                self.lights[i] = sun;
                i
            }
            None => {
                self.lights.push(sun);
                self.lights.len() - 1
            }
        }
    }

    /// Registers a mesh.
    pub fn add_mesh(&mut self, mesh: Mesh) -> MeshId {
        self.meshes.push(mesh);
        MeshId(self.meshes.len() as u32 - 1)
    }

    /// Registers a texture.
    pub fn add_texture(&mut self, texture: Texture) -> TextureId {
        self.textures.push(texture);
        TextureId(self.textures.len() as u32 - 1)
    }

    /// Registers the precomputed 32×32 GGX directional-albedo lookup table
    /// ([`crate::brdf::multiscatter_lut`]) if not already present, and marks it
    /// as [`Scene::energy_lut`] so frames bind it for multiple-scattering
    /// energy compensation.
    pub fn enable_energy_lut(&mut self) -> TextureId {
        if let Some(id) = self.energy_lut {
            return id;
        }
        let id = self.add_texture(crate::brdf::multiscatter_lut());
        self.energy_lut = Some(id);
        id
    }

    /// Places `mesh` with `transform` and `material`; visible, not pickable.
    pub fn add_node(&mut self, mesh: MeshId, transform: Mat4, material: Material) -> NodeId {
        self.nodes.push(Node {
            mesh,
            transform,
            material,
            visible: true,
            pick: None,
            lod: Vec::new(),
        });
        NodeId(self.nodes.len() - 1)
    }

    /// The node behind `id`.
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0]
    }

    /// The node behind `id`, to move or restyle it.
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.0]
    }

    /// World-space bounds of a node.
    pub fn world_bounds(&self, id: NodeId) -> Aabb {
        let n = &self.nodes[id.0];
        self.meshes[n.mesh.0 as usize]
            .bounds()
            .transformed(&n.transform)
    }

    /// The nearest visible, pickable node the ray hits (by bounding box).
    /// The candidates' boxes go into a shared [`Bvh`], so a ray only tests
    /// the nodes near its path; on a tie the earlier node wins.
    pub fn pick(&self, ray: &Ray) -> Option<Hit> {
        let mut tags: Vec<u32> = Vec::new();
        let mut boxes: Vec<Aabb> = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if let (true, Some(tag)) = (n.visible, n.pick) {
                tags.push(tag);
                boxes.push(self.world_bounds(NodeId(i)));
            }
        }
        let (k, distance) = Bvh::build(&boxes).nearest(ray, |k| boxes[k].intersect(ray))?;
        Some(Hit {
            tag: tags[k],
            distance,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two pickable unit boxes on the Z axis, tags 1 near the viewer and 2 far.
    fn two_boxes() -> Scene {
        let mut s = Scene::new();
        let m = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let near = s.add_node(
            m,
            Mat4::translation(Vec3::new(0.0, 0.0, 2.0)),
            Material::lit([1.0; 3]),
        );
        let far = s.add_node(m, Mat4::IDENTITY, Material::lit([1.0; 3]));
        s.node_mut(near).pick = Some(1);
        s.node_mut(far).pick = Some(2);
        s
    }

    fn down_z() -> Ray {
        Ray {
            origin: Vec3::new(0.0, 0.0, 10.0),
            dir: -Vec3::Z,
        }
    }

    /// The nearest pickable node along the ray wins.
    #[test]
    fn pick_returns_the_nearest_hit() {
        let hit = two_boxes().pick(&down_z()).unwrap();
        assert_eq!(hit.tag, 1);
        assert!((hit.distance - 7.5).abs() < 1e-9);
    }

    /// Hidden or untagged nodes are skipped.
    #[test]
    fn hidden_and_untagged_nodes_are_not_picked() {
        let mut s = two_boxes();
        s.nodes[0].visible = false;
        assert_eq!(s.pick(&down_z()).map(|h| h.tag), Some(2));
        s.nodes[1].pick = None;
        assert_eq!(s.pick(&down_z()), None);
    }

    /// A ray that misses everything picks nothing.
    #[test]
    fn a_miss_is_none() {
        let r = Ray {
            origin: Vec3::new(5.0, 0.0, 10.0),
            dir: -Vec3::Z,
        };
        assert_eq!(two_boxes().pick(&r), None);
    }

    /// Ids index meshes and nodes in insertion order; world bounds follow the transform.
    #[test]
    fn ids_and_world_bounds() {
        let s = two_boxes();
        assert_eq!(s.meshes.len(), 1);
        assert_eq!(s.node(NodeId(1)).mesh, MeshId(0));
        let b = s.world_bounds(NodeId(0));
        assert_eq!((b.min.z, b.max.z), (1.5, 2.5));
    }

    /// The material constructors set shading, and blending is needed for translucency and glow only.
    #[test]
    fn materials_know_when_they_blend() {
        let lit = Material::lit([0.5; 3]);
        assert_eq!(
            (lit.shading, lit.alpha, lit.emissive),
            (Shading::Lit, 1.0, 0.0)
        );
        assert!(!lit.is_blended());
        assert!(lit.with_alpha(0.5).is_blended());
        assert!(!Material::unlit([0.0; 3]).with_emissive(2.0).is_blended());
        assert_eq!(Material::unlit([0.0; 3]).with_emissive(2.0).emissive, 2.0);
        let g = Material::glow([1.0; 3], 0.7);
        assert!(g.is_blended());
        assert_eq!(g.emissive, 0.7);
    }

    /// The default light points up and toward the viewer, at unit length.
    #[test]
    fn default_light_is_unit_and_overhead() {
        let l = Light::default();
        assert!((l.direction.length() - 1.0).abs() < 1e-12);
        assert!(l.direction.y > 0.0);
    }

    /// A sun packs as kind 0 with its direction in the position slots and
    /// its illuminance (lux) as the intensity: sunlight is the same
    /// everywhere, so it needs no position and no candela conversion.
    #[test]
    fn sun_packs_direction_and_lux() {
        let p = LightSource::Sun {
            direction: Vec3::new(0.0, 1.0, 0.0),
            lux: 1000.0,
            color: [1.0, 0.9, 0.8],
        }
        .pack();
        assert_eq!(&p[0..4], &[0.0, 1.0, 0.0, 0.0]);
        assert_eq!(&p[4..8], &[1.0, 0.9, 0.8, 1000.0]);
        assert_eq!(&p[8..16], &[0.0; 8]);
    }

    /// A 1000 lm point bulb packs as kind 1 with intensity 1000 / 4π ≈
    /// 79.577 cd, so the shader only has to divide by d². An infinite
    /// range packs as 0, meaning "never cut off".
    #[test]
    fn point_packs_candela_and_range() {
        let pack = |range| {
            LightSource::Point {
                position: Vec3::new(1.0, 2.0, 3.0),
                lumens: 1000.0,
                range,
                color: [1.0; 3],
            }
            .pack()
        };
        let p = pack(5.0);
        assert_eq!(&p[0..4], &[1.0, 2.0, 3.0, 1.0]);
        assert!((p[7] - 79.577_47).abs() < 1e-3, "{} cd", p[7]);
        assert_eq!(p[11], 5.0);
        assert_eq!(pack(f64::INFINITY)[11], 0.0);
    }

    /// A spot packs as kind 2 with its axis and the cosines of its outer
    /// and inner half-angles (60° → 0.5, 0° → 1), which is what the shader
    /// compares against to fade the edge of the beam.
    #[test]
    fn spot_packs_axis_and_cone_cosines() {
        let p = LightSource::Spot {
            position: Vec3::ZERO,
            direction: Vec3::new(0.0, -1.0, 0.0),
            lumens: 500.0,
            inner: 0.0,
            outer: core::f64::consts::FRAC_PI_3,
            range: 0.0,
            color: [1.0; 3],
        }
        .pack();
        assert_eq!(p[3], 2.0);
        assert_eq!(&p[8..11], &[0.0, -1.0, 0.0]);
        assert_eq!(p[11], 0.0);
        assert!((p[12] - 0.5).abs() < 1e-6, "cos outer {}", p[12]);
        assert!((p[13] - 1.0).abs() < 1e-6, "cos inner {}", p[13]);
        assert!(p[7] > 0.0);
    }

    /// Textures get ids in the order they are added, starting at 0, the
    /// same way meshes do, so a backend can upload them by index.
    #[test]
    fn textures_are_numbered_in_order() {
        let mut s = Scene::new();
        let t = |srgb| Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![0; 4],
            srgb,
        };
        assert_eq!(s.add_texture(t(true)), TextureId(0));
        assert_eq!(s.add_texture(t(false)), TextureId(1));
        assert_eq!(s.textures.len(), 2);
        assert!(!s.textures[1].srgb);
    }

    /// The three map slots become the BindTextures words albedo,
    /// metal/rough, normal; an empty slot is NO_TEXTURE (0xFFFF_FFFF).
    #[test]
    fn maps_become_bind_words() {
        assert_eq!(Maps::NONE.words(), [NO_TEXTURE; 3]);
        let m = Maps {
            metal_rough: Some(TextureId(3)),
            normal: Some(TextureId(0)),
            ..Maps::NONE
        };
        assert_eq!(m.words(), [NO_TEXTURE, 3, 0]);
    }

    /// Every material starts with no maps, so older scenes shade exactly
    /// as before; `with_maps` adds them without touching colour,
    /// roughness or metalness.
    #[test]
    fn with_maps_keeps_the_material() {
        let base = Material::pbr([0.5; 3], 0.4, 1.0);
        assert_eq!(base.maps, Maps::NONE);
        assert_eq!(Material::lit([1.0; 3]).maps, Maps::NONE);
        let maps = Maps {
            albedo: Some(TextureId(1)),
            uv_scale: [3.0, 3.0],
            ..Maps::NONE
        };
        let m = base.with_maps(maps);
        assert_eq!(m.maps, maps);
        assert_eq!(
            (m.color, m.roughness, m.metallic),
            (base.color, base.roughness, base.metallic)
        );
    }

    /// A node with the house's brass-ball levels: full detail, a medium
    /// mesh under 120 px tall, a coarse one under 40 px.
    fn ball() -> Node {
        let mut s = Scene::new();
        let full = s.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0)));
        let n = s.add_node(full, Mat4::IDENTITY, Material::lit([1.0; 3]));
        let mut node = s.node(n).clone();
        node.lod = alloc::vec![
            LodLevel {
                mesh: MeshId(1),
                below_pixels: 120.0,
            },
            LodLevel {
                mesh: MeshId(2),
                below_pixels: 40.0,
            },
        ];
        node
    }

    /// Level of detail by size on screen: 200 px tall draws the full mesh,
    /// 100 px the medium one, 30 px the coarse one. Exactly at a threshold
    /// is not "under" it.
    #[test]
    fn mesh_for_picks_the_level_by_pixels() {
        let b = ball();
        assert_eq!(b.mesh_for(200.0), b.mesh);
        assert_eq!(b.mesh_for(100.0), MeshId(1));
        assert_eq!(b.mesh_for(30.0), MeshId(2));
        assert_eq!(b.mesh_for(120.0), b.mesh);
        assert_eq!(b.mesh_for(f64::INFINITY), b.mesh);
    }

    /// A node without levels always draws its one mesh, however small.
    #[test]
    fn mesh_for_without_levels_is_the_mesh() {
        let mut b = ball();
        b.lod.clear();
        assert_eq!(b.mesh_for(0.5), b.mesh);
    }

    fn noon() -> Daylight {
        Daylight {
            sun_toward: Vec3::new(0.0, 2.0, 0.0),
            sun_lux: 90_000.0,
            sun_color: [1.0, 0.9, 0.8],
            ambient_lux: 15_000.0,
        }
    }

    /// Daylight with no sun yet in the scene adds one at the end, with its
    /// direction made unit length, and sets the sky's even ambient light.
    /// The returned index is where a shadow should look for the sun.
    #[test]
    fn set_daylight_adds_a_sun_when_there_is_none() {
        let mut s = Scene::new();
        s.lights.push(LightSource::Point {
            position: Vec3::ZERO,
            lumens: 800.0,
            range: f64::INFINITY,
            color: [1.0; 3],
        });
        let i = s.set_daylight(&noon());
        assert_eq!(i, 1);
        assert_eq!(
            s.lights[1],
            LightSource::Sun {
                direction: Vec3::Y,
                lux: 90_000.0,
                color: [1.0, 0.9, 0.8],
            }
        );
        assert_eq!(s.ambient_lux, 15_000.0);
    }

    /// Calling it again (the clock moved on) replaces the same sun rather
    /// than adding a second one, so the scene always has one sun.
    #[test]
    fn set_daylight_replaces_the_existing_sun() {
        let mut s = Scene::new();
        let first = s.set_daylight(&noon());
        let dusk = Daylight {
            sun_toward: Vec3::new(1.0, 0.0, 0.0),
            sun_lux: -5.0,
            sun_color: [1.0, 0.5, 0.2],
            ambient_lux: -1.0,
        };
        assert_eq!(s.set_daylight(&dusk), first);
        assert_eq!(s.lights.len(), 1);
        // Negative light makes no sense: it is clamped to darkness.
        assert!(matches!(s.lights[0], LightSource::Sun { lux, .. } if lux == 0.0));
        assert_eq!(s.ambient_lux, 0.0);
    }

    /// A zero direction cannot be made unit length, so the sun falls back
    /// to straight overhead rather than producing NaN lighting.
    #[test]
    fn set_daylight_with_no_direction_points_up() {
        let mut s = Scene::new();
        let mut d = noon();
        d.sun_toward = Vec3::ZERO;
        s.set_daylight(&d);
        assert!(matches!(s.lights[0], LightSource::Sun { direction, .. } if direction == Vec3::Y));
    }

    /// Only a projector carries a picture: asking a projector for its
    /// image gives back the texture it throws, so the frame can bind it;
    /// a sun, a bulb or a spot lamp has none.
    #[test]
    fn only_a_projector_has_a_projected_image() {
        let projector = LightSource::Projector {
            position: Vec3::new(0.0, 1.5, 0.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            lux: 0.005,
            throw: 3.0,
            half_width: 0.5,
            half_height: 0.33,
            image: TextureId(4),
            blur: 0.001,
            range: f64::INFINITY,
            color: [1.0; 3],
        };
        assert_eq!(projector.projected_image(), Some(TextureId(4)));
        assert_eq!(projector.position(), Some(Vec3::new(0.0, 1.5, 0.0)));
        let bulb = LightSource::Point {
            position: Vec3::ZERO,
            lumens: 800.0,
            range: 5.0,
            color: [1.0; 3],
        };
        assert_eq!(bulb.projected_image(), None);
    }

    /// A projector packs as light kind 3 with its centre intensity
    /// lux · throw² in candela: 0.05 lux at 3 m is 0.45 cd. Its last four
    /// words carry the picture's half-angle tangents and its blur, which
    /// the shader needs to find each point's place in the picture.
    #[test]
    fn a_projector_packs_as_kind_three_with_its_picture_shape() {
        let p = LightSource::Projector {
            position: Vec3::new(0.0, 1.5, 0.0),
            direction: Vec3::new(0.0, 0.0, -1.0),
            lux: 0.05,
            throw: 3.0,
            half_width: 0.5,
            half_height: 0.25,
            image: TextureId(0),
            blur: 0.002,
            range: f64::INFINITY,
            color: [1.0; 3],
        }
        .pack();
        assert_eq!(p[..3], [0.0, 1.5, 0.0], "position");
        assert_eq!(p[3], 3.0, "kind");
        assert!((p[7] - 0.45).abs() < 1e-6, "centre candela {}", p[7]);
        assert_eq!(p[8..11], [0.0, 0.0, -1.0], "axis");
        assert_eq!(p[11], 0.0, "infinite range packs as 0");
        assert_eq!((p[12], p[13]), (0.5, 0.25), "half-angle tangents");
        assert_eq!(p[15], 0.002, "blur");
    }

    /// Transmissive material builders clamp bounds, report `is_transmissive`,
    /// and derive Beer–Lambert `sigma_a` from glTF attenuation colour and distance.
    #[test]
    fn material_transmission_builders_and_sigma_a() {
        let opaque = Material::pbr([0.8; 3], 0.5, 0.0);
        assert!(!opaque.is_transmissive());
        assert_eq!(opaque.sigma_a(), [0.0; 3]);

        let glass = Material::pbr([0.95; 3], 0.05, 0.0)
            .with_transmission(1.0)
            .with_ior(1.52)
            .with_attenuation([0.5, 1.0, 0.25], 0.1)
            .with_dispersion(0.015);
        assert!(glass.is_transmissive());
        assert!((glass.ior - 1.52).abs() < 1e-6);
        assert!((glass.dispersion - 0.015).abs() < 1e-6);
        let sigma = glass.sigma_a();
        assert!((sigma[0] - (-(0.5_f64).ln() / 0.1)).abs() < 1e-4);
        assert_eq!(sigma[1], 0.0);
        assert!(sigma[2] > sigma[0]);
    }

    /// Subsurface material builders clamp non-finite / negative values, report
    /// `has_subsurface`, and compute positive per-channel Burley `d` shape
    /// parameters while remaining disabled on transmissive or unlit materials.
    #[test]
    fn material_subsurface_builders_and_burley_d() {
        let plain = Material::pbr([0.8; 3], 0.3, 0.0);
        assert!(!plain.has_subsurface());
        assert_eq!(plain.burley_d_rgb(), [0.0; 3]);

        let wax = plain
            .with_subsurface_params([0.014, 0.007, 0.003], [0.997, 0.992, 0.962], 0.65, 1.5)
            .with_thickness(0.012);
        assert!(wax.has_subsurface());
        assert!((wax.thickness - 0.012).abs() < 1e-6);
        let d = wax.burley_d_rgb();
        assert!(d[0] > d[1] && d[1] > d[2] && d[2] > 0.0);

        // Simple `with_subsurface` falls back to material base colour albedo.
        let simple = Material::pbr([0.8, 0.5, 0.3], 0.2, 0.0).with_subsurface([0.01; 3], 1.0);
        assert!(simple.has_subsurface());
        assert!(simple.burley_d_rgb().iter().all(|&x| x > 0.0));

        // Non-finite inputs are sanitised to zero and transmissive materials disable SSS.
        let bad = Material::pbr([0.8; 3], 0.2, 0.0)
            .with_subsurface([f32::NAN, -1.0, 0.0], f32::INFINITY)
            .with_thickness(-2.0);
        assert!(!bad.has_subsurface());
        assert_eq!(bad.thickness, 0.0);
        assert!(!wax.with_transmission(1.0).has_subsurface());
    }
}
