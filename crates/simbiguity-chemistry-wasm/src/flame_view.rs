//! A running flame scene as the page sees it: two charts (the light it
//! gives, and one more number that matters for the scene), a picture of the
//! flame itself, and the readouts. The scene and chart codes, the drawing
//! and the readouts text each live in their own module
//! ([`crate::flame_kind`], [`crate::flame_picture`],
//! [`crate::flame_readouts`]); this one keeps the running scene and its
//! curves.

use std::string::String;
use std::vec::Vec;

use simbiguity_chemistry::flame_scenes::FlameScene;
use simbiguity_chemistry::ChemistryError;
use simbiguity_core::Simulation;
use simbiguity_plot::{Chart, Series};
use simbiguity_render::Mesh;

use crate::clock::{SampleClock, StepClock};
use crate::flame_kind::{second_value, FlameChart, FlameKind, LIGHT_COLOR, SECOND_COLOR};
use crate::flame_picture::picture;
use crate::flame_readouts;
use crate::view::{chart_commands, scrolling_axes, SAMPLES};

/// One running flame scene and its buffers.
pub struct FlameView {
    kind: FlameKind,
    lens_focal_x100: u16,
    lens_ev100_bias: u16,
    scene: FlameScene,
    clock: StepClock,
    samples: SampleClock,
    light: Series,
    second: Series,
    pub(crate) commands: Vec<u32>,
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) labels: String,
    pub(crate) text: String,
}

impl FlameView {
    /// Builds scene `kind` and takes its first sample.
    pub fn new(kind: FlameKind) -> Result<FlameView, ChemistryError> {
        let mut view = FlameView {
            kind,
            lens_focal_x100: 0,
            lens_ev100_bias: 0,
            scene: kind.build()?,
            clock: StepClock::default(),
            samples: SampleClock::new(kind.window() / SAMPLES as f64),
            light: Series::new(SAMPLES),
            second: Series::new(SAMPLES),
            commands: Vec::new(),
            meshes: Vec::new(),
            labels: String::new(),
            text: String::new(),
        };
        view.sample();
        Ok(view)
    }

    /// The scene.
    pub fn scene(&self) -> &FlameScene {
        &self.scene
    }

    /// Which scene this is.
    pub fn kind(&self) -> FlameKind {
        self.kind
    }

    fn sample(&mut self) {
        let t = self.scene.time();
        if !self.samples.due(t) {
            return;
        }
        let (unit, _) = self.kind.time_unit();
        self.light
            .push(t / unit, self.scene.flame.state().luminous_flux);
        self.second
            .push(t / unit, second_value(self.kind, &self.scene));
    }

    /// Runs as many fixed steps as fit in `seconds` (carrying the
    /// remainder), at most [`crate::view::MAX_STEPS_PER_CALL`]; returns the
    /// steps taken.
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

    /// Opens or shuts the door (scenes without one ignore it).
    pub fn set_door(&mut self, open: bool) {
        self.scene.set_door(open);
    }

    /// Turns the wick, 0.1–1.
    pub fn set_wick(&mut self, setting: f64) -> Result<(), ChemistryError> {
        self.scene.set_setting(setting)
    }

    /// Sets the physical 35 mm-equivalent focal length and fixed `EV₁₀₀` used
    /// for camera framing and exposure matching.
    pub fn set_lens(&mut self, focal_35mm: f64, ev100: f64) -> Result<(), ChemistryError> {
        if !focal_35mm.is_finite() || focal_35mm <= 0.0 || !ev100.is_finite() {
            return Err(ChemistryError::InvalidParameter("lens"));
        }
        self.lens_focal_x100 = ((focal_35mm * 100.0 + 0.5) as u16).max(1);
        self.lens_ev100_bias = ((ev100 + 300.0) * 100.0 + 0.5) as u16;
        Ok(())
    }

    /// Configured `(focal_35mm, ev100)` pair when set via [`Self::set_lens`].
    pub fn lens(&self) -> Option<(f64, f64)> {
        if self.lens_focal_x100 == 0 {
            None
        } else {
            Some((
                f64::from(self.lens_focal_x100) * 0.01,
                f64::from(self.lens_ev100_bias) * 0.01 - 300.0,
            ))
        }
    }

    /// Mesh `i` of the last picture.
    pub fn mesh(&self, i: u32) -> Option<&Mesh> {
        self.meshes.get(i as usize)
    }

