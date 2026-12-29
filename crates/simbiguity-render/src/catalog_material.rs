//! Catalog materials for 3D rendering: one-call conversion from a
//! `simbiguity-materials` id (with [`Finish`] and wetness) into a PBR
//! [`Material`] with cached procedural textures, per-object seed variation,
//! triplanar projection weights, and material-aware bevel radii.

use simbiguity_core::Rng;
use simbiguity_materials::find_optical as find_material;
pub use simbiguity_materials::{Finish, MaterialError};
use simbiguity_math::Vec3;
use simbiguity_texture::Image;

pub use crate::material_cache::{CachedMaps, MaterialCache};
pub use crate::scanned_material::{
    format_texture_bindings_json, pack_material_maps, scanned_set_for, set_scene_surface_detail,
    MaterialSource, ScannedSet, TextureBinding,
};
use crate::scene::{Material, Texture};
pub use crate::texture_recipe::TextureRecipe;

/// Default edge-bevel radius (3 mm) for everyday wood, stone and furniture
/// shapes so edges catch a line of highlight instead of reading as razor-sharp
/// polygons.
pub const DEFAULT_BEVEL_RADIUS: f64 = 0.003;

/// Default procedural texture resolution (texels per side) used by [`MaterialCache`].
/// Procedural bakes default to 1024×1024 (executed off the main thread in
/// browsers via [`MaterialCache::progressive`]).
pub const DEFAULT_TEXTURE_SIZE: u32 = 1024;

/// Fast initial preview texture resolution (texels per side) used by
/// [`MaterialCache::progressive`] so the first frame opens immediately while
/// scanned `.sbtex` mip chains stream and 1024×1024 procedural bakes finish off
/// the main thread.
pub const PREVIEW_TEXTURE_SIZE: u32 = 64;

/// Recommended edge bevel radius (metres) for a catalog material id.
///
/// Hard optical surfaces (glass, crystal, porcelain) take a crisp ~1.5 mm
/// chamfer; metals and cut stone take ~2 mm; timber and masonry take the 3 mm
/// default; soft plaster, cloth and leather take ~4 mm.
pub fn bevel_radius_for(material_id: &str) -> f64 {
    match material_id {
        "glass" | "frosted-glass" | "bottle-glass" | "crystal" | "diamond" | "ice"
        | "porcelain" => 0.0015,
        "brass" | "copper" | "cast-iron" | "steel" | "brushed-steel" | "silver" | "aluminium"
        | "lead" | "gold" | "chromium" | "marble" | "granite" | "slate" => 0.002,
        "lime-plaster" | "wool-carpet" | "cotton" | "linen" | "velvet" | "satin" | "leather"
        | "rubber" | "paper" => 0.004,
        _ => DEFAULT_BEVEL_RADIUS,
    }
}

/// Normalised triplanar projection blend weights `[wx, wy, wz]` for a surface
/// normal `normal` (projected onto YZ, XZ and XY world planes respectively).
///
/// Raises each normal component's magnitude to the fourth power before
/// normalising so axis-aligned faces sample a single plane cleanly while
/// bevelled edges blend smoothly. Always non-negative and summing to `1.0`
/// (falling back to `[0.0, 1.0, 0.0]` for a zero or non-finite normal).
pub fn triplanar_weights(normal: Vec3) -> [f64; 3] {
    let p4 = |v: f64| {
        let v2 = v * v;
        v2 * v2
    };
    let (wx, wy, wz) = (p4(normal.x.abs()), p4(normal.y.abs()), p4(normal.z.abs()));
    let sum = wx + wy + wz;
    if !sum.is_finite() || sum <= 1e-30 {
        return [0.0, 1.0, 0.0];
    }
    [wx / sum, wy / sum, wz / sum]
}

