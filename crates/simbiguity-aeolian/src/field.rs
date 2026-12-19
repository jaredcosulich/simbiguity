//! Heightfield dune simulation (`DuneField`) construction and configuration.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::Rng;
use simbiguity_math::float::sqrt;
use simbiguity_math::Vec2;

use crate::error::{check_non_negative, check_positive, AeolianError};
use crate::transport::GrainMaterial;
use crate::werner::{compute_shadow_zone, max_slope_deg, relax_repose, BoundaryMode};
use crate::{AeolianState, DEFAULT_SEED};

/// A 2D heightfield aeolian sand/snow transport simulation using Bagnold flux
/// and Werner (1995) cellular slab hopping with 15° shadow zones and avalanching.
#[derive(Debug, Clone, PartialEq)]
pub struct DuneField {
    pub(crate) nx: usize,
    pub(crate) nz: usize,
    pub(crate) cell_size: f64,
    pub(crate) material: GrainMaterial,
    pub(crate) boundary: BoundaryMode,
    pub(crate) wind_dir: Vec2,
    pub(crate) bedrock: Vec<f64>,
    pub(crate) sand: Vec<f64>,
    pub(crate) obstacles: Vec<f64>,
    pub(crate) u_star: Vec<f64>,
    pub(crate) max_u_star: f64,
    pub(crate) uniform_u_star: Option<f64>,
    pub(crate) has_bedrock: bool,
    pub(crate) has_obstacles: bool,
    pub(crate) in_shadow: Vec<u8>,
    pub(crate) shadow_buf: Vec<f64>,
    pub(crate) delta_buf: Vec<f64>,
    pub(crate) active_cells: Vec<usize>,
    pub(crate) next_active: Vec<usize>,
    pub(crate) in_active: Vec<u8>,
    pub(crate) rng: Rng,
    pub(crate) state: AeolianState,
}

impl DuneField {
    /// Creates a new `nx × nz` dune heightfield from initial loose sand/snow
    /// depths `heights` (row-major `iz * nx + ix`, metres, all `>= 0`), horizontal
    /// grid spacing `cell_size` (metres), and grain [`GrainMaterial`].
    ///
    /// Defaults to periodic boundaries, flat zero-elevation bedrock, wind blowing
    /// toward `+X` with `u* = 0 m/s` (still air), and [`DEFAULT_SEED`].
    pub fn new(
        nx: usize,
        nz: usize,
        heights: &[f64],
        cell_size: f64,
        material: GrainMaterial,
    ) -> Result<Self, AeolianError> {
        if nx < 2 || nz < 2 {
            return Err(AeolianError::InvalidDimensions {
                reason: "nx and nz must both be >= 2",
            });
        }
        let n = nx.checked_mul(nz).ok_or(AeolianError::InvalidDimensions {
            reason: "nx * nz overflows usize",
        })?;
        if heights.len() != n {
            return Err(AeolianError::InvalidDimensions {
                reason: "heights slice length must equal nx * nz",
            });
        }
        check_positive("cell_size", cell_size)?;
        material.validate()?;
        for &h in heights {
            check_non_negative("heights", h)?;
        }

        let bedrock = vec![0.0; n];
        let sand = heights.to_vec();
        let obstacles = vec![0.0; n];
        let u_star = vec![0.0; n];
        let mut in_shadow = vec![0u8; n];
        let mut shadow_buf = vec![0.0; n];
        let wind_dir = Vec2::new(1.0, 0.0);
        let boundary = BoundaryMode::Periodic;

        let shadowed = compute_shadow_zone(
            nx,
            nz,
            cell_size,
            wind_dir.x,
            wind_dir.y,
            boundary,
            &bedrock,
            &sand,
            &obstacles,
            &mut shadow_buf,
            &mut in_shadow,
        );

        let cell_area = cell_size * cell_size;
        let total_volume_m3 = sand.iter().copied().sum::<f64>() * cell_area;
        let max_height_m = sand.iter().copied().fold(0.0_f64, f64::max);
        let slope_deg = max_slope_deg(nx, nz, cell_size, boundary, &bedrock, &sand);

        Ok(Self {
            nx,
            nz,
            cell_size,
            material,
            boundary,
            wind_dir,
            bedrock,
            sand,
            obstacles,
            u_star,
            max_u_star: 0.0,
            uniform_u_star: Some(0.0),
            has_bedrock: false,
            has_obstacles: false,
            in_shadow,
            shadow_buf,
            delta_buf: vec![0.0; n],
            active_cells: Vec::with_capacity(n / 4 + 16),
            next_active: Vec::with_capacity(n / 4 + 16),
            in_active: vec![0u8; n],
            rng: Rng::new(DEFAULT_SEED),
            state: AeolianState {
                elapsed_s: 0.0,
                total_volume_m3,
                max_height_m,
                max_slope_deg: slope_deg,
                mean_flux_kg_m_s: 0.0,
                shadowed_fraction: shadowed as f64 / n as f64,
            },
        })
    }

