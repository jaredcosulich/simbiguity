//! The material library by name: every generator behind one enum, so a
//! demo or a bridge can ask for "walnut" by number.

use crate::maps::MaterialMaps;
use crate::{cloth, leather, metal, plaster, stone, wallpaper, wood, TextureError};

/// A ready-made material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Preset {
    /// European oak.
    Oak = 0,
    /// Black walnut.
    Walnut = 1,
    /// Worn oak floorboards.
    Floorboards = 2,
    /// Lime plaster.
    Plaster = 3,
    /// Green and gold damask wallpaper.
    Damask = 4,
    /// Freshly polished brass.
    Brass = 5,
    /// Brass after a century of tarnish.
    TarnishedBrass = 6,
    /// Carrara marble tiles with recessed mortar grout.
    Marble = 7,
    /// Speckled granite tiles with recessed mortar grout.
    Granite = 8,
    /// Riven blue-grey slate.
    Slate = 9,
    /// Full-grain vegetable-tanned saddle leather.
    Leather = 10,
    /// Plain-weave natural flax linen.
    Linen = 11,
    /// Directional brushed steel.
    BrushedSteel = 12,
    /// Flaking iron-oxide rust.
    Rust = 13,
    /// Photograph-calibrated woven wool.
    Wool = 14,
    /// Photograph-calibrated primed artist's canvas.
    Canvas = 15,
    /// Photograph-calibrated worn pine floorboards.
    PineFloorboards = 16,
}

impl Preset {
    /// Every preset, in id order.
    pub const ALL: [Preset; 17] = [
        Preset::Oak,
        Preset::Walnut,
        Preset::Floorboards,
        Preset::Plaster,
        Preset::Damask,
        Preset::Brass,
        Preset::TarnishedBrass,
        Preset::Marble,
        Preset::Granite,
        Preset::Slate,
        Preset::Leather,
        Preset::Linen,
        Preset::BrushedSteel,
        Preset::Rust,
        Preset::Wool,
        Preset::Canvas,
        Preset::PineFloorboards,
    ];

    /// The preset with id `id`, if there is one.
    pub fn from_id(id: u32) -> Option<Preset> {
        Preset::ALL.get(id as usize).copied()
    }

    /// A human name.
    pub fn name(self) -> &'static str {
        match self {
            Preset::Oak => "oak",
            Preset::Walnut => "walnut",
            Preset::Floorboards => "floorboards",
            Preset::Plaster => "plaster",
            Preset::Damask => "damask wallpaper",
            Preset::Brass => "brass",
            Preset::TarnishedBrass => "tarnished brass",
            Preset::Marble => "marble",
            Preset::Granite => "granite",
            Preset::Slate => "slate",
            Preset::Leather => "leather",
            Preset::Linen => "linen",
            Preset::BrushedSteel => "brushed steel",
            Preset::Rust => "rust",
            Preset::Wool => "wool",
            Preset::Canvas => "canvas",
            Preset::PineFloorboards => "pine floorboards",
        }
    }

    /// Bakes the preset at `size × size` from `seed`.
    pub fn bake(self, seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
        match self {
            Preset::Oak => wood::wood_with(&crate::calibrated::OAK_PARAMS, seed, size),
            Preset::Walnut => wood::wood_with(&crate::calibrated::WALNUT_PARAMS, seed, size),
            Preset::Floorboards => wood::floorboards(seed, size),
            Preset::Plaster => plaster::plaster(seed, size),
            Preset::Damask => wallpaper::damask(seed, size),
            Preset::Brass => metal::brass(seed, size, 0.0),
            Preset::TarnishedBrass => {
                metal::brass_with(&crate::calibrated::AGED_BRASS_PARAMS, seed, size)
            }
            Preset::Marble => stone::marble(seed, size),
            Preset::Granite => stone::granite(seed, size),
            Preset::Slate => stone::slate(seed, size),
            Preset::Leather => leather::leather(seed, size),
            Preset::Linen => cloth::linen(seed, size),
            Preset::BrushedSteel => metal::brushed_steel(seed, size),
            Preset::Rust => metal::rust(seed, size),
            Preset::Wool => cloth::wool(seed, size),
            Preset::Canvas => cloth::canvas(seed, size),
            Preset::PineFloorboards => wood::pine_floorboards(seed, size),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The id a bridge sends picks the preset at that position; ids past
    /// the end pick nothing instead of panicking.
    #[test]
    fn preset_ids_round_trip() {
        for (i, p) in Preset::ALL.iter().enumerate() {
            assert_eq!(Preset::from_id(i as u32), Some(*p));
            assert_eq!(*p as u32, i as u32);
        }
        assert_eq!(Preset::from_id(Preset::ALL.len() as u32), None);
    }

    /// Bake every preset twice from the same seed and the pixel hashes
    /// match (the plan's `same_seed_same_pixels` acceptance value: 1 =
    /// identical). A different seed gives a different texture.
    #[test]
    fn same_seed_same_pixels() {
        for p in Preset::ALL {
            let a = p.bake(9, 32).map(|m| m.hash());
            let b = p.bake(9, 32).map(|m| m.hash());
            let c = p.bake(10, 32).map(|m| m.hash());
            assert!(a.is_ok());
            let identical = u32::from(a == b);
            assert_eq!(identical, 1, "{}", p.name());
            assert_ne!(a, c, "{}", p.name());
        }
    }

    /// Every preset has its own name, for labels.
    #[test]
    fn preset_names_are_distinct() {
        for (i, a) in Preset::ALL.iter().enumerate() {
            for b in &Preset::ALL[i + 1..] {
                assert_ne!(a.name(), b.name());
            }
        }
    }

    /// Acceptance value (`textures_deterministic_for_seed`): baking every
    /// preset twice with the same seed yields zero differing bytes across all
    /// five output maps (albedo, metal_rough, normal, height, ao).
    #[test]
    fn textures_deterministic_for_seed() {
        let mut diff_bytes = 0usize;
        for p in Preset::ALL {
            let (Ok(a), Ok(b)) = (p.bake(42, 32), p.bake(42, 32)) else {
                panic!("bake failed for {}", p.name())
            };
            for (ia, ib) in [
                (&a.albedo, &b.albedo),
                (&a.metal_rough, &b.metal_rough),
                (&a.normal, &b.normal),
                (&a.height, &b.height),
                (&a.ao, &b.ao),
            ] {
                diff_bytes += ia
                    .pixels
                    .iter()
                    .zip(&ib.pixels)
                    .filter(|(x, y)| x != y)
                    .count();
            }
            assert_eq!(a.height_range.to_bits(), b.height_range.to_bits());
        }
        assert_eq!(diff_bytes, 0);
    }

    /// Asking for an impossible size is an error, not a crash.
    #[test]
    fn bad_size_is_an_error() {
        assert!(matches!(
            Preset::Oak.bake(1, 0),
            Err(TextureError::BadSize { .. })
        ));
    }
}
