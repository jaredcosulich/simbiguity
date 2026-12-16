//! Daisyworld scene state, luminosity-sweep caching, and `simbiguity-plot`
//! chart rendering for `simbiguity-life-wasm`.

use std::string::String;
use std::vec::Vec;

use simbiguity_core::Seconds;
use simbiguity_life::{
    DaisySpecies, Daisyworld, DaisyworldParams, DaisyworldSweepPoint, LifeError,
    CLASSIC_BLACK_ALBEDO, CLASSIC_WHITE_ALBEDO,
};
use simbiguity_plot::Series;

use crate::charts::{render_series_chart, ChartOutput, SERIES_CAPACITY};
use crate::daisyworld_readouts::write_daisyworld_json;

/// Lower bound of the Daisyworld luminosity sweep plotted in the browser.
pub(crate) const DAISY_L_MIN: f64 = 0.5;
/// Upper bound of the Daisyworld luminosity sweep plotted in the browser.
pub(crate) const DAISY_L_MAX: f64 = 2.0;
/// Sample count for the Daisyworld luminosity sweep curves.
const DAISY_SWEEP_SAMPLES: usize = 151;

/// Encapsulates the Daisyworld planet, cached luminosity sweep, and chart
/// indicator markers for [`crate::LifeView`].
pub(crate) struct DaisyworldView {
    world: Daisyworld,
    sweep: Vec<DaisyworldSweepPoint>,
    lifeless: bool,
    marker_temp: Series,
    marker_cov: Series,
}

impl DaisyworldView {
    /// Creates a classic Daisyworld view without eagerly running the sweep
    /// until the Daisyworld tab is activated.
    pub(crate) fn new() -> Self {
        Self {
            world: Daisyworld::classic(),
            sweep: Vec::new(),
            lifeless: false,
            marker_temp: Series::new(8),
            marker_cov: Series::new(8),
        }
    }

    /// Advances the planet simulation by `dt`.
    pub(crate) fn step(&mut self, dt: f64) -> Result<(), LifeError> {
        self.world.try_step(Seconds(dt))
    }

    /// Configures Daisyworld at star `luminosity` (`lifeless = true` disables
    /// daisies), lazily computes the luminosity-sweep curves, and populates the
    /// shared plot series when the sweep is first computed.
    pub(crate) fn configure(
        &mut self,
        luminosity: f64,
        lifeless: bool,
        series_a: &mut Series,
        series_b: &mut Series,
        series_c: &mut Series,
        phase_series: &mut Series,
    ) -> Result<(), LifeError> {
        if !luminosity.is_finite() || luminosity < 0.0 {
            return Err(LifeError::InvalidParameter("luminosity"));
        }
        self.lifeless = lifeless;
        if self.sweep.is_empty() {
            let base = Daisyworld::classic();
            self.sweep =
                base.sweep_luminosity_detailed(DAISY_L_MIN..=DAISY_L_MAX, DAISY_SWEEP_SAMPLES);
            populate_sweep_series(&self.sweep, series_a, series_b, series_c, phase_series);
        }

        let mut world = if lifeless {
            Daisyworld::new(DaisyworldParams::classic(), luminosity, Vec::new())?
        } else if let Some(prev) = self
            .sweep
            .iter()
            .rev()
            .find(|pt| pt.luminosity <= luminosity)
        {
            let seeded_b = prev.black_coverage.max(0.01);
            let seeded_w = prev.white_coverage.max(0.01);
            Daisyworld::new(
                DaisyworldParams::classic(),
                luminosity,
                std::vec![
                    DaisySpecies::new(CLASSIC_BLACK_ALBEDO, seeded_b),
                    DaisySpecies::new(CLASSIC_WHITE_ALBEDO, seeded_w),
                ],
            )?
        } else {
            let mut w = Daisyworld::classic();
            w.set_luminosity(luminosity)?;
            w
        };
        if !lifeless {
            world.relax_to_equilibrium(0.01, 100.0)?;
        }
        self.world = world;
        self.update_markers(luminosity);
        Ok(())
    }

    /// Renders Daisyworld chart `0` (temperature vs `L`) or `1` (daisy coverage vs `L`).
    pub(crate) fn draw_chart(
        &self,
        chart_id: u32,
        series_a: &Series,
        series_b: &Series,
        series_c: &Series,
        phase_series: &Series,
        size: (f64, f64),
    ) -> Result<ChartOutput, LifeError> {
        let (width, height) = size;
        match chart_id {
            0 => {
                if self.lifeless {
                    Ok(render_series_chart(
                        &[
                            (series_b, [0.84, 0.33, 0.15, 1.0]),
                            (&self.marker_temp, [0.16, 0.44, 0.76, 0.95]),
                        ],
                        (DAISY_L_MIN, DAISY_L_MAX, -25.0, 85.0),
                        width,
                        height,
                    ))
                } else {
                    Ok(render_series_chart(
                        &[
                            (series_a, [0.14, 0.54, 0.34, 1.0]),
                            (series_b, [0.84, 0.33, 0.15, 0.85]),
                            (&self.marker_temp, [0.16, 0.44, 0.76, 0.95]),
                        ],
                        (DAISY_L_MIN, DAISY_L_MAX, -25.0, 85.0),
                        width,
                        height,
                    ))
                }
            }
            1 => Ok(render_series_chart(
                &[
                    (phase_series, [0.14, 0.16, 0.20, 1.0]),
                    (series_c, [0.16, 0.44, 0.76, 1.0]),
                    (&self.marker_cov, [0.84, 0.33, 0.15, 0.95]),
                ],
                (DAISY_L_MIN, DAISY_L_MAX, 0.0, 0.85),
                width,
                height,
            )),
            _ => Err(LifeError::InvalidParameter("chart index must be 0 or 1")),
        }
    }

    /// Formats live Daisyworld JSON readouts into `out`.
    pub(crate) fn write_readouts(&self, out: &mut String) {
        write_daisyworld_json(out, &self.world, &self.sweep, self.lifeless);
    }

    /// Mixes this Daisyworld's live simulation state into `fp`.
    pub(crate) fn mix_fingerprint(&self, fp: &mut simbiguity_core::Fingerprint) {
        use simbiguity_core::Simulation;
        let st = self.world.state();
        fp.u8(u8::from(self.lifeless))
            .f64(st.time)
            .u64(st.steps)
            .f64(st.luminosity)
            .usize(st.species.len());
        for sp in &st.species {
            fp.f64(sp.albedo).f64(sp.coverage);
        }
    }

    fn update_markers(&mut self, luminosity: f64) {
        self.marker_temp = Series::new(4);
        self.marker_temp.push(luminosity, -25.0);
        self.marker_temp.push(luminosity, 85.0);

        self.marker_cov = Series::new(4);
        self.marker_cov.push(luminosity, 0.0);
        self.marker_cov.push(luminosity, 0.85);
    }
}

fn populate_sweep_series(
    sweep: &[DaisyworldSweepPoint],
    series_a: &mut Series,
    series_b: &mut Series,
    series_c: &mut Series,
    phase_series: &mut Series,
) {
    *series_a = Series::new(SERIES_CAPACITY);
    *series_b = Series::new(SERIES_CAPACITY);
    *series_c = Series::new(SERIES_CAPACITY);
    *phase_series = Series::new(SERIES_CAPACITY);
    for pt in sweep {
        series_a.push(pt.luminosity, pt.planet_temp_c);
        series_b.push(pt.luminosity, pt.bare_temp_c);
        phase_series.push(pt.luminosity, pt.black_coverage);
        series_c.push(pt.luminosity, pt.white_coverage);
    }
}
