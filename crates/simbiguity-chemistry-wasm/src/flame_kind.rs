//! The flame scenes the page can ask for and the charts each one draws:
//! their codes, time windows, ranges and captions.
//!
//! Scene codes for `chemistry_flame_new`: `0` a candle through an evening,
//! `1` a candle by a door, `2` an oil lamp. Chart codes for
//! `chemistry_draw`: `0` light, `1` the scene's second number, `2` the
//! picture.

use std::string::String;

use simbiguity_chemistry::flame_scenes::{self, FlameScene};
use simbiguity_chemistry::ChemistryError;
use simbiguity_core::Simulation;

use crate::view::TimeWindow;

/// Light curve colour.
pub const LIGHT_COLOR: [f32; 4] = [0.85, 0.55, 0.05, 1.0];
/// Second chart's colour.
pub const SECOND_COLOR: [f32; 4] = [0.20, 0.50, 0.80, 1.0];

/// Which flame scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlameKind {
    /// A candle burning down through an evening.
    Evening,
    /// A candle near a door that can be opened.
    Door,
    /// An oil lamp whose wick can be turned up and down.
    Lamp,
}

/// Which picture `draw` builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlameChart {
    /// Luminous flux against time.
    Light,
    /// The scene's second number against time.
    Second,
    /// A drawing of the flame, its candle or lamp, and the room's glow.
    Picture,
}

impl FlameChart {
    /// The chart for a page's code, or `None`.
    pub fn from_code(n: u32) -> Option<FlameChart> {
        match n {
            0 => Some(FlameChart::Light),
            1 => Some(FlameChart::Second),
            2 => Some(FlameChart::Picture),
            _ => None,
        }
    }
}

impl FlameKind {
    /// The scene for a page's code, or `None`.
    pub fn from_code(n: u32) -> Option<FlameKind> {
        match n {
            0 => Some(FlameKind::Evening),
            1 => Some(FlameKind::Door),
            2 => Some(FlameKind::Lamp),
            _ => None,
        }
    }

    /// Builds the scene.
    pub fn build(self) -> Result<FlameScene, ChemistryError> {
        match self {
            FlameKind::Evening => flame_scenes::candle_evening(),
            FlameKind::Door => flame_scenes::candle_by_door(),
            FlameKind::Lamp => flame_scenes::oil_lamp(),
        }
    }

    /// How much time the charts show, s: an evening, or ten seconds of
    /// flicker.
    pub fn window(self) -> f64 {
        match self {
            FlameKind::Evening => 6.0 * 3600.0,
            FlameKind::Door | FlameKind::Lamp => 10.0,
        }
    }

    /// The charts' time unit: seconds per unit and its name.
    pub fn time_unit(self) -> (f64, &'static str) {
        match self {
            FlameKind::Evening => (3600.0, "hours"),
            FlameKind::Door | FlameKind::Lamp => (1.0, "seconds"),
        }
    }

    /// The charts' window and unit together, for [`crate::view::scrolling_axes`].
    pub fn time_window(self) -> TimeWindow {
        TimeWindow {
            seconds: self.window(),
            unit: self.time_unit().0,
        }
    }

    /// The vertical range of a chart.
    pub fn range(self, chart: FlameChart) -> (f64, f64) {
        match (self, chart) {
            (FlameKind::Lamp, FlameChart::Light) => (0.0, 150.0),
            (_, FlameChart::Light) => (0.0, 20.0),
            (FlameKind::Evening, _) => (0.0, 40.0),
            (FlameKind::Door, _) => (-10.0, 60.0),
            (FlameKind::Lamp, _) => (0.0, 350.0),
        }
    }

    /// The caption under a chart.
    pub fn caption(self, chart: FlameChart) -> String {
        let (_, unit) = self.time_unit();
        let what = match (self, chart) {
            (_, FlameChart::Light) => "Light given, lumens",
            (FlameKind::Evening, _) => "Wax left, grams",
            (FlameKind::Door, _) => "How far the flame leans, degrees",
            (FlameKind::Lamp, _) => "Heat given, watts",
        };
        let mut out = String::from(what);
        out.push_str(" (up) against time in ");
        out.push_str(unit);
        out.push_str(" (across)");
        out
    }
}

/// The scene's second plotted number now.
pub fn second_value(kind: FlameKind, scene: &FlameScene) -> f64 {
    let s = scene.flame.state();
    match kind {
        FlameKind::Evening => s.fuel_left * 1000.0,
        FlameKind::Door => s.lean.to_degrees(),
        FlameKind::Lamp => s.heat_output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page's codes map one-to-one onto scenes and charts; anything
    /// else is refused with `None` rather than guessed.
    #[test]
    fn flame_codes_round_trip() {
        let kinds = [FlameKind::Evening, FlameKind::Door, FlameKind::Lamp];
        for (code, kind) in kinds.iter().enumerate() {
            assert_eq!(FlameKind::from_code(code as u32), Some(*kind));
        }
        assert_eq!(FlameKind::from_code(3), None);
        assert_eq!(FlameChart::from_code(2), Some(FlameChart::Picture));
        assert_eq!(FlameChart::from_code(3), None);
    }

    /// The evening is charted in hours over six hours; the flicker scenes
    /// in seconds over ten seconds, enough to see a hundred flickers.
    #[test]
    fn flame_time_windows_suit_each_scene() {
        assert_eq!(
            FlameKind::Evening.time_window(),
            TimeWindow {
                seconds: 21600.0,
                unit: 3600.0
            }
        );
        assert_eq!(FlameKind::Door.time_window().seconds, 10.0);
        assert_eq!(FlameKind::Lamp.time_unit(), (1.0, "seconds"));
    }

    /// Each scene's second chart plots the number that matters for it,
    /// with a caption that says which.
    #[test]
    fn flame_second_chart_matches_the_scene() {
        let evening = FlameKind::Evening.build().unwrap();
        let grams = second_value(FlameKind::Evening, &evening);
        assert!((grams - 34.2).abs() < 0.1, "{grams}");
        let mut lamp = FlameKind::Lamp.build().unwrap();
        lamp.try_step().unwrap();
        assert!((second_value(FlameKind::Lamp, &lamp) - 290.0 * 0.6).abs() < 1.0);
        assert!(FlameKind::Door
            .caption(FlameChart::Second)
            .contains("leans"));
        assert!(FlameKind::Evening
            .caption(FlameChart::Light)
            .ends_with("in hours (across)"));
    }

    /// The light chart is taller for the lamp, ten candles' worth, and
    /// the door's lean chart dips below zero for gusts the other way.
    #[test]
    fn flame_chart_ranges_fit_their_numbers() {
        assert_eq!(FlameKind::Lamp.range(FlameChart::Light), (0.0, 150.0));
        assert_eq!(FlameKind::Evening.range(FlameChart::Light), (0.0, 20.0));
        assert!(FlameKind::Door.range(FlameChart::Second).0 < 0.0);
    }
}
