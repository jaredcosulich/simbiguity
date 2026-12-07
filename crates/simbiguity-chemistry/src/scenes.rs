//! Ready-made scenes for demos and lessons: a few reactions plus what drives
//! them.
//!
//! - [`letter_by_lamp`]: a letter written in lemon juice, held near a hot
//!   bulb. The ink appears; hold it too long and the paper scorches.
//! - [`painting_by_window`]: a painting beside a sunny window for a century.
//!   Its red lake fades first; vermilion and lead white follow slowly.
//! - [`radium_dial`]: the radium on a luminous dial, decaying over a century.
//!
//! A scene's [`Driver`] stands in for another engine. The letter's
//! temperature here warms toward a fixed figure by Newton's law; a program
//! with the heat engine would read the paper's temperature from
//! `simbiguity-thermal` each step and pass it in instead.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Seconds;
use simbiguity_math::float::exp;

use crate::catalog::{
    lead_white_darkening, lemon_juice_ink, paper_scorch, radium_226_decay, red_lake_fading,
    vermilion_darkening,
};
use crate::error::ChemistryError;
use crate::rates::{
    celsius_to_kelvin, kelvin_to_celsius, light_dose, Conditions, SECONDS_PER_DAY,
    SECONDS_PER_HOUR, SECONDS_PER_YEAR,
};
use crate::reactions::{ReactionId, Reactions};

/// The temperature, °C, a sheet of paper settles at when held about 5 cm
/// from a hot 60 W incandescent bulb. An assumption: the bulb's glass runs
/// at over 200 °C, and a sheet that close sits well above the boiling point
/// of water but below the glass.
pub const LETTER_NEAR_BULB_CELSIUS: f64 = 150.0;

/// Room temperature, °C.
pub const ROOM_CELSIUS: f64 = 20.0;

/// How quickly a sheet of paper follows a change of heating, s: a 5 g sheet
/// of paper (≈ 7 J/K) against about 0.35 W/K of convection and radiation
/// from both faces.
pub const PAPER_TIME_CONSTANT: f64 = 20.0;

/// The average illuminance, lux, on a painting beside a sunny window: one
/// million lux·hours a year, a figure conservators use for a bright,
/// daylit room.
pub const WINDOW_LUX: f64 = 1e6 * SECONDS_PER_HOUR / SECONDS_PER_YEAR;

/// A sheet of paper warming toward a lamp's heat, or cooling back to the
/// room when pulled away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lamp {
    /// Whether the letter is held to the lamp.
    pub on: bool,
    /// The temperature the paper settles at by the lamp, K.
    pub hot: f64,
    /// The room's temperature, K.
    pub room: f64,
    /// How quickly the paper follows, s.
    pub time_constant: f64,
    /// The paper's temperature now, K.
    pub kelvin: f64,
}

impl Lamp {
    /// Newton's law over `dt`: the paper closes the gap to its target by
    /// the factor `1 − e^(−dt/τ)`, exactly, whatever the step.
    pub fn advance(&mut self, dt: f64) {
        let target = if self.on { self.hot } else { self.room };
        self.kelvin = target + (self.kelvin - target) * exp(-dt / self.time_constant);
    }
}

/// What sets the scene's conditions, and the second number worth plotting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Driver {
    /// A lamp heating every reaction; the paper's temperature is plotted.
    Lamp(Lamp),
    /// Steady light on every reaction, lux; the dose received is plotted.
    Window {
        /// Illuminance, lux.
        lux: f64,
    },
    /// Nothing changes the conditions; the activity left (100 % fresh) of
    /// the first probe is plotted.
    Decay,
}

impl Driver {
    /// The conditions this driver imposes on every reaction for the coming
    /// step: the lamp's paper temperature in the dark, or room temperature
    /// under the window's light. `None` when nothing is imposed (decay).
    pub fn conditions(&self) -> Option<Conditions> {
        match *self {
            Driver::Lamp(lamp) => Some(Conditions {
                kelvin: lamp.kelvin,
                lux: 0.0,
            }),
            Driver::Window { lux } => Some(Conditions {
                lux,
                ..Conditions::default()
            }),
            Driver::Decay => None,
        }
    }

