//! Seeded 3D mass-consistent wind field simulation over a terrain heightfield.

mod sample;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::Vec2;

use crate::error::{check_finite, check_non_negative, check_positive, WindError};
use crate::mass_consistent::{MassConsistentField, MassConsistentScratch, DEFAULT_ALPHA_RATIO};
use crate::roughness::estimate_displacement_from_z0;
use crate::turbulence::{SpectralTurbulence, TURBULENCE_GRID_N, TURBULENCE_TILE_SPAN_M};
use crate::types::{validate_layer_inputs, WindInput, WindSnapshot, WindState};
use crate::{direction_from_degrees, DEFAULT_DOMAIN_HEIGHT_M, DEFAULT_VERTICAL_LAYERS};

/// A seeded 3D mass-consistent wind field over a terrain heightfield.
#[derive(Debug, Clone, PartialEq)]
pub struct WindField {
    nx: usize,
    ny: usize,
    nz: usize,
    cell_size: f64,
    domain_height: f64,
    alpha_ratio: f64,
    heights: Vec<f64>,
    z0: Vec<f64>,
    displacement: Vec<f64>,
    dir_x: f64,
    dir_z: f64,
    mean_wind_xz: Vec2,
    turbulence_scale: f64,
    turbulence: SpectralTurbulence,
    solved: MassConsistentField,
    scratch: MassConsistentScratch,
    state: WindState,
    dirty: bool,
}

impl WindField {
    /// Creates a 3D wind field over an `nx × nz` terrain heightfield `heights`
    /// (row-major `iz * nx + ix`, metres) with per-cell roughness length `z0`
    /// (metres), horizontal grid spacing `cell_size` (metres), and deterministic
    /// turbulence `seed`.
    ///
    /// Uses [`DEFAULT_VERTICAL_LAYERS`] (`16`) stretched terrain-following
    /// vertical layers up to [`DEFAULT_DOMAIN_HEIGHT_M`] (`250 m`) above the
    /// highest peak, starting in still air until [`Self::set_mean_wind`] is
    /// called.
    pub fn new(
        nx: usize,
        nz: usize,
        heights: &[f64],
        cell_size: f64,
        z0: &[f64],
        seed: u64,
    ) -> Result<Self, WindError> {
        Self::with_layers(
            nx,
            nz,
            DEFAULT_VERTICAL_LAYERS,
            DEFAULT_DOMAIN_HEIGHT_M,
            heights,
            cell_size,
            z0,
            None,
            seed,
        )
    }

    /// Convenience constructor with a uniform roughness length `z0_m` (metres)
    /// across the whole landscape.
    pub fn uniform_roughness(
        nx: usize,
        nz: usize,
        heights: &[f64],
        cell_size: f64,
        z0_m: f64,
        seed: u64,
    ) -> Result<Self, WindError> {
        check_positive("z0", z0_m)?;
        let count = nx.saturating_mul(nz);
        let z0 = vec![z0_m; count];
        Self::new(nx, nz, heights, cell_size, &z0, seed)
    }

    /// Full constructor allowing custom vertical layer count `ny`, vertical
    /// `domain_height` (m), and optional explicit per-cell displacement heights
    /// `displacement` (m).
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    pub fn with_layers(
        nx: usize,
        nz: usize,
        ny: usize,
        domain_height: f64,
        heights: &[f64],
        cell_size: f64,
        z0: &[f64],
        displacement: Option<&[f64]>,
        seed: u64,
    ) -> Result<Self, WindError> {
        let disp_vec = validate_layer_inputs(
            nx,
            nz,
            ny,
            domain_height,
            heights,
            cell_size,
            z0,
            displacement,
        )?;

        let turbulence =
            SpectralTurbulence::generate(seed, TURBULENCE_GRID_N, TURBULENCE_TILE_SPAN_M);
        let (dir_x, dir_z) = direction_from_degrees(270.0);
        let mut solved = MassConsistentField::new(nx, ny, nz, cell_size);
        let mut scratch = MassConsistentScratch::new(nx, ny, nz);
        solved.solve_in_place(
            &mut scratch,
            domain_height,
            heights,
            z0,
            &disp_vec,
            0.0,
            dir_x,
            dir_z,
            10.0,
            DEFAULT_ALPHA_RATIO,
        )?;
        let max_divergence = solved.max_divergence;

        Ok(Self {
            nx,
            ny,
            nz,
            cell_size,
            domain_height,
            alpha_ratio: DEFAULT_ALPHA_RATIO,
            heights: heights.to_vec(),
            z0: z0.to_vec(),
            displacement: disp_vec,
            dir_x,
            dir_z,
            mean_wind_xz: Vec2::ZERO,
            turbulence_scale: 1.0,
            turbulence,
            solved,
            scratch,
            state: WindState {
                elapsed_s: 0.0,
                mean_speed_m_s: 0.0,
                from_deg: 270.0,
                reference_height_m: 10.0,
                advection_m: Vec2::ZERO,
                max_divergence,
            },
            dirty: false,
        })
    }

    /// Sets the regional mean wind speed (m/s), meteorological direction
    /// `from_deg` (degrees clockwise from North: `270°` blows West-to-East
    /// along `+X`), and `reference_height` (m above ground), then re-solves the
    /// mass-consistent steady field.
    #[inline(never)]
    pub fn set_mean_wind(
        &mut self,
        speed: f64,
        from_deg: f64,
        reference_height: f64,
    ) -> Result<(), WindError> {
        check_non_negative("speed", speed)?;
        check_finite("from_deg", from_deg)?;
        check_positive("reference_height", reference_height)?;

        let (dir_x, dir_z) = direction_from_degrees(from_deg);
        self.dir_x = dir_x;
        self.dir_z = dir_z;
        self.mean_wind_xz = Vec2::new(speed * dir_x, speed * dir_z);
        self.state.mean_speed_m_s = speed;
        self.state.from_deg = from_deg;
        self.state.reference_height_m = reference_height;
        self.resolve_mass_consistent()
    }

