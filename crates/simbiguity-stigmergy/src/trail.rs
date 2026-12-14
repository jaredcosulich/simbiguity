//! Shared 2D diffusing and evaporating pheromone / chemoattractant trail field.
//!
//! Both the ant colony ([`crate::Colony`]) and the Physarum agent swarm
//! ([`crate::SlimeMould`]) communicate solely by writing to and sampling from a
//! [`TrailField`] on the horizontal `(x, z)` ground plane. External callers
//! (such as a game steering NPCs or a renderer uploading a trail texture) can
//! query [`TrailField::trail_at`] at arbitrary world coordinates without
//! copying the grid.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::float;

use crate::error::StigmergyError;

/// Boundary condition for [`TrailField`] diffusion and coordinate sampling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryMode {
    /// Zero-flux reflecting walls at the edges of the domain (default for
    /// bounded arenas).
    Clamp,
    /// Periodic wrap-around on both `x` and `z` axes (exact torus for
    /// conservation benchmarks).
    Periodic,
}

/// Multi-channel 2D scalar field storing pheromone or chemoattractant
/// concentrations on the horizontal `(x, z)` plane.
///
/// Each step diffuses every channel with a mass-conserving 5-point stencil
/// (respecting optional obstacle cells as zero-flux walls) and then multiplies
/// every cell by `(1 - rho)`, giving exact discrete decay `M_n = M_0 (1 - rho)^n`
/// on a periodic or zero-flux domain when there is no deposition.
#[derive(Debug, Clone, PartialEq)]
pub struct TrailField {
    width: usize,
    height: usize,
    cell_size: f64,
    channels: usize,
    boundary: BoundaryMode,
    max_concentration: f64,
    data: Vec<f64>,
    scratch: Vec<f64>,
}

impl TrailField {
    /// Creates a zero-initialised trail field of `width × height` cells, each
    /// `cell_size` metres across, with `channels` independent pheromone layers.
    pub fn new(
        width: usize,
        height: usize,
        cell_size: f64,
        channels: usize,
    ) -> Result<Self, StigmergyError> {
        if width < 2 || height < 2 || channels == 0 {
            return Err(StigmergyError::InvalidGrid {
                width,
                height,
                channels,
            });
        }
        if !(cell_size.is_finite() && cell_size > 0.0) {
            return Err(StigmergyError::InvalidParameter {
                name: "cell_size",
                value: cell_size,
            });
        }
        let len = width
            .checked_mul(height)
            .and_then(|n| n.checked_mul(channels))
            .ok_or(StigmergyError::InvalidGrid {
                width,
                height,
                channels,
            })?;
        let plane = width * height;
        Ok(Self {
            width,
            height,
            cell_size,
            channels,
            boundary: BoundaryMode::Clamp,
            max_concentration: f64::INFINITY,
            data: vec![0.0; len],
            scratch: vec![0.0; plane],
        })
    }

    /// Sets the domain boundary mode ([`BoundaryMode::Clamp`] or
    /// [`BoundaryMode::Periodic`]).
    pub fn with_boundary(mut self, boundary: BoundaryMode) -> Self {
        self.boundary = boundary;
        self
    }

    /// Caps per-cell pheromone concentration (default: unbounded `f64::INFINITY`).
    pub fn with_max_concentration(mut self, cap: f64) -> Result<Self, StigmergyError> {
        if !(cap > 0.0 && !cap.is_nan()) {
            return Err(StigmergyError::InvalidParameter {
                name: "max_concentration",
                value: cap,
            });
        }
        self.max_concentration = cap;
        Ok(self)
    }

    /// Number of cells along the `x` axis.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Number of cells along the `z` axis.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Side length of one grid cell in metres.
    pub fn cell_size(&self) -> f64 {
        self.cell_size
    }

    /// Physical domain extent `(width * cell_size, height * cell_size)` in metres.
    pub fn world_size(&self) -> (f64, f64) {
        (
            self.width as f64 * self.cell_size,
            self.height as f64 * self.cell_size,
        )
    }

    /// Number of independent pheromone channels.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Active boundary mode.
    pub fn boundary(&self) -> BoundaryMode {
        self.boundary
    }

    /// Clears all channels to zero.
    pub fn clear(&mut self) {
        self.data.fill(0.0);
    }

    /// Clears a single channel to zero.
    pub fn clear_channel(&mut self, channel: usize) -> Result<(), StigmergyError> {
        let slice = self.channel_slice_mut(channel)?;
        slice.fill(0.0);
        Ok(())
    }

    /// Read-only flat slice (`z * width + x`) of one pheromone channel.
    pub fn channel_slice(&self, channel: usize) -> Result<&[f64], StigmergyError> {
        if channel >= self.channels {
            return Err(StigmergyError::InvalidChannel {
                channel,
                count: self.channels,
            });
        }
        let plane = self.width * self.height;
        let start = channel * plane;
        Ok(&self.data[start..start + plane])
    }

