//! The material library by name: every generator behind one enum, so a
//! demo or a bridge can ask for "walnut" by number.

use crate::maps::MaterialMaps;
use crate::{metal, plaster, wallpaper, wood, TextureError};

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
}

impl Preset {
    /// Every preset, in id order.
    pub const ALL: [Preset; 7] = [
        Preset::Oak,
        Preset::Walnut,
        Preset::Floorboards,
        Preset::Plaster,
        Preset::Damask,
        Preset::Brass,
        Preset::TarnishedBrass,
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
        }
    }

    /// Bakes the preset at `size × size` from `seed`.
    pub fn bake(self, seed: u64, size: u32) -> Result<MaterialMaps, TextureError> {
        match self {
            Preset::Oak => wood::wood(&wood::Species::OAK, seed, size),
            Preset::Walnut => wood::wood(&wood::Species::WALNUT, seed, size),
            Preset::Floorboards => wood::floorboards(seed, size),
            Preset::Plaster => plaster::plaster(seed, size),
            Preset::Damask => wallpaper::damask(seed, size),
            Preset::Brass => metal::brass(seed, size, 0.0),
            Preset::TarnishedBrass => metal::brass(seed, size, 0.85),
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
        assert_eq!(Preset::from_id(7), None);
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

    /// Asking for an impossible size is an error, not a crash.
    #[test]
    fn bad_size_is_an_error() {
        assert!(matches!(
            Preset::Oak.bake(1, 0),
            Err(TextureError::BadSize { .. })
        ));
    }
}
