//! Catalog materials for 3D rendering: one-call conversion from a
//! `simbiguity-materials` id (with [`Finish`] and wetness) into a PBR
//! [`Material`] with cached procedural textures, per-object seed variation,
//! triplanar projection weights, and material-aware bevel radii.

use alloc::collections::BTreeMap;

use simbiguity_core::Rng;
use simbiguity_materials::{find as find_material, DEFAULT_DIELECTRIC_IOR};
pub use simbiguity_materials::{Finish, MaterialError};
use simbiguity_math::Vec3;
use simbiguity_texture::wood::{wood, Species};
use simbiguity_texture::{Image, MaterialMaps, Preset, TextureError};

use crate::scene::{Maps, Material, Scene, Texture, TextureId};

/// Default edge-bevel radius (3 mm) for everyday wood, stone and furniture
/// shapes so edges catch a line of highlight instead of reading as razor-sharp
/// polygons.
pub const DEFAULT_BEVEL_RADIUS: f64 = 0.003;

/// Default procedural texture resolution (texels per side) used by [`MaterialCache`].
/// 64×64 tiles bake in a few milliseconds in single-threaded WebAssembly even
/// when a room caches 6–8 distinct materials at startup.
pub const DEFAULT_TEXTURE_SIZE: u32 = 64;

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

/// Procedural texture recipes supported by [`MaterialCache`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TextureRecipe {
    /// European oak grain.
    Oak,
    /// Scots pine grain.
    Pine,
    /// Black walnut grain.
    Walnut,
    /// Worn oak floorboards.
    Floorboards,
    /// Lime plaster.
    Plaster,
    /// Damask wallpaper.
    Damask,
    /// Polished brass.
    Brass,
    /// Tarnished brass.
    TarnishedBrass,
    /// Carrara marble tiles.
    Marble,
    /// Speckled granite tiles.
    Granite,
    /// Riven blue-grey slate.
    Slate,
    /// Full-grain saddle leather.
    Leather,
    /// Plain-weave flax linen.
    Linen,
    /// Photograph-calibrated woven wool.
    Wool,
    /// Photograph-calibrated primed artist's canvas.
    Canvas,
    /// Photograph-calibrated worn pine floorboards.
    PineFloorboards,
    /// Directional brushed steel.
    BrushedSteel,
    /// Flaking iron-oxide rust.
    Rust,
}

impl TextureRecipe {
    /// Resolves the procedural texture recipe for a catalog material `id`
    /// (reading `Look::texture` from `simbiguity-materials`, plus `"pine"`,
    /// `"floorboards"` and `"pine-floorboards"`). Returns `None` for materials
    /// that have no procedural surface generator (such as clear glass or flat
    /// rubber).
    pub fn from_catalog_id(id: &str) -> Option<TextureRecipe> {
        match id {
            "pine" => return Some(TextureRecipe::Pine),
            "floorboards" => return Some(TextureRecipe::Floorboards),
            "pine-floorboards" => return Some(TextureRecipe::PineFloorboards),
            _ => {}
        }
        let key = find_material(id).ok()?.look?.texture?;
        Self::from_key(key)
    }

    /// Resolves a `simbiguity-texture` recipe key (e.g. `"oak"`, `"plaster"`).
    pub fn from_key(key: &str) -> Option<TextureRecipe> {
        match key {
            "oak" => Some(TextureRecipe::Oak),
            "pine" => Some(TextureRecipe::Pine),
            "walnut" => Some(TextureRecipe::Walnut),
            "floorboards" => Some(TextureRecipe::Floorboards),
            "pine-floorboards" | "pine floorboards" => Some(TextureRecipe::PineFloorboards),
            "plaster" => Some(TextureRecipe::Plaster),
            "damask" | "damask wallpaper" => Some(TextureRecipe::Damask),
            "brass" => Some(TextureRecipe::Brass),
            "tarnished brass" | "aged brass" => Some(TextureRecipe::TarnishedBrass),
            "marble" => Some(TextureRecipe::Marble),
            "granite" => Some(TextureRecipe::Granite),
            "slate" => Some(TextureRecipe::Slate),
            "leather" => Some(TextureRecipe::Leather),
            "linen" => Some(TextureRecipe::Linen),
            "wool" | "wool-carpet" => Some(TextureRecipe::Wool),
            "canvas" | "primed-canvas" => Some(TextureRecipe::Canvas),
            "brushed steel" | "brushed-steel" => Some(TextureRecipe::BrushedSteel),
            "rust" => Some(TextureRecipe::Rust),
            _ => None,
        }
    }

