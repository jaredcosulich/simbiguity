//! Ready-made flame scenes for demos and lessons.
//!
//! - [`candle_evening`]: a 10 cm paraffin candle burning down through an
//!   evening, a candle as a clock.
//! - [`candle_by_door`]: a candle on a table near a door; open the door and
//!   the draught arrives, bending the flame and making it gutter.
//! - [`oil_lamp`]: a paraffin oil lamp whose wick can be turned up and
//!   down: brighter, hotter, burning faster.
//!
//! The door's draught here is a stand-in for the fluids engine: when the
//! door opens, the air at the candle speeds up toward
//! [`DOOR_DRAUGHT`] over [`DRAUGHT_TIME`]. A program with
//! `simbiguity-fluids` would read the air velocity at the flame instead.

use simbiguity_core::Seconds;
use simbiguity_math::float::exp;

use crate::error::ChemistryError;
use crate::flames::{Flame, LAMP_OIL, PARAFFIN_DENSITY, PARAFFIN_WAX};

/// Air speed at the candle once the door is open, m/s: a gentle indoor
/// draught (doorway flows run at 0.2–1 m/s).
pub const DOOR_DRAUGHT: f64 = 0.5;

/// How long the draught takes to build or die away, s.
pub const DRAUGHT_TIME: f64 = 2.0;

/// The candle's diameter, m (a common household candle).
pub const CANDLE_DIAMETER: f64 = 0.022;

/// The seed every scene's gusts are drawn from.
pub const SCENE_SEED: u64 = 1861;

/// Air moving past the flame because of a door.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Door {
    /// Whether it is open.
    pub open: bool,
    /// The air speed at the flame now, m/s.
    pub air_speed: f64,
}

impl Door {
    /// The air closes on its target (the draught when open, still when
    /// shut) by `1 − e^(−dt/τ)`, exactly for any step.
    pub fn advance(&mut self, dt: f64) {
        let target = if self.open { DOOR_DRAUGHT } else { 0.0 };
        self.air_speed = target + (self.air_speed - target) * exp(-dt / DRAUGHT_TIME);
    }
}

/// A flame, the step it is run at, and a door if there is one.
#[derive(Debug, Clone, PartialEq)]
pub struct FlameScene {
    /// The flame.
    pub flame: Flame,
    /// The fixed step, s.
    pub step: f64,
    /// The door, if the scene has one.
    pub door: Option<Door>,
}

impl FlameScene {
    /// Simulated time since the start, s.
    pub fn time(&self) -> f64 {
        use simbiguity_core::Simulation;
        self.flame.state().time
    }

    /// Opens (`true`) or shuts the door; nothing if there is no door.
    pub fn set_door(&mut self, open: bool) {
        if let Some(door) = &mut self.door {
            door.open = open;
        }
    }

    /// Whether the door is open, or `None` without a door.
    pub fn door_open(&self) -> Option<bool> {
        self.door.map(|d| d.open)
    }

    /// Turns the wick up or down, 0.1–1.
    pub fn set_setting(&mut self, setting: f64) -> Result<(), ChemistryError> {
        self.flame.set_setting(setting)
    }

    /// One fixed step: the door's air moves on and is passed to the flame,
    /// then the flame burns.
    pub fn try_step(&mut self) -> Result<(), ChemistryError> {
        if let Some(door) = &mut self.door {
            door.advance(self.step);
            self.flame.set_air_speed(door.air_speed)?;
        }
        self.flame.try_step(Seconds(self.step))
    }
}

/// The candle both candle scenes use: a fresh 10 cm, 22 mm paraffin candle
/// (about 34 g of wax), its gusts drawn from [`SCENE_SEED`].
pub fn household_candle() -> Result<Flame, ChemistryError> {
    Flame::candle(
        PARAFFIN_WAX,
        0.10,
        CANDLE_DIAMETER,
        PARAFFIN_DENSITY,
        SCENE_SEED,
    )
}

