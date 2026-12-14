//! Core 2D shallow-water finite-volume solver (`RiverField`), `Simulation` and `Snapshot`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{abs, clamp_f64, floor};
use simbiguity_math::{Vec2, Vec3};

use crate::error::RiversError;
use crate::friction::inv_cbrt_positive;
use crate::hll::{hll_flux, hll_flux_with_celerities};
use crate::reconstruct::{bed_slope_correction, hydrostatic_reconstruct};
use crate::wetdry::{
    froude_number, recover_velocity, sanitize_cell, wave_celerity, GRAVITY, H_DRY,
};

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
    /// Cached maximum CFL wave speed matching `u_buf` / `v_buf` / `c_buf`; `None` when dirty.
    cached_max_wave: Option<f64>,
    ring_dh: [Vec<f64>; 2],
    ring_dhu: [Vec<f64>; 2],
    ring_dhv: [Vec<f64>; 2],
    fx_h: Vec<f64>,
    fx_ml: Vec<f64>,
    fx_mr: Vec<f64>,
    fx_t: Vec<f64>,
    u_buf: Vec<f64>,
    v_buf: Vec<f64>,
    c_buf: Vec<f64>,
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
        for &n in manning {
            if !n.is_finite() || n < 0.0 {
                return Err(RiversError::InvalidManningN { value: n });
            }
        }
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
            ring_dh: [vec![0.0; width], vec![0.0; width]],
            ring_dhu: [vec![0.0; width], vec![0.0; width]],
            ring_dhv: [vec![0.0; width], vec![0.0; width]],
            fx_h: vec![0.0; width],
            fx_ml: vec![0.0; width],
            fx_mr: vec![0.0; width],
            fx_t: vec![0.0; width],
            u_buf: vec![0.0; n_cells],
            v_buf: vec![0.0; n_cells],
            c_buf: vec![0.0; n_cells],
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
        let is_2d = self.state.width > 1 && self.state.height > 1;
        let depth = &self.state.depth;
        let hu = &self.state.hu;
        let hv = &self.state.hv;
        let u_buf = &mut self.u_buf;
        let v_buf = &mut self.v_buf;
        let c_buf = &mut self.c_buf;
        for i in 0..depth.len() {
            let h = depth[i];
            if h > H_DRY {
                let inv_h = 1.0 / h;
                let u = hu[i] * inv_h;
                let v = hv[i] * inv_h;
                let c = simbiguity_math::float::sqrt(GRAVITY * h);
                u_buf[i] = u;
                v_buf[i] = v;
                c_buf[i] = c;
                let s = if is_2d {
                    (abs(u) + c) + (abs(v) + c)
                } else if self.state.width > 1 {
                    abs(u) + c
                } else {
                    abs(v) + c
                };
                if s > max_s {
                    max_s = s;
                }
            } else {
                u_buf[i] = 0.0;
                v_buf[i] = 0.0;
                c_buf[i] = 0.0;
            }
        }
        for b in self.boundaries {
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

    /// Branchless Audusse hydrostatic-reconstructed HLL face flux (vectorizable).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn face_audusse_hll(
        z_l: f64,
        h_l: f64,
        u_l: f64,
        v_l: f64,
        z_r: f64,
        h_r: f64,
        u_r: f64,
        v_r: f64,
    ) -> (crate::hll::Flux, f64, f64) {
        let z_star = z_l.max(z_r);
        let hl_s = (h_l + (z_l - z_star)).max(0.0);
        let hr_s = (h_r + (z_r - z_star)).max(0.0);
        let cl_s = simbiguity_math::float::sqrt(GRAVITY * hl_s);
        let cr_s = simbiguity_math::float::sqrt(GRAVITY * hr_s);
        let fl = hll_flux_with_celerities(hl_s, cl_s, u_l, v_l, hr_s, cr_s, u_r, v_r);
        (fl, hl_s, hr_s)
    }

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
        dh_r: &[f64],
        dhu_r: &[f64],
        dhv_r: &[f64],
        depth: &mut [f64],
        hu: &mut [f64],
        hv: &mut [f64],
        manning: &[f64],
        u_buf: &mut [f64],
        v_buf: &mut [f64],
        c_buf: &mut [f64],
        max_wave: &mut f64,
    ) {
        let row = z * w;
        let d_r = &mut depth[row..row + w];
        let hu_r = &mut hu[row..row + w];
        let hv_r = &mut hv[row..row + w];
        let m_r = &manning[row..row + w];
        let u_r = &mut u_buf[row..row + w];
        let v_r = &mut v_buf[row..row + w];
        let c_r = &mut c_buf[row..row + w];
        let rf_r = rain_field.map(|rf| &rf[row..row + w]);
        let mut local_max = *max_wave;

        for x in 0..w {
            let rain_rate = match rf_r {
                Some(r) => r[x],
                None => rain_uniform,
            };
            let h_new = d_r[x] + scale * dh_r[x] + rain_rate * dt;
            let hu_new = hu_r[x] + scale * dhu_r[x];
            let hv_new = hv_r[x] + scale * dhv_r[x];
            let (h_s, hu_s, hv_s) = sanitize_cell(h_new, hu_new, hv_new);

            if h_s > H_DRY {
                let inv_h = 1.0 / h_s;
                let mut u = hu_s * inv_h;
                let mut v = hv_s * inv_h;
                let n = m_r[x];
                let (hu_f, hv_f) = if n > 0.0 && (u != 0.0 || v != 0.0) {
                    let speed = simbiguity_math::float::sqrt(u * u + v * v);
                    let inv_h43 = inv_h * inv_cbrt_positive(h_s);
                    let factor = 1.0 / (1.0 + dt * GRAVITY * n * n * speed * inv_h43);
                    u *= factor;
                    v *= factor;
                    (hu_s * factor, hv_s * factor)
                } else {
                    (hu_s, hv_s)
                };
                d_r[x] = h_s;
                hu_r[x] = hu_f;
                hv_r[x] = hv_f;
                u_r[x] = u;
                v_r[x] = v;
                let c = simbiguity_math::float::sqrt(GRAVITY * h_s);
                c_r[x] = c;
                let s = if is_2d {
                    (abs(u) + c) + (abs(v) + c)
                } else if w > 1 {
                    abs(u) + c
                } else if h_rows > 1 {
                    abs(v) + c
                } else {
                    c
                };
                if s > local_max {
                    local_max = s;
                }
            } else {
                d_r[x] = h_s;
                hu_r[x] = 0.0;
                hv_r[x] = 0.0;
                u_r[x] = 0.0;
                v_r[x] = 0.0;
                c_r[x] = 0.0;
            }
        }
        *max_wave = local_max;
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

            self.ring_dh[cur].fill(0.0);
            self.ring_dhu[cur].fill(0.0);
            self.ring_dhv[cur].fill(0.0);

            // 1. X-direction faces for row z (branchless, loop-carried-free Audusse-HLL).
            if do_x {
                let bed_r = &self.state.bed[row..row + w];
                let d_r = &self.state.depth[row..row + w];
                let u_r = &self.u_buf[row..row + w];
                let v_r = &self.v_buf[row..row + w];
                let dh_r = &mut self.ring_dh[cur][..w];
                let dhu_r = &mut self.ring_dhu[cur][..w];
                let dhv_r = &mut self.ring_dhv[cur][..w];

                // West boundary face (x = 0).
                {
                    let hi0 = d_r[0];
                    let ui0 = u_r[0];
                    let vi0 = v_r[0];
                    let z_inner = if w > 1 { bed_r[1] } else { bed_r[0] };
                    let (zg, hg, ug, vg) =
                        Self::ghost_state(west_bc, 1.0, bed_r[0], z_inner, hi0, ui0, vi0);
                    let rec = hydrostatic_reconstruct(zg, hg, bed_r[0], hi0);
                    let mut fl = hll_flux(rec.h_l, ug, vg, rec.h_r, ui0, vi0);
                    if matches!(west_bc, Boundary::Closed) {
                        fl.h = 0.0;
                    }
                    dh_r[0] += fl.h;
                    dhu_r[0] += fl.mom_n + bed_slope_correction(hi0, rec.h_r);
                    dhv_r[0] += fl.mom_t;
                }

                // Interior X faces between x and x + 1.
                let n_faces = w - 1;
                let fx_h = &mut self.fx_h[..n_faces];
                let fx_ml = &mut self.fx_ml[..n_faces];
                let fx_mr = &mut self.fx_mr[..n_faces];
                let fx_t = &mut self.fx_t[..n_faces];
                for x in 0..n_faces {
                    let hi = d_r[x];
                    let hj = d_r[x + 1];
                    let (fl, hl_s, hr_s) = Self::face_audusse_hll(
                        bed_r[x],
                        hi,
                        u_r[x],
                        v_r[x],
                        bed_r[x + 1],
                        hj,
                        u_r[x + 1],
                        v_r[x + 1],
                    );
                    fx_h[x] = fl.h;
                    fx_ml[x] = fl.mom_n + bed_slope_correction(hi, hl_s);
                    fx_mr[x] = fl.mom_n + bed_slope_correction(hj, hr_s);
                    fx_t[x] = fl.mom_t;
                }
                for x in 0..n_faces {
                    dh_r[x] -= fx_h[x];
                    dhu_r[x] -= fx_ml[x];
                    dhv_r[x] -= fx_t[x];
                }
                for x in 0..n_faces {
                    dh_r[x + 1] += fx_h[x];
                    dhu_r[x + 1] += fx_mr[x];
                    dhv_r[x + 1] += fx_t[x];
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
                    let rec = hydrostatic_reconstruct(zi, hi, zg, hg);
                    let mut fl = hll_flux(rec.h_l, ui, vi, rec.h_r, ug, vg);
                    if matches!(east_bc, Boundary::Closed) {
                        fl.h = 0.0;
                    }
                    dh_r[last] -= fl.h;
                    dhu_r[last] -= fl.mom_n + bed_slope_correction(hi, rec.h_l);
                    dhv_r[last] -= fl.mom_t;
                }
            }

            // 2. Z-direction faces involving row z (branchless, vectorizable Audusse-HLL).
            if do_z {
                if z == 0 {
                    let bed_0 = &self.state.bed[..w];
                    let d_0 = &self.state.depth[..w];
                    let u_0 = &self.u_buf[..w];
                    let v_0 = &self.v_buf[..w];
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
                        let rec = hydrostatic_reconstruct(zg, hg, bed_0[x], hi);
                        let mut fl = hll_flux(rec.h_l, vg, ug, rec.h_r, vi, ui);
                        if matches!(north_bc, Boundary::Closed) {
                            fl.h = 0.0;
                        }
                        dh_0[x] += fl.h;
                        dhv_0[x] += fl.mom_n + bed_slope_correction(hi, rec.h_r);
                        dhu_0[x] += fl.mom_t;
                    }
                } else {
                    let prev_row = row - w;
                    let bed_p = &self.state.bed[prev_row..prev_row + w];
                    let bed_c = &self.state.bed[row..row + w];
                    let d_p = &self.state.depth[prev_row..prev_row + w];
                    let d_c = &self.state.depth[row..row + w];
                    let u_p = &self.u_buf[prev_row..prev_row + w];
                    let u_c = &self.u_buf[row..row + w];
                    let v_p = &self.v_buf[prev_row..prev_row + w];
                    let v_c = &self.v_buf[row..row + w];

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

                    for x in 0..w {
                        let hi = d_p[x];
                        let hj = d_c[x];
                        let (fl, hl_s, hr_s) = Self::face_audusse_hll(
                            bed_p[x], hi, v_p[x], u_p[x], bed_c[x], hj, v_c[x], u_c[x],
                        );
                        dh_prev[x] -= fl.h;
                        dhv_prev[x] -= fl.mom_n + bed_slope_correction(hi, hl_s);
                        dhu_prev[x] -= fl.mom_t;

                        dh_cur[x] += fl.h;
                        dhv_cur[x] += fl.mom_n + bed_slope_correction(hj, hr_s);
                        dhu_cur[x] += fl.mom_t;
                    }
                }

                if z + 1 == h_rows {
                    let bed_last = &self.state.bed[row..row + w];
                    let d_last = &self.state.depth[row..row + w];
                    let u_last = &self.u_buf[row..row + w];
                    let v_last = &self.v_buf[row..row + w];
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
                        let rec = hydrostatic_reconstruct(zi, hi, zg, hg);
                        let mut fl = hll_flux(rec.h_l, vi, ui, rec.h_r, vg, ug);
                        if matches!(south_bc, Boundary::Closed) {
                            fl.h = 0.0;
                        }
                        dh_last[x] -= fl.h;
                        dhv_last[x] -= fl.mom_n + bed_slope_correction(hi, rec.h_l);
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
                    &self.ring_dh[prev],
                    &self.ring_dhu[prev],
                    &self.ring_dhv[prev],
                    &mut self.state.depth,
                    &mut self.state.hu,
                    &mut self.state.hv,
                    &self.state.manning,
                    &mut self.u_buf,
                    &mut self.v_buf,
                    &mut self.c_buf,
                    &mut next_max_wave,
                );
            }
        }

        // Flush the final row.
        let last_z = h_rows - 1;
        let last_slot = last_z & 1;
        Self::flush_row(
            last_z,
            w,
            is_2d,
            h_rows,
            dt,
            scale,
            rain_uniform,
            self.rain_field.as_deref(),
            &self.ring_dh[last_slot],
            &self.ring_dhu[last_slot],
            &self.ring_dhv[last_slot],
            &mut self.state.depth,
            &mut self.state.hu,
            &mut self.state.hv,
            &self.state.manning,
            &mut self.u_buf,
            &mut self.v_buf,
            &mut self.c_buf,
            &mut next_max_wave,
        );

        for b in self.boundaries {
            match b {
                Boundary::FixedInflow { depth, velocity } if depth > H_DRY => {
                    let s = abs(velocity) + wave_celerity(depth);
                    let s2 = if is_2d { 2.0 * s } else { s };
                    if s2 > next_max_wave {
                        next_max_wave = s2;
                    }
                }
                Boundary::FixedDepth { depth } if depth > H_DRY => {
                    let s = wave_celerity(depth);
                    let s2 = if is_2d { 2.0 * s } else { s };
                    if s2 > next_max_wave {
                        next_max_wave = s2;
                    }
                }
                _ => {}
            }
        }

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
