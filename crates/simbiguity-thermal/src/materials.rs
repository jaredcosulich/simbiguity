//! Thermal links and masses built from the shared material catalog.
//!
//! This crate keeps no table of its own: conductivity, specific heat,
//! density and emissivity all come from `simbiguity-materials`, where each
//! number names its source. These helpers turn "a 20 cm brick wall of
//! 10 m²" or "a kilogram of water" into the conductances and heat
//! capacities a [`crate::ThermalNetwork`] needs.

use simbiguity_materials::find;

use crate::error::{in_range, ThermalError};
use crate::network::LinkKind;

/// A typical heat-transfer coefficient for still air against a wall or a
/// cup, W/(m²·K). Free convection in gases spans roughly 2–25 W/(m²·K)
/// (Incropera, *Fundamentals of Heat and Mass Transfer*, 7th ed., Table 1.1);
/// 10 is a common middle value for indoor surfaces.
pub const STILL_AIR_CONVECTION: f64 = 10.0;

/// A slab of the catalog material `id` with face `area` m² and `thickness` m,
/// as a conduction link (`G = k·A/L`, with `k` from the catalog).
pub fn wall(id: &str, area: f64, thickness: f64) -> Result<LinkKind, ThermalError> {
    let m = find(id)?;
    Ok(LinkKind::Conduction {
        conductivity: m.heat.conductivity.value,
        area: in_range(area, 0.0, f64::MAX, "area")?,
        thickness: in_range(thickness, f64::MIN_POSITIVE, f64::MAX, "thickness")?,
    })
}

/// The heat capacity `m·c` in J/K of `mass` kg of the catalog material `id`:
/// the joules needed to warm it by one kelvin.
pub fn heat_capacity(id: &str, mass: f64) -> Result<f64, ThermalError> {
    let m = find(id)?;
    Ok(in_range(mass, 0.0, f64::MAX, "mass")? * m.heat.specific_heat.value)
}

/// The heat capacity `ρ·V·c` in J/K of `volume` m³ of the catalog material
/// `id` (the air in a room, a brick wall).
pub fn heat_capacity_of_volume(id: &str, volume: f64) -> Result<f64, ThermalError> {
    let m = find(id)?;
    let volume = in_range(volume, 0.0, f64::MAX, "volume")?;
    Ok(m.mechanics.density.value * volume * m.heat.specific_heat.value)
}

/// A surface of the catalog material `id` and `area` m² radiating to large
/// surroundings, as a radiation link with the catalog emissivity. Fails for
/// a material with no emissivity data (air does not have a surface).
pub fn radiating_surface(id: &str, area: f64) -> Result<LinkKind, ThermalError> {
    let m = find(id)?;
    let emissivity = m
        .heat
        .emissivity
        .ok_or(simbiguity_materials::MaterialError::NoData("emissivity"))?
        .value;
    Ok(LinkKind::Radiation {
        emissivity,
        area: in_range(area, 0.0, f64::MAX, "area")?,
    })
}

/// A surface of `area` m² in still indoor air, as a convection link using
/// [`STILL_AIR_CONVECTION`].
pub fn still_air(area: f64) -> Result<LinkKind, ThermalError> {
    Ok(LinkKind::Convection {
        coefficient: STILL_AIR_CONVECTION,
        area: in_range(area, 0.0, f64::MAX, "area")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_materials::MaterialError;

    /// A 20 cm brick wall of 10 m² takes brick's conductivity from the
    /// catalog (0.72 W/(m·K)), so its conductance is k·A/L = 0.72 × 10 /
    /// 0.2 = 36 W/K: 720 W for every 20 K across it.
    #[test]
    fn brick_wall_takes_its_conductivity_from_the_catalog() {
        let g = wall("brick", 10.0, 0.2).unwrap().conductance(0.0, 0.0);
        assert!((g - 36.0).abs() < 1e-9);
    }

    /// A wall needs a real material and a positive thickness.
    #[test]
    fn wall_refuses_unknown_material_and_zero_thickness() {
        assert!(matches!(
            wall("unobtainium", 1.0, 0.1),
            Err(ThermalError::Material(_))
        ));
        assert_eq!(
            wall("brick", 1.0, 0.0),
            Err(ThermalError::InvalidParameter("thickness"))
        );
    }

    /// Heat capacity is mass × specific heat: a quarter litre of water
    /// (0.25 kg × 4182 J/(kg·K)) needs 1045.5 J to warm by one kelvin.
    #[test]
    fn heat_capacity_of_a_cup_of_water() {
        assert!((heat_capacity("water", 0.25).unwrap() - 1045.5).abs() < 1e-9);
        assert_eq!(
            heat_capacity("water", -1.0),
            Err(ThermalError::InvalidParameter("mass"))
        );
    }

    /// By volume it is density × volume × specific heat: the 40 m³ of air
    /// in a small room (1.204 kg/m³, 1005 J/(kg·K)) holds about 48.4 kJ/K,
    /// less than twelve litres of water.
    #[test]
    fn heat_capacity_of_the_air_in_a_room() {
        let c = heat_capacity_of_volume("air", 40.0).unwrap();
        assert!((c - 1.204 * 40.0 * 1005.0).abs() < 1e-6);
        assert_eq!(
            heat_capacity_of_volume("air", f64::NAN),
            Err(ThermalError::InvalidParameter("volume"))
        );
    }

    /// A radiating surface takes its emissivity from the catalog (brick
    /// 0.93); air has no surface, so it has no emissivity and is refused.
    #[test]
    fn radiating_surface_uses_catalog_emissivity() {
        assert_eq!(
            radiating_surface("brick", 2.0),
            Ok(LinkKind::Radiation {
                emissivity: 0.93,
                area: 2.0
            })
        );
        assert_eq!(
            radiating_surface("air", 1.0),
            Err(ThermalError::Material(MaterialError::NoData("emissivity")))
        );
    }

    /// Still indoor air gives h·A with h = 10 W/(m²·K): half a square metre
    /// is a 5 W/K link. A negative area is refused.
    #[test]
    fn still_air_is_ten_watts_per_square_metre_kelvin() {
        let g = still_air(0.5).unwrap().conductance(0.0, 0.0);
        assert!((g - 5.0).abs() < 1e-12);
        assert_eq!(still_air(-1.0), Err(ThermalError::InvalidParameter("area")));
    }
}
