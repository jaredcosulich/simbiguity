//! One running scene and everything the page draws from it: the
//! temperature curves, the chart's meshes and draw commands, and the
//! readouts text. The `extern "C"` exports in the crate root only find a
//! [`View`] by handle and call one of its methods.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::Seconds;
use simbiguity_plot::json::labels_json;
use simbiguity_plot::{flip_winding, Axes, Chart, Series};
use simbiguity_render::{Command, CommandBuffer, Mesh, Program};
use simbiguity_thermal::scenes::{self, PinFinParams, Scene};
use simbiguity_thermal::{kelvin_to_celsius, NodeId, ThermalError};

use crate::{fin, readouts};

/// Points kept per temperature curve: one plot window's worth.
pub const SAMPLES: usize = 600;

/// The most engine steps one `thermal_advance` call runs, so a huge speed-up
/// cannot freeze the page; simulated time beyond it is dropped.
pub const MAX_STEPS_PER_CALL: usize = 4000;

/// Line colours for the curves, in probe order (RGBA, linear 0..1).
pub const COLORS: [[f32; 4]; 5] = [
    [0.85, 0.25, 0.10, 1.0],
    [0.55, 0.35, 0.20, 1.0],
    [0.20, 0.55, 0.80, 1.0],
    [0.30, 0.65, 0.30, 1.0],
    [0.45, 0.45, 0.45, 1.0],
];

/// Which ready-made network to build: `0` tea, `1` room, `2` lamp, `3` fin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// [`scenes::tea_cup`].
    Tea,
    /// [`scenes::fire_warms_room`].
    Room,
    /// [`scenes::lamp_and_shade`].
    Lamp,
    /// [`scenes::pin_fin`].
    Fin,
}

impl Kind {
    /// The kind numbered `n` by the page, if there is one.
    pub fn from_code(n: u32) -> Option<Kind> {
        match n {
            0 => Some(Kind::Tea),
            1 => Some(Kind::Room),
            2 => Some(Kind::Lamp),
            3 => Some(Kind::Fin),
            _ => None,
        }
    }

    fn build(self) -> Result<Scene, ThermalError> {
        match self {
            Kind::Tea => scenes::tea_cup(),
            Kind::Room => scenes::fire_warms_room(),
            Kind::Lamp => scenes::lamp_and_shade(),
            Kind::Fin => build_settled_fin(PinFinParams::default()),
        }
    }

    /// How much simulated time one plot window shows, s.
    pub fn window(self) -> f64 {
        match self {
            Kind::Tea => 2.0 * 3600.0,
            Kind::Room => 12.0 * 3600.0,
            Kind::Lamp => 30.0 * 60.0,
            Kind::Fin => 10.0 * 60.0,
        }
    }

    /// The plot's time unit: seconds per unit and its name.
    pub fn time_unit(self) -> (f64, &'static str) {
        match self {
            Kind::Tea | Kind::Lamp | Kind::Fin => (60.0, "min"),
            Kind::Room => (3600.0, "h"),
        }
    }

    /// The temperature range the plot shows, °C.
    pub fn celsius_range(self) -> (f64, f64) {
        match self {
            Kind::Tea => (15.0, 85.0),
            Kind::Room => (0.0, 30.0),
            Kind::Lamp => (0.0, 250.0),
            Kind::Fin => (20.0, 105.0),
        }
    }
}

