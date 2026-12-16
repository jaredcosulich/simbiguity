//! Interactive 2D spatial reaction–diffusion landscape view for
//! `simbiguity-life-wasm`: Fisher–KPP invasion waves, Rosenzweig–MacArthur
//! predator–prey spiral waves and patches, predator-free prey refuges, and
//! seasonal habitat-gradient migration compared against a well-mixed point baseline.

mod presets;
mod readouts;
mod render;

use std::string::String;
use std::vec;
use std::vec::Vec;

use simbiguity_core::Seconds;
use simbiguity_life::{LifeError, SpatialPopulations};
use simbiguity_math::clamp_f64;
use simbiguity_plot::Series;

use crate::charts::{ChartOutput, SERIES_CAPACITY};

use presets::{
    build_preset, circle_cells, grazing_peak_z, seasonal_habitat, PointBaseline, SpatialPreset,
    SPATIAL_NX, SPATIAL_NZ,
};
use readouts::{estimate_front_radius, prey_center_z, write_spatial_readouts};
use render::{draw_spatial_chart, render_rgba};

/// Complete browser state for the Spatial Landscape tab in [`crate::LifeView`].
pub(crate) struct SpatialView {
    preset: SpatialPreset,
    sim: SpatialPopulations,
    /// Synchronized 0D point-model baseline (same initial mean densities, D = 0, no refuge).
    point: PointBaseline,
    diffusion: f64,
    advection: f64,
    stochastic: bool,
    seed: u64,
    min_spatial_prey: f64,
    min_point_prey: f64,
    front_start_x: f64,
    front_start_t: f64,
    measured_wave_speed: f64,
    rgba: Vec<u8>,
    series_spatial_prey: Series,
    series_spatial_pred: Series,
    series_point_prey: Series,
    series_secondary_a: Series,
    series_secondary_b: Series,
}

impl SpatialView {
    /// Creates a new spatial view initialized to the invasion preset.
    pub(crate) fn new(seed: u64) -> Result<Self, LifeError> {
        let setup = build_preset(SpatialPreset::Invasion, 0.25, 0.0, false, seed)?;
        let mut view = Self {
            preset: SpatialPreset::Invasion,
            sim: setup.sim,
            point: setup.point,
            diffusion: 0.25,
            advection: 0.0,
            stochastic: false,
            seed,
            min_spatial_prey: 0.0,
            min_point_prey: 0.0,
            front_start_x: 0.0,
            front_start_t: 0.0,
            measured_wave_speed: 0.0,
            rgba: vec![0u8; SPATIAL_NX * SPATIAL_NZ * 4],
            series_spatial_prey: Series::new(SERIES_CAPACITY),
            series_spatial_pred: Series::new(SERIES_CAPACITY),
            series_point_prey: Series::new(SERIES_CAPACITY),
            series_secondary_a: Series::new(SERIES_CAPACITY),
            series_secondary_b: Series::new(SERIES_CAPACITY),
        };
        view.finish_setup(setup.warmup_steps, setup.warmup_dt)?;
        Ok(view)
    }

    /// Configures a built-in spatial ecology preset and runs its warm-up so the
    /// live canvas immediately displays the signature spatial phenomenon.
    pub(crate) fn configure(
        &mut self,
        preset_code: u32,
        diffusion: f64,
        advection: f64,
        stochastic: bool,
    ) -> Result<(), LifeError> {
        let preset = SpatialPreset::from_code(preset_code)
            .ok_or(LifeError::InvalidParameter("spatial_preset"))?;
        if !diffusion.is_finite() || diffusion < 0.0 {
            return Err(LifeError::InvalidParameter("diffusion"));
        }
        if !advection.is_finite() || advection < 0.0 {
            return Err(LifeError::InvalidParameter("advection"));
        }

        self.preset = preset;
        self.diffusion = diffusion;
        self.advection = advection;
        self.stochastic = stochastic;

        let setup = build_preset(preset, diffusion, advection, stochastic, self.seed)?;
        self.sim = setup.sim;
        self.point = setup.point;
        self.finish_setup(setup.warmup_steps, setup.warmup_dt)
    }

