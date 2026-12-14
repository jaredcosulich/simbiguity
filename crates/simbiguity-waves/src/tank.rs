//! A ripple tank: waves on a 2D sheet of water, with walls, slits and
//! sources. The classic way to *see* interference and diffraction.
//!
//! ## The equation and scheme
//!
//! Small ripples obey the 2D wave equation `∂²u/∂t² = c²(∂²u/∂x² + ∂²u/∂y²)`.
//! The tank is a grid of square cells `h` metres across; each step applies
//! the same leapfrog update as [`crate::Line`], with a **nine-point
//! isotropic Laplacian**:
//!
//! ```text
//! h²∇²u ≈ ⅔·(four edge neighbours) + ⅙·(four corner neighbours) − (10/3)·u
//! ```
//!
//! The simpler five-point Laplacian (edge neighbours only) lets waves run a
//! little faster along the diagonals than along the grid lines. That sounds
//! harmless, but two slits see a screen point at different angles, so the
//! speed mismatch adds a false phase difference and stretches Young's
//! fringes by about 6% at ten cells per wavelength. The nine-point stencil's
//! leading error is the same in every direction, so that bias disappears.
//!
//! Its CFL limit is `C = c·dt/h ≤ √3/2 ≈ 0.866`: the fastest-changing pattern
//! the grid can hold, a checkerboard, must still be followed.
//!
//! ## Walls, sources and edges
//!
//! * A **wall** cell holds the water still (`u = 0`), so waves reflect off it.
//!   A barrier with two gaps is a **double slit**.
//! * A **source** cell is driven up and down as `A·sin(2πft)`: a dipper
//!   bobbing in the water. A **line source** drives a whole column at once,
//!   making straight (plane) wavefronts.
//! * The tank's **absorbing edges** are a sponge layer: a band of cells whose
//!   damping rises smoothly (as the square of depth) toward the border. A
//!   wave entering it fades away before it can bounce back, so the tank acts
//!   like a small window onto open water. (A true *perfectly matched layer*
//!   is reflectionless for every angle; this graded sponge is the simpler
//!   cousin and reflects well under a percent at the widths used here.)
//!
//! ## Two-slit interference
//!
//! Two slits `d` apart, lit by waves of wavelength `λ`, act as two sources in
//! step. On a screen `L` away the waves arrive in step (bright) wherever the
//! paths differ by a whole number of wavelengths, giving bright fringes
//! `λL/d` apart (Young, 1804). Move the slits closer and the fringes spread.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_core::{FixedClock, Seconds};
use simbiguity_math::float;

use crate::error::{non_negative, positive, WaveError};

/// The largest stable Courant number for the tank's nine-point scheme:
/// `√3/2`. A checkerboard mode makes the stencil's Laplacian `−16/(3h²)`,
/// and leapfrog stays stable while `C²·16/3 ≤ 4`.
pub const TANK_CFL_LIMIT: f64 = 0.866_025_403_784_438_6;

/// How to build a [`Tank`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TankParams {
    /// Tank size along x, in metres.
    pub width: f64,
    /// Tank size along y, in metres.
    pub height: f64,
    /// Cell size `h` in metres. About a tenth of the shortest wavelength
    /// keeps waves from drifting off their true speed.
    pub spacing: f64,
    /// Ripple speed `c` in metres per second.
    pub wave_speed: f64,
    /// Time step in seconds; must satisfy `c·dt/h ≤ √3/2`.
    pub dt: f64,
    /// Depth of the absorbing sponge on every edge, in metres. Zero makes
    /// the border a reflecting wall.
    pub absorbing_width: f64,
}

/// A driven point in the water.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    /// Cell column.
    pub i: usize,
    /// Cell row.
    pub j: usize,
    /// Driving frequency in hertz.
    pub frequency: f64,
    /// Driving amplitude.
    pub amplitude: f64,
}

/// A change requested of a [`Tank`] from outside.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TankInput {
    /// Add a bobbing point source at `(x, y)` metres.
    PointSource {
        /// x position in metres.
        x: f64,
        /// y position in metres.
        y: f64,
        /// Frequency in hertz.
        frequency: f64,
        /// Amplitude.
        amplitude: f64,
    },
    /// Stop all sources and still the water (walls stay).
    Calm,
}