    /// Bakes this recipe at `size × size` texels from `seed`.
    pub fn bake(self, seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
        match self {
            TextureRecipe::Pine => wood(&Species::PINE, seed, size),
            TextureRecipe::Oak => Preset::Oak.bake(seed, size),
            TextureRecipe::Walnut => Preset::Walnut.bake(seed, size),
            TextureRecipe::Floorboards => Preset::Floorboards.bake(seed, size),
            TextureRecipe::PineFloorboards => Preset::PineFloorboards.bake(seed, size),
            TextureRecipe::Plaster => Preset::Plaster.bake(seed, size),
            TextureRecipe::Damask => Preset::Damask.bake(seed, size),
            TextureRecipe::Brass => Preset::Brass.bake(seed, size),
            TextureRecipe::TarnishedBrass => Preset::TarnishedBrass.bake(seed, size),
            TextureRecipe::Marble => Preset::Marble.bake(seed, size),
            TextureRecipe::Granite => Preset::Granite.bake(seed, size),
            TextureRecipe::Slate => Preset::Slate.bake(seed, size),
            TextureRecipe::Leather => Preset::Leather.bake(seed, size),
            TextureRecipe::Linen => Preset::Linen.bake(seed, size),
            TextureRecipe::Wool => Preset::Wool.bake(seed, size),
            TextureRecipe::Canvas => Preset::Canvas.bake(seed, size),
            TextureRecipe::BrushedSteel => Preset::BrushedSteel.bake(seed, size),
            TextureRecipe::Rust => Preset::Rust.bake(seed, size),
        }
    }
}

/// Converts a catalog material `id` with `finish`, `wetness` (`0..=1`) and
/// instance `seed` into a physically based renderer [`Material`] (untextured
/// flat path).
///
/// Reads `Look` (albedo, roughness, IOR, layered coat/sheen/anisotropy,
/// optical transmission and subsurface scattering) from `simbiguity-materials`
/// and runs `apply_finish` / `apply_wetness`. For procedural texture maps and
/// caching across instances, use [`MaterialCache::material`].
pub fn render_material(
    id: &str,
    finish: Finish,
    wetness: f64,
    seed: u64,
) -> Result<Material, MaterialError> {
    let entry = find_material(id)?;
    let look = entry.look.ok_or(MaterialError::NoData("look"))?;
    let surface = entry.surface(finish, wetness)?;
    let ior = look.ior.map_or(DEFAULT_DIELECTRIC_IOR, |c| c.value) as f32;
    let metallic = if entry.metal { 1.0 } else { 0.0 };

    let mut mat = Material::pbr(
        surface.albedo.map(|c| c as f32),
        surface.roughness as f32,
        metallic,
    )
    .with_ior(ior)
    .with_clearcoat(surface.clearcoat as f32, surface.clearcoat_roughness as f32)
    .with_sheen(
        surface.sheen_color.map(|c| c as f32),
        surface.sheen_roughness as f32,
    )
    .with_anisotropy(
        surface.anisotropy as f32,
        surface.anisotropy_rotation as f32,
    )
    .with_uv_offset(seed_uv_offset(seed));

    if entry.metal {
        mat = mat.with_multiscatter(true);
    }
    if let Some(metal_key) = look.optical_constants {
        mat.optical_metal = Some(metal_key);
    }
    if let Some(tr) = &look.transmission {
        mat = mat
            .with_transmission(tr.factor.value as f32)
            .with_attenuation(
                tr.attenuation_color.value.map(|c| c as f32),
                tr.attenuation_distance.value as f32,
            );
        if let Some(disp) = &tr.dispersion {
            mat = mat.with_dispersion(disp.value as f32);
        }
    }
    if let Some(sss) = look.subsurface {
        mat = mat.with_subsurface_params(
            sss.mean_free_path.value.map(|m| m as f32),
            sss.single_scatter_albedo.value.map(|a| a as f32),
            sss.g.value as f32,
            1.0,
        );
    }
    if wetness > 0.0 && !entry.metal {
        let coat = (0.45 * wetness) as f32;
        if coat > mat.clearcoat {
            mat = mat.with_clearcoat(coat, 0.08);
        }
    }
    Ok(mat)
}

