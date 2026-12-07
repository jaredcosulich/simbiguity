//! One running scene and everything the page draws from it: the progress
//! curves and the driver's curve (temperature, light dose or activity), the
//! two charts' meshes and draw commands, and the readouts text. The
//! `extern "C"` exports in the crate root only find a [`View`] by handle and
//! call one of its methods.

use std::string::String;
use std::vec::Vec;

use simbiguity_chemistry::scenes::Scene;
use simbiguity_chemistry::ChemistryError;
use simbiguity_plot::json::labels_json;
use simbiguity_plot::{flip_winding, Axes, Chart, Series};
use simbiguity_render::{Command, CommandBuffer, Mesh, Program};

use crate::clock::{SampleClock, StepClock};
use crate::kind::{Kind, Which, CONDITION_COLOR};
use crate::readouts;

/// Points kept per curve: one plot window's worth.
pub const SAMPLES: usize = 600;

/// The most engine steps one `chemistry_advance` call runs, so a huge speed-up
/// cannot freeze the page; simulated time beyond it is dropped.
pub const MAX_STEPS_PER_CALL: usize = 6000;

/// The axes of chart `which` for a `kind` scene at simulated `time` seconds
/// on a `width` × `height` pixel canvas: one plot window wide, scrolling once
/// the curves reach the right-hand edge.
pub fn chart_axes(kind: Kind, which: Which, time: f64, width: f64, height: f64) -> Axes {
    let (unit, _) = kind.time_unit();
    let window = TimeWindow {
        seconds: kind.window(),
        unit,
    };
    scrolling_axes(window, kind.range(which), time, width, height)
}

/// How much time a chart shows and in what unit its axis counts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimeWindow {
    /// Simulated seconds across the whole chart.
    pub seconds: f64,
    /// Seconds per axis unit (60 for minutes, 3600 for hours).
    pub unit: f64,
}

/// Axes one `window` wide on a `width` × `height` canvas with the vertical
/// `range`: fixed at zero until simulated `time` fills the window, then
/// scrolling so `time` sits at the right-hand edge. Every scene's charts
/// use it.
pub fn scrolling_axes(
    window: TimeWindow,
    (y_min, y_max): (f64, f64),
    time: f64,
    width: f64,
    height: f64,
) -> Axes {
    let span = window.seconds / window.unit;
    let x_min = (time / window.unit - span).max(0.0);
    Axes {
        x_min,
        x_max: x_min + span,
        y_min,
        y_max,
        px_x: 0.0,
        px_y: 0.0,
        px_w: width,
        px_h: height,
    }
}

/// Draws `chart` on a white page with the flat-colour program (chosen before
/// the chart sets its projection, since a uniform needs a program to belong
/// to): the command words, the meshes facing the viewer, and the tick labels
/// as JSON.
pub fn chart_commands(chart: &Chart) -> (Vec<u32>, Vec<Mesh>, String) {
    let mut cmd = CommandBuffer::new();
    cmd.push(&Command::Clear([1.0, 1.0, 1.0, 1.0]));
    cmd.push(&Command::SetProgram(Program::Unlit));
    let (mut meshes, labels) = chart.draw(&mut cmd, 0);
    flip_winding(&mut meshes);
    (cmd.words().to_vec(), meshes, labels_json(&labels))
}

/// `seconds` if it is a finite, non-negative amount of time to advance.
pub fn validate_seconds(seconds: f64) -> Result<f64, ChemistryError> {
    if seconds.is_finite() && seconds >= 0.0 {
        Ok(seconds)
    } else {
        Err(ChemistryError::InvalidParameter("seconds to advance"))
    }
}

/// One running scene and everything drawn from it.
pub struct View {
    kind: Kind,
    scene: Scene,
    clock: StepClock,
    samples: SampleClock,
    series: Vec<Series>,
    condition: Series,
    pub(crate) commands: Vec<u32>,
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) labels: String,
    pub(crate) text: String,
}

impl View {
    /// Builds the scene and records its starting point.
    pub fn new(kind: Kind) -> Result<View, ChemistryError> {
        let scene = kind.build()?;
        let series = scene.probes.iter().map(|_| Series::new(SAMPLES)).collect();
        let mut view = View {
            kind,
            scene,
            clock: StepClock::default(),
            samples: SampleClock::new(kind.window() / SAMPLES as f64),
            series,
            condition: Series::new(SAMPLES),
            commands: Vec::new(),
            meshes: Vec::new(),
            labels: String::new(),
            text: String::new(),
        };
        view.sample();
        Ok(view)
    }

    /// The scene being run.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// The scene kind.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Simulated time, s.
    pub fn time(&self) -> f64 {
        self.scene.reactions.time()
    }

