//! Core 2D shallow-water finite-volume solver (`RiverField`), `Simulation` and `Snapshot`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{abs, clamp_f64, floor};
use simbiguity_math::simd::F64x2;
use simbiguity_math::{Vec2, Vec3};

use crate::error::RiversError;
use crate::hll::hll_flux;
use crate::reconstruct::{bed_slope_correction, hydrostatic_reconstruct};
use crate::wetdry::{froude_number, recover_velocity, wave_celerity, GRAVITY, H_DRY};

/// Boundary condition applied along one edge of a [`RiverField`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Boundary {
    /// Reflective solid wall with zero normal mass flux (conserves volume).
    Closed,
    /// Transmissive zero-gradient outflow (extrapolates uniform bed slope).
    Open,
    /// Prescribed inward depth and inward normal velocity (`velocity >= 0`).
    FixedInflow {
        /// Water depth at the ghost cell in metres.
        depth: f64,
        /// Inward normal flow speed in m/s (always directed into the domain).
        velocity: f64,
    },
    /// Prescribed water depth with zero-gradient velocity (e.g. tailwater level).
    FixedDepth {
        /// Water depth at the ghost cell in metres.
        depth: f64,
    },
}

/// A point water source (positive `rate_m3_s`) or sink (negative `rate_m3_s`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Source {
    /// Cell x coordinate (`0..width`).
    pub x: usize,
    /// Cell z coordinate (`0..height`).
    pub z: usize,
    /// Volumetric inflow/outflow rate in m^3/s.
    pub rate_m3_s: f64,
}

/// Inputs applied to [`RiverField`] via [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum RiverInput {
    /// Sets uniform rainfall rate across all cells in m/s (must be `>= 0`).
    SetRain(f64),
    /// Sets per-cell rainfall rates in m/s (length `width * height`).
    SetRainField(Vec<f64>),
    /// Adds a volumetric source (`> 0`) or sink (`< 0`) at `(x, z)` in m^3/s.
    AddSource {
        /// Cell x coordinate.
        x: usize,
        /// Cell z coordinate.
        z: usize,
        /// Volumetric discharge in m^3/s.
        rate_m3_s: f64,
    },
    /// Removes all point sources and sinks.
    ClearSources,
    /// Sets a uniform Manning roughness `n` across the grid.
    SetManningUniform(f64),
    /// Updates a single bed cell elevation in metres (e.g. dropping a weir).
    SetBedCell {
        /// Cell x coordinate.
        x: usize,
        /// Cell z coordinate.
        z: usize,
        /// New bed elevation in metres.
        elevation: f64,
    },
    /// Lowers the bed elevation of a list of cells to `target_elevation` (dam breach).
    Breach {
        /// List of `(x, z)` cells forming the breached wall.
        cells: Vec<(usize, usize)>,
        /// Bed elevation assigned to breached cells in metres.
        target_elevation: f64,
    },
}

/// Observable shallow-water state of a [`RiverField`].
#[derive(Debug, Clone, PartialEq)]
pub struct RiverState {
    width: usize,
    height: usize,
    cell_size: f64,
    time: f64,
    bed: Vec<f64>,
    depth: Vec<f64>,
    hu: Vec<f64>,
    hv: Vec<f64>,
    manning: Vec<f64>,
}

impl RiverState {
    /// Number of cells along the x axis.
    #[inline]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Number of cells along the z axis.
    #[inline]
    pub fn height(&self) -> usize {
        self.height
    }

    /// Side length of each square cell in metres.
    #[inline]
    pub fn cell_size(&self) -> f64 {
        self.cell_size
    }

    /// Total elapsed simulated time in seconds.
    #[inline]
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Bed elevations `z(x, z)` in metres, row-major (`z * width + x`).
    #[inline]
    pub fn bed(&self) -> &[f64] {
        &self.bed
    }

    /// Water depths `h(x, z)` in metres, row-major (`z * width + x`).
    #[inline]
    pub fn depth(&self) -> &[f64] {
        &self.depth
    }

    /// X-direction discharge `h * vx` in m^2/s, row-major.
    #[inline]
    pub fn hu(&self) -> &[f64] {
        &self.hu
    }

    /// Z-direction discharge `h * vz` in m^2/s, row-major.
    #[inline]
    pub fn hv(&self) -> &[f64] {
        &self.hv
    }

    /// Per-cell Manning roughness coefficient `n`, row-major.
    #[inline]
    pub fn manning(&self) -> &[f64] {
        &self.manning
    }

    /// Bilinear world-space water depth query at `(x, z)` metres.
    pub fn depth_at(&self, x: f64, z: f64) -> f64 {
        self.sample_bilinear(&self.depth, x, z)
    }

    /// Bilinear world-space horizontal velocity query `(vx, vz)` in m/s at `(x, z)` metres.
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec2 {
        let (x0, z0, x1, z1, tx, tz) = self.bilinear_coords(x, z);
        let c00 = self.cell_velocity(x0, z0);
        let c10 = self.cell_velocity(x1, z0);
        let c01 = self.cell_velocity(x0, z1);
        let c11 = self.cell_velocity(x1, z1);
        let vx0 = c00.0 + (c10.0 - c00.0) * tx;
        let vx1 = c01.0 + (c11.0 - c01.0) * tx;
        let vz0 = c00.1 + (c10.1 - c00.1) * tx;
        let vz1 = c01.1 + (c11.1 - c01.1) * tx;
        Vec2::new(vx0 + (vx1 - vx0) * tz, vz0 + (vz1 - vz0) * tz)
    }

    /// World-space 3D velocity `(vx, 0.0, vz)` in m/s for coupling with 3D scenes.
    pub fn velocity_3d_at(&self, x: f64, z: f64) -> Vec3 {
        let v = self.velocity_at(x, z);
        Vec3::new(v.x, 0.0, v.y)
    }

    /// Local Froude number `Fr = |u| / sqrt(g * h)` at world position `(x, z)` metres.
    pub fn froude_at(&self, x: f64, z: f64) -> f64 {
        let h = self.depth_at(x, z);
        let v = self.velocity_at(x, z);
        froude_number(h, v.x, v.y)
    }

    /// Water surface elevation `bed + depth` at world position `(x, z)` metres.
    pub fn water_surface_at(&self, x: f64, z: f64) -> f64 {
        self.sample_bilinear(&self.bed, x, z) + self.sample_bilinear(&self.depth, x, z)
    }

    /// Total water volume across the domain in cubic metres (`sum(h) * cell_size^2`).
    pub fn water_volume(&self) -> f64 {
        let area = self.cell_size * self.cell_size;
        let mut sum = 0.0;
        for &h in &self.depth {
            sum += h;
        }
        sum * area
    }

    /// Maximum water depth across all cells in metres.
    pub fn max_depth(&self) -> f64 {
        let mut m = 0.0_f64;
        for &h in &self.depth {
            if h > m {
                m = h;
            }
        }
        m
    }

    /// Maximum horizontal flow speed across all cells in m/s.
    pub fn max_speed(&self) -> f64 {
        let mut m = 0.0_f64;
        for i in 0..self.depth.len() {
            let (u, v) = recover_velocity(self.depth[i], self.hu[i], self.hv[i]);
            let s = simbiguity_math::float::sqrt(u * u + v * v);
            if s > m {
                m = s;
            }
        }
        m
    }

    /// Maximum Froude number across all wet cells.
    pub fn max_froude(&self) -> f64 {
        let mut m = 0.0_f64;
        for i in 0..self.depth.len() {
            let (u, v) = recover_velocity(self.depth[i], self.hu[i], self.hv[i]);
            let fr = froude_number(self.depth[i], u, v);
            if fr > m {
                m = fr;
            }
        }
        m
    }

    #[inline]
    fn cell_velocity(&self, x: usize, z: usize) -> (f64, f64) {
        let idx = z * self.width + x;
        recover_velocity(self.depth[idx], self.hu[idx], self.hv[idx])
    }

    #[inline]
    fn bilinear_coords(&self, x: f64, z: f64) -> (usize, usize, usize, usize, f64, f64) {
        let gx = clamp_f64(
            x / self.cell_size - 0.5,
            0.0,
            (self.width.saturating_sub(1)) as f64,
        );
        let gz = clamp_f64(
            z / self.cell_size - 0.5,
            0.0,
            (self.height.saturating_sub(1)) as f64,
        );
        let x0 = floor(gx) as usize;
        let z0 = floor(gz) as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let z1 = (z0 + 1).min(self.height - 1);
        let tx = gx - x0 as f64;
        let tz = gz - z0 as f64;
        (x0, z0, x1, z1, tx, tz)
    }

    #[inline]
    fn sample_bilinear(&self, grid: &[f64], x: f64, z: f64) -> f64 {
        let (x0, z0, x1, z1, tx, tz) = self.bilinear_coords(x, z);
        let v00 = grid[z0 * self.width + x0];
        let v10 = grid[z0 * self.width + x1];
        let v01 = grid[z1 * self.width + x0];
        let v11 = grid[z1 * self.width + x1];
        let a = v00 + (v10 - v00) * tx;
        let b = v01 + (v11 - v01) * tx;
        a + (b - a) * tz
    }
}

/// Complete saved snapshot of a [`RiverField`], including RNG and inputs.
#[derive(Debug, Clone, PartialEq)]
pub struct RiverSnapshot {
    state: RiverState,
    rain: f64,
    rain_field: Option<Vec<f64>>,
    sources: Vec<Source>,
    boundaries: [Boundary; 4],
    cfl: f64,
    rng: Rng,
}

/// 2D shallow-water river and flood simulation over an arbitrary bed heightfield.
///
/// Uses Audusse et al. (2004) hydrostatic reconstruction with HLL fluxes and
/// semi-implicit Manning bed friction. Conserves water volume on closed basins,
/// preserves lake-at-rest equilibrium over bumpy beds, and captures dam breaks
/// and hydraulic jumps without spurious oscillations.
#[derive(Debug, Clone)]
pub struct RiverField {
    state: RiverState,
    rain: f64,
    rain_field: Option<Vec<f64>>,
    sources: Vec<Source>,
    /// `[west, east, north, south]`.
    boundaries: [Boundary; 4],
    cfl: f64,
    rng: Rng,
    /// Cached maximum CFL wave speed matching `uvc_buf`; `None` when dirty.
    cached_max_wave: Option<f64>,
    /// Uniform Manning roughness when all cells share one value, skipping per-cell loads.
    uniform_manning: Option<f64>,
    ring_dh: [Vec<f64>; 2],
    ring_dhu: [Vec<f64>; 2],
    ring_dhv: [Vec<f64>; 2],
    /// Row-interleaved `(u, v, c)` scratch with 8-element cache-set stagger per stripe:
    /// row `z` occupies `z * uvc_stride`, with `u` at `0..w`, `v` at `w+8..2w+8`, `c` at `2w+16..3w+16`.
    uvc_buf: Vec<f64>,
    uvc_stride: usize,
}

impl RiverField {
    /// Creates a dry [`RiverField`] over a caller-supplied `width x height` bed
    /// heightfield with uniform Manning roughness `manning_n`.
    pub fn new(
        width: usize,
        height: usize,
        bed: &[f64],
        cell_size: f64,
        manning_n: f64,
    ) -> Result<Self, RiversError> {
        if !manning_n.is_finite() || manning_n < 0.0 {
            return Err(RiversError::InvalidManningN { value: manning_n });
        }
        let n_cells = width.saturating_mul(height);
        let manning = vec![manning_n; n_cells];
        Self::with_manning_field(width, height, bed, cell_size, &manning)
    }