    fn finish_setup(&mut self, warmup_steps: usize, warmup_dt: f64) -> Result<(), LifeError> {
        self.reset_series();
        self.advance_recorded(warmup_steps, warmup_dt)?;

        if self.preset == SpatialPreset::Invasion {
            self.front_start_x = estimate_front_radius(&self.sim);
            self.front_start_t = self.sim.time();
            self.advance_recorded(16, 0.25)?;
            let dt_front = self.sim.time() - self.front_start_t;
            self.measured_wave_speed = if dt_front > 0.0 {
                (estimate_front_radius(&self.sim) - self.front_start_x).max(0.0) / dt_front
            } else {
                0.0
            };
        }

        render_rgba(&self.sim, &mut self.rgba);
        Ok(())
    }

    /// Advances the spatial landscape and synchronized point baseline by `dt`.
    pub(crate) fn step(&mut self, dt: f64) -> Result<(), LifeError> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(LifeError::InvalidTimeStep);
        }
        if dt == 0.0 {
            return Ok(());
        }
        if self.preset == SpatialPreset::Migration {
            let next_t = self.sim.time() + dt;
            let hab = seasonal_habitat(self.sim.grid(), next_t);
            self.sim.set_habitat(hab)?;
        }
        self.sim.try_step(Seconds(dt))?;
        self.point.step(dt);
        self.record_sample();
        if self.preset == SpatialPreset::Invasion {
            let dt_front = self.sim.time() - self.front_start_t;
            if dt_front > 0.5 {
                let r = estimate_front_radius(&self.sim);
                if r < self.sim.grid().width() * 0.9 {
                    self.measured_wave_speed = (r - self.front_start_x).max(0.0) / dt_front;
                }
            }
        }
        render_rgba(&self.sim, &mut self.rgba);
        Ok(())
    }

    /// Applies an interactive brush action on the map at normalized coordinates `(u, v) ∈ [0, 1]²`.
    ///
    /// - `tool = 0`: release rabbits
    /// - `tool = 1`: release foxes
    /// - `tool = 2`: paint predator-free refuge
    /// - `tool = 3`: erase refuge
    pub(crate) fn interact(
        &mut self,
        tool: u32,
        u: f64,
        v: f64,
        norm_radius: f64,
    ) -> Result<(), LifeError> {
        if !u.is_finite() || !v.is_finite() || !norm_radius.is_finite() {
            return Err(LifeError::InvalidParameter("interact"));
        }
        let u = clamp_f64(u, 0.0, 1.0);
        let v = clamp_f64(v, 0.0, 1.0);
        let g = self.sim.grid();
        let wx = g.origin_x + u * g.width();
        let wz = g.origin_z + v * g.depth();
        let rad_world = clamp_f64(norm_radius, 0.02, 0.35) * g.width();

        match tool {
            0 => self.sim.release_patch(wx, wz, rad_world, 0, 18.0)?,
            1 => self.sim.release_patch(wx, wz, rad_world, 1, 10.0)?,
            2 | 3 => {
                let cx = ((u * g.nx as f64) as usize).min(g.nx - 1);
                let cz = ((v * g.nz as f64) as usize).min(g.nz - 1);
                let rad_cells = clamp_f64(norm_radius, 0.02, 0.35) * (g.nx as f64);
                let cells = circle_cells(cx, cz, rad_cells);
                if tool == 2 {
                    self.sim.add_refuge(&cells);
                } else {
                    self.sim.clear_refuge(&cells);
                }
            }
            _ => return Err(LifeError::InvalidParameter("spatial_tool")),
        }
        render_rgba(&self.sim, &mut self.rgba);
        Ok(())
    }

    /// Returns pointer to the `SPATIAL_NX × SPATIAL_NZ × 4` RGBA map texture.
    pub(crate) fn rgba_ptr(&self) -> *const u8 {
        self.rgba.as_ptr()
    }

    /// Returns byte length of the RGBA map texture.
    pub(crate) fn rgba_len(&self) -> u32 {
        self.rgba.len() as u32
    }

    /// Renders Spatial chart `0` or `1`.
    pub(crate) fn draw_chart(
        &self,
        chart_id: u32,
        size: (f64, f64),
    ) -> Result<ChartOutput, LifeError> {
        draw_spatial_chart(
            self.preset,
            &self.sim,
            &self.series_spatial_prey,
            &self.series_spatial_pred,
            &self.series_point_prey,
            &self.series_secondary_a,
            &self.series_secondary_b,
            chart_id,
            size,
        )
    }

    /// Formats live JSON readouts for the Spatial Landscape tab.
    pub(crate) fn write_readouts(&self, out: &mut String) {
        write_spatial_readouts(
            out,
            self.preset,
            &self.sim,
            &self.point,
            self.diffusion,
            self.advection,
            self.stochastic,
            self.min_spatial_prey,
            self.min_point_prey,
            self.measured_wave_speed,
        );
    }

    fn reset_series(&mut self) {
        self.series_spatial_prey = Series::new(SERIES_CAPACITY);
        self.series_spatial_pred = Series::new(SERIES_CAPACITY);
        self.series_point_prey = Series::new(SERIES_CAPACITY);
        self.series_secondary_a = Series::new(SERIES_CAPACITY);
        self.series_secondary_b = Series::new(SERIES_CAPACITY);
        self.min_spatial_prey = self.sim.mean_density(0);
        self.min_point_prey = self.point.u;
        self.measured_wave_speed = 0.0;
        self.record_sample();
    }

    fn advance_recorded(&mut self, steps: usize, dt: f64) -> Result<(), LifeError> {
        for _ in 0..steps {
            if self.preset == SpatialPreset::Migration {
                let next_t = self.sim.time() + dt;
                let hab = seasonal_habitat(self.sim.grid(), next_t);
                self.sim.set_habitat(hab)?;
            }
            self.sim.try_step(Seconds(dt))?;
            self.point.step(dt);
            self.record_sample();
        }
        Ok(())
    }

    fn record_sample(&mut self) {
        let t = self.sim.time();
        let sp_u = self.sim.mean_density(0);
        let sp_v = self.sim.mean_density(1);
        let pt_u = self.point.u;
        let pt_v = self.point.v;

        if sp_u < self.min_spatial_prey {
            self.min_spatial_prey = sp_u;
        }
        if pt_u < self.min_point_prey {
            self.min_point_prey = pt_u;
        }

        self.series_spatial_prey.push(t, sp_u);
        self.series_spatial_pred.push(t, sp_v);
        self.series_point_prey.push(t, pt_u);

        match self.preset {
            SpatialPreset::Migration => {
                self.series_secondary_a.push(t, prey_center_z(&self.sim));
                self.series_secondary_b
                    .push(t, grazing_peak_z(self.sim.grid(), t));
            }
            SpatialPreset::Spirals | SpatialPreset::Refuge => {
                self.series_secondary_a.push(sp_u, sp_v);
                self.series_secondary_b.push(pt_u, pt_v);
            }
            SpatialPreset::Invasion => {}
        }
    }

    /// Mixes this spatial ecology simulation state into `fp`.
    pub(crate) fn mix_fingerprint(&self, fp: &mut simbiguity_core::Fingerprint) {
        use simbiguity_core::Simulation;
        let st = self.sim.state();
        fp.f64(st.time).u64(st.steps).usize(st.densities.len());
        for grid in &st.densities {
            fp.f64s(grid);
        }
    }
}