    /// Probe `i`'s progress as a percentage (0 for a probe that does not
    /// exist, which the scenes never ask for).
    pub fn percent(&self, i: usize) -> f64 {
        self.scene
            .probes
            .get(i)
            .and_then(|p| self.scene.reactions.progress(p.id).ok())
            .map_or(0.0, |p| 100.0 * p)
    }

    fn sample(&mut self) {
        let t = self.time();
        if !self.samples.due(t) {
            return;
        }
        let (unit, _) = self.kind.time_unit();
        for i in 0..self.series.len() {
            let pct = self.percent(i);
            self.series[i].push(t / unit, pct);
        }
        self.condition.push(t / unit, self.scene.condition());
    }

    /// Runs whole engine steps covering `seconds` of simulated time (the
    /// remainder carries to the next call). Returns the steps taken.
    pub fn advance(&mut self, seconds: f64) -> Result<usize, ChemistryError> {
        let mut clock = self.clock;
        let dt = self.scene.step;
        let steps = clock.run(seconds, dt, || {
            self.scene.try_step()?;
            self.sample();
            Ok(())
        });
        self.clock = clock;
        steps
    }

    /// Holds the letter to the lamp or pulls it away (no effect on a scene
    /// without a lamp).
    pub fn set_lamp(&mut self, on: bool) {
        self.scene.set_lamp(on);
    }

    /// The curves chart `which` plots, each with its line colour: one per
    /// probe for progress, or the driver's single curve.
    pub fn chart_series(&self, which: Which) -> Vec<(&Series, [f32; 4])> {
        match which {
            Which::Progress => self
                .series
                .iter()
                .enumerate()
                .map(|(i, s)| (s, self.kind.color(i)))
                .collect(),
            Which::Condition => std::vec![(&self.condition, CONDITION_COLOR)],
        }
    }

    /// Mesh `i` of the last chart drawn, if there is one.
    pub fn mesh(&self, i: u32) -> Option<&Mesh> {
        self.meshes.get(i as usize)
    }

    /// Builds chart `which` for a `width` × `height` pixel canvas.
    pub fn draw(&mut self, which: Which, width: f64, height: f64) {
        let axes = chart_axes(self.kind, which, self.time(), width, height);
        let chart = Chart {
            axes,
            series: self.chart_series(which),
        };
        let (commands, meshes, labels) = chart_commands(&chart);
        self.commands = commands;
        self.meshes = meshes;
        self.labels = labels;
    }

