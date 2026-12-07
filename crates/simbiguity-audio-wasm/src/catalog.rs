//! Which catalog materials the demo offers, and the few numbers the catalog
//! does not have yet.

use std::vec::Vec;

/// The material the shared wall is built of.
pub const WALL: &str = "brick";
/// The material of the door in it.
pub const DOOR: &str = "oak";

/// How stiffly a floor covering pushes back on a dropped object, N/m.
///
/// These are estimates, chosen so a 1 kg book's contact lasts about 1 ms on
/// a hard floor and about 4 ms on carpet, in line with the 15–30 dB impact
/// improvement soft coverings give in ISO 717-2 tests. The catalog has no
/// stiffness column yet, so the bridge keeps these two numbers.
pub fn floor_stiffness(id: &str) -> f64 {
    match id {
        "wool-carpet" | "cotton" | "linen" | "soil" => 6.0e5,
        "rubber" => 2.0e6,
        _ => 1.0e7,
    }
}

/// Every catalog material a surface can be made of (it has absorption data).
pub fn materials() -> Vec<&'static str> {
    simbiguity_materials::all()
        .iter()
        .filter(|m| m.sound.absorption.is_some())
        .map(|m| m.id)
        .collect()
}

/// The index of material `id` in [`materials`] (0 if missing).
pub fn material_index(id: &str) -> usize {
    materials().iter().position(|m| *m == id).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The demo's pickers list only materials with sound absorption data:
    /// brick, oak and wool carpet are there; air (not a surface) is not.
    #[test]
    fn materials_lists_only_surfaces_with_sound_data() {
        let ids = materials();
        for id in ["brick", "oak", "wool-carpet", "slate", "lime-plaster"] {
            assert!(ids.contains(&id), "{id} missing");
        }
        assert!(!ids.contains(&"air"));
    }

    /// `material_index` finds a material's place in the list, and falls back
    /// to the first entry for an unknown id rather than failing.
    #[test]
    fn material_index_finds_ids_and_falls_back_to_zero() {
        let ids = materials();
        assert_eq!(ids[material_index("oak")], "oak");
        assert_eq!(material_index("unobtainium"), 0);
    }

    /// Carpet gives way far more than oak under a dropped book, so its
    /// stiffness is lower; anything unlisted counts as a hard floor.
    #[test]
    fn carpet_is_softer_than_a_hard_floor() {
        assert!(floor_stiffness("wool-carpet") < floor_stiffness("rubber"));
        assert!(floor_stiffness("rubber") < floor_stiffness("oak"));
        assert_eq!(floor_stiffness("slate"), 1.0e7);
    }
}
