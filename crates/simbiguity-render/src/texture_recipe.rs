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

impl TextureRecipe {
    /// Stable numeric code for cross-FFI procedural bake requests.
    pub const fn code(self) -> u32 {
        match self {
            TextureRecipe::Oak => 0,
            TextureRecipe::Pine => 1,
            TextureRecipe::Walnut => 2,
            TextureRecipe::Floorboards => 3,
            TextureRecipe::Plaster => 4,
            TextureRecipe::Damask => 5,
            TextureRecipe::Brass => 6,
            TextureRecipe::TarnishedBrass => 7,
            TextureRecipe::Marble => 8,
            TextureRecipe::Granite => 9,
            TextureRecipe::Slate => 10,
            TextureRecipe::Leather => 11,
            TextureRecipe::Linen => 12,
            TextureRecipe::Wool => 13,
            TextureRecipe::Canvas => 14,
            TextureRecipe::PineFloorboards => 15,
            TextureRecipe::BrushedSteel => 16,
            TextureRecipe::Rust => 17,
        }
    }

    /// Converts a numeric code from [`Self::code`] back into a [`TextureRecipe`].
    pub const fn from_code(code: u32) -> Option<TextureRecipe> {
        match code {
            0 => Some(TextureRecipe::Oak),
            1 => Some(TextureRecipe::Pine),
            2 => Some(TextureRecipe::Walnut),
            3 => Some(TextureRecipe::Floorboards),
            4 => Some(TextureRecipe::Plaster),
            5 => Some(TextureRecipe::Damask),
            6 => Some(TextureRecipe::Brass),
            7 => Some(TextureRecipe::TarnishedBrass),
            8 => Some(TextureRecipe::Marble),
            9 => Some(TextureRecipe::Granite),
            10 => Some(TextureRecipe::Slate),
            11 => Some(TextureRecipe::Leather),
            12 => Some(TextureRecipe::Linen),
            13 => Some(TextureRecipe::Wool),
            14 => Some(TextureRecipe::Canvas),
            15 => Some(TextureRecipe::PineFloorboards),
            16 => Some(TextureRecipe::BrushedSteel),
            17 => Some(TextureRecipe::Rust),
            _ => None,
        }
    }

    /// Canonical key string for this procedural recipe.
    pub const fn key_name(self) -> &'static str {
        match self {
            TextureRecipe::Oak => "oak",
            TextureRecipe::Pine => "pine",
            TextureRecipe::Walnut => "walnut",
            TextureRecipe::Floorboards => "floorboards",
            TextureRecipe::Plaster => "plaster",
            TextureRecipe::Damask => "damask",
            TextureRecipe::Brass => "brass",
            TextureRecipe::TarnishedBrass => "tarnished-brass",
            TextureRecipe::Marble => "marble",
            TextureRecipe::Granite => "granite",
            TextureRecipe::Slate => "slate",
            TextureRecipe::Leather => "leather",
            TextureRecipe::Linen => "linen",
            TextureRecipe::Wool => "wool",
            TextureRecipe::Canvas => "canvas",
            TextureRecipe::PineFloorboards => "pine-floorboards",
            TextureRecipe::BrushedSteel => "brushed-steel",
            TextureRecipe::Rust => "rust",
        }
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
