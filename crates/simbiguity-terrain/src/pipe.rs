//! Fast "storm" mode hydraulic erosion via the shallow-water virtual-pipe model
//! (Mei, Decaudin & Hu 2007, *Fast Hydraulic Erosion Simulation and
//! Visualization on GPU*).
//!
//! Designed for small-scale patches and short storm durations (seconds to
//! minutes) where rainfall collects into fast surface runoff, carves sharp
//! branching gullies down bare slopes, and deposits alluvial fans at the toe.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::float;

use crate::layers::Layers;

/// Gravity acceleration used in hydrostatic pipe flow, `m/s²`.
const GRAVITY: f64 = 9.81;

/// Physical parameters for the shallow-water virtual-pipe storm model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StormParams {
    /// Rainfall intensity, `m/s` (default `0.015`, an intense cloudburst).
    pub rain_rate: f64,
    /// Cross-sectional pipe area coefficient (default `1.0`).
    pub pipe_area: f64,
    /// Sediment transport capacity constant `K_c` (default `0.08`).
    pub sediment_capacity: f64,
    /// Dissolving / erosion rate constant `K_s` (default `0.35`).
    pub erosion_rate: f64,
    /// Deposition rate constant `K_d` (default `0.25`).
    pub deposition_rate: f64,
    /// Evaporation rate `K_e`, `s⁻¹` (default `0.015`).
    pub evaporation_rate: f64,
    /// Minimum effective sine of slope so flat sheets still carry slight sediment.
    pub min_slope_sin: f64,
}

impl Default for StormParams {
    fn default() -> StormParams {
        StormParams {
            rain_rate: 0.015,
            pipe_area: 1.0,
            sediment_capacity: 0.08,
            erosion_rate: 0.35,
            deposition_rate: 0.25,
            evaporation_rate: 0.015,
            min_slope_sin: 0.01,
        }
    }
}

/// Persistent shallow-water virtual-pipe state for storm-mode erosion.
#[derive(Debug, Clone, PartialEq)]
pub struct PipeState {
    /// Outflow flux to left neighbour `(x - 1, y)`, `m³/s`.
    pub flux_l: Vec<f64>,
    /// Outflow flux to right neighbour `(x + 1, y)`, `m³/s`.
    pub flux_r: Vec<f64>,
    /// Outflow flux to top neighbour `(x, y - 1)`, `m³/s`.
    pub flux_t: Vec<f64>,
    /// Outflow flux to bottom neighbour `(x, y + 1)`, `m³/s`.
    pub flux_b: Vec<f64>,
    /// Water velocity along X, `m/s`.
    pub vel_x: Vec<f64>,
    /// Water velocity along Y (grid row), `m/s`.
    pub vel_y: Vec<f64>,
    /// Scratch buffer for semi-Lagrangian sediment advection.
    sediment_next: Vec<f64>,
}

impl PipeState {
    /// Allocates zero-initialized shallow-water pipe buffers for `n` cells.
    pub fn new(n: usize) -> PipeState {
        PipeState {
            flux_l: vec![0.0; n],
            flux_r: vec![0.0; n],
            flux_t: vec![0.0; n],
            flux_b: vec![0.0; n],
            vel_x: vec![0.0; n],
            vel_y: vec![0.0; n],
            sediment_next: vec![0.0; n],
        }
    }

    /// Resets all fluxes and velocities to zero.
    pub fn clear(&mut self) {
        self.flux_l.fill(0.0);
        self.flux_r.fill(0.0);
        self.flux_t.fill(0.0);
        self.flux_b.fill(0.0);
        self.vel_x.fill(0.0);
        self.vel_y.fill(0.0);
        self.sediment_next.fill(0.0);
    }