/// Convenience wrapper over [`render_material`] for known built-in catalog ids
/// (e.g. `"oak"`, `"brass"`, `"lime-plaster"`), avoiding repetitive error
/// handling in 3D scene builders. Falls back to `"concrete"` if `id` is
/// unknown or has no look data.
pub fn catalog_material(id: &str, finish: Finish, wetness: f64, seed: u64) -> Material {
    render_material(id, finish, wetness, seed).unwrap_or_else(|_| {
        render_material("concrete", Finish::Raw, 0.0, seed)
            .unwrap_or_else(|_| Material::debug_pbr([0.4, 0.4, 0.38], 0.9, 0.0))
    })
}

/// Cached GPU texture bindings and physical tile span for one baked recipe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedMaps {
    /// Albedo, ORM (`metal_rough`) and normal texture handles registered on the scene.
    pub maps: Maps,
    /// Physical size (metres) covered by one `0..1` repeat of the baked tile.
    pub tile_metres: f64,
}

/// Per-scene cache of procedural PBR textures keyed by `(recipe, seed, size)`.
///
/// A room with twenty pine crates requests `"pine"` twenty times with distinct
/// per-object seeds; the cache bakes the pine texture set once and gives each
/// crate its own deterministic UV offset and subtle tonal variation.
#[derive(Debug, Clone)]
pub struct MaterialCache {
    entries: BTreeMap<(TextureRecipe, u64, u32), CachedMaps>,
    base_seed: u64,
    size: u32,
    generations: usize,
}

impl Default for MaterialCache {
    fn default() -> Self {
        Self::new(DEFAULT_TEXTURE_SIZE)
    }
}

impl MaterialCache {
    /// Creates an empty cache that bakes textures at `size × size` texels.
    pub fn new(size: u32) -> Self {
        Self {
            entries: BTreeMap::new(),
            base_seed: 1,
            size: size.max(8),
            generations: 0,
        }
    }

    /// Sets the base texture-bake seed used by [`Self::material`] when sharing
    /// one baked tile across instances of the same material.
    pub const fn with_base_seed(mut self, base_seed: u64) -> Self {
        self.base_seed = base_seed;
        self
    }

    /// Number of procedural texture bakes performed by this cache so far.
    pub fn generations(&self) -> usize {
        self.generations
    }

    /// Number of distinct `(recipe, seed, size)` entries currently cached.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` when no texture sets have been baked yet.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns the cached GPU texture handles for `(recipe, seed, size)`,
    /// baking and registering them in `scene` on a cache miss.
    pub fn get_or_bake(
        &mut self,
        scene: &mut Scene,
        recipe: TextureRecipe,
        seed: u64,
        size: u32,
    ) -> Result<CachedMaps, TextureError> {
        let key = (recipe, seed, size);
        if let Some(&cached) = self.entries.get(&key) {
            return Ok(cached);
        }
        let baked = recipe.bake(seed, size)?;
        let albedo: TextureId = scene.add_texture(to_scene_texture(&baked.albedo, true));
        let metal_rough: TextureId = scene.add_texture(to_scene_texture(&baked.metal_rough, false));
        let normal: TextureId = scene.add_texture(to_scene_texture(&baked.normal, false));
        let triplanar_scale = if baked.tile_metres > 1e-6 {
            (1.0 / baked.tile_metres) as f32
        } else {
            1.0
        };
        let cached = CachedMaps {
            maps: Maps {
                albedo: Some(albedo),
                metal_rough: Some(metal_rough),
                normal: Some(normal),
                triplanar_scale,
                ..Maps::NONE
            },
            tile_metres: baked.tile_metres,
        };
        self.entries.insert(key, cached);
        self.generations += 1;
        Ok(cached)
    }

    /// Builds a textured PBR [`Material`] for catalog `id` with `finish`,
    /// `wetness` (`0..=1`) and per-instance `seed`, caching the procedural
    /// texture set on `scene`.
    ///
    /// Instances with different `seed` values share one baked texture per
    /// preset while getting distinct UV offsets and subtle tonal variation.
    pub fn material(
        &mut self,
        scene: &mut Scene,
        id: &str,
        finish: Finish,
        wetness: f64,
        seed: u64,
    ) -> Result<Material, MaterialError> {
        let recipe = if id == "brass" && finish == Finish::Worn {
            Some(TextureRecipe::TarnishedBrass)
        } else {
            TextureRecipe::from_catalog_id(id)
        };
        self.build_material(scene, id, recipe, finish, wetness, seed)
    }