    /// Mutable flat slice (`z * width + x`) of one pheromone channel.
    pub fn channel_slice_mut(&mut self, channel: usize) -> Result<&mut [f64], StigmergyError> {
        if channel >= self.channels {
            return Err(StigmergyError::InvalidChannel {
                channel,
                count: self.channels,
            });
        }
        let plane = self.width * self.height;
        let start = channel * plane;
        Ok(&mut self.data[start..start + plane])
    }

    /// Reads cell `(ix, iz)` of `channel`, returning `0.0` if out of range.
    #[inline]
    pub fn cell(&self, channel: usize, ix: usize, iz: usize) -> f64 {
        if channel >= self.channels || ix >= self.width || iz >= self.height {
            return 0.0;
        }
        let plane = self.width * self.height;
        self.data[channel * plane + iz * self.width + ix]
    }

    /// Sets cell `(ix, iz)` of `channel` to `value` (clamped to `[0, max_concentration]`).
    #[inline]
    pub fn set_cell(&mut self, channel: usize, ix: usize, iz: usize, value: f64) {
        if channel >= self.channels || ix >= self.width || iz >= self.height || !value.is_finite() {
            return;
        }
        let plane = self.width * self.height;
        let v = float::clamp_f64(value, 0.0, self.max_concentration);
        self.data[channel * plane + iz * self.width + ix] = v;
    }

    /// Adds `amount` (clamped at zero floor and optional cap) to the cell
    /// containing world coordinate `(x, z)`.
    #[inline]
    pub fn deposit(&mut self, channel: usize, x: f64, z: f64, amount: f64) {
        if channel >= self.channels || !(amount.is_finite() && amount > 0.0) {
            return;
        }
        let Some((ix, iz)) = self.world_to_cell(x, z) else {
            return;
        };
        let plane = self.width * self.height;
        let idx = channel * plane + iz * self.width + ix;
        let updated = self.data[idx] + amount;
        self.data[idx] = if self.max_concentration.is_finite() {
            float::clamp_f64(updated, 0.0, self.max_concentration)
        } else {
            updated
        };
    }

    /// Bilinear point query of `channel` at world coordinate `(x, z)` in metres.
    ///
    /// Allocation-free so a game or agent loop can sample it thousands of times
    /// per frame.
    #[inline]
    pub fn trail_at(&self, channel: usize, x: f64, z: f64) -> f64 {
        if channel >= self.channels || !x.is_finite() || !z.is_finite() {
            return 0.0;
        }
        let w = self.width as f64;
        let h = self.height as f64;
        let gx = x / self.cell_size - 0.5;
        let gz = z / self.cell_size - 0.5;

        let (x0, x1, tx) = self.interp_axis(gx, self.width, w);
        let (z0, z1, tz) = self.interp_axis(gz, self.height, h);

        let plane = self.width * self.height;
        let base = channel * plane;
        let r0 = base + z0 * self.width;
        let r1 = base + z1 * self.width;

        let c00 = self.data[r0 + x0];
        let c10 = self.data[r0 + x1];
        let c01 = self.data[r1 + x0];
        let c11 = self.data[r1 + x1];

        let top = c00 + (c10 - c00) * tx;
        let bot = c01 + (c11 - c01) * tx;
        top + (bot - top) * tz
    }

    /// Sum of pheromone concentration across every cell in `channel`.
    pub fn total_mass(&self, channel: usize) -> f64 {
        let Ok(slice) = self.channel_slice(channel) else {
            return 0.0;
        };
        let mut sum = 0.0;
        for &v in slice {
            sum += v;
        }
        sum
    }

    /// Maximum concentration currently stored in `channel`.
    pub fn max_value(&self, channel: usize) -> f64 {
        let Ok(slice) = self.channel_slice(channel) else {
            return 0.0;
        };
        let mut best = 0.0;
        for &v in slice {
            if v > best {
                best = v;
            }
        }
        best
    }

    /// Maps a world coordinate `(x, z)` to its integer grid cell `(ix, iz)`.
    #[inline]
    pub fn world_to_cell(&self, x: f64, z: f64) -> Option<(usize, usize)> {
        if !x.is_finite() || !z.is_finite() {
            return None;
        }
        let gx = float::floor(x / self.cell_size) as isize;
        let gz = float::floor(z / self.cell_size) as isize;
        match self.boundary {
            BoundaryMode::Periodic => {
                let ix = gx.rem_euclid(self.width as isize) as usize;
                let iz = gz.rem_euclid(self.height as isize) as usize;
                Some((ix, iz))
            }
            BoundaryMode::Clamp => {
                let ix = gx.clamp(0, (self.width - 1) as isize) as usize;
                let iz = gz.clamp(0, (self.height - 1) as isize) as usize;
                Some((ix, iz))
            }
        }
    }

