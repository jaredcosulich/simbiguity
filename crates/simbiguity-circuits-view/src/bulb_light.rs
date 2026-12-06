//! A circuit bulb as a real light source.
//!
//! The circuit solver says how many watts each bulb absorbs. A tungsten
//! filament turns that power into visible light at a known rate (its
//! luminous efficacy), so the bulb's flux in lumens follows directly, and
//! the renderer lights the board with it using the inverse-square law.

use simbiguity_math::Vec3;
use simbiguity_render::LightSource;

use crate::look::TUNGSTEN_LIGHT;

/// Luminous efficacy of a small tungsten filament bulb, lumens per watt.
/// Incandescent lamps turn only about 2 % of their power into visible
/// light; tabulated efficacies run from about 12 lm/W for a 40 W lamp to
/// 17.5 lm/W for a 100 W one (Wikipedia, "Luminous efficacy", table of
/// light sources). 15 lm/W is a fair middle value.
pub const TUNGSTEN_LUMENS_PER_WATT: f64 = 15.0;

/// How far a bulb's light reaches before the renderer's smooth window
/// fades it out, metres. The whole board fits well inside it.
pub const BULB_RANGE: f64 = 8.0;

/// The light a bulb gives when it absorbs `watts`:
/// `Φ = P × 15 lm/W`. The demo's 12 V / 6 W bulb makes 90 lm at full
/// brightness, about a tenth of a 60 W household lamp. No power, no light.
pub fn bulb_lumens(watts: f64) -> f64 {
    watts.max(0.0) * TUNGSTEN_LUMENS_PER_WATT
}

/// The point light a bulb at `position` puts into the scene when it
/// absorbs `watts`, or `None` when it gives no light: a blown filament
/// carries no current, and an unpowered bulb is dark.
pub fn bulb_light(position: Vec3, watts: f64, blown: bool) -> Option<LightSource> {
    let lumens = if blown { 0.0 } else { bulb_lumens(watts) };
    (lumens > 0.0).then_some(LightSource::Point {
        position,
        lumens,
        range: BULB_RANGE,
        color: TUNGSTEN_LIGHT,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 6 W bulb at 15 lm/W gives 6 × 15 = 90 lumens, about a tenth of a
    /// 60 W household lamp.
    #[test]
    fn six_watt_bulb_makes_ninety_lumens() {
        assert!((bulb_lumens(6.0) - 90.0).abs() < 1e-12);
    }

    /// A bulb cannot give light back by absorbing negative power (a solver
    /// rounding error), so negative watts mean zero lumens.
    #[test]
    fn negative_power_gives_no_light() {
        assert_eq!(bulb_lumens(-1.0), 0.0);
        assert_eq!(bulb_lumens(0.0), 0.0);
    }

    /// A lit 6 W bulb becomes a 90 lm warm point light exactly where its
    /// glass sits, so the board brightens around it.
    #[test]
    fn lit_bulb_becomes_a_point_light_at_its_glass() {
        let at = Vec3::new(1.0, 0.5, -2.0);
        match bulb_light(at, 6.0, false) {
            Some(LightSource::Point {
                position,
                lumens,
                range,
                color,
            }) => {
                assert_eq!(position, at);
                assert!((lumens - 90.0).abs() < 1e-12);
                assert_eq!(range, BULB_RANGE);
                assert_eq!(color, TUNGSTEN_LIGHT);
            }
            other => panic!("expected a point light, got {other:?}"),
        }
    }

    /// A blown bulb gives no light even if the solver still reports power
    /// for it: the filament is broken.
    #[test]
    fn blown_bulb_gives_no_light() {
        assert_eq!(bulb_light(Vec3::ZERO, 6.0, true), None);
    }

    /// With the switch open no current flows, the bulb absorbs 0 W and
    /// adds no light to the scene (rather than a zero-lumen light that
    /// would still use one of the eight slots).
    #[test]
    fn unpowered_bulb_adds_no_light() {
        assert_eq!(bulb_light(Vec3::ZERO, 0.0, false), None);
    }
}
