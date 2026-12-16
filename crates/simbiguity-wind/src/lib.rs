//! # simbiguity-wind
//!
//! A seeded, deterministic 3D mass-consistent wind field over a caller-supplied
//! terrain heightfield.
//!
//! # Quickstart
//!
//! See `examples/wind_quickstart.rs` for the full logarithmic boundary-layer
//! and stepped `WindField` example
//! (`cargo run -p simbiguity-wind --example wind_quickstart`).
//!
//! ```
//! use simbiguity_wind::{friction_velocity_from_speed, log_law_speed};
//!
//! let u_10 = log_law_speed(10.0, 0.5, 0.03, 0.0);
//! let u_star = friction_velocity_from_speed(u_10, 10.0, 0.03, 0.0);
//! assert!((u_10 - 7.084).abs() <= 0.005);
//! assert!((u_star - 0.5).abs() <= 1e-12);
//! ```
//!
//! ## Physical models
//!
//! - **Logarithmic boundary layer** ([`profile`]): neutral surface-layer shear
//!   `u(z) = (u* / κ) · ln((z − d) / z₀)` with von Kármán constant `κ = 0.41`
//!   and canopy displacement height `d`.
//! - **Aerodynamic roughness table** ([`roughness`]): cited `z₀` and `d` values
//!   for water, snow, short grass, crops, shrubs, forest, and urban cover
//!   (Wieringa 1992; Stull 1988).
//! - **Mass-consistent projection** ([`mass_consistent`]): Sherman (1978)
//!   variational Poisson projection on a terrain-following staggered grid,
//!   driving discrete divergence below `10⁻⁶ s⁻¹`, speeding wind up over hill
//!   crests (`ΔS ≈ 1.6 · H / L`, Taylor & Lee 1984), and sheltering lee slopes.
//! - **Frozen spectral turbulence** ([`turbulence`]): seeded Kaimal-spectrum
//!   gust patches synthesized once via `simbiguity_math::fft::ifft2d` (`σ_u / u*
//!   ≈ 2.4`) and advected downwind at the mean wind speed (Taylor's hypothesis).
//!
//! ## Coordinate convention
//!
//! Positions and velocities use simbiguity's right-handed **Y-up** frame:
//! `+X` is East, `+Y` is vertical elevation up, `+Z` is South (`−Z` is North).
//! Meteorological wind direction `from_deg` is the compass bearing the wind blows
//! **from**: `0°` = from North (toward `+Z`), `90°` = from East (toward `−X`),
//! `180°` = from South (toward `−Z`), `270°` = from West (toward `+X`).
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
#![no_std]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

extern crate alloc;
#[cfg(any(test, feature = "std"))]
extern crate std;

pub mod error;
pub mod mass_consistent;
pub mod profile;
pub mod roughness;
mod slice;
pub mod turbulence;

pub use error::WindError;
pub use mass_consistent::DEFAULT_ALPHA_RATIO;
pub use profile::{
    blended_friction_velocity, friction_velocity_from_speed, log_law_speed, stretched_eta_faces,
    VON_KARMAN,
};
pub use roughness::{estimate_displacement_from_z0, SurfaceCover, ALL_SURFACE_COVERS};
pub use slice::WindSlice;
pub use turbulence::{
    kaimal_spectral_weight, SIGMA_U_OVER_USTAR, SIGMA_V_OVER_USTAR, SIGMA_W_OVER_USTAR,
};

use alloc::vec;
use alloc::vec::Vec;
use core::f64::consts::PI;

use simbiguity_core::{Seconds, Simulation, Snapshot};
use simbiguity_math::float::{sin_cos, sqrt};
use simbiguity_math::{Vec2, Vec3};

use crate::error::{check_finite, check_non_negative, check_positive};
use crate::mass_consistent::MassConsistentField;
use crate::turbulence::{SpectralTurbulence, TURBULENCE_GRID_N, TURBULENCE_TILE_SPAN_M};

/// Default number of stretched vertical layers above the terrain.
pub const DEFAULT_VERTICAL_LAYERS: usize = 16;