    /// Moves the driver itself on by `dt` seconds: a lamp's paper warms or
    /// cools; a window and decay have nothing of their own to change.
    pub fn advance(&mut self, dt: f64) {
        if let Driver::Lamp(lamp) = self {
            lamp.advance(dt);
        }
    }
}

/// A named reaction worth watching.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Probe {
    /// What it is, for a legend ("ink", "red lake").
    pub name: &'static str,
    /// Its reaction.
    pub id: ReactionId,
}

impl Probe {
    /// A probe called `name` watching reaction `id`.
    pub fn new(name: &'static str, id: ReactionId) -> Probe {
        Probe { name, id }
    }
}

/// Reactions ready to step, with what to show and what drives them.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// The reactions.
    pub reactions: Reactions,
    /// Reactions to plot, in legend order.
    pub probes: Vec<Probe>,
    /// What sets their conditions.
    pub driver: Driver,
    /// A comfortable step, s.
    pub step: f64,
}

impl Scene {
    /// Runs one step: the driver's conditions, held for the step, set each
    /// reaction's rate, then the driver itself moves on.
    pub fn try_step(&mut self) -> Result<(), ChemistryError> {
        if let Some(c) = self.driver.conditions() {
            self.apply_to_probes(c)?;
        }
        self.reactions.try_step(Seconds(self.step))?;
        self.driver.advance(self.step);
        Ok(())
    }

    /// Sets `conditions` on every probed reaction.
    fn apply_to_probes(&mut self, conditions: Conditions) -> Result<(), ChemistryError> {
        for p in &self.probes {
            self.reactions.set_conditions(p.id, conditions)?;
        }
        Ok(())
    }

    /// The first probe's progress, 0..=1 (0 for a scene with no probes).
    pub fn first_probe_progress(&self) -> f64 {
        self.probes
            .first()
            .and_then(|p| self.reactions.progress(p.id).ok())
            .unwrap_or(0.0)
    }

    /// Holds the letter to the lamp (`true`) or pulls it away. No effect on
    /// a scene without a lamp.
    pub fn set_lamp(&mut self, on: bool) {
        if let Driver::Lamp(lamp) = &mut self.driver {
            lamp.on = on;
        }
    }

    /// Whether the scene has a lamp and it is on (`None` with no lamp).
    pub fn lamp_on(&self) -> Option<bool> {
        match self.driver {
            Driver::Lamp(lamp) => Some(lamp.on),
            _ => None,
        }
    }

    /// The driver's number worth plotting: the paper's temperature in °C,
    /// the light dose received in millions of lux·hours, or the activity
    /// left as a percentage of fresh.
    pub fn condition(&self) -> f64 {
        match self.driver {
            Driver::Lamp(lamp) => kelvin_to_celsius(lamp.kelvin),
            Driver::Window { lux } => light_dose(lux, self.reactions.time()) / 1e6,
            Driver::Decay => 100.0 * (1.0 - self.first_probe_progress()),
        }
    }
}

/// A letter written in lemon juice, held about 5 cm from a hot bulb: the
/// paper warms from 20 °C toward 150 °C with a 20 s time constant. The ink
/// is readable in about four minutes; the paper takes over two hours to
/// scorch at that heat.
pub fn letter_by_lamp() -> Result<Scene, ChemistryError> {
    let room = celsius_to_kelvin(ROOM_CELSIUS);
    let start = Conditions {
        kelvin: room,
        lux: 0.0,
    };
    let mut reactions = Reactions::new();
    let ink = reactions.add(lemon_juice_ink(), 0.0, start)?;
    let paper = reactions.add(paper_scorch(), 0.0, start)?;
    Ok(Scene {
        reactions,
        probes: vec![Probe::new("ink", ink), Probe::new("paper", paper)],
        driver: Driver::Lamp(Lamp {
            on: true,
            hot: celsius_to_kelvin(LETTER_NEAR_BULB_CELSIUS),
            room,
            time_constant: PAPER_TIME_CONSTANT,
            kelvin: room,
        }),
        step: 1.0,
    })
}

