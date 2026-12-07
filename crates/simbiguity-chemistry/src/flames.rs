//! Flames: candles, oil lamps, gas jets and fires as sources of heat, light
//! and smoke.
//!
//! Before electricity every room was lit and warmed by flame. A flame is
//! several things at once, and this module keeps them together without
//! simulating combustion in detail:
//!
//! - **Heat.** Fuel burns at a rate `ṁ` (kg/s) and releases its heat of
//!   combustion `ΔH` (J/kg), so the flame gives `Q = ṁ·ΔH` watts. A
//!   paraffin-wax candle gives about 80 W, which means it burns
//!   80 / 42 000 000 kg/s ≈ 6.9 g of wax an hour.
//! - **Light.** Only a sliver of that heat comes out as visible light. A
//!   candle's luminous flux is about 4π ≈ 12.6 lumens (one candela in every
//!   direction: the candle is where the unit came from), so its *luminous
//!   efficacy* is 12.6 / 80 ≈ 0.16 lumens per watt. An electric LED gives
//!   about a thousand times more light per watt.
//! - **Colour.** The yellow of a flame is glowing soot, close to a black
//!   body at the flame's colour temperature: about 1900 K for a candle,
//!   much redder than the 2700 K of a tungsten bulb. Pass
//!   [`FlameState::colour_temperature`] to `simbiguity-colour`'s
//!   `blackbody_rgb` to get the colour.
//! - **Smoke and a plume.** A small share of the fuel leaves as soot, and
//!   the hot gas rises as a plume; [`Flame::plume_speed`] gives its speed
//!   above the flame for the fluids engine.
//! - **Burning down.** The fuel runs out: a candle shortens by a known
//!   length an hour (a candle is a clock), a lamp's reservoir empties.
//! - **Flicker and lean** come from [`crate::flicker`].
//!
//! A flame needs oxygen. Its burning rate is taken as proportional to the
//! oxygen in the air around it (a diffusion flame burns as fast as oxygen
//! reaches it), and below about 16 % oxygen — a candle under a jar — it
//! goes out.
//!
//! The engine knows nothing of the room. A program reads the air speed at
//! the flame from the fluids engine and passes it in with
//! [`FlameInput::AirSpeed`]; it reads back [`FlameState::heat_output`] for
//! the heat engine, [`FlameState::luminous_flux`] and the colour
//! temperature for the renderer, and the smoke rate and plume for the
//! fluids engine. Plain numbers, so the engines stay independent.

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float::powf;

use crate::error::{in_range, ChemistryError};
use crate::flicker::{Flicker, Look, Shape, GRAVITY, ROOM_KELVIN};

pub use crate::fuels::{
    Fuel, BEESWAX, COAL, COAL_GAS, FUELS, LAMP_OIL, OAK, PARAFFIN_DENSITY, PARAFFIN_WAX, TALLOW,
};

/// Oxygen in ordinary air, by volume.
pub const AIR_OXYGEN: f64 = 0.2095;

/// The share of a flame's heat carried away by the rising gas; the rest
/// leaves as radiation. About 0.7 for small, sooty flames (SFPE Handbook).
pub const CONVECTIVE_FRACTION: f64 = 0.7;

/// Density of room air at 20 °C, kg/m³.
pub const AIR_DENSITY: f64 = 1.204;

/// Specific heat of air, J/(kg·K).
pub const AIR_SPECIFIC_HEAT: f64 = 1005.0;

/// Heskestad's coefficient for the speed up the middle of a fire plume:
/// `w = 3.4 · B^⅓ · z^−⅓`.
pub const PLUME_COEFFICIENT: f64 = 3.4;

/// How much a wick that has grown too long speeds the burning: the rate is
/// multiplied by `1 + excess / WICK_SCALE`, so a centimetre of untrimmed
/// wick doubles it.
pub const WICK_SCALE: f64 = 0.01;