/// Default vertical domain height (m) above the highest terrain point.
pub const DEFAULT_DOMAIN_HEIGHT_M: f64 = 250.0;

/// Observable summary state of a [`WindField`] returned by [`Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct WindState {
    /// Elapsed simulation time (seconds).
    pub elapsed_s: f64,
    /// Configured reference mean wind speed at [`Self::reference_height_m`] (m/s).
    pub mean_speed_m_s: f64,
    /// Meteorological direction the mean wind blows from (degrees clockwise from North).
    pub from_deg: f64,
    /// Reference height above ground for [`Self::mean_speed_m_s`] (m).
    pub reference_height_m: f64,
    /// Horizontal advection offset `(x, z)` accumulated by Taylor's frozen turbulence (m).
    pub advection_m: Vec2,
    /// Maximum discrete divergence `max |∇·v|` of the solved steady base field (s⁻¹).
    pub max_divergence: f64,
}

/// Inputs accepted by [`WindField`] via [`Simulation::apply`].
#[derive(Debug, Clone, PartialEq)]
pub enum WindInput {
    /// Updates the regional mean wind speed (m/s), meteorological direction
    /// `from_deg`, and reference height above ground (m), re-solving the
    /// mass-consistent base field.
    SetMeanWind {
        /// Reference speed (m/s, `>= 0`).
        speed_m_s: f64,
        /// Compass bearing the wind blows from (degrees).
        from_deg: f64,
        /// Reference height above ground (m, `> 0`).
        reference_height_m: f64,
    },
    /// Scales the synthetic turbulence amplitude (`1.0` = neutral standard,
    /// `0.0` = laminar steady field).
    SetTurbulenceScale(f64),
}

