//! Per-scene procedural and scanned PBR material texture cache (`MaterialCache`).

use alloc::vec::Vec;

use simbiguity_materials::{find_optical as find_material, Finish, MaterialError};
use simbiguity_texture::TextureError;

use crate::catalog_material::{
    render_material_from_entry, seed_uv_offset, seed_variation, to_scene_texture,
    DEFAULT_TEXTURE_SIZE, PREVIEW_TEXTURE_SIZE,
};
use crate::scanned_material::{
    pack_material_maps, scanned_set_for, MaterialSource, ScannedSet, TextureBinding,
};
use crate::scene::{Maps, Material, Scene, TextureId};
use crate::texture_recipe::TextureRecipe;

/// Cached GPU texture bindings and physical tile span for one baked recipe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedMaps {
    /// Albedo, ORM (`metal_rough`) and normal texture handles registered on the scene.
    pub maps: Maps,
    /// Physical size (metres) covered by one `0..1` repeat of the baked tile.
    pub tile_metres: f64,
    /// Optional scanned CC0 set metadata matched for this entry.
    pub scanned: Option<ScannedSet>,
}

type CacheKey = (TextureRecipe, Option<&'static str>, u64, u32);

/// Per-scene cache of procedural and scanned PBR textures keyed by
/// `(recipe, scanned_id, seed, size)`.
///
/// A room with twenty pine crates requests `"pine"` twenty times with distinct
/// per-object seeds; the cache bakes the pine texture set once and gives each
/// crate its own deterministic UV offset and subtle tonal variation.
#[derive(Debug, Clone)]
pub struct MaterialCache {
    entries: Vec<(CacheKey, CachedMaps)>,
    base_seed: u64,
    size: u32,
    initial_size: Option<u32>,
    prefer_scanned: bool,
    packed_surface: bool,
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
            entries: Vec::new(),
            base_seed: 1,
            size: size.max(8),
            initial_size: None,
            prefer_scanned: false,
            packed_surface: false,
            generations: 0,
        }
    }

    /// Creates a progressive browser-ready cache: bakes lightweight
    /// [`PREVIEW_TEXTURE_SIZE`] (`64×64`) packed fallbacks immediately so the
    /// first frame opens in milliseconds, resolves catalog materials to
    /// shipped CC0 scanned sets when available, and queues remaining procedural
    /// recipes for [`DEFAULT_TEXTURE_SIZE`] (`1024×1024`) off-main-thread
    /// baking via [`Scene::texture_bindings`].
    pub fn progressive() -> Self {
        Self {
            entries: Vec::new(),
            base_seed: 1,
            size: DEFAULT_TEXTURE_SIZE,
            initial_size: Some(PREVIEW_TEXTURE_SIZE),
            prefer_scanned: true,
            packed_surface: true,
            generations: 0,
        }
    }

    /// Sets the fast synchronous initial bake resolution while preserving
    /// [`Self::texture_size`] as the off-main-thread target size.
    pub const fn with_initial_size(mut self, initial_size: u32) -> Self {
        self.initial_size = Some(if initial_size < 8 { 8 } else { initial_size });
        self
    }

    /// Enables or disables resolving catalog materials to shipped CC0 scanned sets.
    pub const fn with_prefer_scanned(mut self, prefer_scanned: bool) -> Self {
        self.prefer_scanned = prefer_scanned;
        self
    }

    /// Enables or disables packed surface channel layout (`Nxy + Roughness + AO`
    /// on slot 1 and fine detail map on slot 2).
    pub const fn with_packed_surface(mut self, packed_surface: bool) -> Self {
        self.packed_surface = packed_surface;
        self
    }

    /// Target texture resolution configured on this cache (defaults to
    /// [`DEFAULT_TEXTURE_SIZE`], `1024`).
    pub const fn texture_size(&self) -> u32 {
        self.size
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

    /// Number of distinct cached entries.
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
        self.get_or_bake_with_scan(scene, recipe, None, seed, size)
    }

    fn get_or_bake_with_scan(
        &mut self,
        scene: &mut Scene,
        recipe: TextureRecipe,
        scanned: Option<ScannedSet>,
        seed: u64,
        size: u32,
    ) -> Result<CachedMaps, TextureError> {
        let scan_id = scanned.map(|s| s.id);
        let key = (recipe, scan_id, seed, size);
        if let Some((_, cached)) = self.entries.iter().find(|(k, _)| *k == key) {
            return Ok(*cached);
        }
        let bake_size = self.initial_size.map_or(size, |init| init.min(size));
        let baked = recipe.bake(seed, bake_size)?;
        let tile_metres = scanned.map_or(baked.tile_metres, |s| s.tile_metres);
        let triplanar_scale = if tile_metres > 1e-6 {
            (1.0 / tile_metres) as f32
        } else {
            1.0
        };

        let maps = if self.packed_surface {
            let detail_dim = (bake_size / 2).clamp(32, 256);
            let (alb_tex, surf_tex, det_tex) = pack_material_maps(&baked, detail_dim);
            let albedo = scene.add_texture(alb_tex);
            let surface = scene.add_texture(surf_tex);
            let detail = scene.add_texture(det_tex);
            let source = match scanned {
                Some(s) => MaterialSource::Scanned(s.id),
                None => MaterialSource::Procedural(recipe),
            };
            scene.texture_bindings.push(TextureBinding {
                albedo,
                surface,
                detail,
                source,
                recipe,
                seed,
                initial_size: bake_size,
                target_size: size,
                tile_metres,
                max_tier: scanned.map_or(size, |s| s.max_tier),
            });
            let (detail_scale, detail_strength, macro_variation, stochastic) = match scanned {
                Some(s) => (
                    s.detail_scale,
                    s.detail_strength,
                    s.macro_variation,
                    s.stochastic,
                ),
                None => (4.0, 0.35, 0.08, 0),
            };
            Maps {
                albedo: Some(albedo),
                metal_rough: Some(surface),
                normal: Some(detail),
                triplanar_scale,
                packed_surface: true,
                detail_scale,
                detail_strength,
                macro_variation,
                stochastic,
                ..Maps::NONE
            }
        } else {
            let albedo: TextureId = scene.add_texture(to_scene_texture(&baked.albedo, true));
            let metal_rough: TextureId =
                scene.add_texture(to_scene_texture(&baked.metal_rough, false));
            let normal: TextureId = scene.add_texture(to_scene_texture(&baked.normal, false));
            Maps {
                albedo: Some(albedo),
                metal_rough: Some(metal_rough),
                normal: Some(normal),
                triplanar_scale,
                ..Maps::NONE
            }
        };

        let cached = CachedMaps {
            maps,
            tile_metres,
            scanned,
        };
        self.entries.push((key, cached));
        self.generations += 1;
        Ok(cached)
    }

    /// Builds a textured PBR [`Material`] for catalog `id` with `finish`,
    /// `wetness` (`0..=1`) and per-instance `seed`, caching the procedural
    /// or scanned texture set on `scene`.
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
        let scanned = if self.prefer_scanned {
            scanned_set_for(id)
        } else {
            None
        };
        self.build_material(scene, id, recipe, scanned, finish, wetness, seed)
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

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn floorboards_inner(
        &mut self,
        scene: &mut Scene,
        mat_id: &str,
        scan_key: &str,
        recipe: TextureRecipe,
        finish: Finish,
        wetness: f64,
        seed: u64,
        triplanar: bool,
    ) -> Result<Material, MaterialError> {
        let scanned = if self.prefer_scanned {
            scanned_set_for(scan_key)
        } else {
            None
        };
        let mut mat =
            self.build_material(scene, mat_id, Some(recipe), scanned, finish, wetness, seed)?;
        if triplanar && mat.maps.albedo.is_some() {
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
        self.floorboards_inner(
            scene,
            "oak",
            "floorboards",
            TextureRecipe::Floorboards,
            finish,
            wetness,
            seed,
            triplanar,
        )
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
        self.floorboards_inner(
            scene,
            "pine",
            "pine-floorboards",
            TextureRecipe::PineFloorboards,
            finish,
            wetness,
            seed,
            triplanar,
        )
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn build_material(
        &mut self,
        scene: &mut Scene,
        id: &str,
        recipe: Option<TextureRecipe>,
        scanned: Option<ScannedSet>,
        finish: Finish,
        wetness: f64,
        seed: u64,
    ) -> Result<Material, MaterialError> {
        let entry = find_material(id)?;
        if !entry.has_look {
            return Err(MaterialError::NoData("look"));
        }
        let surface = entry.surface(finish, wetness)?;
        let dry_raw = entry.surface(Finish::Raw, 0.0)?;
        let mut mat = render_material_from_entry(id, &entry, &surface, wetness, seed);
        let (var_color, var_rough) = seed_variation(seed);

        if let Some(rec) = recipe {
            if let Ok(cached) =
                self.get_or_bake_with_scan(scene, rec, scanned, self.base_seed, self.size)
            {
                let scan_tint = cached.scanned.map_or([1.0, 1.0, 1.0], |s| s.albedo_tint);
                let mut color = [1.0f32; 3];
                for (c, out) in color.iter_mut().enumerate() {
                    let ratio = if dry_raw.albedo[c] > 1e-6 {
                        (surface.albedo[c] / dry_raw.albedo[c]) as f32
                    } else {
                        1.0
                    };
                    *out = (ratio * var_color[c] * scan_tint[c]).clamp(0.0, 1.5);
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

        if seed != 0 {
            for (dst, &mul) in mat.color.iter_mut().zip(&var_color) {
                *dst = (*dst * mul).clamp(0.0, 1.0);
            }
            mat.roughness = (mat.roughness * var_rough).clamp(0.04, 1.0);
        }
        Ok(mat)
    }
}