    /// Replaces the per-cell roughness lengths `z0` (and optional displacement
    /// heights) and re-solves the mass-consistent steady field.
    #[inline(never)]
    pub fn set_roughness_map(
        &mut self,
        z0: &[f64],
        displacement: Option<&[f64]>,
    ) -> Result<(), WindError> {
        let expected = self.nx * self.nz;
        if z0.len() != expected {
            return Err(WindError::InvalidDimensions {
                reason: "z0 slice length must equal nx * nz",
            });
        }
        for &r in z0 {
            check_positive("z0", r)?;
        }
        if let Some(d_slice) = displacement {
            if d_slice.len() != expected {
                return Err(WindError::InvalidDimensions {
                    reason: "displacement slice length must equal nx * nz",
                });
            }
            for &d in d_slice {
                check_non_negative("displacement", d)?;
            }
            self.displacement.copy_from_slice(d_slice);
        } else {
            for (d, &r) in self.displacement.iter_mut().zip(z0.iter()) {
                *d = estimate_displacement_from_z0(r);
            }
        }
        self.z0.copy_from_slice(z0);
        self.resolve_mass_consistent()
    }

    /// Sets the turbulence amplitude multiplier (`1.0` = neutral standard,
    /// `0.0` = laminar steady field without gusts).
    pub fn set_turbulence_scale(&mut self, scale: f64) -> Result<(), WindError> {
        check_non_negative("turbulence_scale", scale)?;
        self.turbulence_scale = scale;
        Ok(())
    }

    /// Re-solves the Sherman mass-consistent steady field from current terrain,
    /// roughness, and mean wind parameters.
    #[inline(never)]
    fn resolve_mass_consistent(&mut self) -> Result<(), WindError> {
        self.solved.solve_in_place(
            &mut self.scratch,
            self.domain_height,
            &self.heights,
            &self.z0,
            &self.displacement,
            self.state.mean_speed_m_s,
            self.dir_x,
            self.dir_z,
            self.state.reference_height_m,
            self.alpha_ratio,
        )?;
        self.state.max_divergence = self.solved.max_divergence;
        self.dirty = false;
        Ok(())
    }

    /// Maximum discrete divergence `max |∇·v|` of the solved mass-consistent
    /// base field across all cells (s⁻¹).
    pub fn max_divergence(&self) -> f64 {
        self.state.max_divergence
    }

    /// Returns `(nx, ny, nz)` grid dimensions.
    pub fn grid_dimensions(&self) -> (usize, usize, usize) {
        (self.nx, self.ny, self.nz)
    }

    /// Returns horizontal cell spacing in metres.
    pub fn cell_size(&self) -> f64 {
        self.cell_size
    }

    /// Returns world-space horizontal extent `(width_x, depth_z)` in metres.
    pub fn world_extent(&self) -> (f64, f64) {
        (
            self.nx as f64 * self.cell_size,
            self.nz as f64 * self.cell_size,
        )
    }
}

impl Simulation for WindField {
    type State = WindState;
    type Input = WindInput;

    fn apply(&mut self, input: Self::Input) {
        match input {
            WindInput::SetMeanWind {
                speed_m_s,
                from_deg,
                reference_height_m,
            } => {
                if speed_m_s.is_finite()
                    && speed_m_s >= 0.0
                    && from_deg.is_finite()
                    && reference_height_m.is_finite()
                    && reference_height_m > 0.0
                {
                    let (dx, dz) = direction_from_degrees(from_deg);
                    self.dir_x = dx;
                    self.dir_z = dz;
                    self.mean_wind_xz = Vec2::new(speed_m_s * dx, speed_m_s * dz);
                    self.state.mean_speed_m_s = speed_m_s;
                    self.state.from_deg = from_deg;
                    self.state.reference_height_m = reference_height_m;
                    self.dirty = true;
                }
            }
            WindInput::SetTurbulenceScale(scale) => {
                if scale.is_finite() && scale >= 0.0 {
                    self.turbulence_scale = scale;
                }
            }
        }
    }

    fn step(&mut self, dt: Seconds) {
        let dt_s = dt.get();
        if !dt_s.is_finite() || dt_s <= 0.0 {
            return;
        }
        if self.dirty {
            let _ = self.resolve_mass_consistent();
        }
        self.state.elapsed_s += dt_s;
        self.state.advection_m = Vec2::new(
            self.state.advection_m.x + self.mean_wind_xz.x * dt_s,
            self.state.advection_m.y + self.mean_wind_xz.y * dt_s,
        );
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for WindField {
    type Snapshot = WindSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        WindSnapshot {
            state: self.state.clone(),
            turbulence_scale: self.turbulence_scale,
            dir_x: self.dir_x,
            dir_z: self.dir_z,
            mean_wind_xz: self.mean_wind_xz,
            solved: self.solved.clone(),
            z0: self.z0.clone(),
            displacement: self.displacement.clone(),
            dirty: self.dirty,
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        self.state = snapshot.state.clone();
        self.turbulence_scale = snapshot.turbulence_scale;
        self.dir_x = snapshot.dir_x;
        self.dir_z = snapshot.dir_z;
        self.mean_wind_xz = snapshot.mean_wind_xz;
        self.solved = snapshot.solved.clone();
        self.z0 = snapshot.z0.clone();
        self.displacement = snapshot.displacement.clone();
        self.dirty = snapshot.dirty;
    }
}