/// Complete save/restore snapshot of a [`WindField`].
#[derive(Debug, Clone, PartialEq)]
pub struct WindSnapshot {
    state: WindState,
    turbulence_scale: f64,
    dir_x: f64,
    dir_z: f64,
    mean_wind_xz: Vec2,
    solved: MassConsistentField,
    z0: Vec<f64>,
    displacement: Vec<f64>,
    dirty: bool,
}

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
        if nx < 2 || nz < 2 {
            return Err(WindError::InvalidDimensions {
                reason: "nx and nz must each be >= 2",
            });
        }
        if ny < 2 {
            return Err(WindError::InvalidDimensions {
                reason: "vertical layer count ny must be >= 2",
            });
        }
        let expected = nx.saturating_mul(nz);
        if heights.len() != expected {
            return Err(WindError::InvalidDimensions {
                reason: "heights slice length must equal nx * nz",
            });
        }
        if z0.len() != expected {
            return Err(WindError::InvalidDimensions {
                reason: "z0 slice length must equal nx * nz",
            });
        }
        check_positive("cell_size", cell_size)?;
        check_positive("domain_height", domain_height)?;

        for &h in heights {
            check_finite("height", h)?;
        }
        for &r in z0 {
            check_positive("z0", r)?;
        }
        let disp_vec = match displacement {
            Some(d_slice) => {
                if d_slice.len() != expected {
                    return Err(WindError::InvalidDimensions {
                        reason: "displacement slice length must equal nx * nz",
                    });
                }
                for &d in d_slice {
                    check_non_negative("displacement", d)?;
                }
                d_slice.to_vec()
            }
            None => z0
                .iter()
                .map(|&r| estimate_displacement_from_z0(r))
                .collect(),
        };

        let turbulence =
            SpectralTurbulence::generate(seed, TURBULENCE_GRID_N, TURBULENCE_TILE_SPAN_M);
        let (dir_x, dir_z) = direction_from_degrees(270.0);
        let solved = MassConsistentField::solve(
            nx,
            ny,
            nz,
            cell_size,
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
        let disp_vec = match displacement {
            Some(d_slice) => {
                if d_slice.len() != expected {
                    return Err(WindError::InvalidDimensions {
                        reason: "displacement slice length must equal nx * nz",
                    });
                }
                for &d in d_slice {
                    check_non_negative("displacement", d)?;
                }
                d_slice.to_vec()
            }
            None => z0
                .iter()
                .map(|&r| estimate_displacement_from_z0(r))
                .collect(),
        };
        self.z0 = z0.to_vec();
        self.displacement = disp_vec;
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
    fn resolve_mass_consistent(&mut self) -> Result<(), WindError> {
        let solved = MassConsistentField::solve(
            self.nx,
            self.ny,
            self.nz,
            self.cell_size,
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
        self.state.max_divergence = solved.max_divergence;
        self.solved = solved;
        self.dirty = false;
        Ok(())
    }

    /// Samples the instantaneous 3D wind velocity vector `(vx, vy, vz)` (m/s) at
    /// world position `pos` (metres, Y-up): steady mass-consistent base flow
    /// plus advected Kaimal turbulence.
    pub fn wind_at(&self, pos: Vec3) -> Vec3 {
        let base = self.solved.sample(pos, &self.heights);
        if self.turbulence_scale <= 0.0 || self.state.mean_speed_m_s <= 1e-12 {
            return base;
        }
        let h = self.terrain_height_at(pos.x, pos.z);
        let agl = pos.y - h;
        if agl <= 0.0 {
            return Vec3::ZERO;
        }
        let z0 = self.roughness_at(pos.x, pos.z);
        let u_star = self.friction_velocity_at(pos.x, pos.z);
        let turb = self.turbulence.velocity_at(
            pos,
            agl,
            z0,
            u_star * self.turbulence_scale,
            Vec2::new(self.dir_x, self.dir_z),
            self.state.advection_m,
        );
        base + turb
    }

    /// Samples only the steady mass-consistent base wind velocity `(vx, vy, vz)`
    /// (m/s) at world position `pos`, excluding turbulent fluctuations.
    pub fn mean_wind_at(&self, pos: Vec3) -> Vec3 {
        self.solved.sample(pos, &self.heights)
    }

    /// Returns a dimensionless gust envelope in `[0, 1]` at world position `pos`
    /// suitable for visualising travelling gust patches across a landscape.
    pub fn gust_envelope_at(&self, pos: Vec3) -> f64 {
        if self.turbulence_scale <= 0.0 || self.state.mean_speed_m_s <= 1e-12 {
            return 0.5;
        }
        let raw = self
            .turbulence
            .gust_envelope_at(pos.x, pos.z, self.state.advection_m);
        (0.5 + (raw - 0.5) * self.turbulence_scale.min(1.5)).clamp(0.0, 1.0)
    }

    /// Maximum discrete divergence `max |∇·v|` of the solved mass-consistent
    /// base field across all cells (s⁻¹).
    pub fn max_divergence(&self) -> f64 {
        self.state.max_divergence
    }

    /// Bilinearly interpolated terrain elevation `h(x, z)` (m).
    pub fn terrain_height_at(&self, x: f64, z: f64) -> f64 {
        sample_2d(&self.heights, self.nx, self.nz, self.cell_size, x, z)
    }

    /// Bilinearly interpolated aerodynamic roughness length `z₀(x, z)` (m).
    pub fn roughness_at(&self, x: f64, z: f64) -> f64 {
        sample_2d(&self.z0, self.nx, self.nz, self.cell_size, x, z)
    }

    /// Bilinearly interpolated local friction velocity `u*(x, z)` (m/s).
    pub fn friction_velocity_at(&self, x: f64, z: f64) -> f64 {
        sample_2d(&self.solved.u_star, self.nx, self.nz, self.cell_size, x, z)
    }

    /// Samples horizontal wind speed (m/s) at a list of heights above ground
    /// `heights_agl` (m) above horizontal point `(x, z)` using the steady base
    /// field.
    pub fn profile_at(&self, x: f64, z: f64, heights_agl: &[f64]) -> Vec<f64> {
        let h = self.terrain_height_at(x, z);
        let mut out = Vec::with_capacity(heights_agl.len());
        for &agl in heights_agl {
            let v = self.mean_wind_at(Vec3::new(x, h + agl, z));
            out.push(sqrt(v.x * v.x + v.z * v.z));
        }
        out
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

    /// Deterministic 64-bit FNV-1a fingerprint of the current wind field state
    /// and sampled velocities for native-vs-WASM bit-exactness verification.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |hash: &mut u64, bits: u64| {
            for b in bits.to_le_bytes() {
                *hash ^= u64::from(b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        mix(&mut h, self.state.elapsed_s.to_bits());
        mix(&mut h, self.state.advection_m.x.to_bits());
        mix(&mut h, self.state.advection_m.y.to_bits());
        mix(&mut h, self.state.max_divergence.to_bits());
        let (wx, wz) = self.world_extent();
        for iz in 0..4 {
            for ix in 0..4 {
                let x = (ix as f64 + 0.5) * wx * 0.25;
                let z = (iz as f64 + 0.5) * wz * 0.25;
                let y = self.terrain_height_at(x, z) + 10.0;
                let v = self.wind_at(Vec3::new(x, y, z));
                mix(&mut h, v.x.to_bits());
                mix(&mut h, v.y.to_bits());
                mix(&mut h, v.z.to_bits());
            }
        }
        h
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

/// Converts meteorological wind-from bearing (degrees clockwise from North) into
/// horizontal unit velocity direction `(dir_x, dir_z)` in Y-up coordinates
/// (`+X` East, `+Z` South).
#[inline]
fn direction_from_degrees(from_deg: f64) -> (f64, f64) {
    let rad = from_deg * (PI / 180.0);
    let (s, c) = sin_cos(rad);
    // 0 deg (from North) -> blows South (+Z): (0, +1).
    // 270 deg (from West) -> blows East (+X): (+1, 0).
    (-s, c)
}

#[inline]
fn sample_2d(grid: &[f64], nx: usize, nz: usize, cell_size: f64, x: f64, z: f64) -> f64 {
    let fx = (x / cell_size - 0.5).clamp(0.0, (nx - 1) as f64);
    let fz = (z / cell_size - 0.5).clamp(0.0, (nz - 1) as f64);
    let ix0 = (fx as usize).min(nx - 1);
    let iz0 = (fz as usize).min(nz - 1);
    let ix1 = (ix0 + 1).min(nx - 1);
    let iz1 = (iz0 + 1).min(nz - 1);
    let tx = fx - ix0 as f64;
    let tz = fz - iz0 as f64;
    let v00 = grid[iz0 * nx + ix0];
    let v10 = grid[iz0 * nx + ix1];
    let v01 = grid[iz1 * nx + ix0];
    let v11 = grid[iz1 * nx + ix1];
    let v0 = v00 + (v10 - v00) * tx;
    let v1 = v01 + (v11 - v01) * tx;
    v0 + (v1 - v0) * tz
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// Verifies the logarithmic boundary-layer speed at z = 10 m for u* = 0.5 m/s,
    /// κ = 0.41 and z₀ = 0.03 m equals 7.084 ± 0.005 m/s.
    #[test]
    fn log_law_speed_at_10_m() {
        let u = log_law_speed(10.0, 0.5, 0.03, 0.0);
        assert!(
            (u - 7.084).abs() <= 0.005,
            "expected 7.084 ± 0.005 m/s, got {u:.6}"
        );

        let heights = vec![0.0; 16 * 16];
        let mut wf = WindField::uniform_roughness(16, 16, &heights, 20.0, 0.03, 7)
            .expect("flat wind field should construct");
        wf.set_mean_wind(u, 270.0, 10.0)
            .expect("mean wind should solve");
        let v = wf.mean_wind_at(Vec3::new(160.0, 10.0, 160.0));
        let speed = sqrt(v.x * v.x + v.z * v.z);
        assert!(
            (speed - 7.084).abs() <= 0.05,
            "3D field mean speed at 10 m should match log law: got {speed:.4}"
        );
    }

    /// Confirms the Sherman mass-consistent projection drives maximum discrete
    /// divergence over a 3D hill below 1e-6 s⁻¹.
    #[test]
    fn mass_consistent_field_is_divergence_free() {
        let nx = 24;
        let nz = 24;
        let cell = 25.0;
        let cx = nx as f64 * 0.5 * cell;
        let cz = nz as f64 * 0.5 * cell;
        let mut heights = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                let dx = (ix as f64 + 0.5) * cell - cx;
                let dz = (iz as f64 + 0.5) * cell - cz;
                let r2 = (dx * dx + dz * dz) / (120.0 * 120.0);
                heights[iz * nx + ix] = 45.0 / (1.0 + r2);
            }
        }
        let mut wf = WindField::uniform_roughness(nx, nz, &heights, cell, 0.03, 11)
            .expect("hill wind field should construct");
        wf.set_mean_wind(12.0, 270.0, 10.0)
            .expect("hill solve should succeed");
        assert!(
            wf.max_divergence() <= 1e-6,
            "expected max discrete divergence <= 1e-6 s^-1, got {:.3e}",
            wf.max_divergence()
        );
    }

    /// Verifies Jackson–Hunt / Taylor & Lee (1984) fractional speed-up over a
    /// ridge with H = 50 m and L = 250 m: ΔS ≈ 1.6 · H / L = 0.32 ± 0.08.
    #[test]
    fn ridge_crest_speed_up() {
        let nx = 48;
        let nz = 12;
        let cell = 40.0;
        let h_peak = 50.0;
        let half_len = 250.0;
        let cx = nx as f64 * 0.5 * cell;
        let mut heights = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                let x = (ix as f64 + 0.5) * cell - cx;
                let r = x / half_len;
                heights[iz * nx + ix] = h_peak / (1.0 + r * r);
            }
        }
        let mut wf = WindField::with_layers(
            nx,
            nz,
            16,
            400.0,
            &heights,
            cell,
            &vec![0.03; nx * nz],
            None,
            19,
        )
        .expect("ridge wind field should construct");
        wf.set_mean_wind(10.0, 270.0, 10.0)
            .expect("ridge solve should succeed");

        let mid_z = nz as f64 * 0.5 * cell;
        let u_upwind = wf.mean_wind_at(Vec3::new(2.0 * cell, 10.0, mid_z)).x;
        let u_crest = wf.mean_wind_at(Vec3::new(cx, h_peak + 10.0, mid_z)).x;
        let delta_s = (u_crest - u_upwind) / u_upwind;
        assert!(
            (delta_s - 0.32).abs() <= 0.08,
            "expected ridge crest speed-up ΔS = 0.32 ± 0.08, got {delta_s:.4}"
        );
    }

    /// Confirms the neutral surface-layer longitudinal turbulence standard
    /// deviation satisfies σ_u / u* = 2.4 ± 10 %.
    #[test]
    fn turbulence_sigma_u_over_ustar() {
        let heights = vec![0.0; 16 * 16];
        let mut wf = WindField::uniform_roughness(16, 16, &heights, 20.0, 0.03, 12345)
            .expect("flat wind field should construct");
        wf.set_mean_wind(10.0, 270.0, 10.0)
            .expect("mean wind should solve");

        let u_star = wf.friction_velocity_at(160.0, 160.0);
        let base_u = wf.mean_wind_at(Vec3::new(160.0, 10.0, 160.0)).x;

        let mut samples = Vec::new();
        for iz in 0..32 {
            for ix in 0..32 {
                let x = 20.0 + ix as f64 * 8.0;
                let z = 20.0 + iz as f64 * 8.0;
                let u_prime = wf.wind_at(Vec3::new(x, 10.0, z)).x - base_u;
                samples.push(u_prime);
            }
        }
        let mean: f64 = samples.iter().sum::<f64>() / samples.len() as f64;
        let var: f64 =
            samples.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / samples.len() as f64;
        let ratio = sqrt(var) / u_star;
        assert!(
            (ratio - 2.4).abs() <= 0.24,
            "expected σ_u / u* = 2.4 ± 10%, got {ratio:.4}"
        );
    }

    /// Verifies Taylor's frozen turbulence advects gust patches downwind at the
    /// mean wind speed: two sensors 50 m apart in a 10 m/s wind show peak
    /// cross-correlation at lag 5.0 ± 0.5 s.
    #[test]
    fn gusts_travel_at_mean_wind() {
        let heights = vec![0.0; 16 * 16];
        let mut wf = WindField::uniform_roughness(16, 16, &heights, 20.0, 0.03, 99)
            .expect("flat wind field should construct");
        wf.set_mean_wind(10.0, 270.0, 10.0)
            .expect("mean wind should solve");

        let dt = 0.1;
        let steps = 400; // 40 seconds of data
        let p_a = Vec3::new(100.0, 10.0, 160.0);
        let p_b = Vec3::new(150.0, 10.0, 160.0); // 50 m downwind (+X)
        let mut series_a = Vec::with_capacity(steps);
        let mut series_b = Vec::with_capacity(steps);

        for _ in 0..steps {
            series_a.push(wf.wind_at(p_a).x);
            series_b.push(wf.wind_at(p_b).x);
            wf.step(Seconds(dt));
        }

        let mean_a: f64 = series_a.iter().sum::<f64>() / steps as f64;
        let mean_b: f64 = series_b.iter().sum::<f64>() / steps as f64;

        let mut best_lag = 0usize;
        let mut best_corr = f64::NEG_INFINITY;
        for lag in 1..120 {
            let mut sum = 0.0;
            let count = steps - lag;
            for i in 0..count {
                sum += (series_a[i] - mean_a) * (series_b[i + lag] - mean_b);
            }
            let corr = sum / count as f64;
            if corr > best_corr {
                best_corr = corr;
                best_lag = lag;
            }
        }
        let lag_s = best_lag as f64 * dt;
        assert!(
            (lag_s - 5.0).abs() <= 0.5,
            "expected cross-correlation peak at 5.0 ± 0.5 s, got {lag_s:.2} s"
        );
    }

    /// Confirms two identically seeded wind fields produce bit-identical
    /// velocities and fingerprints, and that Snapshot save/restore replays
    /// bit-for-bit.
    #[test]
    fn wind_field_deterministic() {
        let nx = 12;
        let nz = 12;
        let mut heights = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                let x = ix as f64 - 5.5;
                let z = iz as f64 - 5.5;
                heights[iz * nx + ix] = 25.0 / (1.0 + 0.2 * (x * x + z * z));
            }
        }
        let mut a = WindField::uniform_roughness(nx, nz, &heights, 20.0, 0.05, 2026)
            .expect("field A should construct");
        let mut b = WindField::uniform_roughness(nx, nz, &heights, 20.0, 0.05, 2026)
            .expect("field B should construct");
        a.set_mean_wind(9.5, 245.0, 10.0).expect("solve A");
        b.set_mean_wind(9.5, 245.0, 10.0).expect("solve B");

        for _ in 0..10 {
            a.step(Seconds(0.05));
            b.step(Seconds(0.05));
        }
        assert_eq!(a.fingerprint(), b.fingerprint());

        // Snapshot save/restore must replay identically.
        let snap = a.snapshot();
        for _ in 0..15 {
            a.step(Seconds(0.05));
        }
        let after_15 = a.fingerprint();
        a.restore(&snap);
        for _ in 0..15 {
            a.step(Seconds(0.05));
        }
        assert_eq!(a.fingerprint(), after_15);
    }

    /// Verifies that stepping and sampling a 128×128×16 game-scale wind field
    /// stays within the 4 ms advisory real-time budget per frame.
    #[test]
    #[ignore = "realtime_budget"]
    fn wind_field_128x128x16_step() {
        let nx = 128;
        let nz = 128;
        let mut heights = vec![0.0; nx * nz];
        for iz in 0..nz {
            for ix in 0..nx {
                let dx = (ix as f64 - 64.0) / 18.0;
                let dz = (iz as f64 - 64.0) / 18.0;
                heights[iz * nx + ix] = 30.0 / (1.0 + dx * dx + dz * dz);
            }
        }
        let mut wf = WindField::uniform_roughness(nx, nz, &heights, 15.0, 0.03, 77)
            .expect("128x128x16 field should construct");
        wf.set_mean_wind(10.0, 270.0, 10.0)
            .expect("128x128x16 solve should succeed");

        let start = Instant::now();
        let iters = 60;
        let mut acc = 0.0;
        for i in 0..iters {
            wf.step(Seconds(1.0 / 60.0));
            // Sample 1024 active consumers (e.g. meadow tiles + streamlines).
            for s in 0..1024 {
                let x = ((s * 37 + i) % 128) as f64 * 15.0 + 7.5;
                let z = ((s * 53 + i) % 128) as f64 * 15.0 + 7.5;
                acc += wf.wind_at(Vec3::new(x, 12.0, z)).x;
            }
        }
        let per_step_ms = start.elapsed().as_secs_f64() * 1000.0 / iters as f64;
        assert!(acc.is_finite());
        assert!(
            per_step_ms <= 4.0,
            "128x128x16 step + 1024 queries took {per_step_ms:.3} ms (budget <= 4.0 ms)"
        );
    }

    /// Verifies that wind drops sharply across a meadow-to-forest roughness step
    /// and that invalid construction arguments return typed WindError variants.
    #[test]
    fn forest_edge_roughness_step_and_validation() {
        let nx = 24;
        let nz = 12;
        let heights = vec![0.0; nx * nz];
        let mut z0 = vec![SurfaceCover::ShortGrass.roughness_length_m(); nx * nz];
        for iz in 0..nz {
            for ix in (nx / 2)..nx {
                z0[iz * nx + ix] = SurfaceCover::Forest.roughness_length_m();
            }
        }
        let mut wf = WindField::new(nx, nz, &heights, 20.0, &z0, 5)
            .expect("forest-edge field should construct");
        wf.set_mean_wind(10.0, 270.0, 10.0)
            .expect("forest-edge solve should succeed");

        let mid_z = nz as f64 * 0.5 * 20.0;
        let u_meadow = wf.mean_wind_at(Vec3::new(80.0, 10.0, mid_z)).x;
        let u_forest = wf.mean_wind_at(Vec3::new(400.0, 10.0, mid_z)).x;
        assert!(
            u_forest < 0.65 * u_meadow,
            "forest wind ({u_forest:.2}) should be sharply lower than meadow ({u_meadow:.2})"
        );
        assert!(wf.gust_envelope_at(Vec3::new(80.0, 10.0, mid_z)) >= 0.0);
        assert!(wf.gust_envelope_at(Vec3::new(80.0, 10.0, mid_z)) <= 1.0);

        // Error paths.
        assert!(WindField::new(1, 4, &[0.0; 4], 10.0, &[0.03; 4], 1).is_err());
        assert!(WindField::new(4, 4, &[0.0; 15], 10.0, &[0.03; 16], 1).is_err());
        assert!(WindField::uniform_roughness(4, 4, &[0.0; 16], -1.0, 0.03, 1).is_err());
        assert!(wf.set_mean_wind(-2.0, 270.0, 10.0).is_err());
    }

    /// Exercises public query accessors, vertical profiles, turbulence scaling,
    /// and runtime roughness-map updates on a terrain wind field.
    #[test]
    fn public_accessors_profile_and_roughness_update() {
        let nx = 8;
        let nz = 8;
        let heights = vec![5.0; nx * nz];
        let mut wf = WindField::uniform_roughness(nx, nz, &heights, 25.0, 0.03, 33)
            .expect("field should construct");
        assert_eq!(wf.grid_dimensions(), (8, DEFAULT_VERTICAL_LAYERS, 8));
        assert_eq!(wf.cell_size(), 25.0);
        assert_eq!(wf.world_extent(), (200.0, 200.0));
        assert!((wf.terrain_height_at(100.0, 100.0) - 5.0).abs() < 1e-9);
        assert!((wf.roughness_at(100.0, 100.0) - 0.03).abs() < 1e-9);

        wf.set_mean_wind(10.0, 270.0, 10.0).expect("solve");
        let prof = wf.profile_at(100.0, 100.0, &[2.0, 10.0, 40.0]);
        assert_eq!(prof.len(), 3);
        assert!(prof[0] < prof[1] && prof[1] < prof[2]);

        wf.set_turbulence_scale(0.0).expect("zero turbulence");
        let steady = wf.mean_wind_at(Vec3::new(100.0, 15.0, 100.0));
        let inst = wf.wind_at(Vec3::new(100.0, 15.0, 100.0));
        assert_eq!(steady, inst);
        assert!(wf.set_turbulence_scale(-1.0).is_err());

        let rough = vec![SurfaceCover::Forest.roughness_length_m(); nx * nz];
        wf.set_roughness_map(&rough, None).expect("update z0");
        assert!((wf.roughness_at(100.0, 100.0) - 1.0).abs() < 1e-9);
        assert!(wf.set_roughness_map(&[0.03; 3], None).is_err());
    }

    /// Verifies simbiguity-core's GridField2 agrees bit-for-bit with
    /// simbiguity-wind's private sample_2d across 10,000 seeded points on a
    /// 17x13 grid (including out-of-bounds clamping), proving adoption cannot
    /// shift any golden fingerprint.
    #[test]
    fn grid_field_matches_wind_sample_2d() {
        use simbiguity_core::{GridField2, Rng, ScalarField2};

        let nx = 17usize;
        let nz = 13usize;
        let dx = 12.5;
        let mut rng = Rng::new(0x5A17_2D01);
        let values: Vec<f64> = (0..(nx * nz))
            .map(|_| rng.next_f64() * 200.0 - 50.0)
            .collect();
        let grid = GridField2::new(nx, nz, dx, &values).expect("valid 17x13 GridField2");

        let extent_x = nx as f64 * dx;
        let extent_z = nz as f64 * dx;
        let mut bit_diffs = 0usize;
        for _ in 0..10_000 {
            let x = (rng.next_f64() * 1.4 - 0.2) * extent_x;
            let z = (rng.next_f64() * 1.4 - 0.2) * extent_z;
            let a = sample_2d(&values, nx, nz, dx, x, z);
            let b = grid.sample(x, z);
            if a.to_bits() != b.to_bits() {
                bit_diffs += 1;
            }
        }
        assert_eq!(
            bit_diffs, 0,
            "GridField2 must match wind::sample_2d bit-for-bit across 10,000 points"
        );
    }

    /// Verifies WindField::horizontal_at_height returns a WindSlice implementing
    /// VectorField2 that matches mean_wind_at(x, terrain_height + agl, z) bit-for-bit.
    #[test]
    fn wind_slice_samples_steady_horizontal_wind_at_agl() {
        use simbiguity_core::VectorField2;

        let nx = 8;
        let nz = 8;
        let dx = 20.0;
        let mut heights = vec![0.0; nx * nz];
        for row in 0..nz {
            for col in 0..nx {
                heights[row * nx + col] = (col as f64) * 3.0;
            }
        }
        let mut wf = WindField::uniform_roughness(nx, nz, &heights, dx, 0.03, 9)
            .expect("wind field should construct");
        wf.set_mean_wind(8.0, 270.0, 10.0)
            .expect("mean wind should solve");

        let agl = 1.5;
        let slice = wf.horizontal_at_height(agl);
        assert_eq!(slice.height_agl_m(), agl);

        for (x, z) in [(50.0, 70.0), (110.0, 30.0), (150.0, 150.0)] {
            let got = slice.sample(x, z);
            let y = wf.terrain_height_at(x, z) + agl;
            let expected = wf.mean_wind_at(Vec3::new(x, y, z));
            assert_eq!(got.x.to_bits(), expected.x.to_bits());
            assert_eq!(got.y.to_bits(), expected.z.to_bits());
        }
    }
}
