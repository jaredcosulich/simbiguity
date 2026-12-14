//! Heightfield dune simulation (`DuneField`), cheap point queries, and
//! [`simbiguity_core::Simulation`] / [`simbiguity_core::Snapshot`] traits.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_core::{Rng, Seconds, Simulation, Snapshot};
use simbiguity_math::float::{floor, sqrt, tan};
use simbiguity_math::Vec2;

use crate::avalanche::max_slope_deg_flat;
use crate::error::{check_non_negative, check_positive, AeolianError};
use crate::transport::{
    saltation_hop_cells, threshold_friction_velocity, volumetric_flux, GrainMaterial,
};
use crate::werner::{
    compute_shadow_zone, compute_shadow_zone_flat_x, max_slope_deg, relax_repose,
    step_slab_transport, step_slab_transport_flat_x_uniform, BoundaryMode,
};
use crate::{AeolianInput, AeolianSnapshot, AeolianState, DEFAULT_SEED};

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
    max_u_star: f64,
    uniform_u_star: Option<f64>,
    has_bedrock: bool,
    has_obstacles: bool,
    pub(crate) in_shadow: Vec<u8>,
    shadow_buf: Vec<f64>,
    delta_buf: Vec<f64>,
    active_cells: Vec<usize>,
    next_active: Vec<usize>,
    in_active: Vec<u8>,
    rng: Rng,
    state: AeolianState,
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

    /// Advances the dune heightfield by `dt` seconds.
    ///
    /// When `max_u_star < threshold_friction_velocity`, strictly zero transport
    /// occurs and all heights remain bit-identical. Large time steps are
    /// automatically sub-stepped so no single slab hop strips more than a
    /// quarter cell thickness, keeping migration smooth and mass-conserved.
    pub fn advance(&mut self, dt: f64) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.state.elapsed_s += dt;

        let u_t = threshold_friction_velocity(&self.material);
        if self.max_u_star < u_t || u_t <= 0.0 {
            self.state.mean_flux_kg_m_s = 0.0;
            return;
        }

        let max_qv = volumetric_flux(&self.material, self.max_u_star);
        let max_hop = saltation_hop_cells(&self.material, self.max_u_star).max(1) as f64;
        let max_slab_one = (max_qv * dt * self.material.p_deposit_bed) / (max_hop * self.cell_size);
        let slab_limit = 0.25 * self.cell_size;
        let substeps = if max_slab_one > slab_limit {
            ((floor(max_slab_one / slab_limit) as usize) + 1).min(32)
        } else {
            1
        };
        let sub_dt = dt / substeps as f64;

        let mut last_flux = 0.0;

        if !self.has_bedrock && !self.has_obstacles && self.wind_dir.y.abs() <= 1e-12 {
            if let Some(us) = self.uniform_u_star {
                let tan_repose = tan(self.material.angle_of_repose_deg.to_radians());
                let mut cur_tan_bound = tan(self.state.max_slope_deg.to_radians());
                let mut any_step_moved = false;
                let mut last_vol_sum = 0.0;
                let mut last_max_h = 0.0;
                let mut last_slope_deg: Option<f64> = None;

                for _ in 0..substeps {
                    let res = step_slab_transport_flat_x_uniform(
                        self.nx,
                        self.nz,
                        self.cell_size,
                        self.wind_dir.x,
                        sub_dt,
                        us,
                        &self.material,
                        self.boundary,
                        &mut self.in_shadow,
                        &mut self.sand,
                        &mut self.delta_buf,
                        &mut self.shadow_buf,
                        &mut self.rng,
                    );
                    last_flux = res.mean_flux;

                    if res.moved {
                        any_step_moved = true;
                        last_vol_sum = res.vol_sum;
                        last_max_h = res.max_h;
                        last_slope_deg = res.max_slope_deg;
                        cur_tan_bound += (2.0 * res.max_abs_delta) / self.cell_size;
                        if cur_tan_bound >= tan_repose - 1e-4 {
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
                            let exact_deg = max_slope_deg_flat(
                                self.nx,
                                self.nz,
                                self.cell_size,
                                self.boundary,
                                &self.sand,
                            );
                            cur_tan_bound = tan(exact_deg.to_radians());
                            last_vol_sum = self.sand.iter().copied().sum();
                            last_max_h = self.sand.iter().copied().fold(0.0_f64, f64::max);
                            last_slope_deg = Some(exact_deg);
                            self.recompute_shadows();
                        } else if let Some(shadowed) = res.shadowed_count {
                            self.state.shadowed_fraction =
                                shadowed as f64 / (self.nx * self.nz) as f64;
                        } else {
                            self.recompute_shadows();
                        }
                    }
                }

                if any_step_moved {
                    self.state.total_volume_m3 = last_vol_sum * (self.cell_size * self.cell_size);
                    self.state.max_height_m = last_max_h;
                    self.state.max_slope_deg = last_slope_deg.unwrap_or_else(|| {
                        max_slope_deg_flat(
                            self.nx,
                            self.nz,
                            self.cell_size,
                            self.boundary,
                            &self.sand,
                        )
                    });
                }
                self.state.mean_flux_kg_m_s = last_flux;
                return;
            }
        }

        for _ in 0..substeps {
            let (mean_flux, moved) = step_slab_transport(
                self.nx,
                self.nz,
                self.cell_size,
                self.wind_dir.x,
                self.wind_dir.y,
                sub_dt,
                &self.material,
                self.boundary,
                &self.u_star,
                &self.bedrock,
                &self.obstacles,
                &self.in_shadow,
                &mut self.sand,
                &mut self.delta_buf,
                &mut self.active_cells,
                &mut self.in_active,
                &mut self.rng,
            );
            last_flux = mean_flux;

            if moved {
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
                    false,
                );
                self.recompute_shadows();
            }
        }

        self.refresh_summary(last_flux);
    }

    fn recompute_shadows(&mut self) {
        let shadowed = if !self.has_bedrock
            && !self.has_obstacles
            && self.wind_dir.y.abs() <= 1e-12
            && self.wind_dir.x.abs() > 1e-12
        {
            compute_shadow_zone_flat_x(
                self.nx,
                self.nz,
                self.cell_size,
                self.wind_dir.x,
                self.boundary,
                &self.sand,
                &mut self.in_shadow,
            )
        } else {
            compute_shadow_zone(
                self.nx,
                self.nz,
                self.cell_size,
                self.wind_dir.x,
                self.wind_dir.y,
                self.boundary,
                &self.bedrock,
                &self.sand,
                &self.obstacles,
                &mut self.shadow_buf,
                &mut self.in_shadow,
            )
        };
        self.state.shadowed_fraction = shadowed as f64 / (self.nx * self.nz) as f64;
    }

    fn refresh_summary(&mut self, mean_flux_kg_m_s: f64) {
        let mut vol = 0.0;
        let mut max_h = f64::NEG_INFINITY;
        for i in 0..self.sand.len() {
            vol += self.sand[i];
            let h = self.bedrock[i] + self.sand[i];
            if h > max_h {
                max_h = h;
            }
        }
        self.state.total_volume_m3 = vol * (self.cell_size * self.cell_size);
        self.state.max_height_m = if max_h.is_finite() { max_h } else { 0.0 };
        self.state.max_slope_deg = self.max_slope_deg();
        self.state.mean_flux_kg_m_s = mean_flux_kg_m_s;
    }
}