/// A 2D ripple tank. See the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct Tank {
    params: TankParams,
    nx: usize,
    ny: usize,
    courant: f64,
    wall: Vec<bool>,
    sigma_dt: Vec<f64>,
    prev: Vec<f64>,
    cur: Vec<f64>,
    next: Vec<f64>,
    sources: Vec<Source>,
    intensity_sum: Vec<f64>,
    intensity_steps: u64,
    clock: FixedClock,
    steps: u64,
}

impl Tank {
    /// Builds a still tank with no walls or sources.
    ///
    /// # Errors
    /// [`WaveError::InvalidParameter`] for non-positive sizes, speed or step,
    /// a tank under 3×3 cells or over 4 million, or a negative sponge width;
    /// [`WaveError::CflViolated`] if `c·dt/h > √3/2`.
    pub fn new(params: TankParams) -> Result<Tank, WaveError> {
        positive(params.width, "width")?;
        positive(params.height, "height")?;
        positive(params.spacing, "spacing")?;
        positive(params.wave_speed, "wave speed")?;
        positive(params.dt, "time step")?;
        non_negative(params.absorbing_width, "absorbing width")?;
        if params.dt < 1e-9 {
            return Err(WaveError::InvalidParameter("time step (below 1 ns)"));
        }
        let nx = float::round(params.width / params.spacing) + 1.0;
        let ny = float::round(params.height / params.spacing) + 1.0;
        if nx < 3.0 || ny < 3.0 || nx * ny > 4.0e6 {
            return Err(WaveError::InvalidParameter(
                "grid size (need 3×3 to 4 million cells)",
            ));
        }
        let (nx, ny) = (nx as usize, ny as usize);
        let courant = params.wave_speed * params.dt / params.spacing;
        if courant > TANK_CFL_LIMIT + 1e-12 {
            return Err(WaveError::CflViolated {
                courant,
                limit: TANK_CFL_LIMIT,
            });
        }
        let cells = nx * ny;
        let mut tank = Tank {
            params,
            nx,
            ny,
            courant,
            wall: vec![false; cells],
            sigma_dt: vec![0.0; cells],
            prev: vec![0.0; cells],
            cur: vec![0.0; cells],
            next: vec![0.0; cells],
            sources: Vec::new(),
            intensity_sum: vec![0.0; cells],
            intensity_steps: 0,
            clock: FixedClock::new(Seconds(params.dt)).with_max_steps(u32::MAX),
            steps: 0,
        };
        tank.build_sponge();
        Ok(tank)
    }

    /// Fills `sigma_dt` with the graded sponge: `σ = σmax·(depth/w)²` where
    /// `σmax = 10·c/w` absorbs all but about a thousandth of a wave's
    /// amplitude on its round trip in and out of the layer.
    fn build_sponge(&mut self) {
        let w_cells = self.params.absorbing_width / self.params.spacing;
        if w_cells < 1.0 {
            return;
        }
        let sigma_max = 10.0 * self.params.wave_speed / self.params.absorbing_width;
        for j in 0..self.ny {
            for i in 0..self.nx {
                let edge = i.min(j).min(self.nx - 1 - i).min(self.ny - 1 - j) as f64;
                if edge < w_cells {
                    let depth = (w_cells - edge) / w_cells;
                    self.sigma_dt[j * self.nx + i] = sigma_max * depth * depth * self.params.dt;
                }
            }
        }
    }

    /// The parameters this tank was built from.
    pub fn params(&self) -> &TankParams {
        &self.params
    }

    /// Cells along x.
    pub fn nx(&self) -> usize {
        self.nx
    }

    /// Cells along y.
    pub fn ny(&self) -> usize {
        self.ny
    }

    /// The Courant number `c·dt/h`.
    pub fn courant(&self) -> f64 {
        self.courant
    }

    /// Simulated time in seconds.
    pub fn time(&self) -> f64 {
        self.steps as f64 * self.params.dt
    }

    /// Steps taken since the tank was built.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// The water height of every cell, row by row (`index = j·nx + i`).
    pub fn field(&self) -> &[f64] {
        &self.cur
    }

    /// Whether each cell is wall, row by row.
    pub fn walls(&self) -> &[bool] {
        &self.wall
    }