/// How much a long wick makes the flame smoke: soot is multiplied, and
/// light divided, by `1 + excess / SOOT_SCALE`. Half a centimetre of
/// untrimmed wick doubles the smoke and halves the light.
pub const SOOT_SCALE: f64 = 0.005;

/// Everything an observer can read about a flame, refreshed every step.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FlameState {
    /// Simulated time since it was made, s.
    pub time: f64,
    /// Whether it is burning.
    pub lit: bool,
    /// Fuel left, kg.
    pub fuel_left: f64,
    /// How far the wick has grown beyond its proper length, m.
    pub wick_excess: f64,
    /// Fuel burning now, kg/s.
    pub burn_rate: f64,
    /// Heat given off, W.
    pub heat_output: f64,
    /// Visible light given off, lm.
    pub luminous_flux: f64,
    /// Colour temperature of that light, K.
    pub colour_temperature: f64,
    /// Soot given off, kg/s.
    pub smoke_rate: f64,
    /// Lean from upright, radians (positive downwind).
    pub lean: f64,
    /// Tip of the flame relative to the wick, m: `[sideways, up]`.
    pub tip: [f64; 2],
    /// The error from the last refused [`Simulation::apply`], if any.
    pub last_error: Option<ChemistryError>,
}

/// Something done to a flame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FlameInput {
    /// The air moving past it, m/s (signed; from the fluids engine).
    AirSpeed(f64),
    /// The oxygen fraction of the air around it (0.2095 in fresh air).
    Oxygen(f64),
    /// The wick or gas tap, 0 (lowest that burns) to 1 (full).
    Setting(f64),
    /// Trim the wick back to its proper length.
    Snuff,
    /// Light it (if there is fuel left).
    Light,
    /// Put it out.
    PutOut,
}

/// One flame: a fuel, how much of it is left, and its flicker.
#[derive(Debug, Clone, PartialEq)]
pub struct Flame {
    fuel: Fuel,
    /// Kilograms of fuel per metre of candle, for burn-down height; zero
    /// when the fuel is not a column (a lamp reservoir, a grate).
    mass_per_length: f64,
    air_speed: f64,
    oxygen: f64,
    setting: f64,
    flicker: Flicker,
    state: FlameState,
}

/// The lowest wick setting, as a share of full, that still burns.
pub const MIN_SETTING: f64 = 0.1;

impl Flame {
    /// A lit flame of `fuel` with `fuel_kg` of it to burn, its gusts drawn
    /// from `seed`.
    pub fn new(fuel: Fuel, fuel_kg: f64, seed: u64) -> Result<Flame, ChemistryError> {
        let fuel_kg = in_range(fuel_kg, 0.0, 1.0e4, "fuel mass")?;
        let mut flame = Flame {
            fuel,
            mass_per_length: 0.0,
            air_speed: 0.0,
            oxygen: AIR_OXYGEN,
            setting: 1.0,
            flicker: Flicker::new(seed),
            state: FlameState {
                lit: fuel_kg > 0.0,
                fuel_left: fuel_kg,
                colour_temperature: fuel.colour_temperature,
                ..FlameState::default()
            },
        };
        flame.refresh(0.0, None);
        Ok(flame)
    }

    /// A candle `length` metres long and `diameter` metres across, of a
    /// fuel with density `density` kg/m³. A 22 mm paraffin candle 10 cm
    /// long holds about 34 g of wax: about five hours.
    pub fn candle(
        fuel: Fuel,
        length: f64,
        diameter: f64,
        density: f64,
        seed: u64,
    ) -> Result<Flame, ChemistryError> {
        let length = in_range(length, 0.0, 10.0, "candle length")?;
        let diameter = in_range(diameter, 1e-4, 1.0, "candle diameter")?;
        let density = in_range(density, 1.0, 1.0e4, "fuel density")?;
        let mass_per_length = mass_per_length(density, diameter);
        let mut flame = Flame::new(fuel, mass_per_length * length, seed)?;
        flame.mass_per_length = mass_per_length;
        Ok(flame)
    }