    /// Creates a dry [`RiverField`] with a per-cell Manning roughness slice.
    pub fn with_manning_field(
        width: usize,
        height: usize,
        bed: &[f64],
        cell_size: f64,
        manning: &[f64],
    ) -> Result<Self, RiversError> {
        if width == 0 || height == 0 {
            return Err(RiversError::InvalidGridDimensions { width, height });
        }
        let n_cells = width * height;
        if bed.len() != n_cells {
            return Err(RiversError::BedLengthMismatch {
                expected: n_cells,
                actual: bed.len(),
            });
        }
        if !cell_size.is_finite() || cell_size <= 0.0 {
            return Err(RiversError::InvalidCellSize { cell_size });
        }
        if manning.len() != n_cells {
            return Err(RiversError::ManningLengthMismatch {
                expected: n_cells,
                actual: manning.len(),
            });
        }
        for (index, &z) in bed.iter().enumerate() {
            if !z.is_finite() {
                return Err(RiversError::NonFiniteBed { index });
            }
        }
        let first_n = manning[0];
        let mut all_same_n = true;
        for &n in manning {
            if !n.is_finite() || n < 0.0 {
                return Err(RiversError::InvalidManningN { value: n });
            }
            if n != first_n {
                all_same_n = false;
            }
        }
        let uvc_stride = 3 * (width + 8);
        let state = RiverState {
            width,
            height,
            cell_size,
            time: 0.0,
            bed: bed.to_vec(),
            depth: vec![0.0; n_cells],
            hu: vec![0.0; n_cells],
            hv: vec![0.0; n_cells],
            manning: manning.to_vec(),
        };
        Ok(Self {
            state,
            rain: 0.0,
            rain_field: None,
            sources: Vec::new(),
            boundaries: [Boundary::Closed; 4],
            cfl: 0.45,
            rng: Rng::new(0x5249_5645_5253_0001),
            cached_max_wave: None,
            uniform_manning: all_same_n.then_some(first_n),
            ring_dh: [vec![0.0; width], vec![0.0; width]],
            ring_dhu: [vec![0.0; width], vec![0.0; width]],
            ring_dhv: [vec![0.0; width], vec![0.0; width]],
            uvc_buf: vec![0.0; uvc_stride * height],
            uvc_stride,
        })
    }