/// The chart's axes for a `kind` scene at simulated `time` seconds on a
/// `width` × `height` pixel canvas: one plot window wide in the scene's
/// time unit, scrolling once the curves reach the right-hand edge.
pub fn chart_axes(kind: Kind, time: f64, width: f64, height: f64) -> Axes {
    let (unit, _) = kind.time_unit();
    let span = kind.window() / unit;
    let x_min = (time / unit - span).max(0.0);
    let (y_min, y_max) = kind.celsius_range();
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

/// Builds a cooling-fin scene with `params` and solves its steady state.
fn build_settled_fin(params: PinFinParams) -> Result<Scene, ThermalError> {
    let mut scene = scenes::pin_fin(params)?;
    scenes::settle_network(&mut scene.network)?;
    Ok(scene)
}

/// Renders `chart` onto a white background with the flat-colour program and
/// returns its flipped meshes, draw-command words, and tick-label JSON.
fn render_chart(chart: Chart<'_>) -> (Vec<Mesh>, Vec<u32>, String) {
    let mut cmd = CommandBuffer::new();
    // A white page, and the flat-colour program chosen before the chart
    // sets its projection (a uniform needs a program to belong to).
    cmd.push(&Command::Clear([1.0, 1.0, 1.0, 1.0]));
    cmd.push(&Command::SetProgram(Program::Unlit));
    let (mut meshes, labels) = chart.draw(&mut cmd, 0);
    flip_winding(&mut meshes);
    (meshes, cmd.words().to_vec(), labels_json(&labels))
}

/// `seconds` if it is a finite, non-negative amount of time to advance.
pub fn validate_seconds(seconds: f64) -> Result<f64, ThermalError> {
    if seconds.is_finite() && seconds >= 0.0 {
        Ok(seconds)
    } else {
        Err(ThermalError::InvalidParameter("seconds to advance"))
    }
}

/// One running scene and everything drawn from it.
pub struct View {
    kind: Kind,
    scene: Scene,
    fin_params: PinFinParams,
    heater_on: bool,
    /// Simulated time asked for but not yet stepped (less than one step), s.
    carry: f64,
    next_sample: f64,
    series: Vec<Series>,
    pub(crate) commands: Vec<u32>,
    pub(crate) meshes: Vec<Mesh>,
    pub(crate) labels: String,
    pub(crate) text: String,
}

impl View {
    /// Builds the scene and records its starting temperatures.
    pub fn new(kind: Kind) -> Result<View, ThermalError> {
        let fin_params = PinFinParams::default();
        let scene = kind.build()?;
        let heater_on = scene.heater.is_some();
        let series = scene.probes.iter().map(|_| Series::new(SAMPLES)).collect();
        let mut view = View {
            kind,
            scene,
            fin_params,
            heater_on,
            carry: 0.0,
            next_sample: 0.0,
            series,
            commands: Vec::new(),
            meshes: Vec::new(),
            labels: String::new(),
            text: String::new(),
        };
        view.sample();
        Ok(view)
    }

    /// Current pin-fin parameters (meaningful when [`Self::kind`] is [`Kind::Fin`]).
    pub fn fin_params(&self) -> PinFinParams {
        self.fin_params
    }

    /// Rebuilds the cooling-fin scene with new length (m), convection `h`
    /// (W/(m²·K)) and conductivity `k` (W/(m·K)), and solves its steady state.
    pub fn set_fin_params(
        &mut self,
        length: f64,
        convection: f64,
        conductivity: f64,
    ) -> Result<(), ThermalError> {
        if self.kind != Kind::Fin {
            return Ok(());
        }
        let params = PinFinParams {
            length,
            convection,
            conductivity,
            ..self.fin_params
        };
        let scene = build_settled_fin(params)?;
        self.fin_params = params;
        self.scene = scene;
        Ok(())
    }

    /// The scene being run.
    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Whether the heater (fire, bulb) is on.
    pub fn heater_on(&self) -> bool {
        self.heater_on
    }

    /// The scene kind.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Simulated time, s.
    pub fn time(&self) -> f64 {
        self.scene.network.time()
    }

    /// `node`'s temperature in °C (0 K, shown as −273.15 °C, for a node
    /// this scene does not have, which the scenes never ask for).
    pub fn celsius(&self, node: NodeId) -> f64 {
        kelvin_to_celsius(self.scene.network.temperature(node).unwrap_or(0.0))
    }

    fn sample(&mut self) {
        let t = self.time();
        if t + 1e-9 < self.next_sample {
            return;
        }
        let (unit, _) = self.kind.time_unit();
        let temps: Vec<f64> = self
            .scene
            .probes
            .iter()
            .map(|p| self.celsius(p.node))
            .collect();
        for (celsius, series) in temps.into_iter().zip(&mut self.series) {
            series.push(t / unit, celsius);
        }
        self.next_sample = t + self.kind.window() / SAMPLES as f64;
    }

    /// Runs whole engine steps covering `seconds` of simulated time (the
    /// remainder carries to the next call). Returns the steps taken.
    pub fn advance(&mut self, seconds: f64) -> Result<usize, ThermalError> {
        let seconds = validate_seconds(seconds)?;
        let dt = self.scene.step;
        self.carry += seconds;
        let mut steps = 0;
        while self.carry >= dt && steps < MAX_STEPS_PER_CALL {
            self.scene.network.try_step(Seconds(dt))?;
            self.carry -= dt;
            steps += 1;
            self.sample();
        }
        if steps == MAX_STEPS_PER_CALL {
            self.carry = 0.0;
        }
        Ok(steps)
    }

    /// Switches the heater on or off (no effect on a scene without one).
    pub fn set_heater(&mut self, on: bool) -> Result<(), ThermalError> {
        if let Some(node) = self.scene.heater {
            let watts = if on { self.scene.heater_watts } else { 0.0 };
            self.scene.network.set_power(node, watts)?;
            self.heater_on = on;
        }
        Ok(())
    }

    /// Builds the chart for a `width` × `height` pixel canvas: one curve per
    /// probe over the last plot window, or the axial temperature profile along
    /// the rod for [`Kind::Fin`].
    pub fn draw(&mut self, width: f64, height: f64) {
        if self.kind == Kind::Fin {
            self.draw_fin(width, height);
            return;
        }
        let axes = chart_axes(self.kind, self.time(), width, height);
        let series = self
            .series
            .iter()
            .zip(COLORS.iter().cycle())
            .map(|(s, c)| (s, *c))
            .collect();
        let (meshes, commands, labels) = render_chart(Chart { axes, series });
        self.meshes = meshes;
        self.commands = commands;
        self.labels = labels;
    }

    fn draw_fin(&mut self, width: f64, height: f64) {
        let (sim, exact) = fin::fin_series(self);
        let axes = fin::fin_axes(self.fin_params.length * 1000.0, width, height);
        let (meshes, commands, labels) = render_chart(Chart {
            axes,
            series: std::vec![(&sim, COLORS[0]), (&exact, COLORS[2])],
        });
        self.meshes = meshes;
        self.commands = commands;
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

    /// The page numbers its scenes 0, 1, 2, 3; any other number is not a
    /// scene and is refused rather than guessed.
    #[test]
    fn kind_from_code_knows_three_scenes() {
        assert_eq!(Kind::from_code(0), Some(Kind::Tea));
        assert_eq!(Kind::from_code(1), Some(Kind::Room));
        assert_eq!(Kind::from_code(2), Some(Kind::Lamp));
        assert_eq!(Kind::from_code(3), Some(Kind::Fin));
        assert_eq!(Kind::from_code(4), None);
    }

    /// The cooling-fin view starts settled at steady state, updates its fin
    /// parameters on demand, ignores parameter updates on other scenes, and
    /// draws its axial temperature chart.
    #[test]
    fn fin_view_settles_updates_params_and_draws_axial_chart() {
        let mut view = View::new(Kind::Fin).unwrap();
        assert_eq!(view.kind(), Kind::Fin);
        assert!((view.fin_params().length - 0.1).abs() < 1e-12);
        let tip = view.scene().probes[2].node;
        assert!((view.celsius(tip) - 84.5).abs() < 0.05);

        view.set_fin_params(0.5, 40.0, 237.0).unwrap();
        assert_eq!(view.fin_params().length, 0.5);
        assert_eq!(view.fin_params().convection, 40.0);
        assert_eq!(view.fin_params().conductivity, 237.0);
        assert!(view.set_fin_params(0.0, 25.0, 400.0).is_err());

        view.draw(640.0, 320.0);
        assert!(!view.meshes.is_empty());
        assert!(!view.commands.is_empty());
        assert!(view.labels.starts_with('['));

        let mut tea = View::new(Kind::Tea).unwrap();
        assert!(tea.set_fin_params(0.2, 10.0, 100.0).is_ok());
    }

    /// Each scene's plot suits its pace: tea in minutes over two hours, a
    /// room in hours over half a day, and a hot lamp up to 250 °C.
    #[test]
    fn each_kind_has_a_plot_window_unit_and_range() {
        assert_eq!(Kind::Tea.window(), 7200.0);
        assert_eq!(Kind::Room.time_unit(), (3600.0, "h"));
        assert_eq!(Kind::Lamp.time_unit(), (60.0, "min"));
        assert_eq!(Kind::Lamp.celsius_range(), (0.0, 250.0));
        assert_eq!(Kind::Room.celsius_range(), (0.0, 30.0));
    }

    /// Until a whole window has passed the chart starts at zero; after
    /// that it scrolls so the newest moment is at the right-hand edge.
    /// The tea's window is 120 minutes, so at 3 hours it shows 60–180 min.
    #[test]
    fn chart_axes_scroll_once_a_window_has_passed() {
        let early = chart_axes(Kind::Tea, 600.0, 800.0, 400.0);
        assert_eq!((early.x_min, early.x_max), (0.0, 120.0));
        assert_eq!((early.y_min, early.y_max), (15.0, 85.0));
        assert_eq!((early.px_w, early.px_h), (800.0, 400.0));
        let late = chart_axes(Kind::Tea, 3.0 * 3600.0, 800.0, 400.0);
        assert_eq!((late.x_min, late.x_max), (60.0, 180.0));
    }

    /// Time can only be advanced by a finite, non-negative amount; zero is
    /// fine (a paused frame), a negative or NaN amount is refused.
    #[test]
    fn validate_seconds_accepts_only_forward_time() {
        assert_eq!(validate_seconds(0.0), Ok(0.0));
        assert_eq!(validate_seconds(2.5), Ok(2.5));
        let err = Err(ThermalError::InvalidParameter("seconds to advance"));
        assert_eq!(validate_seconds(-1.0), err);
        assert_eq!(validate_seconds(f64::NAN), err);
    }

    /// Advancing runs whole engine steps and carries the leftover: the tea
    /// steps every 1 s, so 2.5 s runs 2 steps and the next 0.5 s makes a
    /// third.
    #[test]
    fn advance_runs_whole_steps_and_carries_the_rest() {
        let mut view = View::new(Kind::Tea).unwrap();
        assert_eq!(view.advance(2.5), Ok(2));
        assert_eq!(view.time(), 2.0);
        assert_eq!(view.advance(0.5), Ok(1));
        assert_eq!(view.time(), 3.0);
        assert!(view.advance(-1.0).is_err());
    }

    /// A huge speed-up is capped so one frame cannot freeze the page: at
    /// most `MAX_STEPS_PER_CALL` steps run and the rest is dropped, not
    /// owed to the next frame.
    #[test]
    fn advance_caps_steps_per_call_and_drops_the_excess() {
        let mut view = View::new(Kind::Tea).unwrap();
        assert_eq!(view.advance(1e6), Ok(MAX_STEPS_PER_CALL));
        assert_eq!(view.advance(0.0), Ok(0));
    }

    /// The heater switch turns the scene's source on and off; on the tea,
    /// which has no heater, it does nothing.
    #[test]
    fn set_heater_switches_the_source_power() {
        let mut room = View::new(Kind::Room).unwrap();
        assert!(room.heater_on());
        room.set_heater(false).unwrap();
        let fire = room.scene().heater.unwrap();
        assert_eq!(room.scene().network.power(fire), Ok(0.0));
        assert!(!room.heater_on());
        let mut tea = View::new(Kind::Tea).unwrap();
        assert!(!tea.heater_on());
        tea.set_heater(true).unwrap();
        assert!(!tea.heater_on());
    }

    /// A probe reads in °C: the tea starts at 80 °C.
    #[test]
    fn celsius_reads_a_probe() {
        let view = View::new(Kind::Tea).unwrap();
        let tea = view.scene().probes[0].node;
        assert!((view.celsius(tea) - 80.0).abs() < 1e-9);
    }

    /// Drawing fills the meshes, the draw-command words and the tick-label
    /// JSON that the page copies out.
    #[test]
    fn draw_fills_meshes_commands_and_labels() {
        let mut view = View::new(Kind::Lamp).unwrap();
        view.advance(60.0).unwrap();
        view.draw(640.0, 360.0);
        assert!(!view.meshes.is_empty());
        assert!(!view.commands.is_empty());
        assert!(view.labels.starts_with('[') && view.labels.ends_with(']'));
    }
}