    /// The fuel.
    pub fn fuel(&self) -> &Fuel {
        &self.fuel
    }

    /// The wick or tap setting, 0.1–1.
    pub fn setting(&self) -> f64 {
        self.setting
    }

    /// The air speed last passed in, m/s.
    pub fn air_speed(&self) -> f64 {
        self.air_speed
    }

    /// The oxygen fraction last passed in.
    pub fn oxygen(&self) -> f64 {
        self.oxygen
    }

    /// How much candle is left, m, or `None` if this flame is not a candle.
    pub fn candle_length(&self) -> Option<f64> {
        (self.mass_per_length > 0.0).then(|| self.state.fuel_left / self.mass_per_length)
    }

    /// Sets the air speed at the flame, m/s.
    pub fn set_air_speed(&mut self, speed: f64) -> Result<(), ChemistryError> {
        self.air_speed = in_range(speed, -100.0, 100.0, "air speed")?;
        Ok(())
    }

    /// Sets the oxygen fraction of the air around the flame.
    pub fn set_oxygen(&mut self, fraction: f64) -> Result<(), ChemistryError> {
        self.oxygen = in_range(fraction, 0.0, 1.0, "oxygen fraction")?;
        Ok(())
    }

    /// Turns the wick up or down (or the gas tap): 0.1 (lowest that
    /// burns) to 1 (full). Heat, light and burning rate all scale with it.
    pub fn set_setting(&mut self, setting: f64) -> Result<(), ChemistryError> {
        self.setting = in_range(setting, MIN_SETTING, 1.0, "wick setting")?;
        Ok(())
    }

    /// Lights the flame, if there is fuel to burn.
    pub fn light(&mut self) {
        self.state.lit = self.state.fuel_left > 0.0;
    }

    /// Puts the flame out.
    pub fn put_out(&mut self) {
        self.state.lit = false;
    }

    /// Trims the wick back to its proper length.
    pub fn snuff(&mut self) {
        self.state.wick_excess = 0.0;
    }

    /// How fast the hot gas rises `height` metres above the flame, m/s, by
    /// Heskestad's plume law `w = 3.4·B^⅓·z^−⅓`, where the buoyancy flux
    /// `B = g·Q_c / (ρ·c_p·T)` comes from the convected heat `Q_c`. Half a
    /// metre above a candle the air rises at about half a metre a second.
    pub fn plume_speed(&self, height: f64) -> f64 {
        let b = self.buoyancy_flux();
        if b <= 0.0 || height <= 0.0 {
            return 0.0;
        }
        PLUME_COEFFICIENT * powf(b, 1.0 / 3.0) * powf(height, -1.0 / 3.0)
    }

    /// The plume's buoyancy flux, m⁴/s³: the convected heat as the
    /// fluids engine's buoyancy source.
    pub fn buoyancy_flux(&self) -> f64 {
        GRAVITY * CONVECTIVE_FRACTION * self.state.heat_output
            / (AIR_DENSITY * AIR_SPECIFIC_HEAT * ROOM_KELVIN)
    }

    /// Burns for `dt` seconds, refusing a negative or non-finite step.
    ///
    /// The burning rate is the fuel's usual rate × the setting × the
    /// oxygen relative to fresh air × `(1 + wick excess / 1 cm)` (a long
    /// wick makes a bigger flame). The flame goes out when the fuel is gone,
    /// the oxygen falls below the fuel's limit, or the draught it feels
    /// passes its blow-out speed.
    pub fn try_step(&mut self, dt: Seconds) -> Result<(), ChemistryError> {
        let dt = in_range(dt.get(), 0.0, 1.0e6, "time step")?;
        self.state.time += dt;
        if self.starved() {
            self.state.lit = false;
        }
        if !self.state.lit {
            self.refresh(0.0, None);
            return Ok(());
        }
        let rate = self.burning_rate();
        let burned = (rate * dt).min(self.state.fuel_left);
        self.state.fuel_left -= burned;
        self.state.wick_excess += self.fuel.wick_growth * dt;
        let shape = self.shape();
        let look = self
            .flicker
            .step(dt, self.air_speed * self.fuel.exposure, shape);
        if goes_out(
            self.state.fuel_left,
            look.felt_air,
            self.fuel.blow_out_speed,
        ) {
            self.state.lit = false;
            self.refresh(0.0, None);
            return Ok(());
        }
        let rate = if dt > 0.0 { burned / dt } else { rate };
        self.refresh(rate, Some(look));
        Ok(())
    }

