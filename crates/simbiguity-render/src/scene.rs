//! What exists in the world: meshes, placed nodes, particles and a light.

use alloc::vec::Vec;

use simbiguity_geometry::Bvh;
use simbiguity_math::{Mat4, Quat, Vec3};

use crate::clipmap::{build_center_mesh, build_ring_mesh, Clipmap, ClipmapConfig, Terrain};
use crate::clouds::CloudLayer;
use crate::commands::{
    Blend, CommandBuffer, Program, TargetFormat, Uniform, INSTANCE_TRANSFORM_STRIDE, SCREEN,
};
use crate::ibl::SkyIbl;
pub use crate::interp::StepTransforms;
#[cfg(feature = "spectral-shading")]
pub use crate::light_emitter::LightEmitter;
use crate::media::{Atmosphere, Medium};
use crate::mesh::Mesh;
use crate::motes::Motes;
use crate::photometry::{IesId, IesProfile};
use crate::pick::{Aabb, Hit, Ray};
use crate::pipeline::Post;
use crate::probes::{oct_decode, oct_encode, Probes};
#[cfg(feature = "reflection-probes")]
use crate::reflection_probes::ReflectionProbes;
use crate::screen_gi::ScreenGi;
use crate::shadow::Shadow;
#[cfg(feature = "skinning")]
use crate::skinning::{BonePalette, BonePaletteId};
#[cfg(feature = "surface-weather")]
use crate::surface_weather::{MaterialWeather, SurfaceWeather};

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
    /// Optional per-texel thin-film thickness map (`0..=1` in the red channel,
    /// scaled by [`Self::film_max_thickness_nm`]). When `Some`, replaces the
    /// procedural [`Self::film_variation_nm`] term in [`Shading::Pbr`].
    pub film_thickness_map: Option<TextureId>,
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
    /// Thin-surface diffuse transmission fraction (`0..=1`, default `0`):
    /// fraction of non-metallic diffuse light transmitted through a thin sheet
    /// (leaves, petals, paper) when lit from behind ([`crate::brdf::diffuse_transmission`]).
    pub transmission_diffuse: f32,
    /// Snow-cover overlay parameters for [`Shading::Pbr`] (`u_snow`):
    /// `[coverage (0..=1), snow_albedo (0.5..=0.95), glint (0..=1), mask_mode (0/1)]`.
    /// When `mask_mode > 0.5`, coverage is multiplied per texel by the
    /// Rust-uploaded mask in `metal_rough.r`. Default `[0.0; 4]` (off).
    pub snow: [f32; 4],
    /// Per-material participation in the scene's unified surface weather layer
    /// ([`crate::surface_weather`]: porosity-dependent wetness, puddles, snow,
    /// dust/grime, and rain streaks on glass). Off by default.
    #[cfg(feature = "surface-weather")]
    pub weather: MaterialWeather,
    /// Alpha-cutout threshold (`0.0` = disabled; e.g. `0.45` discards fragments
    /// whose `albedo.a < alpha_cutoff` in both PBR and shadow depth passes).
    pub alpha_cutoff: f32,
    /// `true` for thin two-sided sheets (leaf cards, petals) drawn without
    /// back-face culling and shaded with front-facing flipped normals.
    pub double_sided: bool,
    /// Per-material bare-substrate linear RGB colour exposed where edges or
    /// traffic lanes wear through (`[0; 3]` = unset).
    #[cfg(feature = "wear")]
    pub wear_bare: [f32; 3],
    /// Per-material tint-shift linear RGB target (`u_wearTint`: sun-bleached
    /// fabric colour, brass oxide tarnish, or warm wood patina; `[0; 3]` = unset).
    #[cfg(feature = "wear")]
    pub wear_tint: [f32; 3],
    /// Optional catalog [`simbiguity_texture::WearFamily`] governing per-vertex
    /// lived-in wear masks and shader targets (`None` infers from material fields).
    #[cfg(feature = "wear")]
    pub wear_family: Option<simbiguity_texture::WearFamily>,
    /// Optional 8-band reflectance spectrum ([`simbiguity_colour::Bands`]) for
    /// band-by-band spectral shading ([`crate::brdf::brdf_bands`],
    /// [`crate::brdf::shade_bands`], [`Scene::shade_spectral`]). `None` by
    /// default (plain RGB shading).
    #[cfg(feature = "spectral-shading")]
    pub spectrum: Option<simbiguity_colour::Bands>,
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

impl Texture {
    /// Returns `true` when `width` and `height` are both non-zero and
    /// `pixels.len()` equals `width × height × 4` without arithmetic overflow.
    pub fn has_valid_rgba8_pixels(&self) -> bool {
        if self.width == 0 || self.height == 0 {
            return false;
        }
        (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
            == Some(self.pixels.len())
    }
}

#[inline(never)]
pub(crate) fn srgb_u8_to_linear(v: u8) -> f64 {
    let s = f64::from(v) / 255.0;
    if s <= 0.040_45 {
        s / 12.92
    } else {
        simbiguity_math::float::powf((s + 0.055) / 1.055, 2.4)
    }
}

/// Computes the mean linear RGB channel value for each texture in `textures`,
/// decoding sRGB texels when `tex.srgb` is set.
pub(crate) fn texture_means(textures: &[Texture]) -> Vec<[f32; 3]> {
    let mut srgb_lut = [0.0_f64; 256];
    let mut lut_built = false;
    textures
        .iter()
        .map(|tex| {
            let px_count = tex.pixels.len() / 4;
            if px_count == 0 {
                return [1.0, 1.0, 1.0];
            }
            if tex.srgb && !lut_built {
                for (i, slot) in srgb_lut.iter_mut().enumerate() {
                    *slot = srgb_u8_to_linear(i as u8);
                }
                lut_built = true;
            }
            let step = (px_count / 4096).max(1);
            let mut sum = [0.0_f64; 3];
            let mut n = 0usize;
            let mut i = 0usize;
            while i < px_count {
                let base = i * 4;
                if tex.srgb {
                    sum[0] += srgb_lut[usize::from(tex.pixels[base])];
                    sum[1] += srgb_lut[usize::from(tex.pixels[base + 1])];
                    sum[2] += srgb_lut[usize::from(tex.pixels[base + 2])];
                } else {
                    sum[0] += f64::from(tex.pixels[base]) / 255.0;
                    sum[1] += f64::from(tex.pixels[base + 1]) / 255.0;
                    sum[2] += f64::from(tex.pixels[base + 2]) / 255.0;
                }
                n += 1;
                i += step;
            }
            let inv = 1.0 / (n.max(1) as f64);
            [
                (sum[0] * inv) as f32,
                (sum[1] * inv) as f32,
                (sum[2] * inv) as f32,
            ]
        })
        .collect()
}

/// Folds a material's attached albedo and metallic-roughness texture means into
/// its scalar `color`, `roughness`, and `metallic` fields so CPU light
/// transport (`GiScene`, `TraceScene`) sees the textured surface's actual
/// reflectance rather than the `[1, 1, 1]` tint multiplier.
pub(crate) fn resolve_textured_material(mut mat: Material, means: &[[f32; 3]]) -> Material {
    if let Some(id) = mat.maps.albedo {
        if let Some(&mean) = means.get(id.0 as usize) {
            mat.color = [
                (mat.color[0] * mean[0]).clamp(0.0, 1.0),
                (mat.color[1] * mean[1]).clamp(0.0, 1.0),
                (mat.color[2] * mean[2]).clamp(0.0, 1.0),
            ];
        }
    }
    if let Some(id) = mat.maps.metal_rough {
        if let Some(&mean) = means.get(id.0 as usize) {
            if mat.maps.packed_surface {
                // Packed NxyRAO: R=Nx, G=Ny, B=Roughness, A=AO; metallic stays scalar.
                mat.roughness = (mat.roughness * mean[2]).clamp(0.0, 1.0);
            } else {
                mat.roughness = (mat.roughness * mean[1]).clamp(0.0, 1.0);
                mat.metallic = (mat.metallic * mean[2]).clamp(0.0, 1.0);
            }
        }
    }
    mat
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
    /// Texture coordinate offset `(du, dv)` applied after scaling, so
    /// instances sharing one tile show distinct slices of the grain.
    pub uv_offset: [f32; 2],
    /// How strongly the normal map tilts the surface.
    pub normal_strength: f32,
    /// Parallax occlusion mapping depth in UV units (`0` = disabled).
    pub parallax_scale: f32,
    /// When `true`, sample the material's maps by world-space triplanar
    /// projection (blended across XY, YZ and XZ by the surface normal)
    /// instead of mesh UVs, scaled by [`Self::triplanar_scale`].
    pub triplanar: bool,
    /// World-space repeats per metre for triplanar projection (e.g. `2.0`
    /// means one tile covers 0.5 m).
    pub triplanar_scale: f32,
    /// When `true`, `metal_rough` holds packed `(Nx, Ny, Roughness, AO)`,
    /// `albedo.a` holds linear height, and `normal` holds the fine detail map
    /// `(dNx, dNy, dRough, dAO)` — relieving texture-unit pressure (14/16).
    pub packed_surface: bool,
    /// Fine detail map UV repeat multiplier relative to the base UV (`0` = off).
    pub detail_scale: f32,
    /// Fine detail normal/roughness modulation strength (`0..=1`, `0` = off).
    pub detail_strength: f32,
    /// Low-frequency world-space albedo and roughness variation amplitude (`0..=0.5`, `0` = off).
    pub macro_variation: f32,
    /// Stochastic anti-tiling mode: `0` = off, `1` = isotropic hex-tile,
    /// `2` = directional plank-aligned anti-tiling.
    pub stochastic: u8,
    /// When `true`, enables the 8-layer height-blended terrain material path
    /// in `pbr.frag` / `pbr.wgsl` (reading splat & far-colour bands from the
    /// toroidal clipmap atlas and a `4 × 2` packed material atlas from slots
    /// 0–2).
    pub terrain_splat: bool,
}

impl Maps {
    /// No textures: the material's flat values everywhere.
    pub const NONE: Maps = Maps {
        albedo: None,
        metal_rough: None,
        normal: None,
        height: None,
        uv_scale: [1.0, 1.0],
        uv_offset: [0.0, 0.0],
        normal_strength: 1.0,
        parallax_scale: 0.0,
        triplanar: false,
        triplanar_scale: 1.0,
        packed_surface: false,
        detail_scale: 0.0,
        detail_strength: 0.0,
        macro_variation: 0.0,
        stochastic: 0,
        terrain_splat: false,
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
    #[inline(never)]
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
            film_thickness_map: None,
            film_ior: 1.5,
            optical_metal: None,
            subsurface: Subsurface::NONE,
            thickness: 0.0,
            transmission_diffuse: 0.0,
            snow: [0.0; 4],
            #[cfg(feature = "surface-weather")]
            weather: MaterialWeather::NONE,
            alpha_cutoff: 0.0,
            double_sided: false,
            #[cfg(feature = "wear")]
            wear_bare: [0.0; 3],
            #[cfg(feature = "wear")]
            wear_tint: [0.0; 3],
            #[cfg(feature = "wear")]
            wear_family: None,
            #[cfg(feature = "spectral-shading")]
            spectrum: None,
        }
    }

    /// An opaque unlit material.
    #[inline(never)]
    pub const fn unlit(color: [f32; 3]) -> Material {
        let mut m = Material::lit(color);
        m.shading = Shading::Unlit;
        m
    }

    /// A glow halo of `color` at `strength`.
    #[inline(never)]
    pub const fn glow(color: [f32; 3], strength: f32) -> Material {
        let mut m = Material::lit(color);
        m.emissive = strength;
        m.shading = Shading::Glow;
        m
    }