    /// The sources driving the tank.
    pub fn sources(&self) -> &[Source] {
        &self.sources
    }

    /// The cell `(i, j)` containing the point `(x, y)` metres.
    ///
    /// # Errors
    /// [`WaveError::OutOfBounds`] if the point is outside the tank.
    pub fn cell_at(&self, x: f64, y: f64) -> Result<(usize, usize), WaveError> {
        let i = float::round(x / self.params.spacing);
        let j = float::round(y / self.params.spacing);
        if !(0.0..self.nx as f64).contains(&i) || !(0.0..self.ny as f64).contains(&j) {
            return Err(WaveError::OutOfBounds);
        }
        Ok((i as usize, j as usize))
    }

    /// Makes every cell in the rectangle `[x0, x1] × [y0, y1]` (metres) wall.
    ///
    /// # Errors
    /// [`WaveError::OutOfBounds`] if a corner lies outside the tank.
    pub fn add_wall(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) -> Result<(), WaveError> {
        let (i0, j0) = self.cell_at(x0.min(x1), y0.min(y1))?;
        let (i1, j1) = self.cell_at(x0.max(x1), y0.max(y1))?;
        for j in j0..=j1 {
            for i in i0..=i1 {
                let k = j * self.nx + i;
                self.wall[k] = true;
                self.cur[k] = 0.0;
                self.prev[k] = 0.0;
            }
        }
        Ok(())
    }

    /// A one-cell-thick barrier across the whole tank at `x` metres, with a
    /// gap `slit_width` wide centred on each `y` in `slit_centres`.
    ///
    /// # Errors
    /// [`WaveError::OutOfBounds`] if `x` or a slit lies outside the tank;
    /// [`WaveError::InvalidParameter`] for a non-positive slit width.
    pub fn add_barrier(
        &mut self,
        x: f64,
        slit_centres: &[f64],
        slit_width: f64,
    ) -> Result<(), WaveError> {
        positive(slit_width, "slit width")?;
        let (i, _) = self.cell_at(x, 0.0)?;
        let h = self.params.spacing;
        for j in 0..self.ny {
            let y = j as f64 * h;
            let open = slit_centres
                .iter()
                .any(|c| (y - c).abs() <= slit_width / 2.0 + 1e-12);
            let k = j * self.nx + i;
            self.wall[k] = !open;
            self.cur[k] = 0.0;
            self.prev[k] = 0.0;
        }
        for c in slit_centres {
            self.cell_at(x, *c)?;
        }
        Ok(())
    }

    /// Adds a point source at `(x, y)` metres.
    ///
    /// # Errors
    /// [`WaveError::OutOfBounds`] outside the tank;
    /// [`WaveError::InvalidParameter`] for a non-positive frequency.
    pub fn add_point_source(
        &mut self,
        x: f64,
        y: f64,
        frequency: f64,
        amplitude: f64,
    ) -> Result<(), WaveError> {
        positive(frequency, "frequency")?;
        let (i, j) = self.cell_at(x, y)?;
        self.sources.push(Source {
            i,
            j,
            frequency,
            amplitude,
        });
        Ok(())
    }

    /// Adds a line source: every non-wall cell of the column at `x` metres
    /// is driven in step, sending straight wavefronts across the tank.
    ///
    /// # Errors
    /// As [`Tank::add_point_source`].
    pub fn add_line_source(
        &mut self,
        x: f64,
        frequency: f64,
        amplitude: f64,
    ) -> Result<(), WaveError> {
        positive(frequency, "frequency")?;
        let (i, _) = self.cell_at(x, 0.0)?;
        for j in 1..self.ny - 1 {
            if !self.wall[j * self.nx + i] {
                self.sources.push(Source {
                    i,
                    j,
                    frequency,
                    amplitude,
                });
            }
        }
        Ok(())
    }

