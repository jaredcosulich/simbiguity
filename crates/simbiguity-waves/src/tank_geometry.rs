//! Wall, circular-rim, barrier, source, and impulse geometry builders for
//! [`Tank`].

use simbiguity_math::float;

use super::Tank;
use crate::error::{positive, WaveError};
use crate::tank_params::Source;

impl Tank {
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

    /// Marks every cell whose centre lies on or outside the circle of radius
    /// `radius` metres centred at `(cx, cy)` as a wall (`u = 0`), turning the
    /// open water inside into a circular drum.
    ///
    /// # Errors
    /// [`WaveError::InvalidParameter`] if `radius` is not a positive finite
    /// number; [`WaveError::OutOfBounds`] if `(cx, cy)` is not finite or the
    /// circle does not fit inside the tank.
    #[inline(never)]
    pub fn add_circular_rim(&mut self, cx: f64, cy: f64, radius: f64) -> Result<(), WaveError> {
        positive(radius, "radius")?;
        if !cx.is_finite() || !cy.is_finite() {
            return Err(WaveError::OutOfBounds);
        }
        let h = self.params.spacing;
        let lx = (self.nx - 1) as f64 * h;
        let ly = (self.ny - 1) as f64 * h;
        let tol = 1e-12 * h.max(1.0);
        if cx - radius < -tol
            || cx + radius > lx + tol
            || cy - radius < -tol
            || cy + radius > ly + tol
        {
            return Err(WaveError::OutOfBounds);
        }
        self.has_walls = true;
        // Trim a 1e-12 relative margin from the threshold so exact cardinal
        // rim nodes (where IEEE 754 rounding differs by 1 ULP between +x and
        // -x) are symmetrically marked as wall cells.
        let r_inner = (radius - 1e-12 * radius).max(0.0);
        let r2 = r_inner * r_inner;
        for j in 0..self.ny {
            let dy = j as f64 * h - cy;
            let dy2 = dy * dy;
            let row = j * self.nx;
            for i in 0..self.nx {
                let dx = i as f64 * h - cx;
                if dx * dx + dy2 >= r2 {
                    let k = row + i;
                    self.wall[k] = true;
                    self.cur[k] = 0.0;
                    self.prev[k] = 0.0;
                }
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
    #[inline(never)]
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
}
