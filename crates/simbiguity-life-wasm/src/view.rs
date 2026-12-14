//! Running scene views for `simbiguity-life-wasm`: two-species Lotka–Volterra
//! cycles, the three-species Conservatory predator garden, and Mendelian
//! Punnett-square crosses (`vines` and `mendel`).

use std::string::String;
use std::vec::Vec;

use simbiguity_core::Seconds;
use simbiguity_life::{Garden, LifeError, LotkaVolterra, LotkaVolterraParams};
use simbiguity_plot::Series;
use simbiguity_render::Mesh;

use crate::charts::{auto_bounds, phase_bounds, render_series_chart, SERIES_CAPACITY};
use crate::cross::{build_cross_report, populate_cross_series};
use crate::daisyworld_view::DaisyworldView;
use crate::readouts::{write_cross_json, write_cycles_json, write_garden_json, CrossReport};

/// The five interactive tabs in `site/demos/life/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneKind {
    /// Two-species Lotka–Volterra predator–prey oscillations (`0`).
    Cycles,
    /// Three-species Conservatory garden food chain (`1`).
    Garden,
    /// Conservatory breeding vines with incomplete dominance (`2`).
    Vines,
    /// Mendel's 1866 pea experiments and chi-squared goodness-of-fit (`3`).
    Mendel,
    /// Watson & Lovelock (1983) Daisyworld planetary climate regulation (`4`).
    Daisyworld,
}

impl SceneKind {
    /// Decodes a numeric scene code (`0..=4`).
    pub fn from_code(code: u32) -> Option<SceneKind> {
        match code {
            0 => Some(SceneKind::Cycles),
            1 => Some(SceneKind::Garden),
            2 => Some(SceneKind::Vines),
            3 => Some(SceneKind::Mendel),
            4 => Some(SceneKind::Daisyworld),
            _ => None,
        }
    }

    /// URL slug for this scene.
    pub fn slug(self) -> &'static str {
        match self {
            SceneKind::Cycles => "cycles",
            SceneKind::Garden => "garden",
            SceneKind::Vines => "vines",
            SceneKind::Mendel => "mendel",
            SceneKind::Daisyworld => "daisyworld",
        }
    }
}

/// Complete browser view for one `simbiguity-life` demo tab.
pub struct LifeView {
    kind: SceneKind,
    seed: u64,
    lv: LotkaVolterra,
    lv_initial_invariant: f64,
    garden: Garden,
    garden_start: (f64, f64, f64),
    garden_peak_aphids: f64,
    daisy: DaisyworldView,
    cross_report: CrossReport,
    series_a: Series,
    series_b: Series,
    series_c: Series,
    phase_series: Series,
    eq_marker: Series,
    /// Latest chart meshes built by `draw_chart`.
    pub chart_meshes: Vec<Mesh>,
    /// Latest chart draw-command words.
    pub chart_commands: Vec<u32>,
    /// Latest chart JSON tick labels.
    pub chart_labels: String,
    text: String,
}

impl LifeView {
    /// Creates a new `LifeView` for `kind` with deterministic `seed`.
    pub fn new(kind: SceneKind, seed: u64) -> Result<LifeView, LifeError> {
        let lv = LotkaVolterra::classic(6.0, 1.8)?;
        let lv_initial_invariant = lv.invariant();
        let garden = Garden::balanced()?;
        let garden_start = (garden.aphids(), garden.ladybirds(), garden.birds());
        let cross_mode = if kind == SceneKind::Mendel { 3 } else { 0 };
        let cross_report = build_cross_report(cross_mode, 1, 1, 20, seed)?;

        let mut view = LifeView {
            kind,
            seed,
            lv,
            lv_initial_invariant,
            garden,
            garden_start,
            garden_peak_aphids: garden_start.0,
            daisy: DaisyworldView::new(),
            cross_report,
            series_a: Series::new(SERIES_CAPACITY),
            series_b: Series::new(SERIES_CAPACITY),
            series_c: Series::new(SERIES_CAPACITY),
            phase_series: Series::new(SERIES_CAPACITY),
            eq_marker: Series::new(8),
            chart_meshes: Vec::new(),
            chart_commands: Vec::new(),
            chart_labels: String::new(),
            text: String::new(),
        };

        match kind {
            SceneKind::Cycles => {
                view.reset_population_series();
                view.run_season(28.0)?;
            }
            SceneKind::Garden => {
                view.reset_population_series();
                view.run_season(90.0)?;
            }
            SceneKind::Vines | SceneKind::Mendel => {
                view.rebuild_cross_series();
            }
            SceneKind::Daisyworld => {
                view.set_daisyworld(1.0, false)?;
            }
        }
        Ok(view)
    }