    /// Drops a smooth circular ripple impulse centred at `(x, y)` metres with
    /// radius `radius` metres and peak height `amplitude`. Both `cur` and
    /// `prev` are displaced equally so the water starts from rest and expands
    /// outward as a single clean ring.
    ///
    /// # Errors
    /// [`WaveError::OutOfBounds`] if `(x, y)` is outside the tank;
    /// [`WaveError::InvalidParameter`] if `radius` is non-positive or
    /// `amplitude` is not finite.
    pub fn drop_impulse(
        &mut self,
        x: f64,
        y: f64,
        radius: f64,
        amplitude: f64,
    ) -> Result<(), WaveError> {
        positive(radius, "drop radius")?;
        if !amplitude.is_finite() {
            return Err(WaveError::InvalidParameter("drop amplitude"));
        }
        let _ = self.cell_at(x, y)?;
        let h = self.params.spacing;
        let i0 = (float::floor((x - radius) / h) as isize).max(1) as usize;
        let i1 = (float::floor((x + radius) / h) as isize + 1).min(self.nx as isize - 2) as usize;
        let j0 = (float::floor((y - radius) / h) as isize).max(1) as usize;
        let j1 = (float::floor((y + radius) / h) as isize + 1).min(self.ny as isize - 2) as usize;
        for j in j0..=j1 {
            let dy = j as f64 * h - y;
            for i in i0..=i1 {
                let k = j * self.nx + i;
                if self.wall[k] {
                    continue;
                }
                let dx = i as f64 * h - x;
                let r = float::sqrt(dx * dx + dy * dy);
                if r < radius {
                    let w = 0.5 * (1.0 + float::cos(core::f64::consts::PI * r / radius));
                    let dh = amplitude * w;
                    self.cur[k] += dh;
                    self.prev[k] += dh;
                }
            }
        }
        Ok(())
    }

    /// Advances one time step.
    pub fn advance(&mut self) {
        let nx = self.nx;
        let c2 = self.courant * self.courant;
        for j in 1..self.ny - 1 {
            let row = j * nx;
            for i in 1..nx - 1 {
                let k = row + i;
                if self.wall[k] {
                    self.next[k] = 0.0;
                    continue;
                }
                let u = self.cur[k];
                let c = &self.cur;
                let edges = c[k + 1] + c[k - 1] + c[k + nx] + c[k - nx];
                let corners = c[k + nx + 1] + c[k + nx - 1] + c[k - nx + 1] + c[k - nx - 1];
                let lap = (2.0 / 3.0) * edges + (1.0 / 6.0) * corners - (10.0 / 3.0) * u;
                let loss = self.sigma_dt[k];
                self.next[k] = (2.0 * u - (1.0 - loss) * self.prev[k] + c2 * lap) / (1.0 + loss);
            }
        }
        self.steps += 1;
        let t = self.time();
        for s in &self.sources {
            // Ramp the drive up over the first two cycles so the start
            // does not send a sharp shock across the tank.
            let ramp = (t * s.frequency / 2.0).min(1.0);
            let phase = 2.0 * core::f64::consts::PI * s.frequency * t;
            self.next[s.j * nx + s.i] = s.amplitude * ramp * float::sin(phase);
        }
        core::mem::swap(&mut self.prev, &mut self.cur);
        core::mem::swap(&mut self.cur, &mut self.next);
        for (sum, u) in self.intensity_sum.iter_mut().zip(&self.cur) {
            *sum += u * u;
        }
        self.intensity_steps += 1;
    }

    /// Forgets the intensity collected so far; call once the waves have
    /// settled into a steady pattern.
    pub fn reset_intensity(&mut self) {
        self.intensity_sum.iter_mut().for_each(|s| *s = 0.0);
        self.intensity_steps = 0;
    }

    /// The time-averaged intensity `⟨u²⟩` of the cell `(i, j)` since the
    /// last [`Tank::reset_intensity`]. Bright fringes are where it is large.
    pub fn intensity(&self, i: usize, j: usize) -> f64 {
        if self.intensity_steps == 0 || i >= self.nx || j >= self.ny {
            return 0.0;
        }
        self.intensity_sum[j * self.nx + i] / self.intensity_steps as f64
    }

    /// The averaged intensity down the column at `x` metres, bottom to top:
    /// what a screen standing there would show.
    ///
    /// # Errors
    /// [`WaveError::OutOfBounds`] if `x` is outside the tank.
    pub fn screen(&self, x: f64) -> Result<Vec<f64>, WaveError> {
        let (i, _) = self.cell_at(x, 0.0)?;
        Ok((0..self.ny).map(|j| self.intensity(i, j)).collect())
    }
}