    /// Advances every channel by one discrete diffusion + evaporation step.
    ///
    /// - `diffusion` (`d` in `[0, 1]`): fraction of each cell exchanged with
    ///   its four cardinal neighbours (`d/4` per open neighbour). Conservative:
    ///   sum over all cells is invariant under diffusion alone.
    /// - `evaporation` (`rho` in `[0, 1]`): fraction lost per step, multiplying
    ///   every cell by `1.0 - rho`.
    /// - `obstacles`: optional flat boolean slice of length `width * height`.
    ///   Blocked cells hold zero pheromone and act as zero-flux reflecting walls
    ///   so pheromone never leaks through walls.
    pub fn diffuse_and_evaporate(
        &mut self,
        diffusion: f64,
        evaporation: f64,
        obstacles: Option<&[bool]>,
    ) -> Result<(), StigmergyError> {
        if !(diffusion.is_finite() && (0.0..=1.0).contains(&diffusion)) {
            return Err(StigmergyError::InvalidParameter {
                name: "diffusion",
                value: diffusion,
            });
        }
        if !(evaporation.is_finite() && (0.0..=1.0).contains(&evaporation)) {
            return Err(StigmergyError::InvalidParameter {
                name: "evaporation",
                value: evaporation,
            });
        }
        let w = self.width;
        let h = self.height;
        let plane = w * h;
        let obs = obstacles.filter(|o| o.len() == plane);
        let retain = 1.0 - evaporation;
        let quarter_d = 0.25 * diffusion;

        for ch in 0..self.channels {
            let base = ch * plane;
            let src = &self.data[base..base + plane];
            let dst = &mut self.scratch[..plane];

            if diffusion == 0.0 {
                for i in 0..plane {
                    let blocked = obs.is_some_and(|o| o[i]);
                    dst[i] = if blocked { 0.0 } else { src[i] * retain };
                }
            } else {
                for iz in 0..h {
                    let row = iz * w;
                    let up = match self.boundary {
                        BoundaryMode::Periodic => {
                            if iz == 0 {
                                h - 1
                            } else {
                                iz - 1
                            }
                        }
                        BoundaryMode::Clamp => iz.saturating_sub(1),
                    } * w;
                    let down = match self.boundary {
                        BoundaryMode::Periodic => {
                            if iz + 1 == h {
                                0
                            } else {
                                iz + 1
                            }
                        }
                        BoundaryMode::Clamp => (iz + 1).min(h - 1),
                    } * w;

                    for ix in 0..w {
                        let idx = row + ix;
                        if obs.is_some_and(|o| o[idx]) {
                            dst[idx] = 0.0;
                            continue;
                        }
                        let left_x = match self.boundary {
                            BoundaryMode::Periodic => {
                                if ix == 0 {
                                    w - 1
                                } else {
                                    ix - 1
                                }
                            }
                            BoundaryMode::Clamp => ix.saturating_sub(1),
                        };
                        let right_x = match self.boundary {
                            BoundaryMode::Periodic => {
                                if ix + 1 == w {
                                    0
                                } else {
                                    ix + 1
                                }
                            }
                            BoundaryMode::Clamp => (ix + 1).min(w - 1),
                        };

                        let c = src[idx];
                        let n0 = row + left_x;
                        let n1 = row + right_x;
                        let n2 = up + ix;
                        let n3 = down + ix;

                        // Conservative zero-flux reflection on blocked neighbours:
                        // a blocked neighbour reflects `c` back onto itself so
                        // flux across an obstacle face is zero.
                        let v0 = if obs.is_some_and(|o| o[n0]) {
                            c
                        } else {
                            src[n0]
                        };
                        let v1 = if obs.is_some_and(|o| o[n1]) {
                            c
                        } else {
                            src[n1]
                        };
                        let v2 = if obs.is_some_and(|o| o[n2]) {
                            c
                        } else {
                            src[n2]
                        };
                        let v3 = if obs.is_some_and(|o| o[n3]) {
                            c
                        } else {
                            src[n3]
                        };

                        let diffused = c + quarter_d * ((v0 + v1 + v2 + v3) - 4.0 * c);
                        dst[idx] = diffused * retain;
                    }
                }
            }

            self.data[base..base + plane].copy_from_slice(dst);
        }

        Ok(())
    }

    #[inline]
    fn interp_axis(&self, g: f64, n: usize, n_f: f64) -> (usize, usize, f64) {
        match self.boundary {
            BoundaryMode::Periodic => {
                let wrapped = g - float::floor(g / n_f) * n_f;
                let i0 = float::floor(wrapped) as usize % n;
                let i1 = (i0 + 1) % n;
                let t = wrapped - float::floor(wrapped);
                (i0, i1, t)
            }
            BoundaryMode::Clamp => {
                let clamped = float::clamp_f64(g, 0.0, (n - 1) as f64);
                let i0 = float::floor(clamped) as usize;
                let i1 = (i0 + 1).min(n - 1);
                let t = clamped - i0 as f64;
                (i0, i1, t)
            }
        }
    }
}