    /// Advances the active population simulation by `dt` time units.
    pub fn step(&mut self, dt: f64) -> Result<(), LifeError> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(LifeError::InvalidTimeStep);
        }
        if dt == 0.0 {
            return Ok(());
        }
        match self.kind {
            SceneKind::Cycles => {
                self.lv.try_step(Seconds(dt))?;
                self.record_cycles_sample();
            }
            SceneKind::Garden => {
                self.garden.try_step(Seconds(dt))?;
                self.record_garden_sample();
            }
            SceneKind::Vines | SceneKind::Mendel => {}
            SceneKind::Daisyworld => {
                self.daisy.step(dt)?;
            }
        }
        Ok(())
    }

    /// Runs a full time span `duration` in `240` smooth plotting slices.
    pub fn run_season(&mut self, duration: f64) -> Result<(), LifeError> {
        if !duration.is_finite() || duration <= 0.0 {
            return Err(LifeError::InvalidParameter("duration"));
        }
        let slices = 240usize;
        let dt = duration / (slices as f64);
        for _ in 0..slices {
            self.step(dt)?;
        }
        Ok(())
    }

    /// Rebuilds the Lotka–Volterra simulation with new initial populations and rate parameters,
    /// then integrates `28.0` time units (~3 cycles).
    pub fn set_cycles(
        &mut self,
        prey: f64,
        predators: f64,
        alpha: f64,
        beta: f64,
        delta: f64,
        gamma: f64,
    ) -> Result<(), LifeError> {
        let params = LotkaVolterraParams {
            alpha,
            beta,
            delta,
            gamma,
        };
        self.lv = LotkaVolterra::new(params, prey, predators)?;
        self.lv_initial_invariant = self.lv.invariant();
        self.reset_population_series();
        self.run_season(28.0)
    }

    /// Rebuilds the Conservatory garden with starting `(aphids, ladybirds, birds)`
    /// and runs a 90-day growing season.
    pub fn set_garden(&mut self, aphids: f64, ladybirds: f64, birds: f64) -> Result<(), LifeError> {
        self.garden = Garden::conservatory(aphids, ladybirds, birds)?;
        self.garden_start = (
            self.garden.aphids(),
            self.garden.ladybirds(),
            self.garden.birds(),
        );
        self.garden_peak_aphids = self.garden_start.0;
        self.reset_population_series();
        self.run_season(90.0)
    }

    /// Configures Daisyworld at star `luminosity` (`lifeless = true` disables daisies)
    /// and ensures the luminosity-sweep curves are populated.
    pub fn set_daisyworld(&mut self, luminosity: f64, lifeless: bool) -> Result<(), LifeError> {
        self.daisy.configure(
            luminosity,
            lifeless,
            &mut self.series_a,
            &mut self.series_b,
            &mut self.series_c,
            &mut self.phase_series,
        )
    }

    /// Configures and runs a Mendelian cross (`mode`: `0` vines incomplete dominance,
    /// `1` Mendel monohybrid 3:1, `2` Mendel dihybrid 9:3:3:1, `3` Mendel 1866 historical counts).
    pub fn set_cross(
        &mut self,
        mode: u32,
        parent_a: u32,
        parent_b: u32,
        count: u32,
        seed: u32,
    ) -> Result<(), LifeError> {
        self.seed = u64::from(seed);
        self.cross_report = build_cross_report(
            mode,
            parent_a,
            parent_b,
            (count as usize).clamp(1, 20_000),
            self.seed,
        )?;
        self.rebuild_cross_series();
        Ok(())
    }

    /// Builds chart `chart_id` (`0` = primary time series / convergence chart,
    /// `1` = phase-plane loop / expected-vs-observed bar chart) for a `width × height` canvas.
    pub fn draw_chart(&mut self, chart_id: u32, width: f64, height: f64) -> Result<(), LifeError> {
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Err(LifeError::InvalidParameter("chart dimensions"));
        }
        let built = match (self.kind, chart_id) {
            (SceneKind::Cycles, 0) => {
                let bounds = auto_bounds(&[&self.series_a, &self.series_b], 10.0, 6.0);
                render_series_chart(
                    &[
                        (&self.series_a, [0.14, 0.54, 0.34, 1.0]),
                        (&self.series_b, [0.82, 0.34, 0.16, 1.0]),
                    ],
                    bounds,
                    width,
                    height,
                )
            }
            (SceneKind::Cycles, 1) => {
                let (eq_x, eq_y) = self.lv.equilibrium();
                let bounds = phase_bounds(&self.phase_series, eq_x, eq_y);
                render_series_chart(
                    &[
                        (&self.phase_series, [0.16, 0.44, 0.76, 1.0]),
                        (&self.eq_marker, [0.82, 0.34, 0.16, 0.85]),
                    ],
                    bounds,
                    width,
                    height,
                )
            }
            (SceneKind::Garden, 0) => {
                let bounds = auto_bounds(
                    &[&self.series_a, &self.series_b, &self.series_c],
                    90.0,
                    80.0,
                );
                render_series_chart(
                    &[
                        (&self.series_a, [0.18, 0.58, 0.32, 1.0]),
                        (&self.series_b, [0.84, 0.33, 0.15, 1.0]),
                        (&self.series_c, [0.18, 0.44, 0.78, 1.0]),
                    ],
                    bounds,
                    width,
                    height,
                )
            }
            (SceneKind::Garden, 1) => {
                let (eq_a, eq_l, _) = self.garden.equilibrium();
                let bounds = phase_bounds(&self.phase_series, eq_a, eq_l);
                render_series_chart(
                    &[
                        (&self.phase_series, [0.18, 0.58, 0.32, 1.0]),
                        (&self.eq_marker, [0.84, 0.33, 0.15, 0.85]),
                    ],
                    bounds,
                    width,
                    height,
                )
            }
            (SceneKind::Vines | SceneKind::Mendel, 0) => {
                let n_max = (self.cross_report.children.len().max(20)) as f64;
                render_series_chart(
                    &[
                        (&self.series_a, [0.14, 0.54, 0.34, 1.0]),
                        (&self.series_b, [0.83, 0.33, 0.15, 1.0]),
                        (&self.series_c, [0.14, 0.41, 0.66, 0.85]),
                    ],
                    (0.0, n_max, 0.0, 1.05),
                    width,
                    height,
                )
            }
            (SceneKind::Vines | SceneKind::Mendel, 1) => {
                let cats = self.cross_report.expected.len().max(2) as f64;
                render_series_chart(
                    &[
                        (&self.phase_series, [0.16, 0.44, 0.76, 0.9]),
                        (&self.eq_marker, [0.83, 0.33, 0.15, 1.0]),
                    ],
                    (0.0, cats + 0.8, 0.0, 1.05),
                    width,
                    height,
                )
            }
            (SceneKind::Daisyworld, id) => self.daisy.draw_chart(
                id,
                &self.series_a,
                &self.series_b,
                &self.series_c,
                &self.phase_series,
                (width, height),
            )?,
            _ => return Err(LifeError::InvalidParameter("chart index must be 0 or 1")),
        };
        self.chart_meshes = built.meshes;
        self.chart_commands = built.commands;
        self.chart_labels = built.labels;
        Ok(())
    }

    /// Formats live JSON readouts into `self.text` and returns the UTF-8 byte slice.
    pub fn format_readouts(&mut self) -> &[u8] {
        match self.kind {
            SceneKind::Cycles => {
                write_cycles_json(&mut self.text, &self.lv, self.lv_initial_invariant);
            }
            SceneKind::Garden => {
                write_garden_json(
                    &mut self.text,
                    &self.garden,
                    self.garden_start,
                    self.garden_peak_aphids,
                );
            }
            SceneKind::Vines | SceneKind::Mendel => {
                write_cross_json(&mut self.text, self.kind.slug(), &self.cross_report);
            }
            SceneKind::Daisyworld => {
                self.daisy.write_readouts(&mut self.text);
            }
        }
        self.text.as_bytes()
    }

    /// Pointer to the UTF-8 readout JSON buffer.
    pub fn text_ptr(&self) -> *const u8 {
        self.text.as_ptr()
    }

    fn reset_population_series(&mut self) {
        self.series_a = Series::new(SERIES_CAPACITY);
        self.series_b = Series::new(SERIES_CAPACITY);
        self.series_c = Series::new(SERIES_CAPACITY);
        self.phase_series = Series::new(SERIES_CAPACITY);
        self.eq_marker = Series::new(8);

        match self.kind {
            SceneKind::Cycles => {
                let (eq_x, eq_y) = self.lv.equilibrium();
                self.eq_marker.push(eq_x * 0.96, eq_y);
                self.eq_marker.push(eq_x * 1.04, eq_y);
                self.record_cycles_sample();
            }
            SceneKind::Garden => {
                let (eq_a, eq_l, _) = self.garden.equilibrium();
                self.eq_marker.push(eq_a * 0.95, eq_l);
                self.eq_marker.push(eq_a * 1.05, eq_l);
                self.record_garden_sample();
            }
            SceneKind::Vines | SceneKind::Mendel | SceneKind::Daisyworld => {}
        }
    }

    fn record_cycles_sample(&mut self) {
        let t = self.lv.time();
        let x = self.lv.prey();
        let y = self.lv.predators();
        self.series_a.push(t, x);
        self.series_b.push(t, y);
        self.phase_series.push(x, y);
    }

    fn record_garden_sample(&mut self) {
        let t = self.garden.time();
        let a = self.garden.aphids();
        let l = self.garden.ladybirds();
        let b = self.garden.birds();
        if a > self.garden_peak_aphids {
            self.garden_peak_aphids = a;
        }
        // Plot aphids in tens (A / 10), ladybirds at 1×, and birds at 10× (B * 10)
        // so all three trophic levels share a readable [0, 200] y-axis.
        self.series_a.push(t, a * 0.1);
        self.series_b.push(t, l);
        self.series_c.push(t, b * 10.0);
        self.phase_series.push(a, l);
    }

    fn rebuild_cross_series(&mut self) {
        self.series_a = Series::new(SERIES_CAPACITY);
        self.series_b = Series::new(SERIES_CAPACITY);
        self.series_c = Series::new(SERIES_CAPACITY);
        self.phase_series = Series::new(64);
        self.eq_marker = Series::new(64);

        populate_cross_series(
            &self.cross_report,
            &mut self.series_a,
            &mut self.series_b,
            &mut self.series_c,
            &mut self.phase_series,
            &mut self.eq_marker,
        );
    }
}