/// The distance between neighbouring bright fringes in a screen profile,
/// measured around the brightest fringe nearest the middle.
///
/// Peaks are found as local maxima above a fifth of the brightest, refined
/// with a parabola through each peak and its neighbours, then the gaps to
/// the fringes either side of the central one are averaged. `spacing` is the
/// distance between profile samples in metres. `None` if fewer than three
/// fringes are visible.
pub fn fringe_spacing(profile: &[f64], spacing: f64) -> Option<f64> {
    let loudest = profile.iter().cloned().fold(0.0_f64, f64::max);
    if loudest <= 0.0 || profile.len() < 3 {
        return None;
    }
    let mut peaks: Vec<f64> = Vec::new();
    for k in 1..profile.len() - 1 {
        let (a, b, c) = (profile[k - 1], profile[k], profile[k + 1]);
        if b > a && b >= c && b > 0.2 * loudest {
            let curve = a - 2.0 * b + c;
            let offset = if curve != 0.0 {
                0.5 * (a - c) / curve
            } else {
                0.0
            };
            peaks.push((k as f64 + offset) * spacing);
        }
    }
    if peaks.len() < 3 {
        return None;
    }
    let middle = (profile.len() - 1) as f64 * spacing / 2.0;
    let mut centre = 0;
    for (n, p) in peaks.iter().enumerate() {
        if (p - middle).abs() < (peaks[centre] - middle).abs() {
            centre = n;
        }
    }
    if centre == 0 || centre + 1 >= peaks.len() {
        return None;
    }
    Some(0.5 * (peaks[centre + 1] - peaks[centre - 1]))
}

/// A ready-made two-slit experiment: plane waves from a line source pass a
/// barrier with two narrow slits, and a screen line stands behind it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DoubleSlit {
    /// Wavelength `λ` in metres.
    pub wavelength: f64,
    /// Centre-to-centre slit separation `d` in metres.
    pub separation: f64,
    /// Width of each slit in metres (narrower than `λ` keeps each slit a
    /// near-point source).
    pub slit_width: f64,
    /// Distance `L` from the barrier to the screen in metres.
    pub screen_distance: f64,
    /// Half the height of the screen region, in metres.
    pub half_height: f64,
    /// Cells per wavelength (10 or more keeps the speed accurate).
    pub cells_per_wavelength: f64,
    /// Courant number to step at (at most √3/2).
    pub courant: f64,
}

/// The barrier's x position in a [`DoubleSlit`] tank is the sponge depth
/// plus this many wavelengths (room for the line source behind it).
const SOURCE_ROOM: f64 = 2.5;

/// The absorbing sponge in a [`DoubleSlit`] tank is this many wavelengths deep.
const SPONGE_WAVELENGTHS: f64 = 5.0;

impl DoubleSlit {
    /// Young's textbook prediction for the fringe spacing: `λL/d`.
    pub fn predicted_spacing(&self) -> f64 {
        self.wavelength * self.screen_distance / self.separation
    }

    /// The sponge depth used.
    fn sponge(&self) -> f64 {
        SPONGE_WAVELENGTHS * self.wavelength
    }

    /// x of the slit barrier, in metres.
    pub fn barrier_x(&self) -> f64 {
        self.sponge() + SOURCE_ROOM * self.wavelength
    }

    /// x of the screen, in metres.
    pub fn screen_x(&self) -> f64 {
        self.barrier_x() + self.screen_distance
    }

    /// The ripple speed the tank is built with, in m/s (shallow water).
    pub const WAVE_SPEED: f64 = 0.25;

    /// Seconds until the pattern on the screen has settled: long enough for
    /// the first ripples to reach the far corner of the screen, plus four
    /// periods for the start-up transient to pass.
    pub fn settle_time(&self) -> f64 {
        let reach = self.screen_x() + self.half_height;
        (reach + 4.0 * self.wavelength) / Self::WAVE_SPEED
    }