    /// Whether the air around the flame holds too little oxygen for its
    /// fuel: a candle under a jar goes out near 16 %.
    fn starved(&self) -> bool {
        self.oxygen < self.fuel.limiting_oxygen
    }

    /// The burning rate now, kg/s: the fuel's usual rate × the setting ×
    /// the oxygen relative to fresh air × the long-wick factor.
    fn burning_rate(&self) -> f64 {
        self.fuel.burn_rate()
            * self.setting
            * (self.oxygen / AIR_OXYGEN)
            * wick_factor(self.state.wick_excess)
    }

    /// The few numbers about this flame the flicker needs; a turned-down
    /// wick makes a shorter flame.
    fn shape(&self) -> Shape {
        Shape {
            frequency: self.fuel.flicker_frequency(),
            height: self.fuel.flame_height * self.setting,
            kelvin: self.fuel.colour_temperature,
            blow_out_speed: self.fuel.blow_out_speed,
        }
    }

    /// How a lit flame looks before any step has been taken: upright,
    /// average brightness, its tip straight above the wick.
    fn steady_look(&self) -> Look {
        Look {
            brightness: 1.0,
            lean: 0.0,
            tip: [0.0, self.fuel.flame_height * self.setting],
            felt_air: 0.0,
        }
    }

    /// Recomputes the outputs from a burning rate and how the flame looks.
    fn refresh(&mut self, rate: f64, look: Option<Look>) {
        if !self.state.lit {
            darken(&mut self.state);
            return;
        }
        let rate = if look.is_none() {
            self.fuel.burn_rate() * self.setting
        } else {
            rate
        };
        let look = look.unwrap_or_else(|| self.steady_look());
        let s = &mut self.state;
        let sooty = soot_factor(s.wick_excess);
        s.burn_rate = rate;
        s.heat_output = rate * self.fuel.heat_of_combustion;
        s.luminous_flux = s.heat_output * self.fuel.luminous_efficacy * look.brightness / sooty;
        s.smoke_rate = rate * self.fuel.smoke_yield * sooty;
        s.colour_temperature = self.fuel.colour_temperature;
        s.lean = look.lean;
        s.tip = look.tip;
    }
}

impl Simulation for Flame {
    type State = FlameState;
    type Input = FlameInput;

    fn step(&mut self, dt: Seconds) {
        self.state.last_error = self.try_step(dt).err();
    }

    fn apply(&mut self, input: FlameInput) {
        let result = match input {
            FlameInput::AirSpeed(u) => self.set_air_speed(u),
            FlameInput::Oxygen(o) => self.set_oxygen(o),
            FlameInput::Setting(s) => self.set_setting(s),
            FlameInput::Snuff => {
                self.snuff();
                Ok(())
            }
            FlameInput::Light => {
                self.light();
                Ok(())
            }
            FlameInput::PutOut => {
                self.put_out();
                Ok(())
            }
        };
        self.state.last_error = result.err();
    }

    fn state(&self) -> &FlameState {
        &self.state
    }
}

impl Snapshot for Flame {
    type Snapshot = Flame;

    fn snapshot(&self) -> Flame {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Flame) {
        *self = snapshot.clone();
    }
}

/// Kilograms of fuel in each metre of a round candle `diameter` metres
/// across, of fuel `density` kg/m³: `ρ·π·r²`. A 22 mm paraffin candle
/// holds about 0.342 kg a metre, so 10 cm of it is 34 g of wax.
pub fn mass_per_length(density: f64, diameter: f64) -> f64 {
    let radius = diameter / 2.0;
    density * core::f64::consts::PI * radius * radius
}