    /// Sets the deterministic RNG seed used for Werner stochastic slab deposition.
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.rng = Rng::new(seed);
        self
    }

    /// Configures horizontal domain boundaries ([`BoundaryMode::Periodic`] or
    /// [`BoundaryMode::Closed`]) and refreshes shadow zones and slope stats.
    pub fn with_boundary(mut self, boundary: BoundaryMode) -> Self {
        self.boundary = boundary;
        self.recompute_shadows();
        self.refresh_summary(self.state.mean_flux_kg_m_s);
        self
    }

    /// Sets the horizontal direction the wind blows toward `(wx, wz)`.
    pub fn with_wind_direction(mut self, dir_xz: Vec2) -> Result<Self, AeolianError> {
        self.set_wind_direction(dir_xz)?;
        Ok(self)
    }

    /// Sets immobile bedrock elevations (row-major `iz * nx + ix`, metres).
    pub fn with_bedrock(mut self, bedrock: &[f64]) -> Result<Self, AeolianError> {
        if bedrock.len() != self.nx * self.nz {
            return Err(AeolianError::InvalidDimensions {
                reason: "bedrock slice length must equal nx * nz",
            });
        }
        for &b in bedrock {
            if !b.is_finite() {
                return Err(AeolianError::InvalidParameter {
                    name: "bedrock",
                    value: b,
                    expected: "finite",
                });
            }
        }
        self.bedrock.copy_from_slice(bedrock);
        self.has_bedrock = bedrock.iter().any(|&b| b != 0.0);
        self.recompute_shadows();
        self.refresh_summary(self.state.mean_flux_kg_m_s);
        Ok(self)
    }

    /// Sets non-erodible obstacle heights (e.g. a snow fence, metres above the
    /// bed, row-major `iz * nx + ix`, all `>= 0`).
    pub fn with_obstacles(mut self, obstacles: &[f64]) -> Result<Self, AeolianError> {
        self.set_obstacles(obstacles)?;
        Ok(self)
    }

    /// Updates per-cell wind friction velocity `u*` (m/s, length `nx * nz`, all `>= 0`).
    pub fn set_friction_velocity(&mut self, u_star: &[f64]) -> Result<(), AeolianError> {
        if u_star.len() != self.nx * self.nz {
            return Err(AeolianError::InvalidDimensions {
                reason: "u_star slice length must equal nx * nz",
            });
        }
        let mut max_u = 0.0_f64;
        for &u in u_star {
            check_non_negative("u_star", u)?;
            if u > max_u {
                max_u = u;
            }
        }
        self.u_star.copy_from_slice(u_star);
        self.max_u_star = max_u;
        self.uniform_u_star = None;
        Ok(())
    }

    /// Updates every cell to the same friction velocity `u_star` (m/s, `>= 0`).
    pub fn set_uniform_friction_velocity(&mut self, u_star: f64) -> Result<(), AeolianError> {
        check_non_negative("u_star", u_star)?;
        self.u_star.fill(u_star);
        self.max_u_star = u_star;
        self.uniform_u_star = Some(u_star);
        Ok(())
    }

    /// Updates the horizontal direction the wind blows toward `(wx, wz)`,
    /// normalizing it to unit length and recomputing the 15° shadow zone.
    pub fn set_wind_direction(&mut self, dir_xz: Vec2) -> Result<(), AeolianError> {
        if !dir_xz.x.is_finite() || !dir_xz.y.is_finite() {
            return Err(AeolianError::InvalidParameter {
                name: "wind_dir",
                value: f64::NAN,
                expected: "finite non-zero 2D vector",
            });
        }
        let len = sqrt(dir_xz.x * dir_xz.x + dir_xz.y * dir_xz.y);
        if len <= 1e-12 {
            return Err(AeolianError::InvalidParameter {
                name: "wind_dir",
                value: len,
                expected: "non-zero 2D vector",
            });
        }
        self.wind_dir = Vec2::new(dir_xz.x / len, dir_xz.y / len);
        self.recompute_shadows();
        Ok(())
    }

    /// Switches the active [`GrainMaterial`] (e.g. from sand to fresh or old snow).
    pub fn set_material(&mut self, material: GrainMaterial) -> Result<(), AeolianError> {
        material.validate()?;
        self.material = material;
        Ok(())
    }

    /// Updates non-erodible obstacle heights (metres, length `nx * nz`, all `>= 0`)
    /// and recomputes the 15° shadow zone.
    pub fn set_obstacles(&mut self, obstacles: &[f64]) -> Result<(), AeolianError> {
        if obstacles.len() != self.nx * self.nz {
            return Err(AeolianError::InvalidDimensions {
                reason: "obstacles slice length must equal nx * nz",
            });
        }
        for &o in obstacles {
            check_non_negative("obstacles", o)?;
        }
        self.obstacles.copy_from_slice(obstacles);
        self.has_obstacles = obstacles.iter().any(|&o| o > 0.0);
        self.recompute_shadows();
        Ok(())
    }

    /// Explicitly runs angle-of-repose avalanching across the entire grid
    /// (useful after setting up an initially over-steepened mound).
    pub fn relax_avalanches(&mut self) {
        relax_repose(
            self.nx,
            self.nz,
            self.cell_size,
            self.material.angle_of_repose_deg,
            self.boundary,
            &self.bedrock,
            &mut self.sand,
            &mut self.active_cells,
            &mut self.next_active,
            &mut self.in_active,
            true,
        );
        self.recompute_shadows();
        self.refresh_summary(self.state.mean_flux_kg_m_s);
    }
}