    /// Builds the tank, with ripples at 0.25 m/s (shallow water).
    ///
    /// # Errors
    /// Anything [`Tank::new`] refuses, including [`WaveError::CflViolated`]
    /// for a Courant number above √3/2.
    pub fn build(&self) -> Result<Tank, WaveError> {
        positive(self.wavelength, "wavelength")?;
        positive(self.separation, "separation")?;
        positive(self.screen_distance, "screen distance")?;
        positive(self.half_height, "half height")?;
        positive(self.cells_per_wavelength, "cells per wavelength")?;
        positive(self.courant, "courant number")?;
        let speed = Self::WAVE_SPEED;
        let h = self.wavelength / self.cells_per_wavelength;
        let sponge = self.sponge();
        let width = self.screen_x() + self.wavelength + sponge;
        let height = 2.0 * (self.half_height + sponge);
        let mut tank = Tank::new(TankParams {
            width,
            height,
            spacing: h,
            wave_speed: speed,
            dt: self.courant * h / speed,
            absorbing_width: sponge,
        })?;
        let mid = (tank.ny() - 1) as f64 * h / 2.0;
        let half = self.separation / 2.0;
        tank.add_barrier(self.barrier_x(), &[mid - half, mid + half], self.slit_width)?;
        tank.add_line_source(sponge + 0.5 * self.wavelength, speed / self.wavelength, 1.0)?;
        Ok(tank)
    }
}

impl simbiguity_core::Simulation for Tank {
    type State = Tank;
    type Input = TankInput;

    /// Advances by `dt` of simulated time in whole fixed steps.
    fn step(&mut self, dt: Seconds) {
        let count = self.clock.advance(dt);
        for _ in 0..count.steps {
            self.advance();
        }
    }

    fn apply(&mut self, input: TankInput) {
        match input {
            TankInput::PointSource {
                x,
                y,
                frequency,
                amplitude,
            } => {
                // An out-of-tank source is ignored: inputs cannot fail.
                let _ = self.add_point_source(x, y, frequency, amplitude);
            }
            TankInput::Calm => {
                self.sources.clear();
                self.prev.iter_mut().for_each(|u| *u = 0.0);
                self.cur.iter_mut().for_each(|u| *u = 0.0);
                self.reset_intensity();
            }
        }
    }

    fn state(&self) -> &Tank {
        self
    }
}

impl simbiguity_core::Snapshot for Tank {
    type Snapshot = Tank;

    fn snapshot(&self) -> Tank {
        self.clone()
    }