/// How much faster a wick `excess` metres too long burns: `1 + excess /`
/// [`WICK_SCALE`]. A trimmed wick gives 1.
pub fn wick_factor(excess: f64) -> f64 {
    1.0 + excess / WICK_SCALE
}

/// How much smokier (and dimmer) a wick `excess` metres too long makes
/// the flame: `1 + excess /` [`SOOT_SCALE`].
pub fn soot_factor(excess: f64) -> f64 {
    1.0 + excess / SOOT_SCALE
}

/// Whether a burning flame goes out this step: its fuel is gone, or the
/// air it felt (gusts included, either way) is faster than `blow_out_speed`.
pub fn goes_out(fuel_left: f64, felt_air: f64, blow_out_speed: f64) -> bool {
    fuel_left <= 0.0 || felt_air.abs() > blow_out_speed
}

/// Zeroes everything an unlit flame would give: no heat, light, smoke or
/// lean. Fuel left, time and wick length stay as they are.
pub fn darken(state: &mut FlameState) {
    state.burn_rate = 0.0;
    state.heat_output = 0.0;
    state.luminous_flux = 0.0;
    state.smoke_rate = 0.0;
    state.lean = 0.0;
    state.tip = [0.0, 0.0];
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    fn candle() -> Flame {
        Flame::candle(PARAFFIN_WAX, 0.10, 0.022, PARAFFIN_DENSITY, 7).unwrap()
    }

    /// ρ·π·r² for a 22 mm paraffin candle: 900 × π × 0.011² ≈ 0.342 kg/m,
    /// so a 10 cm candle holds about 34 g of wax.
    #[test]
    fn mass_per_length_of_a_household_candle() {
        let m = mass_per_length(900.0, 0.022);
        assert!(close(m, 0.3421, 1e-4), "{m}");
        assert!(close(candle().state().fuel_left, 0.03421, 1e-5));
        assert_eq!(mass_per_length(900.0, 0.0), 0.0);
    }

    /// A trimmed wick burns at the usual rate; a centimetre too long
    /// doubles it, and half a centimetre doubles the soot.
    #[test]
    fn long_wicks_burn_faster_and_smokier() {
        assert_eq!(wick_factor(0.0), 1.0);
        assert!(close(wick_factor(0.01), 2.0, 1e-12));
        assert_eq!(soot_factor(0.0), 1.0);
        assert!(close(soot_factor(0.005), 2.0, 1e-12));
    }

    /// A flame goes out when the fuel is gone or a draught (from either
    /// side) passes its blow-out speed; at exactly the blow-out speed it
    /// survives.
    #[test]
    fn goes_out_when_fuel_or_air_says_so() {
        assert!(!goes_out(0.01, 0.5, 2.0));
        assert!(goes_out(0.0, 0.0, 2.0));
        assert!(goes_out(0.01, 2.5, 2.0));
        assert!(goes_out(0.01, -2.5, 2.0));
        assert!(!goes_out(0.01, 2.0, 2.0));
    }

    /// Darkening clears what the flame gives but not what it has: the fuel
    /// left and the time stay.
    #[test]
    fn darken_keeps_fuel_and_time() {
        let mut s = FlameState {
            time: 5.0,
            lit: true,
            fuel_left: 0.02,
            heat_output: 80.0,
            luminous_flux: 12.6,
            lean: 0.3,
            tip: [0.01, 0.04],
            ..FlameState::default()
        };
        darken(&mut s);
        assert_eq!((s.heat_output, s.luminous_flux, s.lean), (0.0, 0.0, 0.0));
        assert_eq!(s.tip, [0.0, 0.0]);
        assert_eq!((s.time, s.fuel_left), (5.0, 0.02));
    }

    /// The textbook candle burning for an hour of one-second steps uses
    /// 80 W / 42 MJ/kg × 3600 s = 6.86 g of wax.
    #[test]
    fn a_burning_candle_uses_its_wax_at_the_textbook_rate() {
        let mut c = candle();
        let start = c.state().fuel_left;
        for _ in 0..3600 {
            c.step(Seconds(1.0));
        }
        let grams = (start - c.state().fuel_left) * 1000.0;
        assert!(close(grams, 6.857, 6.86 * 0.01), "{grams}");
        assert!(close(c.state().heat_output, 80.0, 0.5));
    }

    /// A half-metre-a-second draught (an open door) bends a candle flame
    /// well over 10° downwind, toward +x for a positive speed.
    #[test]
    fn flame_bends_downwind() {
        let mut c = candle();
        c.apply(FlameInput::AirSpeed(0.5));
        for _ in 0..400 {
            c.step(Seconds(0.005));
        }
        let lean = c.state().lean.to_degrees();
        assert!(c.state().lit);
        assert!(lean >= 10.0, "{lean}");
        assert!(c.state().tip[0] > 0.0);
    }

    /// Below about 16 % oxygen (a candle under a jar) the flame goes out
    /// and gives nothing; fresh air alone does not relight it.
    #[test]
    fn too_little_oxygen_puts_a_candle_out() {
        let mut c = candle();
        c.apply(FlameInput::Oxygen(0.15));
        c.step(Seconds(1.0));
        assert!(!c.state().lit);
        assert_eq!(c.state().heat_output, 0.0);
        c.apply(FlameInput::Oxygen(AIR_OXYGEN));
        c.step(Seconds(1.0));
        assert!(!c.state().lit);
        c.apply(FlameInput::Light);
        c.step(Seconds(1.0));
        assert!(c.state().lit);
    }

    /// A gale far past the blow-out speed puts a candle out at once.
    #[test]
    fn a_strong_draught_blows_a_candle_out() {
        let mut c = candle();
        c.apply(FlameInput::AirSpeed(10.0));
        c.step(Seconds(0.005));
        assert!(!c.state().lit);
    }

    /// Turning a lamp's wick down to half halves its heat, its light and
    /// how fast it burns its oil.
    #[test]
    fn the_wick_setting_scales_heat_and_light() {
        let mut lamp = Flame::new(LAMP_OIL, 0.25, 3).unwrap();
        let full = *lamp.state();
        lamp.apply(FlameInput::Setting(0.5));
        lamp.step(Seconds(1.0));
        assert!(close(lamp.state().heat_output, full.heat_output / 2.0, 1.0));
        assert!(close(lamp.state().burn_rate, full.burn_rate / 2.0, 1e-8));
        lamp.apply(FlameInput::Setting(0.05));
        assert!(lamp.state().last_error.is_some());
    }

    /// A tallow wick grows as it burns, so the candle smokes more and gives
    /// less light until it is snuffed back to length.
    #[test]
    fn snuffing_a_tallow_candle_clears_its_smoke() {
        let mut c = Flame::candle(TALLOW, 0.10, 0.022, 950.0, 1).unwrap();
        c.step(Seconds(1.0));
        let fresh = *c.state();
        for _ in 0..900 {
            c.step(Seconds(1.0));
        }
        assert!(c.state().smoke_rate > fresh.smoke_rate * 2.0);
        assert!(c.state().luminous_flux < fresh.luminous_flux);
        c.apply(FlameInput::Snuff);
        c.step(Seconds(1.0));
        assert!(close(
            c.state().smoke_rate,
            fresh.smoke_rate,
            fresh.smoke_rate * 0.01
        ));
    }

    /// Half a metre above a candle the hot air rises at about half a metre
    /// a second (Heskestad's plume law); an unlit flame makes no plume.
    #[test]
    fn plume_speed_above_a_candle() {
        let mut c = candle();
        let w = c.plume_speed(0.5);
        assert!(close(w, 0.5, 0.15), "{w}");
        assert!(c.plume_speed(1.0) < w);
        assert_eq!(c.plume_speed(0.0), 0.0);
        c.apply(FlameInput::PutOut);
        c.step(Seconds(1.0));
        assert_eq!(c.plume_speed(0.5), 0.0);
    }

    /// The direct setters a program uses between steps: the air speed and
    /// oxygen are stored for the next step and out-of-range values refused;
    /// putting a candle out stops it on the next step; snuffing trims the
    /// wick back to zero excess.
    #[test]
    fn direct_controls_set_the_flame() {
        let mut c = candle();
        assert_eq!(c.set_air_speed(0.3), Ok(()));
        assert_eq!(c.air_speed(), 0.3);
        assert!(c.set_air_speed(-150.0).is_err());
        assert_eq!(c.air_speed(), 0.3);
        assert_eq!(c.set_oxygen(0.18), Ok(()));
        assert_eq!(c.oxygen(), 0.18);
        assert!(c.set_oxygen(1.5).is_err());
        c.put_out();
        c.step(Seconds(0.005));
        assert!(!c.state().lit);
        let mut tallow = Flame::candle(TALLOW, 0.10, 0.022, 950.0, 1).unwrap();
        for _ in 0..60 {
            tallow.step(Seconds(1.0));
        }
        assert!(tallow.state().wick_excess > 0.0);
        tallow.snuff();
        assert_eq!(tallow.state().wick_excess, 0.0);
    }

    /// A candle's 80 W, 70 % of it carried up by the gas, gives a buoyancy
    /// flux g·Q_c/(ρ·c_p·T) = 9.81 × 56 / (1.204 × 1005 × 293.15) ≈
    /// 1.55 × 10⁻³ m⁴/s³; an unlit flame gives none.
    #[test]
    fn buoyancy_flux_of_a_candle() {
        let mut c = candle();
        let b = c.buoyancy_flux();
        assert!(close(b, 1.549e-3, 0.01e-3), "{b}");
        c.put_out();
        c.step(Seconds(1.0));
        assert_eq!(c.buoyancy_flux(), 0.0);
    }

    /// Bad numbers are refused and kept as the last error, leaving the
    /// flame as it was: a negative step, a 200 m/s wind, a negative mass.
    #[test]
    fn bad_inputs_are_refused() {
        let mut c = candle();
        c.step(Seconds(-1.0));
        assert!(c.state().last_error.is_some());
        c.apply(FlameInput::AirSpeed(200.0));
        assert!(c.state().last_error.is_some());
        assert_eq!(c.air_speed(), 0.0);
        assert!(Flame::new(PARAFFIN_WAX, -1.0, 0).is_err());
    }

    /// Run twice from the same seed through the same inputs, two flames
    /// agree to the last bit; a snapshot restored mid-run replays the
    /// rest identically. Replay and undo depend on it.
    #[test]
    fn flames_replay_bit_identical() {
        fn run(flame: &mut Flame) -> Vec<u64> {
            let mut out = Vec::new();
            for i in 0..2000 {
                if i == 500 {
                    flame.apply(FlameInput::AirSpeed(0.5));
                }
                flame.step(Seconds(0.005));
                let s = flame.state();
                out.push(s.luminous_flux.to_bits() ^ s.lean.to_bits().rotate_left(1));
            }
            out
        }
        let a = run(&mut candle());
        let b = run(&mut candle());
        assert_eq!(a, b);
        let mut c = candle();
        for _ in 0..300 {
            c.step(Seconds(0.005));
        }
        let snap = c.snapshot();
        let first: Vec<u64> = (0..100)
            .map(|_| {
                c.step(Seconds(0.005));
                c.state().luminous_flux.to_bits()
            })
            .collect();
        c.restore(&snap);
        let again: Vec<u64> = (0..100)
            .map(|_| {
                c.step(Seconds(0.005));
                c.state().luminous_flux.to_bits()
            })
            .collect();
        assert_eq!(first, again);
    }
}