    /// Seeds the internal deterministic [`Rng`] and returns `self`.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.rng = Rng::new(seed);
        self
    }

    /// Accesses the internal deterministic [`Rng`].
    pub fn rng(&mut self) -> &mut Rng {
        &mut self.rng
    }

    /// Configures boundary conditions on the `[west, east, north, south]` edges.
    pub fn set_boundaries(
        &mut self,
        west: Boundary,
        east: Boundary,
        north: Boundary,
        south: Boundary,
    ) {
        self.boundaries = [west, east, north, south];
        self.cached_max_wave = None;
    }

    /// Sets the water depth of a single cell, zeroing its momentum.
    pub fn set_depth(&mut self, x: usize, z: usize, depth: f64) -> Result<(), RiversError> {
        self.set_cell_state(x, z, depth, 0.0, 0.0)
    }

    /// Sets depth and horizontal velocity `(vx, vz)` of a single cell.
    pub fn set_cell_state(
        &mut self,
        x: usize,
        z: usize,
        depth: f64,
        vx: f64,
        vz: f64,
    ) -> Result<(), RiversError> {
        let idx = self.cell_index(x, z)?;
        if !depth.is_finite() || depth < 0.0 {
            return Err(RiversError::InvalidDepth { depth });
        }
        if !vx.is_finite() || !vz.is_finite() {
            return Err(RiversError::InvalidRate { rate: vx });
        }
        self.state.depth[idx] = depth;
        self.state.hu[idx] = depth * vx;
        self.state.hv[idx] = depth * vz;
        self.cached_max_wave = None;
        Ok(())
    }

    /// Fills every cell whose bed lies below `surface_elevation` to a flat still lake.
    pub fn fill_to_surface(&mut self, surface_elevation: f64) {
        for i in 0..self.state.depth.len() {
            let h = (surface_elevation - self.state.bed[i]).max(0.0);
            self.state.depth[i] = h;
            self.state.hu[i] = 0.0;
            self.state.hv[i] = 0.0;
        }
        self.cached_max_wave = None;
    }

    /// Adds a volumetric water source (`rate_m3_s > 0`) or sink (`rate_m3_s < 0`).
    pub fn add_source(&mut self, x: usize, z: usize, rate_m3_s: f64) -> Result<(), RiversError> {
        let _ = self.cell_index(x, z)?;
        if !rate_m3_s.is_finite() {
            return Err(RiversError::InvalidRate { rate: rate_m3_s });
        }
        self.sources.push(Source { x, z, rate_m3_s });
        Ok(())
    }

    /// Removes all active point sources and sinks.
    pub fn clear_sources(&mut self) {
        self.sources.clear();
    }

    /// Sets uniform rainfall rate in m/s (clears any per-cell rain field).
    pub fn set_rain(&mut self, rate_m_per_s: f64) -> Result<(), RiversError> {
        if !rate_m_per_s.is_finite() || rate_m_per_s < 0.0 {
            return Err(RiversError::InvalidRate { rate: rate_m_per_s });
        }
        self.rain = rate_m_per_s;
        self.rain_field = None;
        Ok(())
    }

    /// Sets a per-cell rainfall rate slice in m/s (e.g. from `simbiguity-weather`).
    pub fn set_rain_field(&mut self, rates: &[f64]) -> Result<(), RiversError> {
        let n_cells = self.state.bed.len();
        if rates.len() != n_cells {
            return Err(RiversError::RainLengthMismatch {
                expected: n_cells,
                actual: rates.len(),
            });
        }
        for &r in rates {
            if !r.is_finite() || r < 0.0 {
                return Err(RiversError::InvalidRate { rate: r });
            }
        }
        self.rain = 0.0;
        self.rain_field = Some(rates.to_vec());
        Ok(())
    }

    /// Sets a uniform Manning roughness `n` across every cell.
    pub fn set_manning_n(&mut self, manning_n: f64) -> Result<(), RiversError> {
        if !manning_n.is_finite() || manning_n < 0.0 {
            return Err(RiversError::InvalidManningN { value: manning_n });
        }
        self.state.manning.fill(manning_n);
        self.uniform_manning = Some(manning_n);
        Ok(())
    }

    /// Updates a single bed cell elevation (e.g. placing or removing a weir).
    pub fn set_bed_cell(&mut self, x: usize, z: usize, elevation: f64) -> Result<(), RiversError> {
        let idx = self.cell_index(x, z)?;
        if !elevation.is_finite() {
            return Err(RiversError::NonFiniteBed { index: idx });
        }
        self.state.bed[idx] = elevation;
        Ok(())
    }

    /// Breaches a dam by lowering all listed cells to `target_elevation`.
    pub fn breach(
        &mut self,
        cells: &[(usize, usize)],
        target_elevation: f64,
    ) -> Result<(), RiversError> {
        if !target_elevation.is_finite() {
            return Err(RiversError::NonFiniteBed { index: 0 });
        }
        for &(x, z) in cells {
            let _ = self.cell_index(x, z)?;
        }
        for &(x, z) in cells {
            let idx = z * self.state.width + x;
            self.state.bed[idx] = target_elevation;
        }
        Ok(())
    }

    /// Advances the simulation by `dt` seconds using CFL-limited substeps.
    pub fn step_dt(&mut self, dt: f64) -> Result<(), RiversError> {
        if !dt.is_finite() || dt < 0.0 {
            return Err(RiversError::InvalidTimeStep { dt });
        }
        if dt == 0.0 {
            return Ok(());
        }
        let mut remaining = dt;
        while remaining > 1e-15 {
            let max_wave = match self.cached_max_wave {
                Some(w) => w,
                None => self.prepare_velocities_and_max_wave(),
            };
            let dt_sub = if max_wave > 0.0 {
                let dt_cfl = self.cfl * self.state.cell_size / max_wave;
                if dt_cfl < remaining {
                    dt_cfl
                } else {
                    remaining
                }
            } else {
                remaining
            };
            self.substep(dt_sub);
            remaining -= dt_sub;
        }
        Ok(())
    }

    /// Bilinear world-space water depth at `(x, z)` metres.
    #[inline]
    pub fn depth_at(&self, x: f64, z: f64) -> f64 {
        self.state.depth_at(x, z)
    }

    /// Bilinear world-space horizontal velocity `(vx, vz)` at `(x, z)` metres.
    #[inline]
    pub fn velocity_at(&self, x: f64, z: f64) -> Vec2 {
        self.state.velocity_at(x, z)
    }

    /// World-space 3D velocity `(vx, 0.0, vz)` at `(x, z)` metres.
    #[inline]
    pub fn velocity_3d_at(&self, x: f64, z: f64) -> Vec3 {
        self.state.velocity_3d_at(x, z)
    }

    /// Local Froude number at `(x, z)` metres.
    #[inline]
    pub fn froude_at(&self, x: f64, z: f64) -> f64 {
        self.state.froude_at(x, z)
    }

    /// Total water volume in cubic metres.
    #[inline]
    pub fn water_volume(&self) -> f64 {
        self.state.water_volume()
    }

    /// Maximum water depth in metres.
    #[inline]
    pub fn max_depth(&self) -> f64 {
        self.state.max_depth()
    }

    /// Maximum horizontal speed in m/s.
    #[inline]
    pub fn max_speed(&self) -> f64 {
        self.state.max_speed()
    }

    /// Maximum Froude number across wet cells.
    #[inline]
    pub fn max_froude(&self) -> f64 {
        self.state.max_froude()
    }

    fn cell_index(&self, x: usize, z: usize) -> Result<usize, RiversError> {
        if x >= self.state.width || z >= self.state.height {
            return Err(RiversError::CellOutOfBounds {
                x,
                z,
                width: self.state.width,
                height: self.state.height,
            });
        }
        Ok(z * self.state.width + x)
    }

    /// Recovers `(u, v)` into scratch buffers once per substep and returns the
    /// maximum CFL wave speed across the domain and active boundaries.
    fn prepare_velocities_and_max_wave(&mut self) -> f64 {
        let mut max_s = 0.0_f64;
        let w = self.state.width;
        let h_rows = self.state.height;
        let is_2d = w > 1 && h_rows > 1;
        let depth = &self.state.depth;
        let hu = &self.state.hu;
        let hv = &self.state.hv;
        let uvc_stride = self.uvc_stride;
        let v_off = w + 8;
        let c_off = 2 * v_off;
        for z in 0..h_rows {
            let row = z * w;
            let uvc_row = &mut self.uvc_buf[z * uvc_stride..z * uvc_stride + uvc_stride];
            for x in 0..w {
                let i = row + x;
                let h = depth[i];
                if h > H_DRY {
                    let inv_h = 1.0 / h;
                    let u = hu[i] * inv_h;
                    let v = hv[i] * inv_h;
                    let c = simbiguity_math::float::sqrt(GRAVITY * h);
                    uvc_row[x] = u;
                    uvc_row[v_off + x] = v;
                    uvc_row[c_off + x] = c;
                    let s = if is_2d {
                        (abs(u) + c) + (abs(v) + c)
                    } else if w > 1 {
                        abs(u) + c
                    } else {
                        abs(v) + c
                    };
                    if s > max_s {
                        max_s = s;
                    }
                } else {
                    uvc_row[x] = 0.0;
                    uvc_row[v_off + x] = 0.0;
                    uvc_row[c_off + x] = 0.0;
                }
            }
        }
        max_s.max(Self::boundary_max_wave(self.boundaries, is_2d))
    }

    #[inline(never)]
    fn boundary_max_wave(boundaries: [Boundary; 4], is_2d: bool) -> f64 {
        let mut max_s = 0.0_f64;
        for b in boundaries {
            match b {
                Boundary::FixedInflow { depth, velocity } if depth > H_DRY => {
                    let s = abs(velocity) + wave_celerity(depth);
                    let s2 = if is_2d { 2.0 * s } else { s };
                    if s2 > max_s {
                        max_s = s2;
                    }
                }
                Boundary::FixedDepth { depth } if depth > H_DRY => {
                    let s = wave_celerity(depth);
                    let s2 = if is_2d { 2.0 * s } else { s };
                    if s2 > max_s {
                        max_s = s2;
                    }
                }
                _ => {}
            }
        }
        max_s
    }

    #[inline]
    fn ghost_state(
        boundary: Boundary,
        inward_sign: f64,
        z_edge: f64,
        z_inner: f64,
        h_edge: f64,
        u_edge: f64,
        v_edge: f64,
    ) -> (f64, f64, f64, f64) {
        match boundary {
            Boundary::Closed => (z_edge, h_edge, -u_edge, v_edge),
            Boundary::Open => (2.0 * z_edge - z_inner, h_edge, u_edge, v_edge),
            Boundary::FixedInflow { depth, velocity } => {
                (z_edge, depth.max(0.0), inward_sign * velocity, 0.0)
            }
            Boundary::FixedDepth { depth } => (z_edge, depth.max(0.0), u_edge, v_edge),
        }
    }

    /// Deterministic 2-wide inverse cube root `x^(-1/3)` for strictly positive lanes.
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[cfg_attr(target_arch = "wasm32", inline)]
    fn inv_cbrt_positive_x2(x: F64x2) -> F64x2 {
        let xa = x.to_array();
        let y0 = f64::from_bits(0x553e_a000_0000_0000u64.saturating_sub(xa[0].to_bits() / 3));
        let y1 = f64::from_bits(0x553e_a000_0000_0000u64.saturating_sub(xa[1].to_bits() / 3));
        let mut y = F64x2::new(y0, y1);
        let third_x = F64x2::splat(1.0 / 3.0) * x;
        let four_thirds = F64x2::splat(4.0 / 3.0);
        // Four division-free Newton steps reach <6e-16 relative error across all positive f64s.
        for _ in 0..4 {
            let y3 = y * y * y;
            y *= four_thirds - third_x * y3;
        }
        y
    }

    /// Scalar Audusse-HLL face flux for domain boundaries and odd-width tails.
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn boundary_face_flux(
        z_l: f64,
        h_l: f64,
        u_l: f64,
        v_l: f64,
        z_r: f64,
        h_r: f64,
        u_r: f64,
        v_r: f64,
    ) -> (crate::hll::Flux, f64, f64) {
        let rec = hydrostatic_reconstruct(z_l, h_l, z_r, h_r);
        let fl = hll_flux(rec.h_l, u_l, v_l, rec.h_r, u_r, v_r);
        (fl, rec.h_l, rec.h_r)
    }

    /// 2-wide SIMD Audusse hydrostatic-reconstructed HLL face flux reusing precomputed
    /// cell celerities `c_l` / `c_r` on the higher-bed side so only one `sqrtpd` and one
    /// `divpd` run per pair of faces.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    #[allow(clippy::too_many_arguments)]
    fn face_audusse_hll_x2(
        z_l: F64x2,
        h_l: F64x2,
        c_l: F64x2,
        u_l: F64x2,
        v_l: F64x2,
        z_r: F64x2,
        h_r: F64x2,
        c_r: F64x2,
        u_r: F64x2,
        v_r: F64x2,
    ) -> (F64x2, F64x2, F64x2, F64x2, F64x2) {
        let v_zero = F64x2::splat(0.0);
        let v_half = F64x2::splat(0.5);
        let v_quarter = F64x2::splat(0.25);
        let v_one = F64x2::splat(1.0);
        let v_two = F64x2::splat(2.0);
        let v_g = F64x2::splat(GRAVITY);
        let v_half_g = F64x2::splat(0.5 * GRAVITY);
        let v_hdry = F64x2::splat(H_DRY);

        let z_star = z_l.max(z_r);
        let hl_s = (h_l + (z_l - z_star)).max(v_zero);
        let hr_s = (h_r + (z_r - z_star)).max(v_zero);
        let l_ge_r = z_l.ge(z_r);
        let h_need = F64x2::select(l_ge_r, hr_s, hl_s);
        let c_need = (v_g * h_need).sqrt();
        let cl_s = F64x2::select(l_ge_r, c_l, c_need);
        let cr_s = F64x2::select(l_ge_r, c_need, c_r);

        let wet_l = hl_s.gt(v_hdry);
        let wet_r = hr_s.gt(v_hdry);
        let u_star = v_half * (u_l + u_r) + cl_s - cr_s;
        let c_star = v_half * (cl_s + cr_s) + v_quarter * (u_l - u_r);
        let s_l_wet = (u_l - cl_s).min(u_star - c_star);
        let s_r_wet = (u_r + cr_s).max(u_star + c_star);
        let s_l = F64x2::select(
            wet_l,
            F64x2::select(wet_r, s_l_wet, u_l - cl_s),
            F64x2::select(wet_r, u_r - v_two * cr_s, v_zero),
        );
        let s_r = F64x2::select(
            wet_r,
            F64x2::select(wet_l, s_r_wet, u_r + cr_s),
            F64x2::select(wet_l, u_l + v_two * cl_s, v_zero),
        );
        let s_l_neg = s_l.min(v_zero);
        let s_r_pos = s_r.max(v_zero);
        let denom = s_r_pos - s_l_neg;
        let inv = F64x2::select(denom.gt(v_zero), v_one / denom, v_zero);
        let sl_sr = s_l_neg * s_r_pos;

        let hu_l = hl_s * u_l;
        let hu_r = hr_s * u_r;
        let fl_mom_n = hu_l * u_l + v_half_g * hl_s * hl_s;
        let fr_mom_n = hu_r * u_r + v_half_g * hr_s * hr_s;
        let fl_mom_t = hu_l * v_l;
        let fr_mom_t = hu_r * v_r;

        let f_h = (s_r_pos * hu_l - s_l_neg * hu_r + sl_sr * (hr_s - hl_s)) * inv;
        let f_mom_n = (s_r_pos * fl_mom_n - s_l_neg * fr_mom_n + sl_sr * (hu_r - hu_l)) * inv;
        let f_mom_t =
            (s_r_pos * fl_mom_t - s_l_neg * fr_mom_t + sl_sr * (hr_s * v_r - hl_s * v_l)) * inv;
        (f_h, f_mom_n, f_mom_t, hl_s, hr_s)
    }

    /// 4-wide native SIMD Audusse-HLL face flux using Montgomery batch inversion
    /// (one `divpd` and two `sqrtpd` per 4 faces).
    #[cfg(not(target_arch = "wasm32"))]
    #[inline(always)]
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn face_audusse_hll_x4(
        z_l0: F64x2,
        h_l0: F64x2,
        c_l0: F64x2,
        u_l0: F64x2,
        v_l0: F64x2,
        z_r0: F64x2,
        h_r0: F64x2,
        c_r0: F64x2,
        u_r0: F64x2,
        v_r0: F64x2,
        z_l1: F64x2,
        h_l1: F64x2,
        c_l1: F64x2,
        u_l1: F64x2,
        v_l1: F64x2,
        z_r1: F64x2,
        h_r1: F64x2,
        c_r1: F64x2,
        u_r1: F64x2,
        v_r1: F64x2,
    ) -> (
        F64x2,
        F64x2,
        F64x2,
        F64x2,
        F64x2,
        F64x2,
        F64x2,
        F64x2,
        F64x2,
        F64x2,
    ) {
        let v_zero = F64x2::splat(0.0);
        let v_half = F64x2::splat(0.5);
        let v_quarter = F64x2::splat(0.25);
        let v_one = F64x2::splat(1.0);
        let v_two = F64x2::splat(2.0);
        let v_g = F64x2::splat(GRAVITY);
        let v_half_g = F64x2::splat(0.5 * GRAVITY);
        let v_hdry = F64x2::splat(H_DRY);

        let zs0 = z_l0.max(z_r0);
        let zs1 = z_l1.max(z_r1);
        let hl0 = (h_l0 + (z_l0 - zs0)).max(v_zero);
        let hr0 = (h_r0 + (z_r0 - zs0)).max(v_zero);
        let hl1 = (h_l1 + (z_l1 - zs1)).max(v_zero);
        let hr1 = (h_r1 + (z_r1 - zs1)).max(v_zero);

        let lg0 = z_l0.ge(z_r0);
        let lg1 = z_l1.ge(z_r1);
        let cn0 = (v_g * F64x2::select(lg0, hr0, hl0)).sqrt();
        let cn1 = (v_g * F64x2::select(lg1, hr1, hl1)).sqrt();
        let cl0 = F64x2::select(lg0, c_l0, cn0);
        let cr0 = F64x2::select(lg0, cn0, c_r0);
        let cl1 = F64x2::select(lg1, c_l1, cn1);
        let cr1 = F64x2::select(lg1, cn1, c_r1);

        let wl0 = hl0.gt(v_hdry);
        let wr0 = hr0.gt(v_hdry);
        let wl1 = hl1.gt(v_hdry);
        let wr1 = hr1.gt(v_hdry);

        let us0 = v_half * (u_l0 + u_r0) + cl0 - cr0;
        let cs0 = v_half * (cl0 + cr0) + v_quarter * (u_l0 - u_r0);
        let slw0 = (u_l0 - cl0).min(us0 - cs0);
        let srw0 = (u_r0 + cr0).max(us0 + cs0);

        let us1 = v_half * (u_l1 + u_r1) + cl1 - cr1;
        let cs1 = v_half * (cl1 + cr1) + v_quarter * (u_l1 - u_r1);
        let slw1 = (u_l1 - cl1).min(us1 - cs1);
        let srw1 = (u_r1 + cr1).max(us1 + cs1);

        let (sln0, srp0, inv0, sln1, srp1, inv1) = if (wl0 & wr0 & wl1 & wr1).all() {
            let sln0 = slw0.min(v_zero);
            let srp0 = srw0.max(v_zero);
            let sln1 = slw1.min(v_zero);
            let srp1 = srw1.max(v_zero);
            let d0 = srp0 - sln0;
            let d1 = srp1 - sln1;
            let inv_01 = v_one / (d0 * d1);
            (sln0, srp0, d1 * inv_01, sln1, srp1, d0 * inv_01)
        } else {
            let sl0 = F64x2::select(
                wl0,
                F64x2::select(wr0, slw0, u_l0 - cl0),
                F64x2::select(wr0, u_r0 - v_two * cr0, v_zero),
            );
            let sr0 = F64x2::select(
                wr0,
                F64x2::select(wl0, srw0, u_r0 + cr0),
                F64x2::select(wl0, u_l0 + v_two * cl0, v_zero),
            );
            let sl1 = F64x2::select(
                wl1,
                F64x2::select(wr1, slw1, u_l1 - cl1),
                F64x2::select(wr1, u_r1 - v_two * cr1, v_zero),
            );
            let sr1 = F64x2::select(
                wr1,
                F64x2::select(wl1, srw1, u_r1 + cr1),
                F64x2::select(wl1, u_l1 + v_two * cl1, v_zero),
            );
            let sln0 = sl0.min(v_zero);
            let srp0 = sr0.max(v_zero);
            let sln1 = sl1.min(v_zero);
            let srp1 = sr1.max(v_zero);
            let d0 = srp0 - sln0;
            let d1 = srp1 - sln1;
            let p0 = d0.gt(v_zero);
            let p1 = d1.gt(v_zero);
            let s0 = F64x2::select(p0, d0, v_one);
            let s1 = F64x2::select(p1, d1, v_one);
            let inv_01 = v_one / (s0 * s1);
            (
                sln0,
                srp0,
                F64x2::select(p0, s1 * inv_01, v_zero),
                sln1,
                srp1,
                F64x2::select(p1, s0 * inv_01, v_zero),
            )
        };

        let slsr0 = sln0 * srp0;
        let slsr1 = sln1 * srp1;
        let hul0 = hl0 * u_l0;
        let hur0 = hr0 * u_r0;
        let hul1 = hl1 * u_l1;
        let hur1 = hr1 * u_r1;
        let flmn0 = hul0 * u_l0 + v_half_g * hl0 * hl0;
        let frmn0 = hur0 * u_r0 + v_half_g * hr0 * hr0;
        let flmn1 = hul1 * u_l1 + v_half_g * hl1 * hl1;
        let frmn1 = hur1 * u_r1 + v_half_g * hr1 * hr1;

        let fh0 = (srp0 * hul0 - sln0 * hur0 + slsr0 * (hr0 - hl0)) * inv0;
        let fmn0 = (srp0 * flmn0 - sln0 * frmn0 + slsr0 * (hur0 - hul0)) * inv0;
        let fmt0 = (srp0 * (hul0 * v_l0) - sln0 * (hur0 * v_r0)
            + slsr0 * (hr0 * v_r0 - hl0 * v_l0))
            * inv0;

        let fh1 = (srp1 * hul1 - sln1 * hur1 + slsr1 * (hr1 - hl1)) * inv1;
        let fmn1 = (srp1 * flmn1 - sln1 * frmn1 + slsr1 * (hur1 - hul1)) * inv1;
        let fmt1 = (srp1 * (hul1 * v_l1) - sln1 * (hur1 * v_r1)
            + slsr1 * (hr1 * v_r1 - hl1 * v_l1))
            * inv1;

        (fh0, fmn0, fmt0, hl0, hr0, fh1, fmn1, fmt1, hl1, hr1)
    }

    /// 2-wide SIMD cell update with single-division semi-implicit Manning friction.
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn flush_pair_x2(
        d_v: F64x2,
        hu_v: F64x2,
        hv_v: F64x2,
        dh_v: F64x2,
        dhu_v: F64x2,
        dhv_v: F64x2,
        rain_dt: F64x2,
        dt_g_n2: F64x2,
        v_scale: F64x2,
    ) -> (F64x2, F64x2, F64x2, F64x2, F64x2, F64x2) {
        let v_zero = F64x2::splat(0.0);
        let v_one = F64x2::splat(1.0);
        let v_hdry = F64x2::splat(H_DRY);
        let v_g = F64x2::splat(GRAVITY);

        let h_s = (d_v + v_scale * dh_v + rain_dt).max(v_zero);
        let wet = h_s.gt(v_hdry);
        let safe_h = F64x2::select(wet, h_s, v_one);
        let hu_s = F64x2::select(wet, hu_v + v_scale * dhu_v, v_zero);
        let hv_s = F64x2::select(wet, hv_v + v_scale * dhv_v, v_zero);

        let c_raw = (v_g * safe_h).sqrt();
        let q = (hu_s * hu_s + hv_s * hv_s).sqrt();
        let inv_h13 = Self::inv_cbrt_positive_x2(safe_h);
        let h2 = safe_h * safe_h;
        let inv_denom = v_one / (h2 + dt_g_n2 * q * inv_h13);
        let h_inv_denom = safe_h * inv_denom;
        let factor = h2 * inv_denom;
        (
            h_s,
            hu_s * factor,
            hv_s * factor,
            hu_s * h_inv_denom,
            hv_s * h_inv_denom,
            F64x2::select(wet, c_raw, v_zero),
        )
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[allow(clippy::too_many_arguments)]
    fn flush_row(
        z: usize,
        w: usize,
        is_2d: bool,
        h_rows: usize,
        dt: f64,
        scale: f64,
        rain_uniform: f64,
        rain_field: Option<&[f64]>,
        uniform_manning: Option<f64>,
        dh_r: &[f64],
        dhu_r: &[f64],
        dhv_r: &[f64],
        depth: &mut [f64],
        hu: &mut [f64],
        hv: &mut [f64],
        manning: &[f64],
        uvc_buf: &mut [f64],
        uvc_stride: usize,
        max_wave: &mut f64,
    ) {
        let row = z * w;
        let d_r = &mut depth[row..row + w];
        let hu_r = &mut hu[row..row + w];
        let hv_r = &mut hv[row..row + w];
        let m_r = &manning[row..row + w];
        let uvc_row = &mut uvc_buf[z * uvc_stride..z * uvc_stride + uvc_stride];
        let v_off = w + 8;
        let c_off = 2 * v_off;
        let dh_r = &dh_r[..w];
        let dhu_r = &dhu_r[..w];
        let dhv_r = &dhv_r[..w];
        let rf_r = rain_field.map(|rf| &rf[row..row + w]);

        let v_scale = F64x2::splat(scale);
        let v_dt = F64x2::splat(dt);
        let v_rain = F64x2::splat(rain_uniform * dt);
        let v_dt_g = F64x2::splat(dt * GRAVITY);
        let mut local_max_v = F64x2::splat(*max_wave);
        let uniform_dt_g_n2 = uniform_manning.map(|n_u| F64x2::splat(dt * GRAVITY * n_u * n_u));

        let mut x = 0;
        #[cfg(target_arch = "wasm32")]
        while x < w {
            let pair = x + 1 < w;
            let x1 = if pair { x + 1 } else { x };
            let rain_dt = match rf_r {
                Some(r) => F64x2::new(r[x], r[x1]) * v_dt,
                None => v_rain,
            };
            let dt_g_n2 = match uniform_dt_g_n2 {
                Some(v) => v,
                None => {
                    let n = F64x2::new(m_r[x], m_r[x1]);
                    v_dt_g * n * n
                }
            };
            let (h_s, hu_f, hv_f, u, v, c) = Self::flush_pair_x2(
                F64x2::new(d_r[x], d_r[x1]),
                F64x2::new(hu_r[x], hu_r[x1]),
                F64x2::new(hv_r[x], hv_r[x1]),
                F64x2::new(dh_r[x], dh_r[x1]),
                F64x2::new(dhu_r[x], dhu_r[x1]),
                F64x2::new(dhv_r[x], dhv_r[x1]),
                rain_dt,
                dt_g_n2,
                v_scale,
            );
            let ha = h_s.to_array();
            let hua = hu_f.to_array();
            let hva = hv_f.to_array();
            let ua = u.to_array();
            let va = v.to_array();
            let ca = c.to_array();
            d_r[x] = ha[0];
            hu_r[x] = hua[0];
            hv_r[x] = hva[0];
            uvc_row[x] = ua[0];
            uvc_row[v_off + x] = va[0];
            uvc_row[c_off + x] = ca[0];
            if pair {
                d_r[x1] = ha[1];
                hu_r[x1] = hua[1];
                hv_r[x1] = hva[1];
                uvc_row[x1] = ua[1];
                uvc_row[v_off + x1] = va[1];
                uvc_row[c_off + x1] = ca[1];
            }
            let s = if is_2d {
                (u.abs() + c) + (v.abs() + c)
            } else if w > 1 {
                u.abs() + c
            } else if h_rows > 1 {
                v.abs() + c
            } else {
                c
            };
            local_max_v = local_max_v.max(s);
            x += 2;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let v_zero = F64x2::splat(0.0);
            let v_one = F64x2::splat(1.0);
            let v_hdry = F64x2::splat(H_DRY);
            let v_g = F64x2::splat(GRAVITY);
            let n4 = w & !3;
            while x < n4 {
                let rain0 = match rf_r {
                    Some(r) => F64x2::new(r[x], r[x + 1]) * v_dt,
                    None => v_rain,
                };
                let rain1 = match rf_r {
                    Some(r) => F64x2::new(r[x + 2], r[x + 3]) * v_dt,
                    None => v_rain,
                };
                let dtgn0 = match uniform_dt_g_n2 {
                    Some(v) => v,
                    None => {
                        let n = F64x2::new(m_r[x], m_r[x + 1]);
                        v_dt_g * n * n
                    }
                };
                let dtgn1 = match uniform_dt_g_n2 {
                    Some(v) => v,
                    None => {
                        let n = F64x2::new(m_r[x + 2], m_r[x + 3]);
                        v_dt_g * n * n
                    }
                };

                let h0 = (F64x2::new(d_r[x], d_r[x + 1])
                    + v_scale * F64x2::new(dh_r[x], dh_r[x + 1])
                    + rain0)
                    .max(v_zero);
                let h1 = (F64x2::new(d_r[x + 2], d_r[x + 3])
                    + v_scale * F64x2::new(dh_r[x + 2], dh_r[x + 3])
                    + rain1)
                    .max(v_zero);
                let wet0 = h0.gt(v_hdry);
                let wet1 = h1.gt(v_hdry);
                let sh0 = F64x2::select(wet0, h0, v_one);
                let sh1 = F64x2::select(wet1, h1, v_one);
                let hus0 = F64x2::select(
                    wet0,
                    F64x2::new(hu_r[x], hu_r[x + 1]) + v_scale * F64x2::new(dhu_r[x], dhu_r[x + 1]),
                    v_zero,
                );
                let hvs0 = F64x2::select(
                    wet0,
                    F64x2::new(hv_r[x], hv_r[x + 1]) + v_scale * F64x2::new(dhv_r[x], dhv_r[x + 1]),
                    v_zero,
                );
                let hus1 = F64x2::select(
                    wet1,
                    F64x2::new(hu_r[x + 2], hu_r[x + 3])
                        + v_scale * F64x2::new(dhu_r[x + 2], dhu_r[x + 3]),
                    v_zero,
                );
                let hvs1 = F64x2::select(
                    wet1,
                    F64x2::new(hv_r[x + 2], hv_r[x + 3])
                        + v_scale * F64x2::new(dhv_r[x + 2], dhv_r[x + 3]),
                    v_zero,
                );

                let c0 = F64x2::select(wet0, (v_g * sh0).sqrt(), v_zero);
                let c1 = F64x2::select(wet1, (v_g * sh1).sqrt(), v_zero);
                let q0 = (hus0 * hus0 + hvs0 * hvs0).sqrt();
                let q1 = (hus1 * hus1 + hvs1 * hvs1).sqrt();
                let ih0 = Self::inv_cbrt_positive_x2(sh0);
                let ih1 = Self::inv_cbrt_positive_x2(sh1);
                let h2_0 = sh0 * sh0;
                let h2_1 = sh1 * sh1;
                let den0 = h2_0 + dtgn0 * q0 * ih0;
                let den1 = h2_1 + dtgn1 * q1 * ih1;
                let inv_01 = v_one / (den0 * den1);
                let id0 = den1 * inv_01;
                let id1 = den0 * inv_01;
                let hi0 = sh0 * id0;
                let hi1 = sh1 * id1;
                let f0 = h2_0 * id0;
                let f1 = h2_1 * id1;
                let u0 = hus0 * hi0;
                let v0 = hvs0 * hi0;
                let u1 = hus1 * hi1;
                let v1 = hvs1 * hi1;
                let huf0 = hus0 * f0;
                let hvf0 = hvs0 * f0;
                let huf1 = hus1 * f1;
                let hvf1 = hvs1 * f1;

                let ha0 = h0.to_array();
                let ha1 = h1.to_array();
                let hua0 = huf0.to_array();
                let hua1 = huf1.to_array();
                let hva0 = hvf0.to_array();
                let hva1 = hvf1.to_array();
                let ua0 = u0.to_array();
                let ua1 = u1.to_array();
                let va0 = v0.to_array();
                let va1 = v1.to_array();
                let ca0 = c0.to_array();
                let ca1 = c1.to_array();
                d_r[x] = ha0[0];
                d_r[x + 1] = ha0[1];
                d_r[x + 2] = ha1[0];
                d_r[x + 3] = ha1[1];
                hu_r[x] = hua0[0];
                hu_r[x + 1] = hua0[1];
                hu_r[x + 2] = hua1[0];
                hu_r[x + 3] = hua1[1];
                hv_r[x] = hva0[0];
                hv_r[x + 1] = hva0[1];
                hv_r[x + 2] = hva1[0];
                hv_r[x + 3] = hva1[1];
                uvc_row[x] = ua0[0];
                uvc_row[x + 1] = ua0[1];
                uvc_row[x + 2] = ua1[0];
                uvc_row[x + 3] = ua1[1];
                uvc_row[v_off + x] = va0[0];
                uvc_row[v_off + x + 1] = va0[1];
                uvc_row[v_off + x + 2] = va1[0];
                uvc_row[v_off + x + 3] = va1[1];
                uvc_row[c_off + x] = ca0[0];
                uvc_row[c_off + x + 1] = ca0[1];
                uvc_row[c_off + x + 2] = ca1[0];
                uvc_row[c_off + x + 3] = ca1[1];

                let s0 = if is_2d {
                    (u0.abs() + c0) + (v0.abs() + c0)
                } else if w > 1 {
                    u0.abs() + c0
                } else if h_rows > 1 {
                    v0.abs() + c0
                } else {
                    c0
                };
                let s1 = if is_2d {
                    (u1.abs() + c1) + (v1.abs() + c1)
                } else if w > 1 {
                    u1.abs() + c1
                } else if h_rows > 1 {
                    v1.abs() + c1
                } else {
                    c1
                };
                local_max_v = local_max_v.max(s0).max(s1);
                x += 4;
            }
            let n_even = w & !1;
            while x < n_even {
                let rain_dt = match rf_r {
                    Some(r) => F64x2::new(r[x], r[x + 1]) * v_dt,
                    None => v_rain,
                };
                let dt_g_n2 = match uniform_dt_g_n2 {
                    Some(v) => v,
                    None => {
                        let n = F64x2::new(m_r[x], m_r[x + 1]);
                        v_dt_g * n * n
                    }
                };
                let (h_s, hu_f, hv_f, u, v, c) = Self::flush_pair_x2(
                    F64x2::new(d_r[x], d_r[x + 1]),
                    F64x2::new(hu_r[x], hu_r[x + 1]),
                    F64x2::new(hv_r[x], hv_r[x + 1]),
                    F64x2::new(dh_r[x], dh_r[x + 1]),
                    F64x2::new(dhu_r[x], dhu_r[x + 1]),
                    F64x2::new(dhv_r[x], dhv_r[x + 1]),
                    rain_dt,
                    dt_g_n2,
                    v_scale,
                );
                let ha = h_s.to_array();
                let hua = hu_f.to_array();
                let hva = hv_f.to_array();
                let ua = u.to_array();
                let va = v.to_array();
                let ca = c.to_array();
                d_r[x] = ha[0];
                d_r[x + 1] = ha[1];
                hu_r[x] = hua[0];
                hu_r[x + 1] = hua[1];
                hv_r[x] = hva[0];
                hv_r[x + 1] = hva[1];
                uvc_row[x] = ua[0];
                uvc_row[x + 1] = ua[1];
                uvc_row[v_off + x] = va[0];
                uvc_row[v_off + x + 1] = va[1];
                uvc_row[c_off + x] = ca[0];
                uvc_row[c_off + x + 1] = ca[1];

                let s = if is_2d {
                    (u.abs() + c) + (v.abs() + c)
                } else if w > 1 {
                    u.abs() + c
                } else if h_rows > 1 {
                    v.abs() + c
                } else {
                    c
                };
                local_max_v = local_max_v.max(s);
                x += 2;
            }
            if x < w {
                let rain_dt = F64x2::splat(match rf_r {
                    Some(r) => r[x] * dt,
                    None => rain_uniform * dt,
                });
                let dt_g_n2 = uniform_dt_g_n2.unwrap_or_else(|| {
                    let n = m_r[x];
                    F64x2::splat(dt * GRAVITY * n * n)
                });
                let (h_s, hu_f, hv_f, u, v, c) = Self::flush_pair_x2(
                    F64x2::splat(d_r[x]),
                    F64x2::splat(hu_r[x]),
                    F64x2::splat(hv_r[x]),
                    F64x2::splat(dh_r[x]),
                    F64x2::splat(dhu_r[x]),
                    F64x2::splat(dhv_r[x]),
                    rain_dt,
                    dt_g_n2,
                    v_scale,
                );
                d_r[x] = h_s.to_array()[0];
                hu_r[x] = hu_f.to_array()[0];
                hv_r[x] = hv_f.to_array()[0];
                let u0 = u.to_array()[0];
                let v0 = v.to_array()[0];
                let c0 = c.to_array()[0];
                uvc_row[x] = u0;
                uvc_row[v_off + x] = v0;
                uvc_row[c_off + x] = c0;
                let s = if is_2d {
                    (abs(u0) + c0) + (abs(v0) + c0)
                } else if w > 1 {
                    abs(u0) + c0
                } else if h_rows > 1 {
                    abs(v0) + c0
                } else {
                    c0
                };
                local_max_v = local_max_v.max(F64x2::splat(s));
            }
        }

        let ma = local_max_v.to_array();
        *max_wave = ma[0].max(ma[1]);
    }

    fn substep(&mut self, dt: f64) {
        let w = self.state.width;
        let h_rows = self.state.height;
        let is_2d = w > 1 && h_rows > 1;
        let scale = dt / self.state.cell_size;
        let inv_area = 1.0 / (self.state.cell_size * self.state.cell_size);
        let rain_uniform = self.rain;
        let [west_bc, east_bc, north_bc, south_bc] = self.boundaries;
        let do_x =
            w > 1 || !matches!(west_bc, Boundary::Closed) || !matches!(east_bc, Boundary::Closed);
        let do_z = h_rows > 1
            || !matches!(north_bc, Boundary::Closed)
            || !matches!(south_bc, Boundary::Closed);

        let mut next_max_wave = 0.0_f64;

        // Stream row-by-row through a 2-row L1-resident flux ring buffer:
        // once row z finishes its Z-faces with row z - 1, row z - 1 is never read
        // again and is immediately flushed into depth/hu/hv + next step's u/v/c.
        for z in 0..h_rows {
            let cur = z & 1;
            let prev = cur ^ 1;
            let row = z * w;

            // 1. X-direction faces for row z (2-wide SIMD, pure stores into ring[cur]).
            let uvc_stride = self.uvc_stride;
            let v_off = w + 8;
            let c_off = 2 * v_off;
            if do_x {
                let bed_r = &self.state.bed[row..row + w];
                let d_r = &self.state.depth[row..row + w];
                let uvc_r = &self.uvc_buf[z * uvc_stride..z * uvc_stride + uvc_stride];
                let u_r = &uvc_r[..w];
                let v_r = &uvc_r[v_off..v_off + w];
                let c_r = &uvc_r[c_off..c_off + w];
                let dh_r = &mut self.ring_dh[cur][..w];
                let dhu_r = &mut self.ring_dhu[cur][..w];
                let dhv_r = &mut self.ring_dhv[cur][..w];

                // West boundary face (x = 0) seeds carry entering cell 0.
                let (mut carry_h, mut carry_mr, mut carry_t) = {
                    let hi0 = d_r[0];
                    let ui0 = u_r[0];
                    let vi0 = v_r[0];
                    let z_inner = if w > 1 { bed_r[1] } else { bed_r[0] };
                    let (zg, hg, ug, vg) =
                        Self::ghost_state(west_bc, 1.0, bed_r[0], z_inner, hi0, ui0, vi0);
                    let (mut fl, _, hr) =
                        Self::boundary_face_flux(zg, hg, ug, vg, bed_r[0], hi0, ui0, vi0);
                    if matches!(west_bc, Boundary::Closed) {
                        fl.h = 0.0;
                    }
                    (fl.h, fl.mom_n + bed_slope_correction(hi0, hr), fl.mom_t)
                };

                // Interior X faces between x and x + 1 (2-wide SIMD, pure stores).
                let n_faces = w - 1;
                let v_half_g = F64x2::splat(0.5 * GRAVITY);
                let mut x = 0;
                #[cfg(target_arch = "wasm32")]
                while x < n_faces {
                    let pair = x + 1 < n_faces;
                    let x1 = if pair { x + 1 } else { x };
                    let hi_v = F64x2::new(d_r[x], d_r[x1]);
                    let hj_v = F64x2::new(d_r[x + 1], d_r[x1 + 1]);
                    let (f_h, f_mn, f_mt, hl_s, hr_s) = Self::face_audusse_hll_x2(
                        F64x2::new(bed_r[x], bed_r[x1]),
                        hi_v,
                        F64x2::new(c_r[x], c_r[x1]),
                        F64x2::new(u_r[x], u_r[x1]),
                        F64x2::new(v_r[x], v_r[x1]),
                        F64x2::new(bed_r[x + 1], bed_r[x1 + 1]),
                        hj_v,
                        F64x2::new(c_r[x + 1], c_r[x1 + 1]),
                        F64x2::new(u_r[x + 1], u_r[x1 + 1]),
                        F64x2::new(v_r[x + 1], v_r[x1 + 1]),
                    );
                    let ml = f_mn + v_half_g * (hi_v * hi_v - hl_s * hl_s);
                    let mr = f_mn + v_half_g * (hj_v * hj_v - hr_s * hr_s);
                    let fh = f_h.to_array();
                    let mla = ml.to_array();
                    let mra = mr.to_array();
                    let ft = f_mt.to_array();
                    dh_r[x] = carry_h - fh[0];
                    dhu_r[x] = carry_mr - mla[0];
                    dhv_r[x] = carry_t - ft[0];
                    if pair {
                        dh_r[x1] = fh[0] - fh[1];
                        dhu_r[x1] = mra[0] - mla[1];
                        dhv_r[x1] = ft[0] - ft[1];
                        carry_h = fh[1];
                        carry_mr = mra[1];
                        carry_t = ft[1];
                    } else {
                        carry_h = fh[0];
                        carry_mr = mra[0];
                        carry_t = ft[0];
                    }
                    x += 2;
                }
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let n4 = n_faces & !3;
                    while x < n4 {
                        let hi0 = F64x2::new(d_r[x], d_r[x + 1]);
                        let hj0 = F64x2::new(d_r[x + 1], d_r[x + 2]);
                        let hi1 = F64x2::new(d_r[x + 2], d_r[x + 3]);
                        let hj1 = F64x2::new(d_r[x + 3], d_r[x + 4]);
                        let (fh0, fmn0, fmt0, hls0, hrs0, fh1, fmn1, fmt1, hls1, hrs1) =
                            Self::face_audusse_hll_x4(
                                F64x2::new(bed_r[x], bed_r[x + 1]),
                                hi0,
                                F64x2::new(c_r[x], c_r[x + 1]),
                                F64x2::new(u_r[x], u_r[x + 1]),
                                F64x2::new(v_r[x], v_r[x + 1]),
                                F64x2::new(bed_r[x + 1], bed_r[x + 2]),
                                hj0,
                                F64x2::new(c_r[x + 1], c_r[x + 2]),
                                F64x2::new(u_r[x + 1], u_r[x + 2]),
                                F64x2::new(v_r[x + 1], v_r[x + 2]),
                                F64x2::new(bed_r[x + 2], bed_r[x + 3]),
                                hi1,
                                F64x2::new(c_r[x + 2], c_r[x + 3]),
                                F64x2::new(u_r[x + 2], u_r[x + 3]),
                                F64x2::new(v_r[x + 2], v_r[x + 3]),
                                F64x2::new(bed_r[x + 3], bed_r[x + 4]),
                                hj1,
                                F64x2::new(c_r[x + 3], c_r[x + 4]),
                                F64x2::new(u_r[x + 3], u_r[x + 4]),
                                F64x2::new(v_r[x + 3], v_r[x + 4]),
                            );
                        let mla0 = (fmn0 + v_half_g * (hi0 * hi0 - hls0 * hls0)).to_array();
                        let mra0 = (fmn0 + v_half_g * (hj0 * hj0 - hrs0 * hrs0)).to_array();
                        let fh0a = fh0.to_array();
                        let ft0a = fmt0.to_array();
                        let mla1 = (fmn1 + v_half_g * (hi1 * hi1 - hls1 * hls1)).to_array();
                        let mra1 = (fmn1 + v_half_g * (hj1 * hj1 - hrs1 * hrs1)).to_array();
                        let fh1a = fh1.to_array();
                        let ft1a = fmt1.to_array();

                        dh_r[x] = carry_h - fh0a[0];
                        dh_r[x + 1] = fh0a[0] - fh0a[1];
                        dh_r[x + 2] = fh0a[1] - fh1a[0];
                        dh_r[x + 3] = fh1a[0] - fh1a[1];
                        dhu_r[x] = carry_mr - mla0[0];
                        dhu_r[x + 1] = mra0[0] - mla0[1];
                        dhu_r[x + 2] = mra0[1] - mla1[0];
                        dhu_r[x + 3] = mra1[0] - mla1[1];
                        dhv_r[x] = carry_t - ft0a[0];
                        dhv_r[x + 1] = ft0a[0] - ft0a[1];
                        dhv_r[x + 2] = ft0a[1] - ft1a[0];
                        dhv_r[x + 3] = ft1a[0] - ft1a[1];
                        carry_h = fh1a[1];
                        carry_mr = mra1[1];
                        carry_t = ft1a[1];
                        x += 4;
                    }
                    let n_even = n_faces & !1;
                    while x < n_even {
                        let hi_v = F64x2::new(d_r[x], d_r[x + 1]);
                        let hj_v = F64x2::new(d_r[x + 1], d_r[x + 2]);
                        let (f_h, f_mn, f_mt, hl_s, hr_s) = Self::face_audusse_hll_x2(
                            F64x2::new(bed_r[x], bed_r[x + 1]),
                            hi_v,
                            F64x2::new(c_r[x], c_r[x + 1]),
                            F64x2::new(u_r[x], u_r[x + 1]),
                            F64x2::new(v_r[x], v_r[x + 1]),
                            F64x2::new(bed_r[x + 1], bed_r[x + 2]),
                            hj_v,
                            F64x2::new(c_r[x + 1], c_r[x + 2]),
                            F64x2::new(u_r[x + 1], u_r[x + 2]),
                            F64x2::new(v_r[x + 1], v_r[x + 2]),
                        );
                        let ml = f_mn + v_half_g * (hi_v * hi_v - hl_s * hl_s);
                        let mr = f_mn + v_half_g * (hj_v * hj_v - hr_s * hr_s);
                        let fh = f_h.to_array();
                        let mla = ml.to_array();
                        let mra = mr.to_array();
                        let ft = f_mt.to_array();
                        dh_r[x] = carry_h - fh[0];
                        dh_r[x + 1] = fh[0] - fh[1];
                        dhu_r[x] = carry_mr - mla[0];
                        dhu_r[x + 1] = mra[0] - mla[1];
                        dhv_r[x] = carry_t - ft[0];
                        dhv_r[x + 1] = ft[0] - ft[1];
                        carry_h = fh[1];
                        carry_mr = mra[1];
                        carry_t = ft[1];
                        x += 2;
                    }
                    if x < n_faces {
                        let hi = d_r[x];
                        let hj = d_r[x + 1];
                        let (fl, hl, hr) = Self::boundary_face_flux(
                            bed_r[x],
                            hi,
                            u_r[x],
                            v_r[x],
                            bed_r[x + 1],
                            hj,
                            u_r[x + 1],
                            v_r[x + 1],
                        );
                        dh_r[x] = carry_h - fl.h;
                        dhu_r[x] = carry_mr - (fl.mom_n + bed_slope_correction(hi, hl));
                        dhv_r[x] = carry_t - fl.mom_t;
                        carry_h = fl.h;
                        carry_mr = fl.mom_n + bed_slope_correction(hj, hr);
                        carry_t = fl.mom_t;
                    }
                }

                // East boundary face (x = w - 1).
                {
                    let last = w - 1;
                    let hi = d_r[last];
                    let ui = u_r[last];
                    let vi = v_r[last];
                    let zi = bed_r[last];
                    let z_inner = if w > 1 { bed_r[last - 1] } else { zi };
                    let (zg, hg, ug, vg) =
                        Self::ghost_state(east_bc, -1.0, zi, z_inner, hi, ui, vi);
                    let (mut fl, hl, _) = Self::boundary_face_flux(zi, hi, ui, vi, zg, hg, ug, vg);
                    if matches!(east_bc, Boundary::Closed) {
                        fl.h = 0.0;
                    }
                    dh_r[last] = carry_h - fl.h;
                    dhu_r[last] = carry_mr - (fl.mom_n + bed_slope_correction(hi, hl));
                    dhv_r[last] = carry_t - fl.mom_t;
                }
            } else {
                self.ring_dh[cur].fill(0.0);
                self.ring_dhu[cur].fill(0.0);
                self.ring_dhv[cur].fill(0.0);
            }

            // 2. Z-direction faces involving row z (branchless, vectorizable Audusse-HLL).
            if do_z {
                if z == 0 {
                    let bed_0 = &self.state.bed[..w];
                    let d_0 = &self.state.depth[..w];
                    let uvc_0 = &self.uvc_buf[..uvc_stride];
                    let u_0 = &uvc_0[..w];
                    let v_0 = &uvc_0[v_off..v_off + w];
                    let dh_0 = &mut self.ring_dh[cur][..w];
                    let dhu_0 = &mut self.ring_dhu[cur][..w];
                    let dhv_0 = &mut self.ring_dhv[cur][..w];
                    for x in 0..w {
                        let hi = d_0[x];
                        let ui = u_0[x];
                        let vi = v_0[x];
                        let z_inner = if h_rows > 1 {
                            self.state.bed[x + w]
                        } else {
                            bed_0[x]
                        };
                        let (zg, hg, vg, ug) =
                            Self::ghost_state(north_bc, 1.0, bed_0[x], z_inner, hi, vi, ui);
                        let (mut fl, _, hr) =
                            Self::boundary_face_flux(zg, hg, vg, ug, bed_0[x], hi, vi, ui);
                        if matches!(north_bc, Boundary::Closed) {
                            fl.h = 0.0;
                        }
                        dh_0[x] += fl.h;
                        dhv_0[x] += fl.mom_n + bed_slope_correction(hi, hr);
                        dhu_0[x] += fl.mom_t;
                    }
                } else {
                    let prev_row = row - w;
                    let bed_p = &self.state.bed[prev_row..prev_row + w];
                    let bed_c = &self.state.bed[row..row + w];
                    let d_p = &self.state.depth[prev_row..prev_row + w];
                    let d_c = &self.state.depth[row..row + w];
                    let uvc_p =
                        &self.uvc_buf[(z - 1) * uvc_stride..(z - 1) * uvc_stride + uvc_stride];
                    let uvc_c = &self.uvc_buf[z * uvc_stride..z * uvc_stride + uvc_stride];
                    let u_p = &uvc_p[..w];
                    let v_p = &uvc_p[v_off..v_off + w];
                    let c_p = &uvc_p[c_off..c_off + w];
                    let u_c = &uvc_c[..w];
                    let v_c = &uvc_c[v_off..v_off + w];
                    let c_c = &uvc_c[c_off..c_off + w];

                    let (dh_0, dh_1) = self.ring_dh.split_at_mut(1);
                    let (dh_prev, dh_cur) = if prev == 0 {
                        (&mut dh_0[0][..w], &mut dh_1[0][..w])
                    } else {
                        (&mut dh_1[0][..w], &mut dh_0[0][..w])
                    };

                    let (dhu_0, dhu_1) = self.ring_dhu.split_at_mut(1);
                    let (dhu_prev, dhu_cur) = if prev == 0 {
                        (&mut dhu_0[0][..w], &mut dhu_1[0][..w])
                    } else {
                        (&mut dhu_1[0][..w], &mut dhu_0[0][..w])
                    };

                    let (dhv_0, dhv_1) = self.ring_dhv.split_at_mut(1);
                    let (dhv_prev, dhv_cur) = if prev == 0 {
                        (&mut dhv_0[0][..w], &mut dhv_1[0][..w])
                    } else {
                        (&mut dhv_1[0][..w], &mut dhv_0[0][..w])
                    };

                    let v_half_g = F64x2::splat(0.5 * GRAVITY);
                    let mut x = 0;
                    #[cfg(target_arch = "wasm32")]
                    while x < w {
                        let pair = x + 1 < w;
                        let x1 = if pair { x + 1 } else { x };
                        let hi_v = F64x2::new(d_p[x], d_p[x1]);
                        let hj_v = F64x2::new(d_c[x], d_c[x1]);
                        let (f_h, f_mn, f_mt, hl_s, hr_s) = Self::face_audusse_hll_x2(
                            F64x2::new(bed_p[x], bed_p[x1]),
                            hi_v,
                            F64x2::new(c_p[x], c_p[x1]),
                            F64x2::new(v_p[x], v_p[x1]),
                            F64x2::new(u_p[x], u_p[x1]),
                            F64x2::new(bed_c[x], bed_c[x1]),
                            hj_v,
                            F64x2::new(c_c[x], c_c[x1]),
                            F64x2::new(v_c[x], v_c[x1]),
                            F64x2::new(u_c[x], u_c[x1]),
                        );
                        let ml = f_mn + v_half_g * (hi_v * hi_v - hl_s * hl_s);
                        let mr = f_mn + v_half_g * (hj_v * hj_v - hr_s * hr_s);
                        let fh = f_h.to_array();
                        let mla = ml.to_array();
                        let mra = mr.to_array();
                        let ft = f_mt.to_array();

                        dh_prev[x] -= fh[0];
                        dhv_prev[x] -= mla[0];
                        dhu_prev[x] -= ft[0];
                        dh_cur[x] += fh[0];
                        dhv_cur[x] += mra[0];
                        dhu_cur[x] += ft[0];
                        if pair {
                            dh_prev[x1] -= fh[1];
                            dhv_prev[x1] -= mla[1];
                            dhu_prev[x1] -= ft[1];
                            dh_cur[x1] += fh[1];
                            dhv_cur[x1] += mra[1];
                            dhu_cur[x1] += ft[1];
                        }
                        x += 2;
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let n4 = w & !3;
                        while x < n4 {
                            let hi0 = F64x2::new(d_p[x], d_p[x + 1]);
                            let hj0 = F64x2::new(d_c[x], d_c[x + 1]);
                            let hi1 = F64x2::new(d_p[x + 2], d_p[x + 3]);
                            let hj1 = F64x2::new(d_c[x + 2], d_c[x + 3]);
                            let (fh0, fmn0, fmt0, hls0, hrs0, fh1, fmn1, fmt1, hls1, hrs1) =
                                Self::face_audusse_hll_x4(
                                    F64x2::new(bed_p[x], bed_p[x + 1]),
                                    hi0,
                                    F64x2::new(c_p[x], c_p[x + 1]),
                                    F64x2::new(v_p[x], v_p[x + 1]),
                                    F64x2::new(u_p[x], u_p[x + 1]),
                                    F64x2::new(bed_c[x], bed_c[x + 1]),
                                    hj0,
                                    F64x2::new(c_c[x], c_c[x + 1]),
                                    F64x2::new(v_c[x], v_c[x + 1]),
                                    F64x2::new(u_c[x], u_c[x + 1]),
                                    F64x2::new(bed_p[x + 2], bed_p[x + 3]),
                                    hi1,
                                    F64x2::new(c_p[x + 2], c_p[x + 3]),
                                    F64x2::new(v_p[x + 2], v_p[x + 3]),
                                    F64x2::new(u_p[x + 2], u_p[x + 3]),
                                    F64x2::new(bed_c[x + 2], bed_c[x + 3]),
                                    hj1,
                                    F64x2::new(c_c[x + 2], c_c[x + 3]),
                                    F64x2::new(v_c[x + 2], v_c[x + 3]),
                                    F64x2::new(u_c[x + 2], u_c[x + 3]),
                                );
                            let mla0 = (fmn0 + v_half_g * (hi0 * hi0 - hls0 * hls0)).to_array();
                            let mra0 = (fmn0 + v_half_g * (hj0 * hj0 - hrs0 * hrs0)).to_array();
                            let fh0a = fh0.to_array();
                            let ft0a = fmt0.to_array();
                            let mla1 = (fmn1 + v_half_g * (hi1 * hi1 - hls1 * hls1)).to_array();
                            let mra1 = (fmn1 + v_half_g * (hj1 * hj1 - hrs1 * hrs1)).to_array();
                            let fh1a = fh1.to_array();
                            let ft1a = fmt1.to_array();

                            dh_prev[x] -= fh0a[0];
                            dh_prev[x + 1] -= fh0a[1];
                            dh_prev[x + 2] -= fh1a[0];
                            dh_prev[x + 3] -= fh1a[1];
                            dhv_prev[x] -= mla0[0];
                            dhv_prev[x + 1] -= mla0[1];
                            dhv_prev[x + 2] -= mla1[0];
                            dhv_prev[x + 3] -= mla1[1];
                            dhu_prev[x] -= ft0a[0];
                            dhu_prev[x + 1] -= ft0a[1];
                            dhu_prev[x + 2] -= ft1a[0];
                            dhu_prev[x + 3] -= ft1a[1];

                            dh_cur[x] += fh0a[0];
                            dh_cur[x + 1] += fh0a[1];
                            dh_cur[x + 2] += fh1a[0];
                            dh_cur[x + 3] += fh1a[1];
                            dhv_cur[x] += mra0[0];
                            dhv_cur[x + 1] += mra0[1];
                            dhv_cur[x + 2] += mra1[0];
                            dhv_cur[x + 3] += mra1[1];
                            dhu_cur[x] += ft0a[0];
                            dhu_cur[x + 1] += ft0a[1];
                            dhu_cur[x + 2] += ft1a[0];
                            dhu_cur[x + 3] += ft1a[1];
                            x += 4;
                        }
                        let n_even = w & !1;
                        while x < n_even {
                            let hi_v = F64x2::new(d_p[x], d_p[x + 1]);
                            let hj_v = F64x2::new(d_c[x], d_c[x + 1]);
                            let (f_h, f_mn, f_mt, hl_s, hr_s) = Self::face_audusse_hll_x2(
                                F64x2::new(bed_p[x], bed_p[x + 1]),
                                hi_v,
                                F64x2::new(c_p[x], c_p[x + 1]),
                                F64x2::new(v_p[x], v_p[x + 1]),
                                F64x2::new(u_p[x], u_p[x + 1]),
                                F64x2::new(bed_c[x], bed_c[x + 1]),
                                hj_v,
                                F64x2::new(c_c[x], c_c[x + 1]),
                                F64x2::new(v_c[x], v_c[x + 1]),
                                F64x2::new(u_c[x], u_c[x + 1]),
                            );
                            let ml = f_mn + v_half_g * (hi_v * hi_v - hl_s * hl_s);
                            let mr = f_mn + v_half_g * (hj_v * hj_v - hr_s * hr_s);
                            let fh = f_h.to_array();
                            let mla = ml.to_array();
                            let mra = mr.to_array();
                            let ft = f_mt.to_array();

                            dh_prev[x] -= fh[0];
                            dh_prev[x + 1] -= fh[1];
                            dhv_prev[x] -= mla[0];
                            dhv_prev[x + 1] -= mla[1];
                            dhu_prev[x] -= ft[0];
                            dhu_prev[x + 1] -= ft[1];

                            dh_cur[x] += fh[0];
                            dh_cur[x + 1] += fh[1];
                            dhv_cur[x] += mra[0];
                            dhv_cur[x + 1] += mra[1];
                            dhu_cur[x] += ft[0];
                            dhu_cur[x + 1] += ft[1];
                            x += 2;
                        }
                        if x < w {
                            let hi = d_p[x];
                            let hj = d_c[x];
                            let (fl, hl, hr) = Self::boundary_face_flux(
                                bed_p[x], hi, v_p[x], u_p[x], bed_c[x], hj, v_c[x], u_c[x],
                            );
                            dh_prev[x] -= fl.h;
                            dhv_prev[x] -= fl.mom_n + bed_slope_correction(hi, hl);
                            dhu_prev[x] -= fl.mom_t;
                            dh_cur[x] += fl.h;
                            dhv_cur[x] += fl.mom_n + bed_slope_correction(hj, hr);
                            dhu_cur[x] += fl.mom_t;
                        }
                    }
                }

                if z + 1 == h_rows {
                    let bed_last = &self.state.bed[row..row + w];
                    let d_last = &self.state.depth[row..row + w];
                    let uvc_last = &self.uvc_buf[z * uvc_stride..z * uvc_stride + uvc_stride];
                    let u_last = &uvc_last[..w];
                    let v_last = &uvc_last[v_off..v_off + w];
                    let dh_last = &mut self.ring_dh[cur][..w];
                    let dhu_last = &mut self.ring_dhu[cur][..w];
                    let dhv_last = &mut self.ring_dhv[cur][..w];
                    for x in 0..w {
                        let zi = bed_last[x];
                        let hi = d_last[x];
                        let ui = u_last[x];
                        let vi = v_last[x];
                        let z_inner = if h_rows > 1 {
                            self.state.bed[row - w + x]
                        } else {
                            zi
                        };
                        let (zg, hg, vg, ug) =
                            Self::ghost_state(south_bc, -1.0, zi, z_inner, hi, vi, ui);
                        let (mut fl, hl, _) =
                            Self::boundary_face_flux(zi, hi, vi, ui, zg, hg, vg, ug);
                        if matches!(south_bc, Boundary::Closed) {
                            fl.h = 0.0;
                        }
                        dh_last[x] -= fl.h;
                        dhv_last[x] -= fl.mom_n + bed_slope_correction(hi, hl);
                        dhu_last[x] -= fl.mom_t;
                    }
                }
            }

            // 3. Flush row z - 1 immediately while its ring slot is hot in L1 cache.
            if z >= 1 {
                Self::flush_row(
                    z - 1,
                    w,
                    is_2d,
                    h_rows,
                    dt,
                    scale,
                    rain_uniform,
                    self.rain_field.as_deref(),
                    self.uniform_manning,
                    &self.ring_dh[prev],
                    &self.ring_dhu[prev],
                    &self.ring_dhv[prev],
                    &mut self.state.depth,
                    &mut self.state.hu,
                    &mut self.state.hv,
                    &self.state.manning,
                    &mut self.uvc_buf,
                    uvc_stride,
                    &mut next_max_wave,
                );
            }
        }

        // Flush the final row.
        let last_z = h_rows - 1;
        let last_slot = last_z & 1;
        let uvc_stride = self.uvc_stride;
        Self::flush_row(
            last_z,
            w,
            is_2d,
            h_rows,
            dt,
            scale,
            rain_uniform,
            self.rain_field.as_deref(),
            self.uniform_manning,
            &self.ring_dh[last_slot],
            &self.ring_dhu[last_slot],
            &self.ring_dhv[last_slot],
            &mut self.state.depth,
            &mut self.state.hu,
            &mut self.state.hv,
            &self.state.manning,
            &mut self.uvc_buf,
            uvc_stride,
            &mut next_max_wave,
        );

        next_max_wave = next_max_wave.max(Self::boundary_max_wave(self.boundaries, is_2d));

        if self.sources.is_empty() {
            self.cached_max_wave = Some(next_max_wave);
        } else {
            for src in &self.sources {
                let idx = src.z * w + src.x;
                let dh_src = src.rate_m3_s * inv_area * dt;
                let h_new = (self.state.depth[idx] + dh_src).max(0.0);
                if h_new <= H_DRY {
                    self.state.depth[idx] = h_new;
                    self.state.hu[idx] = 0.0;
                    self.state.hv[idx] = 0.0;
                } else {
                    self.state.depth[idx] = h_new;
                }
            }
            self.cached_max_wave = None;
        }

        self.state.time += dt;
    }
}

