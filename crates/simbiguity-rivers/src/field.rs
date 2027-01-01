//! Core 2D shallow-water finite-volume solver (`RiverField`), `Simulation` and `Snapshot`.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{abs, clamp_f64, floor};
#[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
use simbiguity_math::simd::F64x2;
use simbiguity_math::{Vec2, Vec3};

use crate::error::RiversError;
use crate::muscl::{accumulate_x_faces_row, accumulate_z_faces_pair, scalar_audusse_corrected};
use crate::reconstruct::{
    add_centered_bed_source_range, compute_slopes_3slice, compute_x_slopes_row, ghost_state,
    MusclScratch, Slope4,
};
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
    /// Cached maximum CFL wave speed matching `uv_buf`; `None` when dirty.
    cached_max_wave: Option<f64>,
    /// Uniform Manning roughness when all cells share one value, skipping per-cell loads.
    uniform_manning: Option<f64>,
    ring_dh: [Vec<f64>; 2],
    ring_dhu: [Vec<f64>; 2],
    ring_dhv: [Vec<f64>; 2],
    /// Row-interleaved `(u, v)` scratch with 8-element cache-set stagger per stripe:
    /// row `z` occupies `z * uv_stride`, with `u` at `0..w`, `v` at `w+8..2w+8`.
    uv_buf: Vec<f64>,
    uv_stride: usize,
    muscl: MusclScratch,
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
        let uv_stride = 2 * (width + 8);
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
            uv_buf: vec![0.0; uv_stride * height],
            uv_stride,
            muscl: MusclScratch::new(width),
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    fn prepare_velocities_and_max_wave(&mut self) -> f64 {
        let mut max_s = 0.0_f64;
        let w = self.state.width;
        let h_rows = self.state.height;
        let is_2d = w > 1 && h_rows > 1;
        let depth = &self.state.depth;
        let hu = &self.state.hu;
        let hv = &self.state.hv;
        let uv_stride = self.uv_stride;
        let v_off = w + 8;
        for z in 0..h_rows {
            let row = z * w;
            let uv_row = &mut self.uv_buf[z * uv_stride..z * uv_stride + uv_stride];
            for x in 0..w {
                let i = row + x;
                let h = depth[i];
                if h > H_DRY {
                    let inv_h = 1.0 / h;
                    let u = hu[i] * inv_h;
                    let v = hv[i] * inv_h;
                    let c = simbiguity_math::float::sqrt(GRAVITY * h);
                    uv_row[x] = u;
                    uv_row[v_off + x] = v;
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
                    uv_row[x] = 0.0;
                    uv_row[v_off + x] = 0.0;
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

    /// Deterministic 2-wide inverse cube root `x^(-1/3)` for strictly positive lanes.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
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

    /// 2-wide SIMD Euler update with single-division semi-implicit Manning friction.
    #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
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
        let c = F64x2::select(wet, (v_g * safe_h).sqrt(), v_zero);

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
            c,
        )
    }

    /// Flushes one completed row in place with rain, semi-implicit Manning
    /// friction, and next-step velocity / max-wave-speed tracking.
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
        uv_buf: &mut [f64],
        uv_stride: usize,
        max_wave: &mut f64,
    ) {
        let row = z * w;
        let d_r = &mut depth[row..row + w];
        let hu_r = &mut hu[row..row + w];
        let hv_r = &mut hv[row..row + w];
        let m_r = &manning[row..row + w];
        let uv_r = &mut uv_buf[z * uv_stride..z * uv_stride + uv_stride];
        let v_off = w + 8;
        let rf_r = rain_field.map(|rf| &rf[row..row + w]);

        #[cfg(all(target_arch = "wasm32", not(target_feature = "simd128")))]
        {
            let w_u = if w > 1 { 1.0 } else { 0.0 };
            let w_v = if h_rows > 1 { 1.0 } else { 0.0 };
            let w_c = if is_2d { 2.0 } else { 1.0 };
            let mut local_max = *max_wave;
            for x in 0..w {
                let rain_dt = match rf_r {
                    Some(r) => r[x] * dt,
                    None => rain_uniform * dt,
                };
                let dt_g_n2 = match uniform_manning {
                    Some(n_u) => dt * GRAVITY * n_u * n_u,
                    None => {
                        let n = m_r[x];
                        dt * GRAVITY * n * n
                    }
                };
                let h_s = (d_r[x] + scale * dh_r[x] + rain_dt).max(0.0);
                let wet = h_s > H_DRY;
                let safe_h = if wet { h_s } else { 1.0 };
                let hu_s = if wet { hu_r[x] + scale * dhu_r[x] } else { 0.0 };
                let hv_s = if wet { hv_r[x] + scale * dhv_r[x] } else { 0.0 };
                let c = if wet {
                    simbiguity_math::float::sqrt(GRAVITY * safe_h)
                } else {
                    0.0
                };
                let q = simbiguity_math::float::sqrt(hu_s * hu_s + hv_s * hv_s);
                let mut inv_h13 =
                    f64::from_bits(0x553e_a000_0000_0000u64.saturating_sub(safe_h.to_bits() / 3));
                let third_x = (1.0 / 3.0) * safe_h;
                for _ in 0..4 {
                    inv_h13 *= (4.0 / 3.0) - third_x * (inv_h13 * inv_h13 * inv_h13);
                }
                let h2 = safe_h * safe_h;
                let inv_denom = 1.0 / (h2 + dt_g_n2 * q * inv_h13);
                let h_inv_denom = safe_h * inv_denom;
                let factor = h2 * inv_denom;
                let u = hu_s * h_inv_denom;
                let v = hv_s * h_inv_denom;
                d_r[x] = h_s;
                hu_r[x] = hu_s * factor;
                hv_r[x] = hv_s * factor;
                uv_r[x] = u;
                uv_r[v_off + x] = v;
                let s = w_u * abs(u) + w_v * abs(v) + w_c * c;
                if s > local_max {
                    local_max = s;
                }
            }
            *max_wave = local_max;
        }

        #[cfg(not(all(target_arch = "wasm32", not(target_feature = "simd128"))))]
        {
            let v_scale = F64x2::splat(scale);
            let v_dt = F64x2::splat(dt);
            let v_rain = F64x2::splat(rain_uniform * dt);
            let v_dt_g = F64x2::splat(dt * GRAVITY);
            let mut local_max_v = F64x2::splat(*max_wave);
            let uniform_dt_g_n2 = uniform_manning.map(|n_u| F64x2::splat(dt * GRAVITY * n_u * n_u));
            let w_u = F64x2::splat(if w > 1 { 1.0 } else { 0.0 });
            let w_v = F64x2::splat(if h_rows > 1 { 1.0 } else { 0.0 });
            let w_c = F64x2::splat(if is_2d { 2.0 } else { 1.0 });

            let mut x = 0;
            while x < w {
                let pair = x + 1 < w;
                let x1 = if pair { x + 1 } else { x };
                let rain_dt = match rf_r {
                    Some(r) => F64x2::new(r[x], r[x1]) * v_dt,
                    None => v_rain,
                };
                let dt_g_n2 = uniform_dt_g_n2.unwrap_or_else(|| {
                    let n = F64x2::new(m_r[x], m_r[x1]);
                    v_dt_g * n * n
                });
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
                let (ha, hua, hva, ua, va) = (
                    h_s.to_array(),
                    hu_f.to_array(),
                    hv_f.to_array(),
                    u.to_array(),
                    v.to_array(),
                );
                d_r[x] = ha[0];
                hu_r[x] = hua[0];
                hv_r[x] = hva[0];
                uv_r[x] = ua[0];
                uv_r[v_off + x] = va[0];
                if pair {
                    d_r[x1] = ha[1];
                    hu_r[x1] = hua[1];
                    hv_r[x1] = hva[1];
                    uv_r[x1] = ua[1];
                    uv_r[v_off + x1] = va[1];
                }
                let s = w_u * u.abs() + w_v * v.abs() + w_c * c;
                local_max_v = local_max_v.max(s);
                x += 2;
            }
            let ma = local_max_v.to_array();
            *max_wave = ma[0].max(ma[1]);
        }
    }

    /// Evaluates Z-direction boundary faces for row `0` (north) or `h_rows - 1` (south).
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[allow(clippy::too_many_arguments)]
    fn accumulate_z_boundary_row(
        is_north: bool,
        bc: Boundary,
        h_rows: usize,
        bed: &[f64],
        row: usize,
        d_r: &[f64],
        u_r: &[f64],
        v_r: &[f64],
        dh_r: &mut [f64],
        dhu_r: &mut [f64],
        dhv_r: &mut [f64],
    ) {
        let w = d_r.len();
        let bed_r = &bed[row..row + w];
        for x in 0..w {
            let (zi, hi, ui, vi) = (bed_r[x], d_r[x], u_r[x], v_r[x]);
            let z_inner = if h_rows > 1 {
                if is_north {
                    bed[x + w]
                } else {
                    bed[row - w + x]
                }
            } else {
                zi
            };
            let inward = if is_north { 1.0 } else { -1.0 };
            let (zg, hg, vg, ug) = ghost_state(bc, inward, zi, z_inner, hi, vi, ui);
            let (z_l, h_l, vn_l, vt_l, z_r, h_r, vn_r, vt_r) = if is_north {
                (zg, hg, vg, ug, zi, hi, vi, ui)
            } else {
                (zi, hi, vi, ui, zg, hg, vg, ug)
            };
            let (mut fh, ml, mr, ft) =
                scalar_audusse_corrected(z_l, h_l, vn_l, vt_l, z_r, h_r, vn_r, vt_r);
            if matches!(bc, Boundary::Closed) {
                fh = 0.0;
            }
            let mom = if is_north { mr } else { ml };
            dh_r[x] += inward * fh;
            dhv_r[x] += inward * mom;
            dhu_r[x] += inward * ft;
        }
    }

    /// Evaluates Z-direction MUSCL slopes, interior faces, and boundary faces for row `z`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    #[allow(clippy::too_many_arguments)]
    fn eval_muscl_z_row(
        z: usize,
        w: usize,
        h_rows: usize,
        north_bc: Boundary,
        south_bc: Boundary,
        bed: &[f64],
        depth_src: &[f64],
        uv_src: &[f64],
        uv_stride: usize,
        ring_dh: &mut [Vec<f64>; 2],
        ring_dhu: &mut [Vec<f64>; 2],
        ring_dhv: &mut [Vec<f64>; 2],
        sz: &mut [Vec<Slope4>; 2],
    ) {
        let cur = z & 1;
        let prev = cur ^ 1;
        let row = z * w;
        let v_off = w + 8;

        if z == 0 {
            sz[cur][..w].fill([0.0; 4]);
            let uv_0 = &uv_src[..uv_stride];
            Self::accumulate_z_boundary_row(
                true,
                north_bc,
                h_rows,
                bed,
                0,
                &depth_src[..w],
                &uv_0[..w],
                &uv_0[v_off..v_off + w],
                &mut ring_dh[cur][..w],
                &mut ring_dhu[cur][..w],
                &mut ring_dhv[cur][..w],
            );
        } else {
            let prev_row = row - w;
            let (bed_p, bed_c) = (&bed[prev_row..prev_row + w], &bed[row..row + w]);
            let (d_p, d_c) = (&depth_src[prev_row..prev_row + w], &depth_src[row..row + w]);
            let uv_p = &uv_src[(z - 1) * uv_stride..(z - 1) * uv_stride + uv_stride];
            let uv_c = &uv_src[z * uv_stride..z * uv_stride + uv_stride];

            if z + 1 < h_rows {
                let next_row = row + w;
                let uv_n = &uv_src[(z + 1) * uv_stride..(z + 1) * uv_stride + uv_stride];
                compute_slopes_3slice(
                    bed_p,
                    bed_c,
                    &bed[next_row..next_row + w],
                    d_p,
                    d_c,
                    &depth_src[next_row..next_row + w],
                    &uv_p[..w],
                    &uv_c[..w],
                    &uv_n[..w],
                    &uv_p[v_off..v_off + w],
                    &uv_c[v_off..v_off + w],
                    &uv_n[v_off..v_off + w],
                    &mut sz[cur][..w],
                );
            } else {
                sz[cur][..w].fill([0.0; 4]);
            }

            let (dh_prev, dh_cur) = Self::split_ring_pair(ring_dh, prev, w);
            let (dhu_prev, dhu_cur) = Self::split_ring_pair(ring_dhu, prev, w);
            let (dhv_prev, dhv_cur) = Self::split_ring_pair(ring_dhv, prev, w);

            accumulate_z_faces_pair(
                bed_p,
                bed_c,
                d_p,
                d_c,
                &uv_p[..w],
                &uv_c[..w],
                &uv_p[v_off..v_off + w],
                &uv_c[v_off..v_off + w],
                &sz[prev][..w],
                &sz[cur][..w],
                dh_prev,
                dhu_prev,
                dhv_prev,
                dh_cur,
                dhu_cur,
                dhv_cur,
            );
            if z + 1 < h_rows {
                add_centered_bed_source_range(0, w, bed_c, d_c, &sz[cur][..w], dhv_cur);
            }
        }

        if z + 1 == h_rows {
            let uv_last = &uv_src[z * uv_stride..z * uv_stride + uv_stride];
            Self::accumulate_z_boundary_row(
                false,
                south_bc,
                h_rows,
                bed,
                row,
                &depth_src[row..row + w],
                &uv_last[..w],
                &uv_last[v_off..v_off + w],
                &mut ring_dh[cur][..w],
                &mut ring_dhu[cur][..w],
                &mut ring_dhv[cur][..w],
            );
        }
    }

    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
        let uv_stride = self.uv_stride;
        let v_off = w + 8;
        let mut next_max_wave = 0.0_f64;

        // Stream row-by-row through a 2-row L1-resident ring buffer: once row z
        // computes its Z-slopes and Z-faces with row z - 1, row z - 1 is never read
        // again and is immediately flushed in place.
        for z in 0..h_rows {
            let cur = z & 1;
            let prev = cur ^ 1;
            let row = z * w;

            if do_x {
                let bed_r = &self.state.bed[row..row + w];
                let d_r = &self.state.depth[row..row + w];
                let uv_r = &self.uv_buf[z * uv_stride..z * uv_stride + uv_stride];
                let u_r = &uv_r[..w];
                let v_r = &uv_r[v_off..v_off + w];
                compute_x_slopes_row(bed_r, d_r, u_r, v_r, &mut self.muscl.sx);
                accumulate_x_faces_row(
                    west_bc,
                    east_bc,
                    bed_r,
                    d_r,
                    u_r,
                    v_r,
                    &self.muscl.sx,
                    &mut self.ring_dh[cur][..w],
                    &mut self.ring_dhu[cur][..w],
                    &mut self.ring_dhv[cur][..w],
                );
            } else {
                self.ring_dh[cur][..w].fill(0.0);
                self.ring_dhu[cur][..w].fill(0.0);
                self.ring_dhv[cur][..w].fill(0.0);
            }

            if do_z {
                Self::eval_muscl_z_row(
                    z,
                    w,
                    h_rows,
                    north_bc,
                    south_bc,
                    &self.state.bed,
                    &self.state.depth,
                    &self.uv_buf,
                    uv_stride,
                    &mut self.ring_dh,
                    &mut self.ring_dhu,
                    &mut self.ring_dhv,
                    &mut self.muscl.sz,
                );
            }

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
                    &mut self.uv_buf,
                    uv_stride,
                    &mut next_max_wave,
                );
            }
        }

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
            self.uniform_manning,
            &self.ring_dh[last_slot],
            &self.ring_dhu[last_slot],
            &self.ring_dhv[last_slot],
            &mut self.state.depth,
            &mut self.state.hu,
            &mut self.state.hv,
            &self.state.manning,
            &mut self.uv_buf,
            uv_stride,
            &mut next_max_wave,
        );

        next_max_wave = next_max_wave.max(Self::boundary_max_wave(self.boundaries, is_2d));

        if self.sources.is_empty() {
            self.cached_max_wave = Some(next_max_wave);
        } else {
            self.apply_point_sources(dt, inv_area);
            self.cached_max_wave = None;
        }

        self.state.time += dt;
    }

    #[inline]
    fn split_ring_pair(
        ring: &mut [Vec<f64>; 2],
        prev: usize,
        w: usize,
    ) -> (&mut [f64], &mut [f64]) {
        let (r0, r1) = ring.split_at_mut(1);
        if prev == 0 {
            (&mut r0[0][..w], &mut r1[0][..w])
        } else {
            (&mut r1[0][..w], &mut r0[0][..w])
        }
    }

    fn apply_point_sources(&mut self, dt: f64, inv_area: f64) {
        let w = self.state.width;
        for src in &self.sources {
            let idx = src.z * w + src.x;
            let h_new = (self.state.depth[idx] + src.rate_m3_s * inv_area * dt).max(0.0);
            self.state.depth[idx] = h_new;
            if h_new <= H_DRY {
                self.state.hu[idx] = 0.0;
                self.state.hv[idx] = 0.0;
            }
        }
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

    #[cfg_attr(target_arch = "wasm32", inline(never))]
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

    #[cfg_attr(target_arch = "wasm32", inline(never))]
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
