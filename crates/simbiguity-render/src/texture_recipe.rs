//! Procedural texture recipe enum and lookup helpers for [`crate::MaterialCache`].

use simbiguity_materials::find_optical as find_material;
use simbiguity_texture::wood::{wood, Species};
use simbiguity_texture::{MaterialMaps, Preset, TextureError};

/// Procedural texture recipes supported by [`crate::MaterialCache`].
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

const RECIPE_ALL: [TextureRecipe; 18] = [
    TextureRecipe::Oak,
    TextureRecipe::Pine,
    TextureRecipe::Walnut,
    TextureRecipe::Floorboards,
    TextureRecipe::Plaster,
    TextureRecipe::Damask,
    TextureRecipe::Brass,
    TextureRecipe::TarnishedBrass,
    TextureRecipe::Marble,
    TextureRecipe::Granite,
    TextureRecipe::Slate,
    TextureRecipe::Leather,
    TextureRecipe::Linen,
    TextureRecipe::Wool,
    TextureRecipe::Canvas,
    TextureRecipe::PineFloorboards,
    TextureRecipe::BrushedSteel,
    TextureRecipe::Rust,
];

const RECIPE_KEYS: [&str; 18] = [
    "oak",
    "pine",
    "walnut",
    "floorboards",
    "plaster",
    "damask",
    "brass",
    "tarnished-brass",
    "marble",
    "granite",
    "slate",
    "leather",
    "linen",
    "wool",
    "canvas",
    "pine-floorboards",
    "brushed-steel",
    "rust",
];

const RECIPE_PRESETS: [Option<Preset>; 18] = [
    Some(Preset::Oak),
    None,
    Some(Preset::Walnut),
    Some(Preset::Floorboards),
    Some(Preset::Plaster),
    Some(Preset::Damask),
    Some(Preset::Brass),
    Some(Preset::TarnishedBrass),
    Some(Preset::Marble),
    Some(Preset::Granite),
    Some(Preset::Slate),
    Some(Preset::Leather),
    Some(Preset::Linen),
    Some(Preset::Wool),
    Some(Preset::Canvas),
    Some(Preset::PineFloorboards),
    Some(Preset::BrushedSteel),
    Some(Preset::Rust),
];

impl TextureRecipe {
    /// Stable numeric code for cross-FFI procedural bake requests.
    pub const fn code(self) -> u32 {
        self as u32
    }

    /// Converts a numeric code from [`Self::code`] back into a [`TextureRecipe`].
    pub const fn from_code(code: u32) -> Option<TextureRecipe> {
        if (code as usize) < RECIPE_ALL.len() {
            Some(RECIPE_ALL[code as usize])
        } else {
            None
        }
    }

    /// Canonical key string for this procedural recipe.
    pub const fn key_name(self) -> &'static str {
        RECIPE_KEYS[self as usize]
    }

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
        let key = find_material(id).ok()?.texture?;
        Self::from_key(key)
    }

    /// Resolves a `simbiguity-texture` recipe key (e.g. `"oak"`, `"plaster"`).
    pub fn from_key(key: &str) -> Option<TextureRecipe> {
        if let Some(i) = RECIPE_KEYS.iter().position(|&k| k == key) {
            return Some(RECIPE_ALL[i]);
        }
        match key {
            "pine floorboards" => Some(TextureRecipe::PineFloorboards),
            "damask wallpaper" => Some(TextureRecipe::Damask),
            "tarnished brass" | "aged brass" => Some(TextureRecipe::TarnishedBrass),
            "wool-carpet" => Some(TextureRecipe::Wool),
            "primed-canvas" => Some(TextureRecipe::Canvas),
            "brushed steel" => Some(TextureRecipe::BrushedSteel),
            _ => None,
        }
    }

    /// Bakes this recipe at `size × size` texels from `seed`.
    pub fn bake(self, seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
        match RECIPE_PRESETS[self as usize] {
            Some(p) => p.bake(seed, size),
            None => wood(&Species::PINE, seed, size),
        }
    }
}