impl Simulation for RiverField {
    type State = RiverState;
    type Input = RiverInput;

    fn step(&mut self, dt: Seconds) {
        let _ = self.step_dt(dt.get());
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            RiverInput::SetRain(rate) => {
                let _ = self.set_rain(rate);
            }
            RiverInput::SetRainField(rates) => {
                let _ = self.set_rain_field(&rates);
            }
            RiverInput::AddSource { x, z, rate_m3_s } => {
                let _ = self.add_source(x, z, rate_m3_s);
            }
            RiverInput::ClearSources => {
                self.clear_sources();
            }
            RiverInput::SetManningUniform(n) => {
                let _ = self.set_manning_n(n);
            }
            RiverInput::SetBedCell { x, z, elevation } => {
                let _ = self.set_bed_cell(x, z, elevation);
            }
            RiverInput::Breach {
                cells,
                target_elevation,
            } => {
                let _ = self.breach(&cells, target_elevation);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for RiverField {
    type Snapshot = RiverSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        RiverSnapshot {
            state: self.state.clone(),
            rain: self.rain,
            rain_field: self.rain_field.clone(),
            sources: self.sources.clone(),
            boundaries: self.boundaries,
            cfl: self.cfl,
            rng: self.rng.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state = snapshot.state.clone();
        self.rain = snapshot.rain;
        self.rain_field = snapshot.rain_field.clone();
        self.sources = snapshot.sources.clone();
        self.boundaries = snapshot.boundaries;
        self.cfl = snapshot.cfl;
        self.rng = snapshot.rng.clone();
        self.cached_max_wave = None;
        self.uniform_manning = self
            .state
            .manning
            .first()
            .copied()
            .filter(|&n0| self.state.manning.iter().all(|&n| n == n0));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::friction::ManningSurface;
    use crate::wetdry::GRAVITY;
    use simbiguity_math::float::sqrt;

    /// Ritter dam break over a flat dry bed propagates its wetting front at 2*sqrt(g*h0) = 6.264 m/s within +/-3%.
    #[test]
    fn dam_break_front_speed() {
        let nx = 1000;
        let dx = 0.05;
        let bed = vec![0.0; nx];
        let mut field = RiverField::new(nx, 1, &bed, dx, 0.0).expect("valid dam-break channel");
        field.set_boundaries(
            Boundary::Closed,
            Boundary::Open,
            Boundary::Closed,
            Boundary::Closed,
        );

        let dam_cell = 300;
        let h0 = 1.0;
        for x in 0..dam_cell {
            field.set_depth(x, 0, h0).expect("set reservoir depth");
        }

        let sim_time = 4.0;
        let dt = 0.05;
        let steps = (sim_time / dt) as usize;
        for _ in 0..steps {
            field.step(Seconds(dt));
        }

        // In Ritter's analytic solution, sqrt(h(x, t)) = (2*c0 - x/t) / (3*sqrt(g))
        // is linear across the rarefaction fan and hits zero at x_front = 2*c0*t.
        let dam_x = dam_cell as f64 * dx;
        let t = field.state().time();
        let x1_cell = dam_cell + ((1.0 * t) / dx) as usize;
        let x2_cell = dam_cell + ((4.0 * t) / dx) as usize;
        let x1 = (x1_cell as f64 + 0.5) * dx - dam_x;
        let x2 = (x2_cell as f64 + 0.5) * dx - dam_x;
        let sh1 = sqrt(field.state().depth()[x1_cell]);
        let sh2 = sqrt(field.state().depth()[x2_cell]);
        assert!(
            sh1 > sh2 && sh2 > 0.0,
            "rarefaction fan must slope down smoothly"
        );
        let front_x = x1 + sh1 * (x2 - x1) / (sh1 - sh2);
        let measured_speed = front_x / t;
        let expected_speed = 6.264; // Ritter 2*sqrt(g*h0) = 6.26418 m/s
        let analytic_speed = 2.0 * sqrt(GRAVITY * h0);
        assert!((analytic_speed - expected_speed).abs() < 0.001);
        let rel_err = (measured_speed - expected_speed).abs() / expected_speed;
        assert!(
            rel_err <= 0.03,
            "Ritter dam-break front speed {measured_speed:.4} m/s vs expected {expected_speed:.4} m/s (rel_err={rel_err:.4})"
        );

        // Verify physical wetting reached deep into the dry bed and dam-site depth matches 4/9 * h0.
        let mut wet_cell = dam_cell;
        for x in dam_cell..nx {
            if field.state().depth()[x] > 10.0 * H_DRY {
                wet_cell = x;
            }
        }
        let wet_speed = ((wet_cell as f64 + 0.5) * dx - dam_x) / t;
        assert!(
            wet_speed > 5.5,
            "physical dry-bed wetting front lagged at {wet_speed:.3} m/s"
        );
        let dam_depth = field.state().depth()[dam_cell];
        let expected_dam_depth = (4.0 / 9.0) * h0;
        assert!(
            (dam_depth - expected_dam_depth).abs() / expected_dam_depth <= 0.03,
            "Ritter dam-site depth {dam_depth:.4} m vs expected {expected_dam_depth:.4} m"
        );
    }

    /// Stationary hydraulic jump at Fr1 = 3.0 produces Belanger conjugate depth ratio 3.772 within +/-3%.
    #[test]
    fn hydraulic_jump_depth_ratio() {
        let nx = 200;
        let dx = 0.5;
        let bed = vec![0.0; nx];
        let mut field = RiverField::new(nx, 1, &bed, dx, 0.0).expect("valid jump channel");

        let h1 = 0.5;
        let fr1 = 3.0;
        let u1 = fr1 * sqrt(GRAVITY * h1);
        let expected_ratio = 0.5 * (sqrt(1.0 + 8.0 * fr1 * fr1) - 1.0); // 3.77200
        let h2_exact = h1 * expected_ratio;

        // Seed a rough jump in the middle; HLL adjusts it to the exact Rankine-Hugoniot shock.
        for x in 0..nx {
            if x < nx / 2 {
                field
                    .set_cell_state(x, 0, h1, u1, 0.0)
                    .expect("set supercritical");
            } else {
                let u2 = u1 * h1 / h2_exact;
                field
                    .set_cell_state(x, 0, h2_exact, u2, 0.0)
                    .expect("set subcritical");
            }
        }
        field.set_boundaries(
            Boundary::FixedInflow {
                depth: h1,
                velocity: u1,
            },
            Boundary::FixedDepth { depth: h2_exact },
            Boundary::Closed,
            Boundary::Closed,
        );

        for _ in 0..400 {
            field.step(Seconds(0.05));
        }

        let upstream_h = field.state().depth()[20];
        let downstream_h = field.state().depth()[nx - 20];
        let measured_ratio = downstream_h / upstream_h;
        let plan_ratio = 3.772;
        assert!((expected_ratio - plan_ratio).abs() < 0.001);
        let rel_err = (measured_ratio - plan_ratio).abs() / plan_ratio;
        assert!(
            rel_err <= 0.03,
            "hydraulic jump ratio {measured_ratio:.4} vs Belanger {plan_ratio:.4} (rel_err={rel_err:.4})"
        );
        // Confirm upstream is supercritical and downstream is subcritical.
        let fr_up = field.froude_at(20.5 * dx, 0.5 * dx);
        let fr_down = field.froude_at((nx as f64 - 20.5) * dx, 0.5 * dx);
        assert!(
            fr_up > 2.5 && fr_down < 0.5,
            "Fr_up={fr_up:.3}, Fr_down={fr_down:.3}"
        );
    }

    /// Uniform flow down a sloping bed with Manning n = 0.03, h = 1 m, S = 0.001 equilibrates to 1.054 m/s within +/-2%.
    #[test]
    fn manning_uniform_velocity() {
        let nx = 60;
        let dx = 1.0;
        let slope = 0.001;
        let manning_n = ManningSurface::GravelBed.manning_n(); // 0.03
        let bed: Vec<f64> = (0..nx).map(|x| 10.0 - slope * x as f64 * dx).collect();
        let mut field = RiverField::new(nx, 1, &bed, dx, manning_n).expect("valid Manning channel");
        field.set_boundaries(
            Boundary::Open,
            Boundary::Open,
            Boundary::Closed,
            Boundary::Closed,
        );

        for x in 0..nx {
            field.set_depth(x, 0, 1.0).expect("uniform initial depth");
        }

        // Advance long enough for gravity and Manning drag to reach equilibrium.
        for _ in 0..4000 {
            field.step(Seconds(0.1));
        }

        let mid_x = (nx as f64 * 0.5) * dx;
        let measured_v = field.velocity_at(mid_x, 0.5 * dx).x;
        let expected_v = crate::friction::manning_uniform_velocity(manning_n, 1.0, slope);
        let plan_v = 1.054;
        assert!((expected_v - plan_v).abs() < 0.001);
        let rel_err = (measured_v - plan_v).abs() / plan_v;
        assert!(
            rel_err <= 0.02,
            "Manning velocity {measured_v:.4} m/s vs expected {plan_v:.4} m/s (rel_err={rel_err:.4})"
        );
    }

    /// Lake at rest over a steep bumpy bed with submerged mounds and dry islands stays still to <= 1e-12 m/s.
    #[test]
    fn lake_at_rest_stays_still() {
        let w = 24;
        let h = 24;
        let mut bed = vec![0.0; w * h];
        for z in 0..h {
            for x in 0..w {
                let fx = x as f64 / w as f64;
                let fz = z as f64 / h as f64;
                // Steep submerged bumps plus a dry central island rising above eta = 2.0 m.
                let dx = fx - 0.5;
                let dz = fz - 0.5;
                let island = if dx * dx + dz * dz < 0.03 { 3.5 } else { 0.0 };
                let bump = 0.8 * ((x % 5) as f64 / 4.0) + 0.5 * ((z % 3) as f64 / 2.0);
                bed[z * w + x] = bump + island;
            }
        }
        let mut field = RiverField::new(w, h, &bed, 1.0, 0.03).expect("valid bumpy lake");
        field.fill_to_surface(2.0);

        for _ in 0..50 {
            field.step(Seconds(0.05));
        }

        let max_v = field.max_speed();
        assert!(
            max_v <= 1e-12,
            "lake at rest drifted to max_speed = {max_v:e} m/s"
        );
    }

    /// Closed basin conserves total water volume to <= 1e-12 relative error during violent sloshing and wet/dry motion.
    #[test]
    fn water_volume_conserved() {
        let w = 24;
        let h = 24;
        let mut bed = vec![0.0; w * h];
        for z in 0..h {
            for x in 0..w {
                let rx = x as f64 - 11.5;
                let rz = z as f64 - 11.5;
                bed[z * w + x] = 0.02 * (rx * rx + rz * rz);
            }
        }
        let mut field = RiverField::new(w, h, &bed, 1.0, 0.025).expect("valid closed basin");
        // Asymmetric water column causing sloshing across wet and dry regions.
        for z in 2..12 {
            for x in 2..10 {
                field.set_depth(x, z, 1.5).expect("seed water column");
            }
        }
        let initial_vol = field.water_volume();
        assert!(initial_vol > 0.0);

        for _ in 0..200 {
            field.step(Seconds(0.05));
        }

        let final_vol = field.water_volume();
        let rel_err = (final_vol - initial_vol).abs() / initial_vol;
        assert!(
            rel_err <= 1e-12,
            "volume conservation error {rel_err:e} (initial={initial_vol}, final={final_vol})"
        );
    }

    /// Snapshot and restore reproduce bit-identical state and RNG trajectories.
    #[test]
    fn snapshot_restore_is_bit_identical() {
        let bed = vec![0.5, 0.4, 0.3, 0.2, 0.5, 0.3, 0.2, 0.1, 0.6, 0.4, 0.2, 0.1];
        let mut sim = RiverField::new(4, 3, &bed, 1.0, 0.03)
            .expect("valid field")
            .with_seed(42);
        sim.apply(RiverInput::SetRain(0.01));
        sim.apply(RiverInput::AddSource {
            x: 0,
            z: 1,
            rate_m3_s: 0.5,
        });
        let snap = sim.snapshot();
        for _ in 0..20 {
            sim.step(Seconds(0.05));
        }
        let depths_a: Vec<u64> = sim.state().depth().iter().map(|v| v.to_bits()).collect();
        let hu_a: Vec<u64> = sim.state().hu().iter().map(|v| v.to_bits()).collect();

        sim.restore(&snap);
        for _ in 0..20 {
            sim.step(Seconds(0.05));
        }
        let depths_b: Vec<u64> = sim.state().depth().iter().map(|v| v.to_bits()).collect();
        let hu_b: Vec<u64> = sim.state().hu().iter().map(|v| v.to_bits()).collect();

        assert_eq!(depths_a, depths_b);
        assert_eq!(hu_a, hu_b);
    }

    /// Dam breach lowers the barrier cells and lets impounded water flood downstream.
    #[test]
    fn breach_releases_impounded_reservoir() {
        let w = 16;
        let h = 5;
        let mut bed = vec![0.0; w * h];
        // Wall across x = 6.
        for z in 0..h {
            bed[z * w + 6] = 3.0;
        }
        let mut sim = RiverField::new(w, h, &bed, 1.0, 0.02).expect("valid dam scene");
        for z in 0..h {
            for x in 0..6 {
                sim.set_depth(x, z, 2.0).expect("fill reservoir");
            }
        }
        for _ in 0..10 {
            sim.step(Seconds(0.05));
        }
        assert_eq!(sim.depth_at(10.5, 2.5), 0.0);

        sim.breach(&[(6, 1), (6, 2), (6, 3)], 0.0)
            .expect("breach dam");
        for _ in 0..40 {
            sim.step(Seconds(0.05));
        }
        assert!(sim.depth_at(10.5, 2.5) > 0.1);
        assert!(sim.velocity_3d_at(7.5, 2.5).x > 0.5);
    }

    /// Constructor and mutator error validation rejects malformed grids, negative params, and out-of-bounds cells.
    #[test]
    fn constructors_and_mutators_validate_inputs() {
        assert_eq!(
            RiverField::new(0, 4, &[], 1.0, 0.03).unwrap_err(),
            RiversError::InvalidGridDimensions {
                width: 0,
                height: 4
            }
        );
        assert_eq!(
            RiverField::new(2, 2, &[0.0, 0.0], 1.0, 0.03).unwrap_err(),
            RiversError::BedLengthMismatch {
                expected: 4,
                actual: 2
            }
        );
        assert_eq!(
            RiverField::new(2, 2, &[0.0; 4], 0.0, 0.03).unwrap_err(),
            RiversError::InvalidCellSize { cell_size: 0.0 }
        );
        assert_eq!(
            RiverField::new(2, 2, &[0.0; 4], 1.0, -0.01).unwrap_err(),
            RiversError::InvalidManningN { value: -0.01 }
        );
        assert_eq!(
            RiverField::new(2, 2, &[0.0, f64::NAN, 0.0, 0.0], 1.0, 0.03).unwrap_err(),
            RiversError::NonFiniteBed { index: 1 }
        );

        let mut field = RiverField::new(2, 2, &[0.0; 4], 1.0, 0.03).expect("valid 2x2");
        assert!(field.set_depth(5, 0, 1.0).is_err());
        assert!(field.set_depth(0, 0, -1.0).is_err());
        assert!(field.set_rain(-0.1).is_err());
        assert!(field.set_rain_field(&[0.0]).is_err());
        assert!(field.step_dt(-0.1).is_err());
        assert!(field.breach(&[(9, 9)], 0.0).is_err());

        // Exercise spatially-varying Manning field, sources, bed edits, and state/field queries.
        let mut custom = RiverField::with_manning_field(
            2,
            2,
            &[0.5, 0.2, 0.1, 0.0],
            1.0,
            &[0.013, 0.03, 0.045, 0.1],
        )
        .expect("valid manning field");
        assert!(RiverField::with_manning_field(2, 2, &[0.0; 4], 1.0, &[0.03]).is_err());
        custom
            .set_cell_state(0, 0, 1.0, 2.5, 0.0)
            .expect("set cell");
        custom.set_bed_cell(1, 1, 0.75).expect("set bed cell");
        assert!(custom.set_bed_cell(1, 1, f64::NAN).is_err());
        custom.set_manning_n(0.025).expect("set uniform manning");
        assert!(custom.set_manning_n(-0.01).is_err());
        custom.add_source(0, 0, 0.5).expect("add source");
        assert!(custom.add_source(0, 0, f64::NAN).is_err());
        assert!((custom.state().water_surface_at(0.5, 0.5) - 1.5).abs() < 1e-12);
        assert!((custom.state().max_depth() - 1.0).abs() < 1e-12);
        assert!((custom.max_depth() - 1.0).abs() < 1e-12);
        assert!(custom.state().max_froude() > 0.5);
        assert!((custom.max_froude() - custom.state().max_froude()).abs() < 1e-12);
        custom.clear_sources();
    }
}