    /// An opaque physically based material. `color` is the albedo of a
    /// non-metal or the reflectance of a metal; `roughness` and `metallic`
    /// are clamped to `0..=1`. Rough wood is about
    /// `pbr([0.45, 0.3, 0.18], 0.75, 0.0)`, polished brass about
    /// `pbr([0.91, 0.78, 0.42], 0.2, 1.0)`.
    #[inline(never)]
    pub fn pbr(color: [f32; 3], roughness: f32, metallic: f32) -> Material {
        let mut m = Material::lit(color);
        m.shading = Shading::Pbr;
        m.roughness = roughness.clamp(0.0, 1.0);
        m.metallic = metallic.clamp(0.0, 1.0);
        m
    }

    /// The same material with a dielectric clearcoat of `strength` and
    /// perceptual `roughness` (both clamped to `0..=1`).
    #[inline(never)]
    pub fn with_clearcoat(mut self, strength: f32, roughness: f32) -> Material {
        self.clearcoat = strength.clamp(0.0, 1.0);
        self.clearcoat_roughness = roughness.clamp(0.0, 1.0);
        self
    }

    /// The same material with microfibre sheen `color` and perceptual
    /// `roughness` (clamped to `0..=1`).
    #[inline(never)]
    pub fn with_sheen(mut self, color: [f32; 3], roughness: f32) -> Material {
        self.sheen_color = color.map(|c| c.clamp(0.0, 1.0));
        self.sheen_roughness = roughness.clamp(0.0, 1.0);
        self
    }

    /// The same material with directional specular `anisotropy` (`-1..=1`)
    /// rotated by `rotation` radians in the tangent plane.
    #[inline(never)]
    pub fn with_anisotropy(mut self, anisotropy: f32, rotation: f32) -> Material {
        self.anisotropy = anisotropy.clamp(-1.0, 1.0);
        self.anisotropy_rotation = rotation;
        self
    }

    /// The same material with multiple-scattering energy compensation
    /// toggled (`true` = Kulla–Conty energy conservation on rough metals).
    #[inline(never)]
    pub const fn with_multiscatter(mut self, enabled: bool) -> Material {
        self.multiscatter = enabled;
        self
    }

    /// The same material with a baked spectral Fresnel or thin-film LUT.
    #[inline(never)]
    pub const fn with_fresnel_lut(mut self, lut: TextureId) -> Material {
        self.fresnel_lut = Some(lut);
        self
    }

    /// The same material backed by measured optical constants `metal_id`
    /// (for direct spectral path tracing) and its baked `lut` (for WebGL2).
    #[inline(never)]
    pub const fn with_optical_metal(mut self, metal_id: &'static str, lut: TextureId) -> Material {
        self.optical_metal = Some(metal_id);
        self.fresnel_lut = Some(lut);
        self
    }