    fn restore(&mut self, snapshot: &Tank) {
        *self = snapshot.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_core::Simulation;

    /// The plan's textbook setup: λ = 2 cm, slits d = 10 cm apart, screen
    /// L = 1 m behind them, eight cells per wavelength.
    fn young(courant: f64) -> DoubleSlit {
        DoubleSlit {
            wavelength: 0.02,
            separation: 0.1,
            slit_width: 0.01,
            screen_distance: 1.0,
            half_height: 0.3,
            cells_per_wavelength: 8.0,
            courant,
        }
    }

    /// A small still tank: 1 m square, 5 cm cells, no sponge.
    fn small(courant: f64) -> Result<Tank, WaveError> {
        Tank::new(TankParams {
            width: 1.0,
            height: 1.0,
            spacing: 0.05,
            wave_speed: 1.0,
            dt: courant * 0.05,
            absorbing_width: 0.0,
        })
    }

    /// The acceptance test for interference. Young's formula says bright
    /// fringes are λL/d = 0.02 × 1 / 0.1 = 0.20 m apart. We run the ripple
    /// tank until the ripples have settled into a steady pattern, average the
    /// brightness on the screen for two wave periods, and measure the gap
    /// between bright fringes. It must be within 3% of 0.20 m.
    #[test]
    fn double_slit_fringe_spacing() {
        let setup = young(0.6);
        assert!((setup.predicted_spacing() - 0.2).abs() < 1e-12);
        let mut tank = setup.build().unwrap_or_else(|e| panic!("{e}"));
        while tank.time() < setup.settle_time() {
            tank.advance();
        }
        tank.reset_intensity();
        let period = setup.wavelength / DoubleSlit::WAVE_SPEED;
        let end = tank.time() + 2.0 * period;
        while tank.time() < end {
            tank.advance();
        }
        let profile = tank.screen(setup.screen_x()).unwrap_or_default();
        let measured = fringe_spacing(&profile, tank.params().spacing).unwrap_or(f64::NAN);
        assert!((measured - 0.2).abs() <= 0.006, "measured {measured} m");
    }

    /// The acceptance test for stability. The tank's nine-point scheme is
    /// stable up to a Courant number of √3/2 ≈ 0.866. Asking for 0.9 must
    /// return a `CflViolated` error naming both numbers, never a tank whose
    /// water explodes into noise. Exactly at the limit is still allowed.
    #[test]
    fn cfl_violation_is_an_error() {
        // Plan: 1 = an error is returned (0 would be a tank that blows up).
        let refused = u8::from(young(0.9).build().is_err());
        assert_eq!(refused, 1);
        match young(0.9).build() {
            Err(WaveError::CflViolated { courant, limit }) => {
                assert!((courant - 0.9).abs() < 1e-9);
                assert_eq!(limit, TANK_CFL_LIMIT);
            }
            other => panic!("expected a CFL error, got {other:?}"),
        }
        assert!(small(TANK_CFL_LIMIT).is_ok());
    }

    /// √3/2 is the limit because a checkerboard (+1, −1, +1, …) is the
    /// pattern that changes fastest from cell to cell. Just under the limit a
    /// checkerboard keeps its size; that is what "stable" means here.
    #[test]
    fn a_checkerboard_stays_bounded_at_the_limit() {
        let mut tank = small(TANK_CFL_LIMIT * 0.999).unwrap_or_else(|e| panic!("{e}"));
        let nx = tank.nx();
        for j in 1..tank.ny() - 1 {
            for i in 1..nx - 1 {
                let v = if (i + j) % 2 == 0 { 1e-3 } else { -1e-3 };
                tank.cur[j * nx + i] = v;
                tank.prev[j * nx + i] = v;
            }
        }
        for _ in 0..2000 {
            tank.advance();
        }
        let biggest = tank.field().iter().fold(0.0_f64, |m, u| m.max(u.abs()));
        assert!(biggest < 1e-2, "grew to {biggest}");
    }

    /// Grid sizes come from width/spacing + 1: a 1 m tank with 5 cm cells is
    /// 21 × 21. The point (0.5, 0.25) lies in cell (10, 5); a point outside
    /// the tank has no cell.
    #[test]
    fn cells_are_found_from_positions() {
        let tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((tank.nx(), tank.ny()), (21, 21));
        assert_eq!(tank.cell_at(0.5, 0.25), Ok((10, 5)));
        assert_eq!(tank.cell_at(2.0, 0.5), Err(WaveError::OutOfBounds));
    }

    /// A line source drives every open cell of its column except the
    /// border rows, so in a 21-cell-tall tank with no walls it adds 19
    /// sources, all at x = 0.25 m (column 5).
    #[test]
    fn a_line_source_fills_its_column() {
        let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
        tank.add_line_source(0.25, 2.0, 1.0)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(tank.sources().len(), 19);
        assert!(tank.sources().iter().all(|s| s.i == 5));
        assert!(tank.add_line_source(0.25, 0.0, 1.0).is_err());
    }

    /// The double-slit layout: the barrier sits behind a sponge five
    /// wavelengths deep plus 2.5 wavelengths of room for the source, so with
    /// λ = 2 cm it is at 0.10 + 0.05 = 0.15 m, and the screen L = 1 m beyond.
    #[test]
    fn double_slit_layout_puts_the_barrier_after_the_sponge() {
        let setup = young(0.6);
        assert!((setup.barrier_x() - 0.15).abs() < 1e-12);
        assert!((setup.screen_x() - 1.15).abs() < 1e-12);
    }

    /// A barrier with one slit is wall everywhere along its column except
    /// the gap: at 5 cm cells, a 10 cm slit centred on y = 0.5 opens the three
    /// cells at 0.45, 0.50 and 0.55.
    #[test]
    fn a_barrier_leaves_its_slit_open() {
        let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
        tank.add_barrier(0.5, &[0.5], 0.1)
            .unwrap_or_else(|e| panic!("{e}"));
        let open: Vec<usize> = (0..tank.ny())
            .filter(|j| !tank.walls()[j * 21 + 10])
            .collect();
        assert_eq!(open, [9, 10, 11]);
    }

    /// Wall cells hold the water still: even with a source driving right
    /// beside it, a wall cell stays exactly zero.
    #[test]
    fn walls_hold_the_water_still() {
        let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
        tank.add_wall(0.55, 0.0, 0.6, 1.0)
            .unwrap_or_else(|e| panic!("{e}"));
        tank.add_point_source(0.5, 0.5, 2.0, 1.0)
            .unwrap_or_else(|e| panic!("{e}"));
        for _ in 0..200 {
            tank.advance();
        }
        assert_eq!(tank.field()[10 * 21 + 11], 0.0);
        assert!(tank.field()[10 * 21 + 9].abs() > 0.0);
    }

    /// `fringe_spacing` on a hand-made screen: bright peaks at samples 2, 6
    /// and 10 of a profile sampled every 0.05 m are 4 samples = 0.2 m apart.
    /// With only two peaks there is no middle fringe to measure around.
    #[test]
    fn fringe_spacing_on_a_hand_made_profile() {
        let profile = [
            0.0, 0.5, 1.0, 0.5, 0.0, 0.5, 1.0, 0.5, 0.0, 0.5, 1.0, 0.5, 0.0,
        ];
        let s = fringe_spacing(&profile, 0.05).unwrap_or(f64::NAN);
        assert!((s - 0.2).abs() < 1e-12, "{s}");
        assert_eq!(fringe_spacing(&[0.0, 1.0, 0.0, 1.0, 0.0], 0.05), None);
        assert_eq!(fringe_spacing(&[0.0; 8], 0.05), None);
    }

    /// `Calm` stops every source and stills the water, but walls stay.
    #[test]
    fn calm_stills_the_tank() {
        let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
        tank.add_wall(0.1, 0.1, 0.1, 0.1)
            .unwrap_or_else(|e| panic!("{e}"));
        tank.apply(TankInput::PointSource {
            x: 0.5,
            y: 0.5,
            frequency: 2.0,
            amplitude: 1.0,
        });
        for _ in 0..50 {
            tank.advance();
        }
        tank.apply(TankInput::Calm);
        assert!(tank.sources().is_empty());
        assert!(tank.field().iter().all(|u| *u == 0.0));
        assert!(tank.walls()[2 * 21 + 2]);
    }

    /// `drop_impulse` raises a smooth circular bump centred at `(x, y)` that
    /// starts from rest and expands symmetrically outward on subsequent steps,
    /// while rejecting out-of-bounds centres and non-positive radii.
    #[test]
    fn drop_impulse_launches_symmetric_ring_and_validates_inputs() {
        let mut tank = small(0.5).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            tank.drop_impulse(5.0, 0.5, 0.1, 0.02),
            Err(WaveError::OutOfBounds)
        );
        assert!(matches!(
            tank.drop_impulse(0.5, 0.5, 0.0, 0.02),
            Err(WaveError::InvalidParameter(_))
        ));
        assert!(matches!(
            tank.drop_impulse(0.5, 0.5, 0.1, f64::NAN),
            Err(WaveError::InvalidParameter(_))
        ));

        tank.drop_impulse(0.5, 0.5, 0.15, 0.05)
            .unwrap_or_else(|e| panic!("{e}"));
        let centre_idx = 10 * 21 + 10;
        let initial_centre = tank.field()[centre_idx];
        assert!(
            (initial_centre - 0.05).abs() < 1e-12,
            "expected peak 0.05 at centre, got {initial_centre}"
        );
        // Symmetric neighbours equidistant from centre match
        assert!((tank.field()[10 * 21 + 12] - tank.field()[10 * 21 + 8]).abs() < 1e-12);
        assert!((tank.field()[12 * 21 + 10] - tank.field()[8 * 21 + 10]).abs() < 1e-12);

        for _ in 0..8 {
            tank.advance();
        }
        // Centre subsides as the circular wave expands symmetrically outward
        assert!(tank.field()[centre_idx] < initial_centre);
        assert!((tank.field()[10 * 21 + 13] - tank.field()[10 * 21 + 7]).abs() < 1e-12);
        assert!((tank.field()[13 * 21 + 10] - tank.field()[7 * 21 + 10]).abs() < 1e-12);
    }
}