/// A painting beside a sunny window at 20 °C, receiving a million lux·hours
/// a year, with a carmine red lake, vermilion and lead white (in coal-smoke
/// air). Stepped a week at a time.
pub fn painting_by_window() -> Result<Scene, ChemistryError> {
    let lit = Conditions {
        lux: WINDOW_LUX,
        ..Conditions::default()
    };
    let mut reactions = Reactions::new();
    let lake = reactions.add(red_lake_fading(), 0.0, lit)?;
    let vermilion = reactions.add(vermilion_darkening(), 0.0, lit)?;
    let lead = reactions.add(lead_white_darkening(), 0.0, lit)?;
    Ok(Scene {
        reactions,
        probes: vec![
            Probe::new("red lake", lake),
            Probe::new("vermilion", vermilion),
            Probe::new("lead white", lead),
        ],
        driver: Driver::Window { lux: WINDOW_LUX },
        step: 7.0 * SECONDS_PER_DAY,
    })
}

/// The radium-226 in a luminous dial's paint, new at the start, decaying
/// over a century. Stepped a week at a time.
pub fn radium_dial() -> Result<Scene, ChemistryError> {
    let mut reactions = Reactions::new();
    let radium = reactions.add(radium_226_decay(), 0.0, Conditions::default())?;
    Ok(Scene {
        reactions,
        probes: vec![Probe::new("radium-226", radium)],
        driver: Driver::Decay,
        step: 7.0 * SECONDS_PER_DAY,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lamp(on: bool) -> Lamp {
        Lamp {
            on,
            hot: celsius_to_kelvin(150.0),
            room: celsius_to_kelvin(20.0),
            time_constant: 20.0,
            kelvin: celsius_to_kelvin(20.0),
        }
    }

    fn run(scene: &mut Scene, steps: usize) {
        for _ in 0..steps {
            assert_eq!(scene.try_step(), Ok(()));
        }
    }

    /// Holding the letter to the bulb, the ink becomes readable within
    /// minutes while the paper takes hours to scorch: at least twice as
    /// long (in practice about thirty times), because the ink's browning
    /// needs less energy to get going than the paper's.
    #[test]
    fn ink_browns_before_paper_scorches() {
        let mut scene = letter_by_lamp().unwrap();
        let (ink, paper) = (scene.probes[0].id, scene.probes[1].id);
        let (mut readable, mut scorched) = (None, None);
        for _ in 0..6 * 3600 {
            run(&mut scene, 1);
            let t = scene.reactions.time();
            if readable.is_none() && scene.reactions.has_reached(ink, "readable") == Ok(true) {
                readable = Some(t);
            }
            if scorched.is_none() && scene.reactions.has_reached(paper, "scorched") == Ok(true) {
                scorched = Some(t);
                break;
            }
        }
        let (readable, scorched) = (readable.unwrap(), scorched.unwrap());
        assert!(
            scorched / readable >= 2.0,
            "ink {readable} s, paper {scorched} s"
        );
    }

    /// The lamp imposes the paper's temperature in the dark, the window its
    /// light at room temperature, and decay imposes nothing.
    #[test]
    fn each_driver_imposes_its_own_conditions() {
        let warm = Lamp {
            kelvin: 400.0,
            ..lamp(true)
        };
        assert_eq!(
            Driver::Lamp(warm).conditions(),
            Some(Conditions {
                kelvin: 400.0,
                lux: 0.0
            })
        );
        assert_eq!(
            Driver::Window { lux: 50.0 }.conditions(),
            Some(Conditions {
                lux: 50.0,
                ..Conditions::default()
            })
        );
        assert_eq!(Driver::Decay.conditions(), None);
    }

    /// Newton's law: after one time constant (20 s) the paper has closed
    /// 1 − 1/e = 63.2 % of the gap to the lamp's 150 °C, i.e. reached
    /// 20 + 130 × 0.632 = 102.2 °C.
    #[test]
    fn lamp_closes_most_of_the_gap_in_one_time_constant() {
        let mut driver = Driver::Lamp(lamp(true));
        driver.advance(20.0);
        let Driver::Lamp(l) = driver else {
            panic!("still a lamp")
        };
        let expected = 20.0 + 130.0 * (1.0 - (-1.0f64).exp());
        assert!((kelvin_to_celsius(l.kelvin) - expected).abs() < 1e-9);
    }

    /// Pulled away from the lamp, hot paper cools back toward the room.
    #[test]
    fn lamp_off_cools_toward_the_room() {
        let mut l = Lamp {
            kelvin: celsius_to_kelvin(150.0),
            ..lamp(false)
        };
        l.advance(200.0);
        assert!(kelvin_to_celsius(l.kelvin) < 21.0);
    }

    /// Advancing a window or decay driver changes nothing: neither has a
    /// state of its own.
    #[test]
    fn window_and_decay_drivers_do_not_move() {
        for d in [Driver::Window { lux: 10.0 }, Driver::Decay] {
            let mut moved = d;
            moved.advance(1.0e6);
            assert_eq!(moved, d);
        }
    }

    /// By a sunny window (a million lux·hours a year) the carmine red lake
    /// is just noticeably faded after its first year, while vermilion (Blue
    /// Wool 5, thirty times more lightfast) has barely changed.
    #[test]
    fn red_lake_fades_first_by_the_window() {
        let mut scene = painting_by_window().unwrap();
        run(&mut scene, 53);
        let lake = scene
            .reactions
            .has_reached(scene.probes[0].id, "just noticeably faded");
        let vermilion = scene.reactions.progress(scene.probes[1].id).unwrap();
        assert_eq!(lake, Ok(true));
        assert!(vermilion < 0.01, "vermilion {vermilion}");
        let years = scene.reactions.time() / SECONDS_PER_YEAR;
        assert!(
            (scene.condition() - years).abs() < 1e-9,
            "dose in Mlx·h equals years"
        );
    }

    /// After a century the radium on a dial still has 2^(−100/1600) =
    /// 95.76 % of its activity: radium dials dim because the glowing paint
    /// wears out, not because the radium runs out.
    #[test]
    fn radium_dial_keeps_most_of_its_activity_for_a_century() {
        let mut scene = radium_dial().unwrap();
        let weeks = (100.0 * SECONDS_PER_YEAR / scene.step).round() as usize;
        run(&mut scene, weeks);
        let years = scene.reactions.time() / SECONDS_PER_YEAR;
        let expected = 100.0 * (2.0f64).powf(-years / 1600.0);
        assert!(
            (scene.condition() - expected).abs() < 1e-6,
            "{}",
            scene.condition()
        );
        assert!((scene.condition() - 95.76).abs() < 0.01);
    }

    /// A scene with no probes reports zero progress rather than failing.
    #[test]
    fn first_probe_progress_is_zero_without_probes() {
        let mut scene = radium_dial().unwrap();
        scene.probes.clear();
        assert_eq!(scene.first_probe_progress(), 0.0);
    }

    /// The lamp switch works only on a scene that has a lamp.
    #[test]
    fn lamp_switch_only_affects_lamp_scenes() {
        let mut letter = letter_by_lamp().unwrap();
        letter.set_lamp(false);
        assert_eq!(letter.lamp_on(), Some(false));
        let mut dial = radium_dial().unwrap();
        dial.set_lamp(true);
        assert_eq!(dial.lamp_on(), None);
    }
}