    /// The same material coated with an Airy thin film of `thickness_nm` (nm)
    /// and refractive index `film_ior`, using baked `lut` (`max_thickness_nm`
    /// at the top row).
    #[inline(never)]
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
    #[inline(never)]
    pub fn with_film_variation(mut self, variation_nm: f32) -> Material {
        self.film_variation_nm = if variation_nm.is_finite() {
            variation_nm.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// Attaches a per-texel thin-film thickness texture (`0..=1` in the red
    /// channel, mapped onto `0..=film_max_thickness_nm`), replacing the
    /// procedural [`Self::film_variation_nm`] term in [`Shading::Pbr`].
    #[inline(never)]
    pub const fn with_film_thickness_map(mut self, map: TextureId) -> Material {
        self.film_thickness_map = Some(map);
        self
    }

    /// Adds a snow-cover overlay blended onto this PBR surface (`u_snow`).
    ///
    /// - `coverage`: `0..=1` overall snow blend (`0` disables the overlay).
    /// - `albedo`: snow broadband albedo (`0.50..=0.95`, fresh `0.85` → old `0.50`).
    /// - `glint`: sparse ice-crystal sparkle intensity (`0..=1`).
    /// - `use_mask`: when `true`, multiplies `coverage` by the per-texel snow
    ///   mask stored in `maps.metal_rough`'s red channel.
    #[inline(never)]
    pub fn with_snow(mut self, coverage: f32, albedo: f32, glint: f32, use_mask: bool) -> Material {
        self.snow = [
            if coverage.is_finite() {
                coverage.clamp(0.0, 1.0)
            } else {
                0.0
            },
            if albedo.is_finite() {
                albedo.clamp(0.45, 0.95)
            } else {
                0.85
            },
            if glint.is_finite() {
                glint.clamp(0.0, 1.0)
            } else {
                0.0
            },
            if use_mask { 1.0 } else { 0.0 },
        ];
        self
    }

    /// An opaque PBR material explicitly tagged for debug, diagram, or
    /// visual-aid geometry (axis markers, trails, gizmos, synthetic test
    /// swatches) where no physical catalog material applies.
    /// An emissive PBR material for self-luminous light-source geometry
    /// (bulbs, candle flames, glowing LEDs, sky-lit window panes, indicator
    /// markers). `strength` is clamped to a positive floor (`>= 0.01`) so this
    /// constructor is reserved strictly for light-emitting surfaces.
    #[inline(never)]
    pub fn emissive(color: [f32; 3], roughness: f32, strength: f32) -> Material {
        Material::pbr(color, roughness, 0.0).with_emissive(strength.max(0.01))
    }

    /// A literal-colour PBR material reserved strictly for non-physical debug
    /// overlays and colorimetric/radiometric calibration targets (e.g. a
    /// Macbeth ColorChecker chart or neutral projection screen). Physical
    /// scene surfaces must use [`crate::render_material`],
    /// [`fn@crate::catalog_material`], or [`crate::MaterialCache`].
    #[inline(never)]
    pub fn debug_pbr(color: [f32; 3], roughness: f32, metallic: f32) -> Material {
        Material::pbr(color, roughness, metallic)
    }

    /// A neutral-albedo PBR material driven by its procedural or baked
    /// texture `maps` (colour multiplier `[1, 1, 1]`).
    #[inline(never)]
    pub fn textured(maps: Maps, roughness: f32, metallic: f32) -> Material {
        Material::pbr([1.0, 1.0, 1.0], roughness, metallic).with_maps(maps)
    }

    /// `true` when this material carries a snow-cover overlay.
    pub fn has_snow(&self) -> bool {
        self.shading == Shading::Pbr && self.snow[0] > 0.0
    }

    /// Attaches per-material surface weather participation (`MaterialWeather`).
    #[cfg(feature = "surface-weather")]
    #[inline(never)]
    pub const fn with_weather(mut self, weather: MaterialWeather) -> Material {
        self.weather = weather;
        self
    }

    /// `true` when this material participates in the scene's surface-weather
    /// layer or glass rain droplets.
    #[cfg(feature = "surface-weather")]
    pub fn has_weather(&self) -> bool {
        self.shading == Shading::Pbr && self.weather.is_active()
    }

    /// `true` when this material uses world-space triplanar mapping, layered
    /// terrain splatting, or a non-zero UV offset (`Uniform::Triplanar`).
    pub fn has_triplanar(&self) -> bool {
        self.shading == Shading::Pbr
            && (self.maps.triplanar
                || self.maps.terrain_splat
                || self.maps.uv_offset[0] != 0.0
                || self.maps.uv_offset[1] != 0.0)
    }

    /// `true` when this material enables packed surface channels, detail maps,
    /// stochastic anti-tiling, macro variation, or layered terrain splatting
    /// (`Uniform::SurfaceDetail`).
    pub fn has_surface_detail(&self) -> bool {
        self.shading == Shading::Pbr
            && (self.maps.packed_surface
                || self.maps.terrain_splat
                || self.maps.detail_strength > 0.0
                || self.maps.macro_variation > 0.0
                || self.maps.stochastic != 0)
    }

    /// Configures fine detail maps, macro variation, stochastic anti-tiling,
    /// and packed-surface mode (`Uniform::SurfaceDetail`) on this material.
    #[inline(never)]
    pub fn with_surface_detail(
        mut self,
        packed_surface: bool,
        detail_scale: f32,
        detail_strength: f32,
        macro_variation: f32,
        stochastic: u8,
    ) -> Material {
        self.maps.packed_surface = packed_surface;
        self.maps.detail_scale = if detail_scale.is_finite() && detail_scale > 0.0 {
            detail_scale
        } else {
            0.0
        };
        self.maps.detail_strength = if detail_strength.is_finite() {
            detail_strength.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.maps.macro_variation = if macro_variation.is_finite() {
            macro_variation.clamp(0.0, 0.5)
        } else {
            0.0
        };
        self.maps.stochastic = stochastic.min(2);
        self
    }

    /// The same material with its perceptual roughness replaced (clamped to `0..=1`).
    #[inline(never)]
    pub fn with_roughness(mut self, roughness: f32) -> Material {
        self.roughness = roughness.clamp(0.0, 1.0);
        self
    }

    /// The same material with its metalness replaced (clamped to `0..=1`).
    #[inline(never)]
    pub fn with_metallic(mut self, metallic: f32) -> Material {
        self.metallic = metallic.clamp(0.0, 1.0);
        self
    }

    /// The same material with its base colour multiplied channel-wise by
    /// `tint` (useful for dyed fabric, painted plaster or tinted glass).
    #[inline(never)]
    pub fn with_tint(mut self, tint: [f32; 3]) -> Material {
        self.color = [
            (self.color[0] * tint[0]).clamp(0.0, 1.0),
            (self.color[1] * tint[1]).clamp(0.0, 1.0),
            (self.color[2] * tint[2]).clamp(0.0, 1.0),
        ];
        self
    }

    /// The same material with world-space triplanar projection enabled at
    /// `repeats_per_metre` texture repeats per metre.
    #[inline(never)]
    pub fn with_triplanar(mut self, repeats_per_metre: f32) -> Material {
        self.maps.triplanar = true;
        self.maps.triplanar_scale = if repeats_per_metre.is_finite() && repeats_per_metre > 0.0 {
            repeats_per_metre
        } else {
            1.0
        };
        self
    }

    /// The same material with texture coordinate offset `uv_offset`.
    #[inline(never)]
    pub const fn with_uv_offset(mut self, uv_offset: [f32; 2]) -> Material {
        self.maps.uv_offset = uv_offset;
        self
    }

    /// The same material with textures `maps`.
    #[inline(never)]
    pub const fn with_maps(mut self, maps: Maps) -> Material {
        self.maps = maps;
        self
    }

    /// Optional base-colour (albedo) texture id (`self.maps.albedo`).
    pub const fn albedo_map(&self) -> Option<TextureId> {
        self.maps.albedo
    }

    /// Optional roughness/metalness texture id (`self.maps.metal_rough`).
    pub const fn roughness_map(&self) -> Option<TextureId> {
        self.maps.metal_rough
    }

    /// Optional tangent-space normal-map texture id (`self.maps.normal`).
    pub const fn normal_map(&self) -> Option<TextureId> {
        self.maps.normal
    }

    /// The same material with its albedo texture slot set to `map`.
    pub const fn with_albedo_map(mut self, map: TextureId) -> Material {
        self.maps.albedo = Some(map);
        self
    }

    /// The same material with its roughness/metalness texture slot set to `map`.
    pub const fn with_roughness_map(mut self, map: TextureId) -> Material {
        self.maps.metal_rough = Some(map);
        self
    }

    /// The same material with its tangent-space normal-map slot set to `map`.
    pub const fn with_normal_map(mut self, map: TextureId) -> Material {
        self.maps.normal = Some(map);
        self
    }

    /// The same material with opacity `alpha`.
    #[inline(never)]
    pub const fn with_alpha(mut self, alpha: f32) -> Material {
        self.alpha = alpha;
        self
    }

    /// The same material with self-illumination `emissive`.
    #[inline(never)]
    pub const fn with_emissive(mut self, emissive: f32) -> Material {
        self.emissive = emissive;
        self
    }

    /// The same material with optical transmission factor `transmission` (`0..=1`).
    #[inline(never)]
    pub fn with_transmission(mut self, transmission: f32) -> Material {
        self.transmission = transmission.clamp(0.0, 1.0);
        self
    }

    /// The same material with index of refraction `ior` (clamped to `≥ 1.0`).
    #[inline(never)]
    pub fn with_ior(mut self, ior: f32) -> Material {
        self.ior = if ior.is_finite() { ior.max(1.0) } else { 1.5 };
        self
    }

    /// The same material with volumetric Beer–Lambert attenuation `color`
    /// measured at `distance` metres.
    #[inline(never)]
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
    #[inline(never)]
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
    #[inline(never)]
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
    #[inline(never)]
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
    #[inline(never)]
    pub fn with_thickness(mut self, thickness: f32) -> Material {
        self.thickness = if thickness.is_finite() {
            thickness.max(0.0)
        } else {
            0.0
        };
        self
    }

    /// The same material with thin-surface diffuse transmission fraction
    /// `transmission_diffuse` (`0..=1`, e.g. `0.45` for backlit leaves).
    #[inline(never)]
    pub fn with_transmission_diffuse(mut self, transmission_diffuse: f32) -> Material {
        self.transmission_diffuse = if transmission_diffuse.is_finite() {
            transmission_diffuse.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }

    /// The same material with alpha-cutout discard threshold `cutoff`
    /// (`0.0` = disabled; typical foliage card threshold `0.45`).
    pub fn with_alpha_cutoff(mut self, cutoff: f32) -> Material {
        self.alpha_cutoff = if cutoff.is_finite() {
            cutoff.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self
    }

    /// The same material with two-sided foliage rendering enabled (`Cull::Off`
    /// and flipped normals for back faces).
    pub const fn with_double_sided(mut self, double_sided: bool) -> Material {
        self.double_sided = double_sided;
        self
    }

    /// Tags this material with its catalog [`simbiguity_texture::WearFamily`]
    /// for scene-wide lived-in wear baking.
    #[cfg(feature = "wear")]
    pub const fn with_wear_family(mut self, family: simbiguity_texture::WearFamily) -> Material {
        self.wear_family = Some(family);
        self
    }

    /// Sets the bare-substrate (`u_wearBare`) and tint-shift (`u_wearTint`)
    /// linear RGB targets used by the lived-in wear shader stage.
    #[cfg(feature = "wear")]
    pub const fn with_wear_targets(mut self, bare: [f32; 3], tint: [f32; 3]) -> Material {
        self.wear_bare = bare;
        self.wear_tint = tint;
        self
    }

    /// Attaches an 8-band reflectance spectrum (`bands`) to this material for
    /// band-by-band spectral shading.
    #[cfg(feature = "spectral-shading")]
    pub const fn with_bands(mut self, bands: simbiguity_colour::Bands) -> Material {
        self.spectrum = Some(bands);
        self
    }

    /// Attaches an 8-band reflectance spectrum derived from `reflectance` and
    /// sets [`Self::color`] to its daylight (D65) linear sRGB appearance for
    /// plain-RGB fallbacks.
    #[cfg(feature = "spectral-shading")]
    #[inline(never)]
    pub fn with_spectrum(mut self, reflectance: &simbiguity_colour::Spectrum) -> Material {
        let bands = simbiguity_colour::Bands::from_spectrum(reflectance);
        let daylight = simbiguity_colour::Bands::from_spectrum(&simbiguity_colour::Spectrum::d65());
        let colour = crate::spectral::lit_surface_rgb(&bands, &daylight);
        self.color = colour.map(|c| c.min(1.0) as f32);
        self.spectrum = Some(bands);
        self
    }

    /// Optional 8-band reflectance spectrum attached to this material.
    pub const fn spectrum(&self) -> Option<simbiguity_colour::Bands> {
        #[cfg(feature = "spectral-shading")]
        {
            self.spectrum
        }
        #[cfg(not(feature = "spectral-shading"))]
        {
            None
        }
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
    /// Previous frame's model → world transform, when the node is moving
    /// (used to write per-pixel motion vectors into the velocity buffer for
    /// motion blur and TAA). `None` for static geometry.
    pub prev_transform: Option<Mat4>,
    /// Previous and current fixed-step transforms for sub-step interpolation
    /// ([`Scene::interpolate`]). `None` for static nodes whose [`Self::transform`]
    /// is already their rendered pose.
    pub step_transforms: Option<StepTransforms>,
    /// Multiplier on this node's `(curr - prev)` screen displacement when
    /// encoding tangent velocity for fast-spinning parts (default `1.0`).
    pub velocity_scale: f32,
    /// Appearance.
    pub material: Material,
    /// Hidden nodes are neither drawn nor picked.
    pub visible: bool,
    /// A tag returned by [`Scene::pick`] when this node is hit; `None` = not pickable.
    pub pick: Option<u32>,
    /// Coarser stand-ins for `mesh`, for when the node is small on screen
    /// (see [`LodLevel`]). Empty: always draw `mesh`.
    pub lod: Vec<LodLevel>,
    /// When `true` (the default) and the scene carries [`Scene::baked_light`]
    /// with lightmap UVs on this node's mesh, static diffuse indirect light is
    /// read from the per-light lightmap atlas; set `false` for movable objects
    /// so they sample the baked irradiance volume instead.
    pub baked_lightmap: bool,
    /// Optional [`BonePaletteId`] enabling GPU linear blend skinning
    /// ([`Program::PbrSkinned`] / [`Program::DepthSkinned`]) for this node.
    #[cfg(feature = "skinning")]
    pub bone_palette: Option<BonePaletteId>,
}

impl Node {
    /// `true` when this node is marked as movable or animated: carries
    /// [`Self::prev_transform`], [`Self::step_transforms`], or opts out of
    /// static lightmapping (`baked_lightmap == false`).
    pub fn is_dynamic(&self) -> bool {
        #[cfg(feature = "skinning")]
        if self.bone_palette.is_some() {
            return true;
        }
        self.prev_transform.is_some() || self.step_transforms.is_some() || !self.baked_lightmap
    }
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

    /// The mesh for LOD level index `level` (`0` = full mesh, `k + 1` = `lod[k]`).
    pub fn lod_mesh_at(&self, level: usize) -> MeshId {
        if level == 0 {
            self.mesh
        } else {
            self.lod.get(level - 1).map_or(self.mesh, |l| l.mesh)
        }
    }

    /// Selects the active LOD level (and optional dithered cross-fade partner)
    /// for a node projected to `pixels` tall on screen.
    pub fn lod_choice(&self, pixels: f64, fade_band: f64) -> crate::cull::LodChoice {
        if self.lod.is_empty() {
            return crate::cull::LodChoice::single(0);
        }
        let mut thresholds = [0.0_f64; 8];
        let count = self.lod.len().min(thresholds.len());
        for (dst, src) in thresholds.iter_mut().zip(self.lod.iter()).take(count) {
            *dst = src.below_pixels;
        }
        crate::cull::select_lod_chain(&thresholds[..count], pixels, fade_band)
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

/// Full per-instance placement and colour tint for outdoor instanced meshes
/// (rocks, trees, bushes) inside an [`InstanceSet`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InstanceTransform {
    /// World-space position, metres.
    pub translation: Vec3,
    /// Unit rotation quaternion.
    pub rotation: Quat,
    /// Uniform scale factor.
    pub scale: f64,
    /// Linear RGB colour multiplier and alpha (`[1.0; 4]` = unchanged).
    pub tint: [f32; 4],
}

impl Default for InstanceTransform {
    fn default() -> InstanceTransform {
        InstanceTransform {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: 1.0,
            tint: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

/// Normalizes `q` to `[qx, qy, qz, qw]` in `f32`, taking a bit-identical fast
/// path for unit yaw-only rotations (`qx == +0.0 && qz == +0.0 && w*w + y*y == 1.0`).
#[inline]
fn pack_unit_quat_f32(q: Quat) -> [f32; 4] {
    if q.x.to_bits() == 0 && q.z.to_bits() == 0 && (q.w * q.w + q.y * q.y) == 1.0 {
        [0.0_f32, q.y as f32, 0.0_f32, q.w as f32]
    } else {
        let n = q.normalize();
        [n.x as f32, n.y as f32, n.z as f32, n.w as f32]
    }
}

impl InstanceTransform {
    /// Packs this transform relative to `floating_origin` into three 4-float
    /// rows for [`crate::commands::Command::DrawInstancedTransforms`]:
    /// `[tx, ty, tz, scale]`, `[qx, qy, qz, qw]`, `[r, g, b, a]`.
    pub fn pack(&self, floating_origin: Vec3) -> [f32; INSTANCE_TRANSFORM_STRIDE] {
        let rel = self.translation - floating_origin;
        let [qx, qy, qz, qw] = pack_unit_quat_f32(self.rotation);
        [
            rel.x as f32,
            rel.y as f32,
            rel.z as f32,
            self.scale as f32,
            qx,
            qy,
            qz,
            qw,
            self.tint[0],
            self.tint[1],
            self.tint[2],
            self.tint[3],
        ]
    }

    /// Unpacks a 12-float row triple relative to `floating_origin` back into an
    /// [`InstanceTransform`].
    pub fn unpack(
        packed: &[f32; INSTANCE_TRANSFORM_STRIDE],
        floating_origin: Vec3,
    ) -> InstanceTransform {
        InstanceTransform {
            translation: Vec3::new(
                f64::from(packed[0]),
                f64::from(packed[1]),
                f64::from(packed[2]),
            ) + floating_origin,
            scale: f64::from(packed[3]),
            rotation: Quat::new(
                f64::from(packed[7]),
                f64::from(packed[4]),
                f64::from(packed[5]),
                f64::from(packed[6]),
            ),
            tint: [packed[8], packed[9], packed[10], packed[11]],
        }
    }
}

/// An octahedral billboard impostor for distant copies in an [`InstanceSet`].
///
/// The atlas stores a `grid × grid` array of orthographic views of the source
/// mesh whose view directions are decoded by [`crate::probes::oct_decode`]
/// (with `+Y` at the centre of the octahedral square). Distant instances whose
/// projected height falls below [`Self::below_pixels`] draw as camera-facing
/// billboards sampling the matching octahedral cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impostor {
    /// Uploaded RGBA8 octahedral atlas texture (RGB unlit/shaded albedo, A coverage).
    pub atlas: TextureId,
    /// Optional linear RGBA8 octahedral normal + depth atlas (`RGB = object-space
    /// normal * 0.5 + 0.5`, `A = normalized view-axis depth in [0, 1]`).
    pub normal_depth_atlas: Option<TextureId>,
    /// Uploaded unit quad mesh (`[-1, 1]²` in XY) drawn per impostor instance.
    pub quad_mesh: MeshId,
    /// Number of octahedral cells per side of the atlas (e.g. `8`).
    pub grid: u32,
    /// Bounding sphere radius of the source mesh at scale `1.0`, metres.
    pub radius: f64,
    /// Local-space Y offset of the mesh bounding center (e.g. `0.5` for unit
    /// `y ∈ [0, 1]` tree crowns; `0.0` for centered meshes).
    pub center_y_offset: f64,
    /// Switch from mesh LODs to the impostor below this many screen pixels.
    pub below_pixels: f64,
}

impl Impostor {
    /// Builds the unit billboard quad mesh (`[-1, 1]²` in XY, UVs `0..1`).
    pub fn billboard_quad() -> Mesh {
        Mesh {
            vertices: alloc::vec![
                -1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 1.0, -1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0,
                0.0, 1.0, -1.0, 1.0, 0.0, 0.0, 0.0, 1.0,
            ],
            indices: alloc::vec![0, 1, 2, 0, 2, 3],
            surface: alloc::vec![
                0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0,
                0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0,
            ],
        }
    }

    /// View direction from the mesh centre toward octahedral cell `(i, j)` of a
    /// `grid × grid` atlas (Y-up: `(0, 1, 0)` maps to the centre `[0, 0]`).
    pub fn view_direction(i: u32, j: u32, grid: u32) -> Vec3 {
        let g = f64::from(grid.max(1));
        let u = (f64::from(i) + 0.5) / g * 2.0 - 1.0;
        let v = (f64::from(j) + 0.5) / g * 2.0 - 1.0;
        let d = oct_decode([u, v]);
        // oct_decode uses +Z as the pole; map +Z -> +Y so overhead is centred.
        Vec3::new(d.x, d.z, d.y).normalize().unwrap_or(Vec3::Y)
    }

    /// Encodes a unit Y-up view direction into octahedral coordinates `[-1, 1]²`.
    pub fn encode_direction(dir: Vec3) -> [f64; 2] {
        let n = dir.normalize().unwrap_or(Vec3::Y);
        oct_encode(Vec3::new(n.x, n.z, n.y))
    }

    /// Emits Rust-encoded GPU render passes that render `mesh` into a
    /// `grid × grid` octahedral atlas render target (`target_id`) of
    /// `(grid * cell_size)²` pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_bake_passes(
        target_id: u32,
        mesh_id: MeshId,
        index_count: u32,
        bounds: &Aabb,
        material: &Material,
        grid: u32,
        cell_size: u32,
        out: &mut CommandBuffer,
    ) {
        let g = grid.max(1);
        let cell = cell_size.max(4);
        let atlas_px = g * cell;
        let centre = (bounds.min + bounds.max) * 0.5;
        let r = ((bounds.max - bounds.min).length() * 0.5).max(1e-3);
        let proj = crate::camera::orthographic_projection(-r, r, -r, r, 0.01, 4.0 * r);

        out.push_op4(
            15,
            target_id,
            atlas_px,
            atlas_px,
            TargetFormat::Color as u32,
        );
        out.push_op1(16, target_id);
        out.push_op2(2, atlas_px, atlas_px);
        out.push_op4(1, 0, 0, 0, 0);
        out.push_op2(11, 1, 1);
        out.push_op1(10, Blend::Off as u32);
        out.push_op1(3, Program::Lit as u32);
        out.push_vec4(
            Uniform::Color,
            [material.color[0], material.color[1], material.color[2], 1.0],
        );
        out.push_f32(Uniform::Emissive, 0.0);
        out.push_op1(7, mesh_id.0);

        for j in 0..g {
            for i in 0..g {
                let dir = Self::view_direction(i, j, g);
                let up = if simbiguity_math::float::abs(dir.y) > 0.98 {
                    Vec3::Z
                } else {
                    Vec3::Y
                };
                let eye = centre + dir * (2.0 * r);
                let vp = proj * Mat4::look_at(eye, centre, up);
                // Place cell (i, j) into its sub-rectangle of the atlas via NDC scale/bias.
                let inv_g = 1.0 / f64::from(g);
                let ox = (f64::from(i) + 0.5) * 2.0 * inv_g - 1.0;
                let oy = (f64::from(j) + 0.5) * 2.0 * inv_g - 1.0;
                let tile = Mat4 {
                    m: [
                        inv_g, 0.0, 0.0, 0.0, 0.0, inv_g, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, ox, oy,
                        0.0, 1.0,
                    ],
                };
                let tiled_vp = tile * vp;
                out.push_mat4_f64(Uniform::ViewProj, &tiled_vp.m);
                out.push_mat4(
                    Uniform::Model,
                    &[
                        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0,
                        1.0,
                    ],
                );
                out.push_op2(8, index_count, 0);
            }
        }
        out.push_op1(16, SCREEN);
    }

    /// Bakes an RGBA8 octahedral atlas texture of `mesh` on the CPU using
    /// orthographic software rasterization along each [`Self::view_direction`].
    ///
    /// RGB stores subtle directional shading (multiplied by the material colour
    /// and per-instance tint in `impostor.frag`); A stores silhouette coverage.
    pub fn bake_atlas_texture(
        mesh: &Mesh,
        material: &Material,
        grid: u32,
        cell_size: u32,
    ) -> Texture {
        let g = grid.max(1) as usize;
        let cell = cell_size.max(4) as usize;
        let width = g * cell;
        let height = g * cell;
        let mut pixels = alloc::vec![0u8; width * height * 4];
        let bounds = mesh.bounds();
        let centre = (bounds.min + bounds.max) * 0.5;
        let radius = ((bounds.max - bounds.min).length() * 0.5).max(1e-3);
        let mut zbuf = alloc::vec![f32::NEG_INFINITY; cell * cell];
        let to_srgb_u8 = |c: f64| -> u8 {
            (crate::tonemap::srgb_encode(c.clamp(0.0, 1.0)).clamp(0.0, 1.0) * 255.0 + 0.5) as u8
        };

        for j in 0..g {
            for i in 0..g {
                zbuf.fill(f32::NEG_INFINITY);
                let dir = Self::view_direction(i as u32, j as u32, g as u32);
                let up_hint = if simbiguity_math::float::abs(dir.y) > 0.98 {
                    Vec3::Z
                } else {
                    Vec3::Y
                };
                let right = up_hint.cross(dir).normalize().unwrap_or(Vec3::X);
                let up = dir.cross(right).normalize().unwrap_or(Vec3::Y);

                for tri in mesh.indices.chunks_exact(3) {
                    let p0 = mesh.position(tri[0] as usize) - centre;
                    let p1 = mesh.position(tri[1] as usize) - centre;
                    let p2 = mesh.position(tri[2] as usize) - centre;
                    let face_n = (p1 - p0).cross(p2 - p0).normalize().unwrap_or(Vec3::Y);
                    if face_n.dot(dir) < -0.15 {
                        continue;
                    }
                    let proj = |p: Vec3| -> (f32, f32, f32) {
                        let px = ((p.dot(right) / radius * 0.5 + 0.5) * cell as f64) as f32;
                        let py = ((p.dot(up) / radius * 0.5 + 0.5) * cell as f64) as f32;
                        (px, py, p.dot(dir) as f32)
                    };
                    let (x0, y0, z0) = proj(p0);
                    let (x1, y1, z1) = proj(p1);
                    let (x2, y2, z2) = proj(p2);
                    let area = (x1 - x0) * (y2 - y0) - (y1 - y0) * (x2 - x0);
                    if area.abs() < 1e-6 {
                        continue;
                    }
                    let inv_area = 1.0 / area;
                    let min_x = (x0.min(x1).min(x2).max(0.0) as usize).min(cell - 1);
                    let max_x = ((x0.max(x1).max(x2).max(0.0) as usize) + 1).min(cell - 1);
                    let min_y = (y0.min(y1).min(y2).max(0.0) as usize).min(cell - 1);
                    let max_y = ((y0.max(y1).max(y2).max(0.0) as usize) + 1).min(cell - 1);

                    // Bake neutral directional shading (top-down sky occlusion + gentle facet contrast).
                    let shade = (0.55 + 0.45 * (face_n.y * 0.5 + 0.5)).clamp(0.2, 1.0);
                    let rgba = [
                        to_srgb_u8(f64::from(material.color[0]) * shade),
                        to_srgb_u8(f64::from(material.color[1]) * shade),
                        to_srgb_u8(f64::from(material.color[2]) * shade),
                        255,
                    ];

                    for py in min_y..=max_y {
                        let cy = py as f32 + 0.5;
                        for px in min_x..=max_x {
                            let cx = px as f32 + 0.5;
                            let w0 = ((x1 - cx) * (y2 - cy) - (y1 - cy) * (x2 - cx)) * inv_area;
                            let w1 = ((x2 - cx) * (y0 - cy) - (y2 - cy) * (x0 - cx)) * inv_area;
                            let w2 = 1.0 - w0 - w1;
                            if w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4 {
                                let z = w0 * z0 + w1 * z1 + w2 * z2;
                                let zi = py * cell + px;
                                if z > zbuf[zi] {
                                    zbuf[zi] = z;
                                    let idx = ((j * cell + py) * width + (i * cell + px)) * 4;
                                    pixels[idx..idx + 4].copy_from_slice(&rgba);
                                }
                            }
                        }
                    }
                }
            }
        }
        Texture {
            width: width as u32,
            height: height as u32,
            pixels,
            srgb: true,
        }
    }

    /// Bakes a paired `(albedo_atlas, normal_depth_atlas)` octahedral impostor
    /// for `mesh` (with optional alpha-tested `albedo_tex`), storing unlit sRGB
    /// reflectance + cutout alpha in `albedo_atlas` and linear object-space
    /// normals (`RGB`) + normalized view-axis depth (`A`) in `normal_depth_atlas`.
    ///
    /// Edge pixels are dilated 1 px into transparent neighbours inside each cell
    /// so bilinear filtering never bleeds dark halos or invalid normals.
    pub fn bake_octahedral_atlases(
        mesh: &Mesh,
        material: &Material,
        albedo_tex: Option<&Texture>,
        grid: u32,
        cell_size: u32,
    ) -> (Texture, Texture) {
        crate::impostor_bake::bake_octahedral_atlases(mesh, material, albedo_tex, grid, cell_size)
    }
}

/// Many copies of a PBR mesh with full per-instance transforms (translation,
/// rotation quaternion, uniform scale and colour tint), frustum culling,
/// screen-size [`LodLevel`]s and optional octahedral billboard [`Impostor`].
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceSet {
    /// Highest-detail mesh (LOD 0).
    pub mesh: MeshId,
    /// Shared PBR material (tinted per instance by [`InstanceTransform::tint`]).
    pub material: Material,
    /// All instances in world space.
    pub transforms: Vec<InstanceTransform>,
    /// Coarser meshes chosen by projected screen height (coarsest last,
    /// matching [`Node::lod`]).
    pub lods: Vec<LodLevel>,
    /// Optional octahedral billboard impostor for the most distant instances.
    pub impostor: Option<Impostor>,
    /// Whether this set casts shadows into the sun's shadow maps (enabling
    /// canopy sunflecks and volumetric sun shafts through gaps). Defaults to
    /// `false` so existing scenes render bit-identically.
    pub casts_shadow: bool,
}

impl InstanceSet {
    /// Picks the mesh LOD index (`0` = [`Self::mesh`], `k + 1` = `lods[k]`)
    /// for an instance projected to `pixels` tall on screen.
    pub fn lod_index_for(&self, pixels: f64) -> usize {
        for (k, lod) in self.lods.iter().enumerate().rev() {
            if pixels < lod.below_pixels {
                return k + 1;
            }
        }
        0
    }

    /// `true` when an instance at `pixels` screen height should render as the
    /// octahedral billboard [`Self::impostor`].
    pub fn uses_impostor(&self, pixels: f64) -> bool {
        self.impostor
            .as_ref()
            .is_some_and(|imp| pixels < imp.below_pixels)
    }

    /// Selects the active LOD level (including the optional [`Self::impostor`]
    /// as the final level `1 + lods.len()`) and optional dithered cross-fade
    /// partner for an instance projected to `pixels` tall on screen.
    pub fn lod_choice(&self, pixels: f64, fade_band: f64) -> crate::cull::LodChoice {
        let mut thresholds = [0.0_f64; 9];
        let mut count = 0usize;
        for lod in self.lods.iter().take(8) {
            thresholds[count] = lod.below_pixels;
            count += 1;
        }
        if let Some(imp) = self.impostor {
            thresholds[count] = imp.below_pixels;
            count += 1;
        }
        crate::cull::select_lod_chain(&thresholds[..count], pixels, fade_band)
    }
}

/// Instanced wind-bent grass field drawn with [`Program::Grass`]
/// (`site/js/shaders/grass.vert` + `pbr.frag`).
///
/// Rust computes the per-tile bend state and packs it into `bend_texels`
/// (`grid_width × grid_height` packed RGBA8 words: `R = bend_x`, `G = bend_z`,
/// `B = gust_intensity`, `A = 255`). The vertex shader samples the texture
/// bilinearly and bends each instanced blade from root (`y = 0`) to tip (`y = 1`).
#[derive(Debug, Clone, PartialEq)]
pub struct GrassLayer {
    /// Grass blade or tuft mesh (`y ∈ [0, 1]` from root to tip).
    pub mesh: MeshId,
    /// Shared PBR material (tinted per blade by [`InstanceTransform::tint`]).
    pub material: Material,
    /// World-space minimum corner `(min_x, min_z)` of the bend tile grid, metres.
    pub origin_xz: [f64; 2],
    /// World-space extent `(span_x, span_z)` of the bend tile grid, metres.
    pub span_xz: [f64; 2],
    /// Maximum horizontal bend displacement per unit blade height.
    pub max_bend: f32,
    /// Distance (metres) from the camera at which width-compensated thinning
    /// begins (`<= 0.0` uses the 28 m default).
    pub thin_start: f64,
    /// Number of tile columns in `bend_texels`.
    pub grid_width: u32,
    /// Number of tile rows in `bend_texels`.
    pub grid_height: u32,
    /// Packed RGBA8 texels (`grid_width * grid_height` words).
    pub bend_texels: Vec<u32>,
    /// Per-blade instance transforms (root position, yaw quaternion, height scale, tint).
    pub transforms: Vec<InstanceTransform>,
}

pub use crate::ocean::{OceanDetail, OceanLayer};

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

/// Physical emitter shape for an area light ([`LightSource::Area`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LightShape {
    /// Infinitesimal point emitter (may still carry an [`IesId`] fixture profile).
    Point,
    /// Uniform spherical emitter of `radius` metres (frosted bulb, globe lamp).
    Sphere {
        /// Emitter radius, metres.
        radius: f64,
    },
    /// Uniform cylindrical tube emitter centred at the light's position along
    /// unit `axis`, with total `length` and tube `radius` (metres).
    Tube {
        /// Unit axis along the tube.
        axis: Vec3,
        /// Full length of the glowing tube, metres.
        length: f64,
        /// Tube radius, metres.
        radius: f64,
    },
    /// Uniform one-sided rectangular emitter (window, softbox, skylight)
    /// spanned by unit `right` and `up` axes with full `width` and `height`
    /// (metres). The emitting face normal is `right × up`.
    Rect {
        /// Unit vector along the rectangle's width.
        right: Vec3,
        /// Unit vector along the rectangle's height (perpendicular to `right`).
        up: Vec3,
        /// Full width of the rectangle, metres.
        width: f64,
        /// Full height of the rectangle, metres.
        height: f64,
    },
}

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
    /// A physically shaped emitter (sphere, tube, rectangle, or IES-shaped
    /// fixture) measured in lumens.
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
        /// Photometric nadir (`θ = 0°`) aim direction for optional [`IesId`]
        /// profiles (typically `-Vec3::Y` for pendant and ceiling lamps).
        axis: Vec3,
        /// Optional photometric distribution registered in [`Scene::ies_profiles`].
        ies: Option<IesId>,
    },
    /// A light source carrying an explicit 8-band emission spectrum
    /// ([`simbiguity_colour::Bands`]) alongside its underlying geometric
    /// emitter. Built with [`LightSource::with_bands`] or
    /// [`LightSource::with_spectrum`].
    #[cfg(feature = "spectral-shading")]
    Spectral {
        /// Geometric emitter (sun, point, spot, projector or area light).
        emitter: LightEmitter,
        /// 8-band emission spectrum used for band-by-band spectral shading.
        spectrum: simbiguity_colour::Bands,
    },
}

#[cfg(not(feature = "spectral-shading"))]
impl LightSource {
    /// Optional 8-band emission spectrum carried by this light source.
    #[inline(always)]
    pub const fn spectrum(&self) -> Option<simbiguity_colour::Bands> {
        None
    }

    /// Returns the underlying geometric [`LightSource`].
    #[inline(always)]
    pub const fn without_spectrum(&self) -> LightSource {
        *self
    }

    /// The light's linear RGB tint.
    pub const fn color(&self) -> [f32; 3] {
        match *self {
            LightSource::Sun { color, .. }
            | LightSource::Point { color, .. }
            | LightSource::Spot { color, .. }
            | LightSource::Projector { color, .. }
            | LightSource::Area { color, .. } => color,
        }
    }
}

impl LightSource {
    /// Builds a spherical area light of `radius` metres emitting `lumens`.
    #[inline(never)]
    pub fn sphere(
        position: Vec3,
        radius: f64,
        lumens: f64,
        range: f64,
        color: [f32; 3],
    ) -> LightSource {
        LightSource::Area {
            position,
            shape: LightShape::Sphere {
                radius: radius.max(1e-4),
            },
            lumens,
            range,
            color,
            axis: -Vec3::Y,
            ies: None,
        }
    }

    /// Builds a tube area light along `axis` with total `length` and `radius`
    /// emitting `lumens`.
    #[inline(never)]
    pub fn tube(
        position: Vec3,
        axis: Vec3,
        length: f64,
        radius: f64,
        lumens: f64,
        range: f64,
        color: [f32; 3],
    ) -> LightSource {
        let dir = axis.normalize().unwrap_or(Vec3::X);
        LightSource::Area {
            position,
            shape: LightShape::Tube {
                axis: dir,
                length: length.max(1e-3),
                radius: radius.max(1e-4),
            },
            lumens,
            range,
            color,
            axis: -Vec3::Y,
            ies: None,
        }
    }

    /// Builds a one-sided rectangular area light (window, softbox, skylight)
    /// spanned by `right` and `up` (emitting along `right × up`) of `width × height`
    /// metres and total luminous flux `lumens`.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn rect(
        position: Vec3,
        right: Vec3,
        up: Vec3,
        width: f64,
        height: f64,
        lumens: f64,
        range: f64,
        color: [f32; 3],
    ) -> LightSource {
        let r = right.normalize().unwrap_or(Vec3::X);
        let u_raw = up - r * up.dot(r);
        let u = u_raw
            .normalize()
            .unwrap_or_else(|| crate::pathtrace::basis(r).0);
        let normal = r.cross(u).normalize().unwrap_or(-Vec3::Y);
        LightSource::Area {
            position,
            shape: LightShape::Rect {
                right: r,
                up: u,
                width: width.max(1e-3),
                height: height.max(1e-3),
            },
            lumens,
            range,
            color,
            axis: normal,
            ies: None,
        }
    }

    /// Attaches a photometric [`IesId`] profile aimed along `axis` (`θ = 0°`)
    /// to an area or point light. Preserves any attached 8-band spectrum.
    #[inline(never)]
    pub fn with_ies(self, ies: IesId, axis: Vec3) -> LightSource {
        let aim = axis.normalize().unwrap_or(-Vec3::Y);
        match self {
            #[cfg(feature = "spectral-shading")]
            LightSource::Spectral { emitter, spectrum } => emitter
                .into_light()
                .with_ies(ies, axis)
                .with_bands(spectrum),
            LightSource::Area {
                position,
                shape,
                lumens,
                range,
                color,
                ..
            } => LightSource::Area {
                position,
                shape,
                lumens,
                range,
                color,
                axis: aim,
                ies: Some(ies),
            },
            LightSource::Point {
                position,
                lumens,
                range,
                color,
            } => LightSource::Area {
                position,
                shape: LightShape::Point,
                lumens,
                range,
                color,
                axis: aim,
                ies: Some(ies),
            },
            other => other,
        }
    }

    /// Emitter geometry shape of this light.
    pub fn shape(&self) -> LightShape {
        match self.without_spectrum() {
            LightSource::Area { shape, .. } => shape,
            _ => LightShape::Point,
        }
    }

    /// Optional IES photometric profile attached to this light.
    pub fn ies(&self) -> Option<IesId> {
        match self.without_spectrum() {
            LightSource::Area { ies, .. } => ies,
            _ => None,
        }
    }

    /// Effective physical/angular shadow-penumbra size derived from the
    /// emitter's shape (`SUN_ANGULAR_RADIUS` for suns, emitter radius /
    /// half-span for area lights, `default_size` for points and spots).
    pub fn shadow_size(&self, default_size: f64) -> f64 {
        match self.without_spectrum() {
            LightSource::Sun { .. } => crate::shadow::SUN_ANGULAR_RADIUS,
            LightSource::Area { shape, .. } => match shape {
                LightShape::Point => default_size,
                LightShape::Sphere { radius } => radius.max(1e-3),
                LightShape::Tube { length, radius, .. } => radius.max(length * 0.25),
                LightShape::Rect { width, height, .. } => {
                    0.5 * simbiguity_math::float::sqrt((width * height).max(1e-6))
                }
            },
            _ => default_size,
        }
    }

    /// The light as the 16 floats the PBR shader reads (layout on
    /// [`crate::Command::SetLights`]). Lumens become candela here
    /// ([`crate::brdf::point_candela`], [`crate::brdf::spot_candela`]) so
    /// the shader only has to apply `E = I · cos θ / d²`. A projector
    /// (kind 3) sends its centre intensity `lux · throw²` as candela, its
    /// axis in the spot's place, and in the last vec4 the tangents of its
    /// half-width and half-height, the shadow slot, and its blur.
    /// Area lights use kinds 4 (sphere), 5 (tube) and 6 (rect).
    pub fn pack(&self) -> [f32; crate::commands::LIGHT_STRIDE] {
        use crate::brdf::{point_candela, spot_candela, PI};
        let range_word = |r: f64| if r.is_finite() && r > 0.0 { r } else { 0.0 };
        let (pos, kind, color, intensity, axis, range, cones, extra) = match self.without_spectrum()
        {
            LightSource::Sun {
                direction,
                lux,
                color,
            } => (direction, 0.0, color, lux, Vec3::ZERO, 0.0, [0.0, 0.0], 0.0),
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
                0.0,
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
                0.0,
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
            } => (
                position,
                3.0,
                color,
                lux * throw * throw,
                direction,
                range_word(range),
                [half_width, half_height],
                blur.max(0.0) as f32,
            ),
            LightSource::Area {
                position,
                shape,
                lumens,
                range,
                color,
                axis,
                ies,
            } => {
                let ies_word = ies.map_or(0.0f32, |id| (id.0 + 1) as f32);
                let aim = axis.normalize().unwrap_or(-Vec3::Y);
                let (kind, intensity, dir, cones) = match shape {
                    LightShape::Point => (1.0, point_candela(lumens), aim, [0.0, 0.0]),
                    LightShape::Sphere { radius } => {
                        (4.0, point_candela(lumens), aim, [radius.max(1e-4), 0.0])
                    }
                    LightShape::Tube {
                        axis: tube_axis,
                        length,
                        radius,
                    } => {
                        let r = radius.max(1e-4);
                        let len = length.max(1e-3);
                        // Cylinder surface flux: Φ = π · L · (2π r len) = 2π² r len · L.
                        let radiance = lumens / (2.0 * PI * PI * r * len);
                        let dir = tube_axis.normalize().unwrap_or(Vec3::X);
                        (5.0, radiance, dir, [len * 0.5, r])
                    }
                    LightShape::Rect {
                        right,
                        up,
                        width,
                        height,
                    } => {
                        let w = width.max(1e-3);
                        let h = height.max(1e-3);
                        // One-sided Lambertian rect flux: Φ = π · L · (w · h).
                        let radiance = lumens / (PI * w * h);
                        let r_dir = right.normalize().unwrap_or(Vec3::X);
                        let u_raw = up - r_dir * up.dot(r_dir);
                        let u_dir = u_raw
                            .normalize()
                            .unwrap_or_else(|| crate::pathtrace::basis(r_dir).0);
                        let phi = crate::ltc::pack_rect_up_angle(r_dir, u_dir);
                        (6.0, radiance, r_dir * (w * 0.5), [phi, h * 0.5])
                    }
                };
                (
                    position,
                    kind,
                    color,
                    intensity,
                    dir,
                    range_word(range),
                    cones,
                    ies_word,
                )
            }
            #[cfg(feature = "spectral-shading")]
            LightSource::Spectral { .. } => (
                Vec3::ZERO,
                0.0,
                [0.0; 3],
                0.0,
                Vec3::ZERO,
                0.0,
                [0.0, 0.0],
                0.0,
            ),
        };
        let mut p = Self::pack_words(pos, kind, color, intensity, axis, range, cones);
        p[15] = extra;
        p
    }

    /// The light's linear RGB tint, to read or change in place.
    pub fn color_mut(&mut self) -> &mut [f32; 3] {
        match self {
            LightSource::Sun { color, .. }
            | LightSource::Point { color, .. }
            | LightSource::Spot { color, .. }
            | LightSource::Projector { color, .. }
            | LightSource::Area { color, .. } => color,
            #[cfg(feature = "spectral-shading")]
            LightSource::Spectral { emitter, .. } => emitter.color_mut(),
        }
    }

    /// The projector's picture, if this light is a projector.
    pub fn projected_image(&self) -> Option<TextureId> {
        match self.without_spectrum() {
            LightSource::Projector { image, .. } => Some(image),
            _ => None,
        }
    }

    /// Where the light is, or `None` for a sun (it is everywhere at once).
    pub fn position(&self) -> Option<Vec3> {
        match self.without_spectrum() {
            LightSource::Sun { .. } => None,
            #[cfg(feature = "spectral-shading")]
            LightSource::Spectral { .. } => None,
            LightSource::Point { position, .. }
            | LightSource::Spot { position, .. }
            | LightSource::Projector { position, .. }
            | LightSource::Area { position, .. } => Some(position),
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
    /// Full-transform instanced PBR sets with frustum culling, LODs and
    /// optional octahedral impostors (forests, boulder fields, props).
    pub instance_sets: Vec<InstanceSet>,
    /// Optional geometry-clipmap terrain drawn to the horizon.
    pub terrain: Option<Terrain>,
    /// Optional instanced wind-bent grass meadow drawn with [`Program::Grass`].
    pub grass: Option<GrassLayer>,
    /// Optional three-cascade spectral ocean drawn with [`Program::Ocean`].
    pub ocean: Option<OceanLayer>,
    /// Optional exponential-atmosphere aerial perspective (Rayleigh + aerosol
    /// extinction and sky in-scattering combined into the froxel air pass).
    pub atmosphere: Option<Atmosphere>,
    /// Camera-relative floating origin subtracted in `f64` from world
    /// coordinates before narrowing to GPU `f32`, keeping 10 km+ worlds
    /// jitter-free. `Vec3::ZERO` by default.
    pub floating_origin: Vec3,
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
    /// Meshes whose vertices and triangle topology both change from frame to
    /// frame (for example an iso-surface extracted from liquid particles).
    /// Each frame begins with a [`crate::commands::Command::ReplaceMesh`] for
    /// each, carrying its current vertices and indices.
    pub variable_meshes: Vec<MeshId>,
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
    /// Optional light-space sun caustic transmittance-ratio map configuration
    /// and cached frame ([`crate::trace::CausticConfig`]).
    #[cfg(feature = "caustics")]
    pub caustics: Option<crate::trace::caustic_map::CausticConfig>,
    /// Internal dynamic-resolution render scale (`0.25..=1.0`, default `1.0`).
    /// Driven by [`crate::RenderScaleGovernor`] so TAA upsamples to display size.
    pub render_scale: f64,
    /// Maximum directional sun shadow-cascade atlas side in pixels
    /// (`256..=CASCADE_MAP_SIZE`, default `CASCADE_MAP_SIZE`). Lowered by the
    /// quality ladder governor when over frame budget.
    pub shadow_cascade_size: u32,
    /// Photometric IES lamp profiles registered on this scene, indexed by [`IesId`].
    pub ies_profiles: Vec<IesProfile>,
    /// Monotonic version counter bumped whenever [`Self::ies_profiles`] changes.
    pub ies_version: u64,
    /// Optional sky image-based lighting (SH diffuse + prefiltered GGX specular).
    pub sky_ibl: Option<SkyIbl>,
    /// Optional live local reflection probes (box-parallax GGX mip pyramids).
    #[cfg(feature = "reflection-probes")]
    pub reflection_probes: Option<ReflectionProbes>,
    /// Optional per-mesh lightmap UV streams (`2` floats `[u, v]` per vertex,
    /// indexed by [`MeshId`]). Empty entries mean the mesh has no lightmap UVs.
    pub mesh_lightmap_uvs: Vec<Vec<f32>>,
    /// Optional per-mesh lived-in vertex wear streams (`4` RGBA8 bytes
    /// `[dust, worn, smudge, tint]` per vertex, indexed by [`MeshId`]). Empty
    /// entries mean the mesh has no wear.
    #[cfg(feature = "wear")]
    pub mesh_wear: Vec<Vec<u8>>,
    /// Optional per-mesh GPU skinning streams ([`crate::SKIN_STRIDE`] = `8`
    /// floats `[j0, j1, j2, j3, w0, w1, w2, w3]` per vertex, indexed by
    /// [`MeshId`]). Empty entries mean the mesh is unskinned.
    #[cfg(feature = "skinning")]
    pub mesh_skin_weights: Vec<Vec<f32>>,
    /// Bone palettes referenced by skinned [`Node`]s via [`Node::bone_palette`].
    #[cfg(feature = "skinning")]
    pub bone_palettes: Vec<BonePalette>,
    /// Optional per-light path-traced baked lighting asset (lightmaps,
    /// reflection probes, and irradiance volume) mixed live by simulation weights.
    pub baked_light: Option<crate::bake::BakedLight>,
    /// Progressive texture upgrade descriptors (scanned CC0 sets and 1024px
    /// off-main-thread procedural bakes) registered by [`crate::MaterialCache`].
    pub texture_bindings: Vec<crate::catalog_material::TextureBinding>,
    /// When `true`, [`crate::encode_frame`] emits [`crate::Command::UploadTexture`]
    /// once per newly added entry in [`Self::textures`] (tracked in
    /// [`crate::FrameBuf::textures_sent`]) so backends upload RGBA8 textures
    /// straight from the command stream. Defaults to `false` so demos that
    /// upload textures out-of-band or stream compressed `.sbtex` tiers keep
    /// their existing behaviour.
    #[cfg(feature = "texture-uploads")]
    pub upload_textures_in_frame: bool,
    /// Scene-wide surface weather layer forcing (wetness, puddles, up-facing
    /// snow, dust/grime, and rain on glass/lens) driven by simulation outputs.
    #[cfg(feature = "surface-weather")]
    pub surface_weather: SurfaceWeather,
    /// Monotonic vertex-update generation counter per [`MeshId`], incremented
    /// when a dynamic mesh's vertices are rewritten so shadow-map caches detect
    /// deformation without assuming static geometry changed.
    #[cfg(feature = "shadow-cache")]
    pub(crate) mesh_versions: Vec<u32>,
}

impl Default for Scene {
    fn default() -> Scene {
        Scene {
            meshes: Vec::new(),
            textures: Vec::new(),
            nodes: Vec::new(),
            instances: Vec::new(),
            instance_sets: Vec::new(),
            terrain: None,
            grass: None,
            ocean: None,
            atmosphere: None,
            floating_origin: Vec3::ZERO,
            light: Light::default(),
            lights: Vec::new(),
            ambient_lux: 0.0,
            ev100: 4.0,
            clear: [0.09, 0.1, 0.12, 1.0],
            post: Post::default(),
            shadows: Vec::new(),
            dynamic_meshes: Vec::new(),
            variable_meshes: Vec::new(),
            rain_mm_per_h: 0.0,
            outdoor: Vec::new(),
            medium: Medium::default(),
            motes: None,
            spectral: crate::spectral::Spectral::default(),
            probes: None,
            screen_gi: ScreenGi::default(),
            energy_lut: None,
            clouds: None,
            #[cfg(feature = "caustics")]
            caustics: None,
            render_scale: 1.0,
            shadow_cascade_size: crate::shadow::CASCADE_MAP_SIZE,
            ies_profiles: Vec::new(),
            ies_version: 0,
            sky_ibl: None,
            #[cfg(feature = "reflection-probes")]
            reflection_probes: None,
            mesh_lightmap_uvs: Vec::new(),
            #[cfg(feature = "wear")]
            mesh_wear: Vec::new(),
            #[cfg(feature = "skinning")]
            mesh_skin_weights: Vec::new(),
            #[cfg(feature = "skinning")]
            bone_palettes: Vec::new(),
            baked_light: None,
            texture_bindings: Vec::new(),
            #[cfg(feature = "texture-uploads")]
            upload_textures_in_frame: false,
            #[cfg(feature = "surface-weather")]
            surface_weather: SurfaceWeather::NONE,
            #[cfg(feature = "shadow-cache")]
            mesh_versions: Vec::new(),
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
    #[inline(never)]
    pub fn new() -> Scene {
        Scene::default()
    }

    /// Fits and attaches a light-space sun caustic frame to [`Self::caustics`]
    /// at `resolution × resolution` texels when the scene has an active
    /// directional [`LightSource::Sun`] and at least one visible transmissive
    /// node; otherwise clears [`Self::caustics`] to `None`.
    #[cfg(feature = "caustics")]
    #[inline(never)]
    pub fn update_caustic_frame(&mut self, resolution: u32) -> bool {
        let Some(sun_dir) = crate::trace::caustic_map::find_sun_direction(&self.lights) else {
            self.caustics = None;
            return false;
        };
        let Some(frame) = crate::trace::caustic_map::CausticFrame::fit(self, sun_dir, resolution)
        else {
            self.caustics = None;
            return false;
        };
        self.caustics = Some(crate::trace::caustic_map::CausticConfig {
            resolution: frame.texels,
            photons_per_texel: 1,
            seed: 0,
            frame,
        });
        true
    }

    /// Lights the scene with `daylight`: the first [`LightSource::Sun`] in
    /// [`Self::lights`] becomes the sun (one is added at the end if there is
    /// none) and [`Self::ambient_lux`] becomes the sky's light. Returns the
    /// sun's index in [`Self::lights`], so a [`crate::Shadow`] can name it.
    #[inline(never)]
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
            .position(|l| matches!(l.without_spectrum(), LightSource::Sun { .. }))
        {
            Some(i) => {
                #[cfg(feature = "spectral-shading")]
                {
                    self.lights[i] = match self.lights[i].spectrum() {
                        Some(bands) => sun.with_bands(bands),
                        None => sun,
                    };
                }
                #[cfg(not(feature = "spectral-shading"))]
                {
                    self.lights[i] = sun;
                }
                i
            }
            None => {
                self.lights.push(sun);
                self.lights.len() - 1
            }
        }
    }

    /// Registers a mesh.
    #[inline(never)]
    pub fn add_mesh(&mut self, mesh: Mesh) -> MeshId {
        self.meshes.push(mesh);
        MeshId(self.meshes.len() as u32 - 1)
    }

    /// Increments the vertex-update generation counter for `mesh` after its
    /// vertices are rewritten in place (e.g. simulated cloth or water),
    /// feeding downstream shadow-map cache fingerprints.
    #[cfg(feature = "shadow-cache")]
    #[inline(never)]
    pub fn bump_mesh_version(&mut self, mesh: MeshId) {
        let idx = mesh.0 as usize;
        if self.mesh_versions.len() <= idx {
            self.mesh_versions.resize(idx + 1, 0);
        }
        self.mesh_versions[idx] = self.mesh_versions[idx].wrapping_add(1);
    }

    /// Returns the vertex-update generation counter for `mesh` (`0` if never
    /// bumped via [`Self::bump_mesh_version`]).
    #[cfg(feature = "shadow-cache")]
    pub fn mesh_version(&self, mesh: MeshId) -> u64 {
        u64::from(
            self.mesh_versions
                .get(mesh.0 as usize)
                .copied()
                .unwrap_or(0),
        )
    }

    /// `true` when mesh `id` can change between frames (listed in either
    /// [`Self::dynamic_meshes`] or [`Self::variable_meshes`]).
    pub fn is_dynamic_mesh(&self, id: MeshId) -> bool {
        self.dynamic_meshes.contains(&id) || self.variable_meshes.contains(&id)
    }

    /// `true` when node `id` can move or deform (either [`Node::is_dynamic`]
    /// holds or its mesh is listed in [`Self::dynamic_meshes`] or
    /// [`Self::variable_meshes`]).
    pub fn is_dynamic_node(&self, id: NodeId) -> bool {
        let Some(node) = self.nodes.get(id.0) else {
            return false;
        };
        node.is_dynamic() || self.is_dynamic_mesh(node.mesh)
    }

    /// Registers a geometry-clipmap terrain on this scene, uploading its shared
    /// center and coarse ring meshes and returning a mutable handle to it.
    pub fn add_terrain(&mut self, config: ClipmapConfig, material: Material) -> &mut Terrain {
        let n = config.validated_grid_size();
        let center_mesh = self.add_mesh(build_center_mesh(n));
        let (ring, _) = build_ring_mesh(n);
        let ring_mesh = self.add_mesh(ring);
        self.terrain.insert(Terrain {
            clipmap: Clipmap::new(config),
            center_mesh,
            ring_mesh,
            material,
            world_size: config.level_half_extent(config.validated_levels() - 1) * 2.0,
            debug_rings: false,
            visible: true,
        })
    }

    /// Adds a full-transform [`InstanceSet`] and returns its index.
    pub fn add_instance_set(&mut self, set: InstanceSet) -> usize {
        self.instance_sets.push(set);
        self.instance_sets.len() - 1
    }

    /// Registers a texture.
    #[inline(never)]
    pub fn add_texture(&mut self, texture: Texture) -> TextureId {
        self.textures.push(texture);
        TextureId(self.textures.len() as u32 - 1)
    }

    /// Encodes a [`crate::Command::UploadTexture`] for registered texture `id`
    /// into `out`. Returns `false` if `id` is out of range or its pixel buffer
    /// does not match `width × height × 4` with non-zero dimensions.
    pub fn encode_texture_upload(&self, id: TextureId, out: &mut CommandBuffer) -> bool {
        let Some(tex) = self.textures.get(id.0 as usize) else {
            return false;
        };
        if !tex.has_valid_rgba8_pixels() {
            return false;
        }
        out.push_upload_texture(id.0, tex.width, tex.height, tex.srgb, &tex.pixels);
        true
    }

    /// Encodes [`crate::Command::UploadTexture`] for every valid registered
    /// texture in [`Self::textures`] in id order, returning how many were
    /// written.
    pub fn encode_texture_uploads(&self, out: &mut CommandBuffer) -> usize {
        let mut count = 0;
        for i in 0..self.textures.len() {
            if self.encode_texture_upload(TextureId(i as u32), out) {
                count += 1;
            }
        }
        count
    }

    /// Registers an IES photometric lamp profile and returns its [`IesId`].
    pub fn add_ies_profile(&mut self, profile: IesProfile) -> IesId {
        self.ies_profiles.push(profile);
        self.ies_version = self.ies_version.wrapping_add(1);
        IesId(self.ies_profiles.len() as u32 - 1)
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

    /// Returns the packed `[u, v]` lightmap UV float slice for `mesh` (empty if none).
    pub fn mesh_lightmap_uvs(&self, mesh: MeshId) -> &[f32] {
        self.mesh_lightmap_uvs
            .get(mesh.0 as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Attaches packed `[u, v]` lightmap UV coordinates (2 floats per vertex) to `mesh`.
    pub fn set_mesh_lightmap_uvs(&mut self, mesh: MeshId, uvs: Vec<f32>) {
        let idx = mesh.0 as usize;
        if self.mesh_lightmap_uvs.len() <= idx {
            self.mesh_lightmap_uvs.resize_with(idx + 1, Vec::new);
        }
        self.mesh_lightmap_uvs[idx] = uvs;
    }

    /// Returns the packed RGBA8 per-vertex wear byte slice (`[dust, worn, smudge, tint]`
    /// per vertex) for `mesh` (empty if no wear has been baked).
    #[cfg(feature = "wear")]
    pub fn mesh_wear(&self, mesh: MeshId) -> &[u8] {
        self.mesh_wear
            .get(mesh.0 as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Attaches packed RGBA8 per-vertex wear bytes (`4` bytes per vertex) to `mesh`.
    #[cfg(feature = "wear")]
    pub fn set_mesh_wear(&mut self, mesh: MeshId, wear: Vec<u8>) {
        let idx = mesh.0 as usize;
        if self.mesh_wear.len() <= idx {
            self.mesh_wear.resize_with(idx + 1, Vec::new);
        }
        self.mesh_wear[idx] = wear;
    }

    /// `true` when at least one mesh in this scene carries a non-empty per-vertex
    /// wear stream (`Scene::mesh_wear`).
    #[cfg(feature = "wear")]
    pub fn has_wear(&self) -> bool {
        self.mesh_wear.iter().any(|w| !w.is_empty())
    }

    /// Registers a mesh together with its packed per-vertex skinning stream
    /// (`[j0, j1, j2, j3, w0, w1, w2, w3]`, [`crate::SKIN_STRIDE`] floats per vertex).
    #[cfg(feature = "skinning")]
    #[inline(never)]
    pub fn add_skinned_mesh(&mut self, mesh: Mesh, skin: Vec<f32>) -> MeshId {
        let id = self.add_mesh(mesh);
        self.set_mesh_skin_weights(id, skin);
        id
    }

    /// Returns the packed skinning float slice for `mesh` (empty if unskinned).
    #[cfg(feature = "skinning")]
    pub fn mesh_skin_weights(&self, mesh: MeshId) -> &[f32] {
        self.mesh_skin_weights
            .get(mesh.0 as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Attaches packed `[j0, j1, j2, j3, w0, w1, w2, w3]` skinning weights to `mesh`.
    #[cfg(feature = "skinning")]
    pub fn set_mesh_skin_weights(&mut self, mesh: MeshId, skin: Vec<f32>) {
        let idx = mesh.0 as usize;
        if self.mesh_skin_weights.len() <= idx {
            self.mesh_skin_weights.resize_with(idx + 1, Vec::new);
        }
        self.mesh_skin_weights[idx] = skin;
    }

    /// Registers a [`BonePalette`] on this scene and returns its handle.
    #[cfg(feature = "skinning")]
    pub fn add_bone_palette(&mut self, palette: BonePalette) -> BonePaletteId {
        self.bone_palettes.push(palette);
        BonePaletteId(self.bone_palettes.len() - 1)
    }

    /// Updates a registered [`BonePalette`] in place.
    #[cfg(feature = "skinning")]
    pub fn set_bone_palette(&mut self, id: BonePaletteId, palette: BonePalette) {
        if let Some(slot) = self.bone_palettes.get_mut(id.0) {
            *slot = palette;
        }
    }

    /// Looks up a registered [`BonePalette`] by [`BonePaletteId`].
    #[cfg(feature = "skinning")]
    pub fn bone_palette(&self, id: BonePaletteId) -> Option<&BonePalette> {
        self.bone_palettes.get(id.0)
    }

    /// Mutably looks up a registered [`BonePalette`] by [`BonePaletteId`].
    #[cfg(feature = "skinning")]
    pub fn bone_palette_mut(&mut self, id: BonePaletteId) -> Option<&mut BonePalette> {
        self.bone_palettes.get_mut(id.0)
    }

    /// Places `mesh` with `transform` and `material`; visible, not pickable.
    #[inline(never)]
    pub fn add_node(&mut self, mesh: MeshId, transform: Mat4, material: Material) -> NodeId {
        self.nodes.push(Node {
            mesh,
            transform,
            prev_transform: None,
            step_transforms: None,
            velocity_scale: 1.0,
            material,
            visible: true,
            pick: None,
            lod: Vec::new(),
            baked_lightmap: true,
            #[cfg(feature = "skinning")]
            bone_palette: None,
        });
        NodeId(self.nodes.len() - 1)
    }

    /// Places a GPU-skinned `mesh` bound to `palette` with `transform` and `material`.
    #[cfg(feature = "skinning")]
    #[inline(never)]
    pub fn add_skinned_node(
        &mut self,
        mesh: MeshId,
        transform: Mat4,
        material: Material,
        palette: BonePaletteId,
    ) -> NodeId {
        let id = self.add_node(mesh, transform, material);
        self.nodes[id.0].bone_palette = Some(palette);
        self.nodes[id.0].baked_lightmap = false;
        id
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

    /// Distance in metres to the nearest visible opaque node intersected by
    /// `ray` (ignoring glow halos and nodes with `alpha < 0.5`), used for
    /// crosshair autofocus.
    pub fn raycast_distance(&self, ray: &Ray) -> Option<f64> {
        let mut best: Option<f64> = None;
        for (i, n) in self.nodes.iter().enumerate() {
            if !n.visible || n.material.shading == Shading::Glow || n.material.alpha < 0.5 {
                continue;
            }
            if let Some(t) = self.world_bounds(NodeId(i)).intersect(ray) {
                if t > 1e-4 && best.map_or(true, |b| t < b) {
                    best = Some(t);
                }
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Command;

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

    /// The nearest pickable node along the ray wins, and `raycast_distance`
    /// returns the nearest visible AABB distance regardless of pick tags.
    #[test]
    fn pick_returns_the_nearest_hit() {
        let s = two_boxes();
        let hit = s.pick(&down_z()).unwrap();
        assert_eq!(hit.tag, 1);
        assert!((hit.distance - 7.5).abs() < 1e-9);
        assert!((s.raycast_distance(&down_z()).unwrap() - 7.5).abs() < 1e-9);
        let miss = Ray {
            origin: Vec3::new(5.0, 0.0, 10.0),
            dir: -Vec3::Z,
        };
        assert_eq!(s.raycast_distance(&miss), None);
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

    /// Required acceptance test: `InstanceTransform` pack → encode → decode →
    /// unpack round-trips within `1e-6` even with a large floating origin.
    #[test]
    fn instance_transform_roundtrip() {
        let origin = Vec3::new(4_200.0, 0.0, -3_850.0);
        let samples = [
            InstanceTransform {
                translation: Vec3::new(4_212.5, 58.25, -3_819.75),
                rotation: Quat::from_axis_angle(
                    Vec3::new(1.0, 2.0, -1.0).normalize().unwrap(),
                    1.23,
                )
                .normalize(),
                scale: 2.75,
                tint: [0.92, 0.85, 0.78, 1.0],
            },
            InstanceTransform {
                translation: Vec3::new(4_180.125, 12.5, -3_880.5),
                rotation: Quat::from_axis_angle(Vec3::Y, -0.87).normalize(),
                scale: 0.65,
                tint: [0.55, 0.62, 0.58, 1.0],
            },
        ];
        let packed: Vec<[f32; INSTANCE_TRANSFORM_STRIDE]> =
            samples.iter().map(|t| t.pack(origin)).collect();

        let mut buf = CommandBuffer::new();
        buf.push_draw_instanced_transforms(240, &packed);
        let decoded = CommandBuffer::decode(buf.words()).expect("valid command buffer");
        assert_eq!(decoded.len(), 1);
        let Command::DrawInstancedTransforms { count, transforms } = &decoded[0] else {
            panic!("expected DrawInstancedTransforms");
        };
        assert_eq!(*count, 240);
        assert_eq!(transforms.len(), samples.len());

        for (want, raw) in samples.iter().zip(transforms.iter()) {
            let got = InstanceTransform::unpack(raw, origin);
            assert!((got.translation - want.translation).length() <= 1e-6);
            assert!((got.scale - want.scale).abs() <= 1e-6);
            let q_err = ((got.rotation.w - want.rotation.w).abs())
                .max((got.rotation.x - want.rotation.x).abs())
                .max((got.rotation.y - want.rotation.y).abs())
                .max((got.rotation.z - want.rotation.z).abs());
            assert!(q_err <= 1e-6, "quaternion error {q_err}");
            for c in 0..4 {
                assert!((got.tint[c] - want.tint[c]).abs() <= 1e-6);
            }
        }
    }

    /// Octahedral impostor view directions round-trip through `encode_direction`,
    /// CPU atlas baking produces non-empty coverage, GPU bake passes emit valid
    /// commands, and `InstanceSet` selects LODs and impostors by pixel size.
    #[test]
    fn impostor_atlas_bake_and_instance_set_lod_thresholds() {
        let grid = 8u32;
        for j in 0..grid {
            for i in 0..grid {
                let d = Impostor::view_direction(i, j, grid);
                assert!((d.length() - 1.0).abs() < 1e-6);
                let uv = Impostor::encode_direction(d);
                let want_u = (f64::from(i) + 0.5) / f64::from(grid) * 2.0 - 1.0;
                let want_v = (f64::from(j) + 0.5) / f64::from(grid) * 2.0 - 1.0;
                assert!((uv[0] - want_u).abs() < 1e-5);
                assert!((uv[1] - want_v).abs() < 1e-5);
            }
        }

        let cube = Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0));
        let mat = Material::pbr([0.5, 0.45, 0.4], 0.85, 0.0);
        let tex = Impostor::bake_atlas_texture(&cube, &mat, 4, 8);
        assert_eq!((tex.width, tex.height), (32, 32));
        assert!(tex.srgb);
        let covered = tex.pixels.chunks_exact(4).filter(|p| p[3] == 255).count();
        assert!(
            covered > 64,
            "impostor atlas should cover pixels, got {covered}"
        );

        let mut cmds = CommandBuffer::new();
        Impostor::encode_bake_passes(
            40,
            MeshId(0),
            cube.indices.len() as u32,
            &cube.bounds(),
            &mat,
            4,
            8,
            &mut cmds,
        );
        let decoded = CommandBuffer::decode(cmds.words()).expect("valid bake commands");
        let draws = decoded
            .iter()
            .filter(|c| matches!(c, Command::DrawIndexed { .. }))
            .count();
        assert_eq!(draws, 16);

        let quad = Impostor::billboard_quad();
        assert_eq!(quad.indices.len(), 6);
        assert_eq!(quad.surface.len(), 24);

        let set = InstanceSet {
            mesh: MeshId(0),
            material: mat,
            transforms: alloc::vec![InstanceTransform::default()],
            lods: alloc::vec![LodLevel {
                mesh: MeshId(1),
                below_pixels: 30.0,
            }],
            impostor: Some(Impostor {
                atlas: TextureId(0),
                normal_depth_atlas: None,
                quad_mesh: MeshId(2),
                grid: 4,
                radius: 1.0,
                center_y_offset: 0.0,
                below_pixels: 8.0,
            }),
            casts_shadow: false,
        };
        assert_eq!(set.lod_index_for(60.0), 0);
        assert_eq!(set.lod_index_for(20.0), 1);
        assert!(!set.uses_impostor(20.0));
        assert!(set.uses_impostor(4.0));

        let set_far = set.lod_choice(4.0, 0.15);
        assert_eq!(set_far.primary, 2);
        let set_near = set.lod_choice(60.0, 0.15);
        assert_eq!(set_near.primary, 0);
        assert_eq!(set_near.secondary, None);

        let mut s = Scene::new();
        let nid = s.add_node(MeshId(0), Mat4::IDENTITY, mat);
        s.node_mut(nid).lod = alloc::vec![
            LodLevel {
                mesh: MeshId(1),
                below_pixels: 40.0,
            },
            LodLevel {
                mesh: MeshId(2),
                below_pixels: 12.0,
            },
        ];
        let node = &s.nodes[nid.0];
        assert_eq!(node.lod_mesh_at(0), MeshId(0));
        assert_eq!(node.lod_mesh_at(1), MeshId(1));
        assert_eq!(node.lod_mesh_at(2), MeshId(2));
        assert_eq!(node.lod_mesh_at(9), MeshId(0));
        assert_eq!(node.lod_choice(80.0, 0.15).primary, 0);
        assert_eq!(node.lod_choice(20.0, 0.15).primary, 1);
        assert_eq!(node.lod_choice(5.0, 0.15).primary, 2);
        let fade = node.lod_choice(40.0, 0.20);
        assert_eq!(fade.secondary, Some(1));
    }

    /// Area lights derive physical shadow-penumbra sizes from their emitter
    /// geometry, and `Scene::add_ies_profile` registers photometric profiles
    /// while bumping `ies_version`.
    #[test]
    fn area_light_shadow_size_and_scene_ies_profiles() {
        let mut s = Scene::new();
        assert_eq!(s.ies_version, 0);
        let id = s.add_ies_profile(crate::photometry::IesProfile::drum_shade());
        assert_eq!(id, IesId(0));
        assert_eq!(s.ies_version, 1);

        let sphere = LightSource::sphere(Vec3::Y, 0.12, 800.0, 10.0, [1.0; 3]);
        assert!((sphere.shadow_size(0.03) - 0.12).abs() < 1e-12);
        let rect = LightSource::rect(Vec3::Y, Vec3::X, Vec3::Z, 1.0, 1.0, 1000.0, 10.0, [1.0; 3]);
        assert!((rect.shadow_size(0.03) - 0.5).abs() < 1e-12);
        let tube = LightSource::tube(Vec3::Y, Vec3::X, 1.2, 0.04, 1000.0, 10.0, [1.0; 3]);
        assert!((tube.shadow_size(0.03) - 0.3).abs() < 1e-12);
        let point = LightSource::Point {
            position: Vec3::Y,
            lumens: 800.0,
            range: 10.0,
            color: [1.0; 3],
        };
        assert!((point.shadow_size(0.03) - 0.03).abs() < 1e-12);
    }

    /// `Material` texture-slot accessors (`albedo_map`, `roughness_map`,
    /// `normal_map`) and builders (`with_albedo_map`, `with_roughness_map`,
    /// `with_normal_map`) stay in lockstep with `Material::maps`.
    #[test]
    fn material_texture_slot_accessors_and_builders_sync_with_maps() {
        let base = Material::pbr([0.8, 0.7, 0.6], 0.5, 0.1);
        assert_eq!(base.albedo_map(), None);
        assert_eq!(base.roughness_map(), None);
        assert_eq!(base.normal_map(), None);

        let textured = base
            .with_albedo_map(TextureId(3))
            .with_roughness_map(TextureId(4))
            .with_normal_map(TextureId(5));
        assert_eq!(textured.albedo_map(), Some(TextureId(3)));
        assert_eq!(textured.roughness_map(), Some(TextureId(4)));
        assert_eq!(textured.normal_map(), Some(TextureId(5)));
        assert_eq!(textured.maps.albedo, Some(TextureId(3)));
        assert_eq!(textured.maps.metal_rough, Some(TextureId(4)));
        assert_eq!(textured.maps.normal, Some(TextureId(5)));

        let via_maps = Material::pbr([1.0; 3], 0.8, 0.0).with_maps(Maps {
            albedo: Some(TextureId(10)),
            metal_rough: Some(TextureId(11)),
            normal: Some(TextureId(12)),
            ..Maps::NONE
        });
        assert_eq!(via_maps.albedo_map(), Some(TextureId(10)));
        assert_eq!(via_maps.roughness_map(), Some(TextureId(11)));
        assert_eq!(via_maps.normal_map(), Some(TextureId(12)));
    }

    /// `Texture::has_valid_rgba8_pixels` accepts matching non-zero dimensions
    /// and rejects zero dimensions, wrong byte counts, and overflowing sizes.
    #[test]
    fn texture_has_valid_rgba8_pixels_checks_dimensions_and_byte_length() {
        assert!(Texture {
            width: 2,
            height: 3,
            pixels: alloc::vec![0u8; 24],
            srgb: true,
        }
        .has_valid_rgba8_pixels());
        assert!(!Texture {
            width: 0,
            height: 2,
            pixels: alloc::vec![],
            srgb: true,
        }
        .has_valid_rgba8_pixels());
        assert!(!Texture {
            width: 2,
            height: 0,
            pixels: alloc::vec![],
            srgb: false,
        }
        .has_valid_rgba8_pixels());
        assert!(!Texture {
            width: 2,
            height: 2,
            pixels: alloc::vec![0u8; 12],
            srgb: false,
        }
        .has_valid_rgba8_pixels());
        assert!(!Texture {
            width: u32::MAX,
            height: u32::MAX,
            pixels: alloc::vec![],
            srgb: false,
        }
        .has_valid_rgba8_pixels());
    }

    /// `Scene::encode_texture_upload` and `Scene::encode_texture_uploads` emit
    /// `Command::UploadTexture` only for valid in-range RGBA8 textures and
    /// skip malformed or missing entries cleanly.
    #[test]
    fn scene_encode_texture_upload_and_uploads_emit_valid_entries_only() {
        let mut s = Scene::new();
        let t0 = s.add_texture(Texture {
            width: 2,
            height: 1,
            pixels: alloc::vec![1, 2, 3, 255, 4, 5, 6, 255],
            srgb: true,
        });
        // Malformed entry (wrong byte length) must be skipped without writing.
        let t_bad = s.add_texture(Texture {
            width: 2,
            height: 2,
            pixels: alloc::vec![9, 9, 9],
            srgb: false,
        });
        let t2 = s.add_texture(Texture {
            width: 1,
            height: 1,
            pixels: alloc::vec![128, 128, 255, 255],
            srgb: false,
        });

        let mut single = CommandBuffer::new();
        assert!(!s.encode_texture_upload(TextureId(99), &mut single));
        assert!(!s.encode_texture_upload(t_bad, &mut single));
        assert!(CommandBuffer::decode(single.words()).unwrap().is_empty());
        assert!(s.encode_texture_upload(t0, &mut single));
        assert_eq!(
            CommandBuffer::decode(single.words()).unwrap(),
            alloc::vec![Command::UploadTexture {
                id: t0.0,
                width: 2,
                height: 1,
                srgb: true,
                pixels: alloc::vec![1, 2, 3, 255, 4, 5, 6, 255],
            }]
        );

        let mut all = CommandBuffer::new();
        assert_eq!(s.encode_texture_uploads(&mut all), 2);
        assert_eq!(
            CommandBuffer::decode(all.words()).unwrap(),
            alloc::vec![
                Command::UploadTexture {
                    id: t0.0,
                    width: 2,
                    height: 1,
                    srgb: true,
                    pixels: alloc::vec![1, 2, 3, 255, 4, 5, 6, 255],
                },
                Command::UploadTexture {
                    id: t2.0,
                    width: 1,
                    height: 1,
                    srgb: false,
                    pixels: alloc::vec![128, 128, 255, 255],
                },
            ]
        );
    }

    /// Verifies `pack_unit_quat_f32` matches `Quat::normalize` bit-for-bit across
    /// unit yaw-only, scaled yaw-only, zero, and general 3D quaternions.
    #[test]
    fn pack_unit_quat_f32_matches_general_normalize_bit_for_bit() {
        let cases = [
            Quat::IDENTITY,
            Quat::from_axis_angle(Vec3::Y, 1.2345),
            Quat::new(2.0, 0.0, 3.0, 0.0),
            Quat::new(0.0, 0.0, 0.0, 0.0),
            Quat::from_axis_angle(Vec3::new(0.3, 0.7, -0.2).normalize().unwrap(), 0.9),
        ];
        for q in cases {
            let got = pack_unit_quat_f32(q);
            let n = q.normalize();
            let want = [n.x as f32, n.y as f32, n.z as f32, n.w as f32];
            for (a, b) in got.iter().zip(want.iter()) {
                assert_eq!(a.to_bits(), b.to_bits(), "mismatch for {q:?}");
            }
        }
    }

    /// Verifies `Scene::bone_palette_mut` returns mutable access for registered
    /// palette ids and `None` for out-of-range ids.
    #[cfg(feature = "skinning")]
    #[test]
    fn scene_bone_palette_mut_updates_registered_and_rejects_missing() {
        let mut s = Scene::new();
        assert!(s.bone_palette_mut(BonePaletteId(0)).is_none());
        let id = s.add_bone_palette(BonePalette::identity(2));
        let pal = s.bone_palette_mut(id).expect("registered palette");
        pal.update_from_world_and_inv_bind(
            &[Mat4::translation(Vec3::new(3.0, 0.0, 0.0)), Mat4::IDENTITY],
            &[Mat4::IDENTITY, Mat4::IDENTITY],
        );
        assert!((s.bone_palette(id).unwrap().matrices[0][12] - 3.0).abs() < 1e-6);
        assert!(s.bone_palette_mut(BonePaletteId(99)).is_none());
    }
}