    /// Writes the readouts JSON into the text buffer and returns it.
    pub fn readouts(&mut self) -> &str {
        self.text = readouts::json(self);
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter() -> View {
        View::new(Kind::Letter).unwrap()
    }

    /// Until a whole window has passed the chart starts at zero; after that
    /// it scrolls so the newest moment is at the right-hand edge. The
    /// letter's window is 200 minutes, so at 300 minutes it shows 100–300.
    #[test]
    fn chemistry_chart_axes_scroll_once_a_window_has_passed() {
        let early = chart_axes(Kind::Letter, Which::Progress, 600.0, 800.0, 400.0);
        assert_eq!((early.x_min, early.x_max), (0.0, 200.0));
        assert_eq!((early.y_min, early.y_max), (0.0, 100.0));
        assert_eq!((early.px_w, early.px_h), (800.0, 400.0));
        let late = chart_axes(Kind::Letter, Which::Condition, 300.0 * 60.0, 800.0, 400.0);
        assert_eq!((late.x_min, late.x_max), (100.0, 300.0));
        assert_eq!((late.y_min, late.y_max), (0.0, 160.0));
    }

    /// A ten-second window counted in seconds stays at 0–10 until 10 s
    /// have passed, then follows the newest moment: at 25 s it shows 15–25.
    /// The vertical range and canvas size pass straight through.
    #[test]
    fn scrolling_axes_follow_the_newest_moment() {
        let window = TimeWindow {
            seconds: 10.0,
            unit: 1.0,
        };
        let early = scrolling_axes(window, (-10.0, 60.0), 4.0, 300.0, 200.0);
        assert_eq!((early.x_min, early.x_max), (0.0, 10.0));
        assert_eq!((early.y_min, early.y_max), (-10.0, 60.0));
        assert_eq!((early.px_w, early.px_h), (300.0, 200.0));
        let late = scrolling_axes(window, (0.0, 1.0), 25.0, 300.0, 200.0);
        assert_eq!((late.x_min, late.x_max), (15.0, 25.0));
        let hours = TimeWindow {
            seconds: 6.0 * 3600.0,
            unit: 3600.0,
        };
        let evening = scrolling_axes(hours, (0.0, 40.0), 8.0 * 3600.0, 1.0, 1.0);
        assert_eq!((evening.x_min, evening.x_max), (2.0, 8.0));
    }

    /// Time can only be advanced by a finite, non-negative amount; zero is
    /// fine (a paused frame), a negative or NaN amount is refused.
    #[test]
    fn chemistry_validate_seconds_accepts_only_forward_time() {
        assert_eq!(validate_seconds(0.0), Ok(0.0));
        assert_eq!(validate_seconds(2.5), Ok(2.5));
        let err = Err(ChemistryError::InvalidParameter("seconds to advance"));
        assert_eq!(validate_seconds(-1.0), err);
        assert_eq!(validate_seconds(f64::NAN), err);
    }

    /// Frame times rarely fit whole steps: 2.5 s of the letter's 1 s steps
    /// runs two now and carries the half second, so another 0.5 s runs one
    /// more. No simulated time is lost or doubled.
    #[test]
    fn advance_carries_the_remainder_to_the_next_call() {
        let mut v = letter();
        assert_eq!(v.advance(2.5), Ok(2));
        assert_eq!(v.advance(0.5), Ok(1));
        assert_eq!(v.time(), 3.0);
    }

    /// A huge speed-up is capped at MAX_STEPS_PER_CALL steps so the page
    /// stays responsive, and the time beyond the cap is dropped rather than
    /// owed to the next frame.
    #[test]
    fn advance_caps_steps_per_call() {
        let mut v = letter();
        assert_eq!(v.advance(1.0e9), Ok(MAX_STEPS_PER_CALL));
        assert_eq!(v.advance(0.0), Ok(0));
    }

    /// The progress chart has one curve per probe in its own colour; the
    /// condition chart has the driver's single curve.
    #[test]
    fn chart_series_matches_the_chart() {
        let v = View::new(Kind::Painting).unwrap();
        let progress = v.chart_series(Which::Progress);
        assert_eq!(progress.len(), 3);
        assert_eq!(progress[0].1, Kind::Painting.color(0));
        let condition = v.chart_series(Which::Condition);
        assert_eq!(condition.len(), 1);
        assert_eq!(condition[0].1, CONDITION_COLOR);
    }

    /// Samples are kept one plot-window-over-SAMPLES apart (20 s for the
    /// letter), so after 100 s the curves hold t = 0, 20, 40, 60, 80, 100 s.
    #[test]
    fn samples_are_spaced_across_the_window() {
        let mut v = letter();
        v.advance(100.0).unwrap();
        let times: std::vec::Vec<f64> = v.series[0].iter().map(|(t, _)| t * 60.0).collect();
        assert_eq!(times.len(), 6);
        assert!((times[5] - 100.0).abs() < 1e-9);
    }

    /// Drawing a chart leaves draw commands, at least one mesh and tick
    /// labels for the page to read; a mesh past the end is `None`.
    #[test]
    fn draw_fills_the_buffers() {
        let mut v = letter();
        v.advance(60.0).unwrap();
        v.draw(Which::Progress, 640.0, 320.0);
        assert!(!v.commands.is_empty());
        assert!(!v.meshes.is_empty());
        assert!(v.labels.starts_with('[') && v.labels.len() > 2);
        assert!(v.mesh(0).is_some());
        assert!(v.mesh(v.meshes.len() as u32).is_none());
    }

    /// Every chart starts on a clean white page with the flat-colour
    /// program, and its triangles are flipped to face the viewer.
    #[test]
    fn chart_commands_start_with_a_white_page() {
        let v = letter();
        let axes = chart_axes(Kind::Letter, Which::Progress, 0.0, 100.0, 100.0);
        let chart = Chart {
            axes,
            series: v.chart_series(Which::Progress),
        };
        let (words, meshes, labels) = chart_commands(&chart);
        let mut white = CommandBuffer::new();
        white.push(&Command::Clear([1.0, 1.0, 1.0, 1.0]));
        white.push(&Command::SetProgram(Program::Unlit));
        assert!(words.starts_with(white.words()));
        let (mut unflipped, _) = chart.draw(&mut CommandBuffer::new(), 0);
        flip_winding(&mut unflipped);
        assert_eq!(meshes, unflipped);
        assert!(labels.starts_with('['));
    }

    /// A probe that does not exist reads as 0 %, and a fresh scene starts
    /// at 0 % for every probe.
    #[test]
    fn percent_is_zero_for_missing_or_fresh_probes() {
        let v = letter();
        assert_eq!(v.percent(0), 0.0);
        assert_eq!(v.percent(99), 0.0);
    }

    /// Pulling the letter away from the lamp is reflected in the readouts
    /// the page shows.
    #[test]
    fn set_lamp_reaches_the_readouts() {
        let mut v = letter();
        v.set_lamp(false);
        assert!(v.readouts().contains("\"lamp\":\"off\""));
        assert_eq!(v.kind(), Kind::Letter);
    }
}