    /// Builds a textured PBR [`Material`] with world-space triplanar mapping
    /// enabled at the tile's physical scale (`1 / tile_metres` repeats per
    /// metre). Ideal for boxes, walls, floors and imported meshes without UVs.
    pub fn material_triplanar(
        &mut self,
        scene: &mut Scene,
        id: &str,
        finish: Finish,
        wetness: f64,
        seed: u64,
    ) -> Result<Material, MaterialError> {
        let mut mat = self.material(scene, id, finish, wetness, seed)?;
        if mat.maps.albedo.is_some() {
            mat.maps.triplanar = true;
        }
        Ok(mat)
    }

    /// Builds a worn oak floorboards [`Material`] (catalog `"oak"` surface +
    /// [`TextureRecipe::Floorboards`] maps) with optional triplanar projection.
    pub fn floorboards(
        &mut self,
        scene: &mut Scene,
        finish: Finish,
        wetness: f64,
        seed: u64,
        triplanar: bool,
    ) -> Result<Material, MaterialError> {
        let mut mat = self.build_material(
            scene,
            "oak",
            Some(TextureRecipe::Floorboards),
            finish,
            wetness,
            seed,
        )?;
        if triplanar && mat.maps.albedo.is_some() {
            mat.maps.triplanar = true;
        }
        Ok(mat)
    }

    /// Builds a photograph-calibrated worn pine floorboards [`Material`]
    /// (catalog `"pine"` surface + [`TextureRecipe::PineFloorboards`] maps)
    /// with optional triplanar projection.
    pub fn pine_floorboards(
        &mut self,
        scene: &mut Scene,
        finish: Finish,
        wetness: f64,
        seed: u64,
        triplanar: bool,
    ) -> Result<Material, MaterialError> {
        let mut mat = self.build_material(
            scene,
            "pine",
            Some(TextureRecipe::PineFloorboards),
            finish,
            wetness,
            seed,
        )?;
        if triplanar && mat.maps.albedo.is_some() {
            mat.maps.triplanar = true;
        }
        Ok(mat)
    }

    fn build_material(
        &mut self,
        scene: &mut Scene,
        id: &str,
        recipe: Option<TextureRecipe>,
        finish: Finish,
        wetness: f64,
        seed: u64,
    ) -> Result<Material, MaterialError> {
        let mut mat = render_material(id, finish, wetness, seed)?;
        let entry = find_material(id)?;
        let dry_raw = entry.surface(Finish::Raw, 0.0)?;
        let surface = entry.surface(finish, wetness)?;
        let (var_color, var_rough) = seed_variation(seed);

        if let Some(rec) = recipe {
            if let Ok(cached) = self.get_or_bake(scene, rec, self.base_seed, self.size) {
                // Texture albedo & roughness already carry the raw dry catalog
                // appearance; multiply only by the finish/wetness ratio and
                // subtle per-instance variation so dry raw wood is never double-darkened.
                let mut color = [1.0f32; 3];
                for (c, out) in color.iter_mut().enumerate() {
                    let ratio = if dry_raw.albedo[c] > 1e-6 {
                        (surface.albedo[c] / dry_raw.albedo[c]) as f32
                    } else {
                        1.0
                    };
                    *out = (ratio * var_color[c]).clamp(0.0, 1.5);
                }
                let rough_ratio = if dry_raw.roughness > 1e-6 {
                    (surface.roughness / dry_raw.roughness) as f32
                } else {
                    surface.roughness as f32
                };
                mat.color = color;
                mat.roughness = (rough_ratio * var_rough).clamp(0.04, 1.0);
                mat.metallic = if entry.metal { 1.0 } else { 0.0 };
                mat.maps = Maps {
                    uv_offset: seed_uv_offset(seed),
                    ..cached.maps
                };
                return Ok(mat);
            }
        }

        // Untextured catalog material: keep exact catalog albedo for seed 0,
        // apply subtle per-instance variation for non-zero seeds.
        if seed != 0 {
            for (dst, &mul) in mat.color.iter_mut().zip(&var_color) {
                *dst = (*dst * mul).clamp(0.0, 1.0);
            }
            mat.roughness = (mat.roughness * var_rough).clamp(0.04, 1.0);
        }
        Ok(mat)
    }
}

fn to_scene_texture(img: &Image, srgb: bool) -> Texture {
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
