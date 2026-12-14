//! Which scene the page asked for and which of its two charts, with what
//! each looks like: line colours, the plot window, the time unit, the
//! vertical range and the caption.

use std::string::String;

use simbiguity_chemistry::rates::SECONDS_PER_YEAR;
use simbiguity_chemistry::scenes::{self, Scene};
use simbiguity_chemistry::ChemistryError;

/// Ink brown (RGBA, linear 0..1).
const INK: [f32; 4] = [0.45, 0.27, 0.10, 1.0];
/// Scorched-paper orange.
const SCORCH: [f32; 4] = [0.90, 0.55, 0.15, 1.0];
/// Carmine crimson.
const CARMINE: [f32; 4] = [0.75, 0.05, 0.30, 1.0];
/// Vermilion orange-red.
const VERMILION: [f32; 4] = [0.90, 0.25, 0.10, 1.0];
/// Darkened lead-white grey.
const LEAD: [f32; 4] = [0.40, 0.42, 0.48, 1.0];
/// Radium-paint green.
const GLOW: [f32; 4] = [0.20, 0.65, 0.25, 1.0];

/// Line colour for the driver's curve.
pub const CONDITION_COLOR: [f32; 4] = [0.20, 0.50, 0.80, 1.0];

/// Which ready-made scene to build: `0` letter, `1` painting, `2` radium.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// [`scenes::letter_by_lamp`].
    Letter,
    /// [`scenes::painting_by_window`].
    Painting,
    /// [`scenes::radium_dial`].
    Radium,
}

/// Which of a scene's two charts to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// How far each reaction has gone, %.
    Progress,
    /// The driver's number: temperature, light dose or activity.
    Condition,
}

impl Which {
    /// Chart `n` as the page numbers them: `0` progress, `1` condition.
    pub fn from_code(n: u32) -> Option<Which> {
        match n {
            0 => Some(Which::Progress),
            1 => Some(Which::Condition),
            _ => None,
        }
    }
}

impl Kind {
    /// The kind numbered `n` by the page, if there is one.
    pub fn from_code(n: u32) -> Option<Kind> {
        match n {
            0 => Some(Kind::Letter),
            1 => Some(Kind::Painting),
            2 => Some(Kind::Radium),
            _ => None,
        }
    }

    /// Builds this kind's scene from the engine's ready-made scenes.
    pub fn build(self) -> Result<Scene, ChemistryError> {
        match self {
            Kind::Letter => scenes::letter_by_lamp(),
            Kind::Painting => scenes::painting_by_window(),
            Kind::Radium => scenes::radium_dial(),
        }
    }

    /// Line colours for the progress curves, in probe order: each the colour
    /// of the thing changing (ink, scorch, carmine, vermilion, lead, glow).
    pub fn colors(self) -> &'static [[f32; 4]] {
        match self {
            Kind::Letter => &[INK, SCORCH],
            Kind::Painting => &[CARMINE, VERMILION, LEAD],
            Kind::Radium => &[GLOW],
        }
    }

    /// Probe `i`'s line colour (grey past the end of the palette).
    pub fn color(self, i: usize) -> [f32; 4] {
        self.colors().get(i).copied().unwrap_or(LEAD)
    }

    /// How much simulated time one plot window shows, s.
    pub fn window(self) -> f64 {
        match self {
            // 200 minutes, so the last time tick (200) sits on the edge.
            Kind::Letter => 200.0 * 60.0,
            Kind::Painting | Kind::Radium => 100.0 * SECONDS_PER_YEAR,
        }
    }

    /// The plot's time unit: seconds per unit and its name.
    pub fn time_unit(self) -> (f64, &'static str) {
        match self {
            Kind::Letter => (60.0, "min"),
            Kind::Painting | Kind::Radium => (SECONDS_PER_YEAR, "years"),
        }
    }

    /// The vertical range of chart `which`.
    pub fn range(self, which: Which) -> (f64, f64) {
        match (self, which) {
            (Kind::Radium, Which::Progress) => (0.0, 5.0),
            (_, Which::Progress) => (0.0, 100.0),
            (Kind::Letter, Which::Condition) => (0.0, 160.0),
            (Kind::Painting, Which::Condition) => (0.0, 100.0),
            (Kind::Radium, Which::Condition) => (95.0, 100.0),
        }
    }

    /// What chart `which` shows, for its caption.
    pub fn caption(self, which: Which) -> String {
        let (_, unit) = self.time_unit();
        let what = match (self, which) {
            (Kind::Radium, Which::Progress) => "Share of the radium decayed, %",
            (_, Which::Progress) => "How far each change has gone, %",
            (Kind::Letter, Which::Condition) => "The paper's temperature, °C",
            (Kind::Painting, Which::Condition) => "Light received, million lux·hours",
            (Kind::Radium, Which::Condition) => "Activity left, % of new",
        };
        let mut out = String::from(what);
        out.push_str(" (up) against time in ");
        out.push_str(unit);
        out.push_str(" (across)");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page numbers its scenes 0, 1, 2 and its charts 0, 1; any other
    /// number is refused rather than guessed.
    #[test]
    fn codes_name_three_scenes_and_two_charts() {
        assert_eq!(Kind::from_code(0), Some(Kind::Letter));
        assert_eq!(Kind::from_code(1), Some(Kind::Painting));
        assert_eq!(Kind::from_code(2), Some(Kind::Radium));
        assert_eq!(Kind::from_code(3), None);
        assert_eq!(Which::from_code(0), Some(Which::Progress));
        assert_eq!(Which::from_code(1), Some(Which::Condition));
        assert_eq!(Which::from_code(2), None);
    }

    /// Each scene has one line colour per probe, and a probe past the end of
    /// the palette falls back to grey instead of failing.
    #[test]
    fn every_probe_has_a_colour() {
        for kind in [Kind::Letter, Kind::Painting, Kind::Radium] {
            let scene = kind.build().unwrap();
            assert_eq!(kind.colors().len(), scene.probes.len());
        }
        assert_eq!(Kind::Radium.color(5), LEAD);
    }

    /// The letter is plotted in minutes over 200 minutes; the painting and
    /// the dial in years over a century.
    #[test]
    fn each_kind_has_a_window_and_unit() {
        assert_eq!(Kind::Letter.window(), 12_000.0);
        assert_eq!(Kind::Letter.time_unit(), (60.0, "min"));
        assert_eq!(Kind::Painting.time_unit(), (SECONDS_PER_YEAR, "years"));
        assert_eq!(Kind::Radium.window(), 100.0 * SECONDS_PER_YEAR);
    }

    /// The radium's charts zoom in, since only about 4 % decays in a
    /// century: 0–5 % decayed and 95–100 % activity left.
    #[test]
    fn radium_charts_zoom_in() {
        assert_eq!(Kind::Radium.range(Which::Progress), (0.0, 5.0));
        assert_eq!(Kind::Radium.range(Which::Condition), (95.0, 100.0));
        assert_eq!(Kind::Letter.range(Which::Condition), (0.0, 160.0));
    }

    /// Captions say what is up and what is across, in the scene's unit.
    #[test]
    fn captions_name_both_axes() {
        assert_eq!(
            Kind::Letter.caption(Which::Condition),
            "The paper's temperature, °C (up) against time in min (across)"
        );
        assert_eq!(
            Kind::Painting.caption(Which::Progress),
            "How far each change has gone, % (up) against time in years (across)"
        );
    }
}