    /// Advances the shallow-water virtual-pipe storm model by `dt_seconds`.
    ///
    /// Automatically sub-steps large `dt_seconds` into stable hydrodynamic
    /// steps (`<= 0.05 s`) so water depth and sediment stay strictly non-negative.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        width: usize,
        height: usize,
        cell_size: f64,
        params: &StormParams,
        layers: &Layers,
        heights: &mut [f64],
        water_depth: &mut [f64],
        sediment: &mut [f64],
        layer_index: &mut [u8],
        dt_seconds: f64,
    ) {
        if dt_seconds <= 0.0 || width < 3 || height < 3 || cell_size <= 0.0 {
            return;
        }
        let max_dt = 0.05;
        let substeps = (float::floor(dt_seconds / max_dt) as usize + 1).max(1);
        let dt = dt_seconds / substeps as f64;
        for _ in 0..substeps {
            self.substep(
                width,
                height,
                cell_size,
                params,
                layers,
                heights,
                water_depth,
                sediment,
                layer_index,
                dt,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn substep(
        &mut self,
        w: usize,
        h: usize,
        dx: f64,
        params: &StormParams,
        layers: &Layers,
        heights: &mut [f64],
        water: &mut [f64],
        sediment: &mut [f64],
        layer_index: &mut [u8],
        dt: f64,
    ) {
        // 1. Rainfall addition on interior cells (edges drain freely out).
        let rain = params.rain_rate.max(0.0) * dt;
        for y in 1..(h - 1) {
            let row = y * w;
            for x in 1..(w - 1) {
                water[row + x] += rain;
            }
        }

        // 2. Virtual outflow pipe fluxes.
        self.update_fluxes(w, h, dx, params, heights, water, dt);

        // 3. Water depth & velocity update from net fluxes.
        self.update_water_and_velocity(w, h, dx, water, sediment, dt);

        // 4. Erosion & deposition modulated by slope, speed and rock erodibility.
        self.erode_and_deposit(w, h, dx, params, layers, heights, sediment, layer_index, dt);

        // 5. Semi-Lagrangian sediment advection.
        self.advect_sediment(w, h, dx, sediment, dt);

        // 6. Evaporation.
        let keep = (1.0 - params.evaporation_rate * dt).clamp(0.0, 1.0);
        for d in water.iter_mut() {
            *d *= keep;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update_fluxes(
        &mut self,
        w: usize,
        h: usize,
        dx: f64,
        params: &StormParams,
        heights: &[f64],
        water: &[f64],
        dt: f64,
    ) {
        let cell_area = dx * dx;
        let pipe_factor = dt * params.pipe_area * GRAVITY / dx;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let i = row + x;
                let total_h = heights[i] + water[i];

                let fl = if x > 0 {
                    let dh = total_h - (heights[i - 1] + water[i - 1]);
                    (self.flux_l[i] + pipe_factor * dh).max(0.0)
                } else {
                    0.0
                };
                let fr = if x + 1 < w {
                    let dh = total_h - (heights[i + 1] + water[i + 1]);
                    (self.flux_r[i] + pipe_factor * dh).max(0.0)
                } else {
                    0.0
                };
                let ft = if y > 0 {
                    let dh = total_h - (heights[i - w] + water[i - w]);
                    (self.flux_t[i] + pipe_factor * dh).max(0.0)
                } else {
                    0.0
                };
                let fb = if y + 1 < h {
                    let dh = total_h - (heights[i + w] + water[i + w]);
                    (self.flux_b[i] + pipe_factor * dh).max(0.0)
                } else {
                    0.0
                };

                let out_sum = fl + fr + ft + fb;
                let k = if out_sum > 1e-18 {
                    ((water[i] * cell_area) / (out_sum * dt)).min(1.0)
                } else {
                    0.0
                };

                self.flux_l[i] = fl * k;
                self.flux_r[i] = fr * k;
                self.flux_t[i] = ft * k;
                self.flux_b[i] = fb * k;
            }
        }
    }

    fn update_water_and_velocity(
        &mut self,
        w: usize,
        h: usize,
        dx: f64,
        water: &mut [f64],
        sediment: &mut [f64],
        dt: f64,
    ) {
        let cell_area = dx * dx;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let i = row + x;
                let on_edge = x == 0 || y == 0 || x + 1 == w || y + 1 == h;
                if on_edge {
                    water[i] = 0.0;
                    sediment[i] = 0.0;
                    self.vel_x[i] = 0.0;
                    self.vel_y[i] = 0.0;
                    continue;
                }

                let in_l = self.flux_r[i - 1];
                let in_r = self.flux_l[i + 1];
                let in_t = self.flux_b[i - w];
                let in_b = self.flux_t[i + w];

                let out_sum = self.flux_l[i] + self.flux_r[i] + self.flux_t[i] + self.flux_b[i];
                let in_sum = in_l + in_r + in_t + in_b;

                let d1 = water[i];
                let d2 = (d1 + dt * (in_sum - out_sum) / cell_area).max(0.0);
                let d_avg = 0.5 * (d1 + d2);
                water[i] = d2;

                if d_avg > 1e-6 {
                    let qx = 0.5 * ((in_l - self.flux_l[i]) + (self.flux_r[i] - in_r));
                    let qy = 0.5 * ((in_t - self.flux_t[i]) + (self.flux_b[i] - in_b));
                    self.vel_x[i] = qx / (dx * d_avg);
                    self.vel_y[i] = qy / (dx * d_avg);
                } else {
                    self.vel_x[i] = 0.0;
                    self.vel_y[i] = 0.0;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn erode_and_deposit(
        &self,
        w: usize,
        h: usize,
        dx: f64,
        params: &StormParams,
        layers: &Layers,
        heights: &mut [f64],
        sediment: &mut [f64],
        layer_index: &mut [u8],
        dt: f64,
    ) {
        // Normalize rock erodibility relative to soil (1.2e-4) so hard granite
        // resists storm gully incision while soil/sandstone cut rapidly.
        let inv_2dx = 0.5 / dx;
        for y in 1..(h - 1) {
            let row = y * w;
            for x in 1..(w - 1) {
                let i = row + x;
                let gx = (heights[i + 1] - heights[i - 1]) * inv_2dx;
                let gy = (heights[i + w] - heights[i - w]) * inv_2dx;
                let grad = float::sqrt(gx * gx + gy * gy);
                let sin_alpha = (grad / float::sqrt(1.0 + grad * grad)).max(params.min_slope_sin);

                let vx = self.vel_x[i];
                let vy = self.vel_y[i];
                let speed = float::sqrt(vx * vx + vy * vy);

                let capacity = params.sediment_capacity * sin_alpha * speed;
                let (code, layer) = layers.at_elevation(heights[i]);
                let rock_factor = (layer.erodibility / 1.2e-4).clamp(0.05, 4.0);

                if capacity > sediment[i] {
                    let erode = (params.erosion_rate * rock_factor * (capacity - sediment[i]) * dt)
                        .min(0.25 * dx);
                    heights[i] -= erode;
                    sediment[i] += erode;
                } else {
                    let deposit =
                        (params.deposition_rate * (sediment[i] - capacity) * dt).min(sediment[i]);
                    heights[i] += deposit;
                    sediment[i] -= deposit;
                }
                layer_index[i] = if layers.strata().len() == 1 {
                    code
                } else {
                    layers.at_elevation(heights[i]).0
                };
            }
        }
    }

    fn advect_sediment(&mut self, w: usize, h: usize, dx: f64, sediment: &mut [f64], dt: f64) {
        let max_x = (w - 1) as f64;
        let max_y = (h - 1) as f64;
        for y in 0..h {
            let row = y * w;
            for x in 0..w {
                let i = row + x;
                if x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                    self.sediment_next[i] = 0.0;
                    continue;
                }
                let src_x =
                    simbiguity_math::clamp_f64(x as f64 - self.vel_x[i] * dt / dx, 0.0, max_x);
                let src_y =
                    simbiguity_math::clamp_f64(y as f64 - self.vel_y[i] * dt / dx, 0.0, max_y);
                let x0 = float::floor(src_x) as usize;
                let y0 = float::floor(src_y) as usize;
                let x1 = (x0 + 1).min(w - 1);
                let y1 = (y0 + 1).min(h - 1);
                let fx = src_x - x0 as f64;
                let fy = src_y - y0 as f64;
                let s00 = sediment[y0 * w + x0];
                let s10 = sediment[y0 * w + x1];
                let s01 = sediment[y1 * w + x0];
                let s11 = sediment[y1 * w + x1];
                let s0 = s00 + (s10 - s00) * fx;
                let s1 = s01 + (s11 - s01) * fx;
                self.sediment_next[i] = (s0 + (s1 - s0) * fy).max(0.0);
            }
        }
        sediment.copy_from_slice(&self.sediment_next);
    }
}