/// A 10 cm, 22 mm paraffin candle, stepped once a second: it burns about
/// 6.9 g an hour and lasts about five hours.
pub fn candle_evening() -> Result<FlameScene, ChemistryError> {
    Ok(FlameScene {
        flame: household_candle()?,
        step: 1.0,
        door: None,
    })
}

/// A candle near a shut door, stepped 200 times a second so its 10 Hz
/// flicker is seen.
pub fn candle_by_door() -> Result<FlameScene, ChemistryError> {
    Ok(FlameScene {
        flame: household_candle()?,
        step: 0.005,
        door: Some(Door {
            open: false,
            air_speed: 0.0,
        }),
    })
}

/// An oil lamp holding 250 g of paraffin, wick at 60 %, stepped 200 times a
/// second.
pub fn oil_lamp() -> Result<FlameScene, ChemistryError> {
    let mut flame = Flame::new(LAMP_OIL, 0.25, SCENE_SEED)?;
    flame.set_setting(0.6)?;
    Ok(FlameScene {
        flame,
        step: 0.005,
        door: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::Simulation;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    /// The household candle is 10 cm of 22 mm paraffin: 900 × π × 0.011² ×
    /// 0.1 ≈ 34.2 g of wax, and 10 cm of candle left.
    #[test]
    fn household_candle_holds_34_grams() {
        let c = household_candle().unwrap();
        assert!(close(c.state().fuel_left, 0.0342, 1e-4));
        assert!(close(c.candle_length().unwrap(), 0.10, 1e-12));
    }

    /// A candle is a clock: 34.2 g at 6.86 g an hour lasts very nearly five
    /// hours, then goes out.
    #[test]
    fn the_evening_candle_lasts_about_five_hours() {
        let mut s = candle_evening().unwrap();
        while s.flame.state().lit && s.time() < 8.0 * 3600.0 {
            s.try_step().unwrap();
        }
        let hours = s.time() / 3600.0;
        assert!(close(hours, 4.99, 0.05), "{hours}");
        assert_eq!(s.flame.state().heat_output, 0.0);
    }

    /// Opening the door brings the draught up over a few seconds
    /// (1 − e^(−t/2 s)): after 2 s it is 63 % of 0.5 m/s, and shutting it
    /// lets the air settle again. A scene without a door ignores the call.
    #[test]
    fn the_door_draught_builds_and_dies_away() {
        let mut s = candle_by_door().unwrap();
        assert_eq!(s.door_open(), Some(false));
        s.set_door(true);
        for _ in 0..400 {
            s.try_step().unwrap();
        }
        let u = s.door.unwrap().air_speed;
        assert!(
            close(u, DOOR_DRAUGHT * (1.0 - (-1.0f64).exp()), 1e-3),
            "{u}"
        );
        assert_eq!(s.flame.air_speed(), u);
        s.set_door(false);
        for _ in 0..4000 {
            s.try_step().unwrap();
        }
        assert!(s.door.unwrap().air_speed < 0.01);
        let mut lamp = oil_lamp().unwrap();
        lamp.set_door(true);
        assert_eq!(lamp.door_open(), None);
    }

    /// The door's air approaches its target exactly for any step: one big
    /// step of τ gives the same 63 % as many small ones.
    #[test]
    fn door_advance_is_exact_for_any_step() {
        let mut d = Door {
            open: true,
            air_speed: 0.0,
        };
        d.advance(DRAUGHT_TIME);
        assert!(close(
            d.air_speed,
            DOOR_DRAUGHT * (1.0 - (-1.0f64).exp()),
            1e-12
        ));
    }

    /// The lamp starts at 60 % wick; turning it to full raises its heat,
    /// and a wick below the lowest that burns is refused.
    #[test]
    fn the_lamp_wick_turns_up_and_down() {
        let mut lamp = oil_lamp().unwrap();
        assert_eq!(lamp.flame.setting(), 0.6);
        lamp.try_step().unwrap();
        let low = lamp.flame.state().heat_output;
        lamp.set_setting(1.0).unwrap();
        lamp.try_step().unwrap();
        assert!(lamp.flame.state().heat_output > low * 1.5);
        assert!(lamp.set_setting(0.0).is_err());
    }
}
