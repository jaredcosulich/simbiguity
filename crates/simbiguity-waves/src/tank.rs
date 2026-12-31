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
//!   cousin and at the shipped 5-wavelength depth reflects ~0.02% of a
//!   normal-incidence pulse's energy and ~0.3% of an all-angle ring's energy.)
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
use crate::tank_step::advance_field_rows;

pub use crate::double_slit::{fringe_spacing, DoubleSlit};
pub use crate::tank_params::{Source, TankInput, TankParams, TANK_CFL_LIMIT};

/// A 2D ripple tank. See the module docs.
#[derive(Debug, Clone, PartialEq)]
pub struct Tank {
    params: TankParams,
    nx: usize,
    ny: usize,
    courant: f64,
    wall: Vec<bool>,
    has_walls: bool,
    sigma_dt: Vec<f64>,
    sponge_margin: usize,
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
            has_walls: false,
            sigma_dt: vec![0.0; cells],
            sponge_margin: 0,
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
            self.sponge_margin = 0;
            return;
        }
        let w_floor = float::floor(w_cells) as usize;
        self.sponge_margin = if w_cells > w_floor as f64 {
            w_floor + 1
        } else {
            w_floor
        };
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
        self.has_walls = true;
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
        self.has_walls = true;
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
        advance_field_rows(
            nx,
            self.ny,
            c2,
            self.sponge_margin,
            self.has_walls,
            &self.wall,
            &self.cur,
            &self.prev,
            &self.sigma_dt,
            &mut self.next,
        );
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

    /// Overwrites the interior `cur` and `prev` fields for standing-wave mode
    /// tests, keeping border and wall cells at zero.
    #[cfg(test)]
    pub(crate) fn set_field_for_test(&mut self, cur: &[f64], prev: &[f64]) {
        assert_eq!(cur.len(), self.cur.len(), "cur field length mismatch");
        assert_eq!(prev.len(), self.prev.len(), "prev field length mismatch");
        self.cur.fill(0.0);
        self.prev.fill(0.0);
        for j in 1..self.ny - 1 {
            let row = j * self.nx;
            for i in 1..self.nx - 1 {
                let k = row + i;
                if !self.wall[k] {
                    self.cur[k] = cur[k];
                    self.prev[k] = prev[k];
                }
            }
        }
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
#[path = "tank_tests.rs"]
mod tests;