impl Simulation for DuneField {
    type State = AeolianState;
    type Input = AeolianInput;

    fn step(&mut self, dt: Seconds) {
        self.advance(dt.get());
    }

    fn apply(&mut self, input: Self::Input) {
        match input {
            AeolianInput::SetUniformWind {
                u_star,
                wind_dir_xz,
            } => {
                let _ = self.set_uniform_friction_velocity(u_star);
                let _ = self.set_wind_direction(wind_dir_xz);
            }
            AeolianInput::SetWindField {
                u_star,
                wind_dir_xz,
            } => {
                let _ = self.set_friction_velocity(&u_star);
                let _ = self.set_wind_direction(wind_dir_xz);
            }
            AeolianInput::SetWindDirection(dir) => {
                let _ = self.set_wind_direction(dir);
            }
            AeolianInput::SetMaterial(mat) => {
                let _ = self.set_material(mat);
            }
        }
    }

    fn state(&self) -> &Self::State {
        &self.state
    }
}

impl Snapshot for DuneField {
    type Snapshot = AeolianSnapshot;

    fn snapshot(&self) -> Self::Snapshot {
        AeolianSnapshot {
            field: self.clone(),
        }
    }

    fn restore(&mut self, snapshot: &Self::Snapshot) {
        *self = snapshot.field.clone();
    }
}