    /// Builds `chart` for a `width` × `height` canvas.
    pub fn draw(&mut self, chart: FlameChart, width: f64, height: f64) {
        let (commands, meshes, labels) = match chart {
            FlameChart::Picture => picture(&self.scene, width, height),
            FlameChart::Light | FlameChart::Second => {
                let axes = scrolling_axes(
                    self.kind.time_window(),
                    self.kind.range(chart),
                    self.scene.time(),
                    width,
                    height,
                );
                chart_commands(&Chart {
                    axes,
                    series: std::vec![self.chart_series(chart)],
                })
            }
        };
        self.commands = commands;
        self.meshes = meshes;
        self.labels = labels;
    }

    /// The curve a chart plots and its colour: the light, or the scene's
    /// second number (also used for the picture, which plots no curve).
    pub fn chart_series(&self, chart: FlameChart) -> (&Series, [f32; 4]) {
        if chart == FlameChart::Light {
            (&self.light, LIGHT_COLOR)
        } else {
            (&self.second, SECOND_COLOR)
        }
    }

    /// Writes the readouts JSON into the text buffer and returns it.
    pub fn readouts(&mut self) -> &str {
        self.text = flame_readouts::json(self);
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Building each scene takes a first point at time zero on both curves.
    #[test]
    fn flame_view_starts_with_one_point() {
        for kind in [FlameKind::Evening, FlameKind::Door, FlameKind::Lamp] {
            let v = FlameView::new(kind).unwrap();
            assert_eq!(v.kind(), kind);
            assert_eq!(v.chart_series(FlameChart::Light).0.iter().count(), 1);
            assert_eq!(v.chart_series(FlameChart::Second).0.iter().count(), 1);
        }
    }

    /// The door scene steps every 5 ms: a second of frame time runs 200
    /// steps. A point is due every 10 s / 600 ≈ 16.7 ms, which with 5 ms
    /// steps means every fourth step (20 ms), so 1 + 50 = 51 points.
    #[test]
    fn flame_view_advances_in_fixed_steps() {
        let mut v = FlameView::new(FlameKind::Door).unwrap();
        assert_eq!(v.advance(1.0), Ok(200));
        assert!((v.scene().time() - 1.0).abs() < 1e-9);
        let points = v.chart_series(FlameChart::Light).0.iter().count();
        assert_eq!(points, 51);
        assert!(v.advance(-1.0).is_err());
    }

    /// Opening the door reaches the scene and bends the flame within a
    /// couple of seconds; the wick refuses a setting below the lowest.
    #[test]
    fn flame_view_controls_reach_the_scene() {
        let mut v = FlameView::new(FlameKind::Door).unwrap();
        v.set_door(true);
        v.advance(3.0).unwrap();
        assert!(v.scene().flame.state().lean.to_degrees() > 10.0);
        let mut lamp = FlameView::new(FlameKind::Lamp).unwrap();
        assert!(lamp.set_wick(1.0).is_ok());
        assert!(lamp.set_wick(0.0).is_err());
    }

    /// Each chart fills the buffers: the light and second charts carry tick
    /// labels, the picture none; a mesh past the end is `None`.
    #[test]
    fn flame_view_draws_every_chart() {
        let mut v = FlameView::new(FlameKind::Evening).unwrap();
        v.advance(600.0).unwrap();
        for chart in [FlameChart::Light, FlameChart::Second] {
            v.draw(chart, 400.0, 200.0);
            assert!(!v.commands.is_empty() && !v.meshes.is_empty());
            assert!(v.labels.len() > 2);
        }
        v.draw(FlameChart::Picture, 400.0, 300.0);
        assert_eq!(v.labels, "[]");
        assert!(v.mesh(0).is_some());
        assert!(v.mesh(v.meshes.len() as u32).is_none());
    }

    /// The readouts land in the text buffer the page reads.
    #[test]
    fn flame_view_readouts_fill_the_text_buffer() {
        let mut v = FlameView::new(FlameKind::Lamp).unwrap();
        let len = v.readouts().len();
        assert_eq!(len, v.text.len());
        assert!(v.text.contains("\"wick\":0.60"));
        assert!(v.text.contains("\"door\":null"));
    }

    /// Setting a valid physical lens stores focal length and fixed EV100 while
    /// non-positive focal lengths or non-finite inputs are rejected.
    #[test]
    fn flame_view_set_lens_stores_valid_dials_and_rejects_invalid() {
        let mut v = FlameView::new(FlameKind::Evening).unwrap();
        assert_eq!(v.lens(), None);
        assert!(v.set_lens(0.0, 5.9).is_err());
        assert!(v.set_lens(50.0, f64::NAN).is_err());
        v.set_lens(26.0, 5.9).unwrap();
        let (focal, ev) = v.lens().unwrap();
        assert!((focal - 26.0).abs() < 1e-6);
        assert!((ev - 5.9).abs() < 1e-6);
    }
}