/// Effective perceptual roughness for a normal-mapped catalog material after
/// applying Toksvig normal-map variance (weighted by `normal_strength ∈ [0, 1]`)
/// and Tokuyoshi & Kaplanyan (2019) screen-space normal derivatives (`dn_dx`,
/// `dn_dy`).
///
/// When `normal_strength <= 0.0`, the normal map contributes zero Toksvig
/// variance (effective filtered normal length `1.0`), leaving only geometric
/// screen-space normal variation. On a flat surface with a constant normal,
/// returns `roughness.clamp(MIN_ROUGHNESS, 1.0)` unchanged.
/// Mirrors `site/js/shaders/pbr.frag`'s planar and triplanar specular AA paths.
pub fn catalog_specular_aa_roughness(
    roughness: f64,
    normal_strength: f64,
    filtered_normal_len: f64,
    dn_dx: Vec3,
    dn_dy: Vec3,
) -> f64 {
    let strength = if normal_strength.is_finite() {
        normal_strength.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let eff_len = if filtered_normal_len.is_finite() {
        1.0 + (filtered_normal_len.clamp(0.0, 1.0) - 1.0) * strength
    } else {
        1.0
    };
    crate::brdf::specular_aa_roughness(roughness, eff_len, dn_dx, dn_dy)
}

/// Deterministic UV offset `(du, dv)` derived from an instance `seed`.
///
/// Seed `0` yields `[0.0, 0.0]` (canonical origin); any non-zero seed picks a
/// distinct tile phase in `[0, 1)²` so neighbouring instances sharing one
/// cached texture never show identical grain.
pub fn seed_uv_offset(seed: u64) -> [f32; 2] {
    if seed == 0 {
        return [0.0, 0.0];
    }
    let mut rng = Rng::with_stream(seed, 11);
    [rng.next_f64() as f32, rng.next_f64() as f32]
}

/// Subtle deterministic per-instance `(color_multiplier, roughness_multiplier)`
/// derived from `seed`, so twenty crates made of the same pine vary naturally
/// in tone and sheen without leaving the material's physical range.
///
/// Seed `0` returns neutral `([1.0, 1.0, 1.0], 1.0)`.
pub fn seed_variation(seed: u64) -> ([f32; 3], f32) {
    if seed == 0 {
        return ([1.0, 1.0, 1.0], 1.0);
    }
    let mut rng = Rng::with_stream(seed, 17);
    let value = 0.93 + 0.14 * rng.next_f64();
    let warmth = (rng.next_f64() - 0.5) * 0.06;
    let r = (value * (1.0 + warmth)) as f32;
    let g = value as f32;
    let b = (value * (1.0 - warmth)) as f32;
    let rough = (0.94 + 0.12 * rng.next_f64()) as f32;
    ([r, g, b], rough)
}

pub(crate) fn render_material_from_entry(
    id: &str,
    entry: &simbiguity_materials::OpticalMaterial,
    surface: &simbiguity_materials::Surface,
    wetness: f64,
    seed: u64,
) -> Material {
    let ior = entry.ior as f32;
    let metallic = if entry.metal { 1.0 } else { 0.0 };

    let mut mat = Material::pbr(
        surface.albedo.map(|c| c as f32),
        surface.roughness as f32,
        metallic,
    );
    mat.ior = ior.clamp(1.0, 3.0);
    mat.clearcoat = (surface.clearcoat as f32).clamp(0.0, 1.0);
    mat.clearcoat_roughness = (surface.clearcoat_roughness as f32).clamp(0.0, 1.0);
    mat.sheen_color = surface.sheen_color.map(|c| (c as f32).clamp(0.0, 1.0));
    mat.sheen_roughness = (surface.sheen_roughness as f32).clamp(0.0, 1.0);
    mat.anisotropy = (surface.anisotropy as f32).clamp(-1.0, 1.0);
    mat.anisotropy_rotation = surface.anisotropy_rotation as f32;
    mat.maps.uv_offset = seed_uv_offset(seed);
    let _ = id;
    #[cfg(feature = "wear")]
    {
        mat.wear_family = Some(simbiguity_texture::WearFamily::from_catalog(id));
    }

    if entry.metal {
        mat.multiscatter = true;
    }
    if let Some(metal_key) = entry.optical_constants {
        mat.optical_metal = Some(metal_key);
    }
    if let Some(tr) = entry.transmission {
        mat.transmission = (tr.factor as f32).clamp(0.0, 1.0);
        mat.attenuation_color = tr.attenuation_color.map(|c| (c as f32).clamp(0.0, 1.0));
        mat.attenuation_distance = (tr.attenuation_distance as f32).max(1e-6);
        if let Some(disp) = tr.dispersion {
            mat.dispersion = (disp as f32).max(0.0);
        }
    }
    if let Some(sss) = entry.subsurface {
        mat.subsurface = crate::scene::Subsurface {
            mfp: sss.mean_free_path.map(|m| (m as f32).max(0.0)),
            single_scatter_albedo: sss
                .single_scatter_albedo
                .map(|a| (a as f32).clamp(0.0, 1.0)),
            g: (sss.g as f32).clamp(-0.999, 0.999),
            scale: 1.0,
        };
    }
    if wetness > 0.0 && !entry.metal {
        let coat = (0.45 * wetness) as f32;
        if coat > mat.clearcoat {
            mat.clearcoat = coat.clamp(0.0, 1.0);
            mat.clearcoat_roughness = 0.08;
        }
    }
    mat
}

/// Converts a catalog material `id` with `finish`, `wetness` (`0..=1`) and
/// instance `seed` into a physically based renderer [`Material`] (untextured
/// flat path).
///
/// Reads `Look` (albedo, roughness, IOR, layered coat/sheen/anisotropy,
/// optical transmission and subsurface scattering) from `simbiguity-materials`
/// and runs `apply_finish` / `apply_wetness`. For procedural texture maps and
/// caching across instances, use [`MaterialCache::material`].
#[inline(never)]
pub fn render_material(
    id: &str,
    finish: Finish,
    wetness: f64,
    seed: u64,
) -> Result<Material, MaterialError> {
    let entry = find_material(id)?;
    if !entry.has_look {
        return Err(MaterialError::NoData("look"));
    }
    let surface = entry.surface(finish, wetness)?;
    Ok(render_material_from_entry(
        id, &entry, &surface, wetness, seed,
    ))
}

/// Convenience wrapper over [`render_material`] for known built-in catalog ids
/// (e.g. `"oak"`, `"brass"`, `"lime-plaster"`), avoiding repetitive error
/// handling in 3D scene builders. Falls back to `"concrete"` if `id` is
/// unknown or has no look data.
#[inline(never)]
pub fn catalog_material(id: &str, finish: Finish, wetness: f64, seed: u64) -> Material {
    render_material(id, finish, wetness, seed).unwrap_or_else(|_| {
        render_material("concrete", Finish::Raw, 0.0, seed)
            .unwrap_or_else(|_| Material::debug_pbr([0.4, 0.4, 0.38], 0.9, 0.0))
    })
}

pub(crate) fn to_scene_texture(img: &Image, srgb: bool) -> Texture {
    Texture {
        width: img.width,
        height: img.height,
        pixels: img.pixels.clone(),
        srgb,
    }
}

#[cfg(test)]
#[path = "catalog_material_tests.rs"]
mod tests;
