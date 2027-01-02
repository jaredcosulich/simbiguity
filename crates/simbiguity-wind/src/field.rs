//! Seeded 3D mass-consistent wind field simulation over a terrain heightfield.

mod sample;
mod traits;

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::Vec2;

use crate::error::{check_finite, check_non_negative, check_positive, WindError};
use crate::mass_consistent::{
    ApproachWind, MassConsistentField, MassConsistentScratch, DEFAULT_ALPHA_RATIO,
};
use crate::roughness::estimate_displacement_from_z0;
use crate::turbulence::{SpectralTurbulence, TURBULENCE_GRID_N, TURBULENCE_TILE_SPAN_M};
use crate::types::{validate_layer_inputs, WindState};
use crate::{direction_from_degrees, DEFAULT_DOMAIN_HEIGHT_M, DEFAULT_VERTICAL_LAYERS};

/// Validates `(speed_m_s, from_deg, reference_height_m)` and returns
/// `(dir_x, dir_z, mean_wind_xz)`.
#[inline]
fn validate_and_resolve_wind(
    speed_m_s: f64,
    from_deg: f64,
    reference_height_m: f64,
) -> Result<(f64, f64, Vec2), WindError> {
    check_non_negative("speed", speed_m_s)?;
    check_finite("from_deg", from_deg)?;
    check_positive("reference_height", reference_height_m)?;
    let (dir_x, dir_z) = direction_from_degrees(from_deg);
    let mean_wind_xz = if speed_m_s == 0.0 {
        Vec2::ZERO
    } else {
        Vec2::new(speed_m_s * dir_x, speed_m_s * dir_z)
    };
    Ok((dir_x, dir_z, mean_wind_xz))
}

/// A seeded 3D mass-consistent wind field over a terrain heightfield.
#[derive(Debug, Clone)]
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
    solve_count: u64,
}

impl PartialEq for WindField {
    fn eq(&self, other: &Self) -> bool {
        self.nx == other.nx
            && self.ny == other.ny
            && self.nz == other.nz
            && self.cell_size == other.cell_size
            && self.domain_height == other.domain_height
            && self.alpha_ratio == other.alpha_ratio
            && self.heights == other.heights
            && self.z0 == other.z0
            && self.displacement == other.displacement
            && self.dir_x == other.dir_x
            && self.dir_z == other.dir_z
            && self.mean_wind_xz == other.mean_wind_xz
            && self.turbulence_scale == other.turbulence_scale
            && self.turbulence == other.turbulence
            && self.solved == other.solved
            && self.scratch == other.scratch
            && self.state == other.state
            && self.dirty == other.dirty
    }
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
    /// `displacement` (m), starting in still air until [`Self::set_mean_wind`]
    /// is called.
    #[allow(clippy::too_many_arguments)]
    #[inline]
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
        Self::with_layers_and_wind(
            nx,
            nz,
            ny,
            domain_height,
            heights,
            cell_size,
            z0,
            displacement,
            0.0,
            270.0,
            10.0,
            seed,
        )
    }

    /// Allocates and validates a [`WindField`] configured with `(speed_m_s,
    /// from_deg, reference_height_m)` without running the mass-consistent solve
    /// yet. Cannot fail once buffers are constructed, avoiding duplicate drop
    /// glue in `opt-level = 3` builds.
    #[allow(clippy::too_many_arguments)]
    #[inline(never)]
    fn new_unsolved(
        nx: usize,
        nz: usize,
        ny: usize,
        domain_height: f64,
        heights: &[f64],
        cell_size: f64,
        z0: &[f64],
        displacement: Option<&[f64]>,
        speed_m_s: f64,
        from_deg: f64,
        reference_height_m: f64,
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
        let (dir_x, dir_z, mean_wind_xz) =
            validate_and_resolve_wind(speed_m_s, from_deg, reference_height_m)?;

        let turbulence =
            SpectralTurbulence::generate(seed, TURBULENCE_GRID_N, TURBULENCE_TILE_SPAN_M);
        let solved = MassConsistentField::new(nx, ny, nz, cell_size);
        let scratch = MassConsistentScratch::new(nx, ny, nz);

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
            mean_wind_xz,
            turbulence_scale: 1.0,
            turbulence,
            solved,
            scratch,
            state: WindState {
                elapsed_s: 0.0,
                mean_speed_m_s: speed_m_s,
                from_deg,
                reference_height_m,
                advection_m: Vec2::ZERO,
                max_divergence: 0.0,
            },
            dirty: false,
            solve_count: 0,
        })
    }

    /// Full constructor allowing custom vertical layer count `ny`, vertical
    /// `domain_height` (m), optional explicit per-cell displacement heights
    /// `displacement` (m), and an initial regional mean wind `(speed_m_s,
    /// from_deg, reference_height_m)`, solving the mass-consistent steady field
    /// once without an intermediate still-air solve.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn with_layers_and_wind(
        nx: usize,
        nz: usize,
        ny: usize,
        domain_height: f64,
        heights: &[f64],
        cell_size: f64,
        z0: &[f64],
        displacement: Option<&[f64]>,
        speed_m_s: f64,
        from_deg: f64,
        reference_height_m: f64,
        seed: u64,
    ) -> Result<Self, WindError> {
        let mut wf = Self::new_unsolved(
            nx,
            nz,
            ny,
            domain_height,
            heights,
            cell_size,
            z0,
            displacement,
            speed_m_s,
            from_deg,
            reference_height_m,
            seed,
        )?;
        wf.resolve_mass_consistent()?;
        Ok(wf)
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
        let (dir_x, dir_z, mean_wind_xz) =
            validate_and_resolve_wind(speed, from_deg, reference_height)?;
        self.dir_x = dir_x;
        self.dir_z = dir_z;
        self.mean_wind_xz = mean_wind_xz;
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
            ApproachWind::LogLawWithLeeShelter,
        )?;
        self.state.max_divergence = self.solved.max_divergence;
        self.dirty = false;
        self.solve_count += 1;
        Ok(())
    }

    /// Number of mass-consistent steady-field solves executed on this instance
    /// (including initial construction).
    pub fn solve_count(&self) -> u64 {
        self.solve_count
    }

    /// MGPCG iteration count recorded by the most recent mass-consistent solve
    /// (`0` in still air or when the initial divergence was already zero).
    pub fn last_pcg_iterations(&self) -> u32 {
        self.scratch.last_pcg_iterations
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

#[cfg(test)]
mod tests {
    use alloc::vec;

    use simbiguity_core::Simulation;
    use simbiguity_math::float::{cos, exp, sin};

    use super::*;
    use crate::SurfaceCover;

    fn preset_terrain_inputs(preset: usize) -> (Vec<f64>, Vec<f64>, f64, f64, u64) {
        let n = 24usize;
        let cell = 20.0;
        let half = n as f64 * cell * 0.5;
        let mut heights = vec![0.0; n * n];
        let mut z0 = vec![SurfaceCover::ShortGrass.roughness_length_m(); n * n];
        for iz in 0..n {
            let z = (iz as f64 + 0.5) * cell - half;
            for ix in 0..n {
                let x = (ix as f64 + 0.5) * cell - half;
                let idx = iz * n + ix;
                match preset {
                    0 | 1 => {
                        let rim_z = (z / 170.0) * (z / 170.0);
                        let undulation = 3.5 * sin(x * 0.014) * cos(z * 0.015);
                        let knoll = 14.0
                            * exp(-((x - 75.0) * (x - 75.0) + (z + 65.0) * (z + 65.0)) / 9500.0);
                        heights[idx] = (14.0 * rim_z + undulation + knoll).max(0.0);
                    }
                    2 => {
                        let rx = x / 95.0;
                        heights[idx] = (52.0 / (1.0 + rx * rx)) * (0.85 + 0.15 * cos(z * 0.014));
                    }
                    _ => {
                        let gentle = 4.0 + 3.0 * sin(x * 0.012 + 0.4) * cos(z * 0.013);
                        let east_rise = if x > 10.0 {
                            7.0 * (1.0 - exp(-(x - 10.0) / 140.0))
                        } else {
                            0.0
                        };
                        heights[idx] = (gentle + east_rise).max(0.0);
                        if x >= 10.0 && z.abs() < 185.0 {
                            z0[idx] = SurfaceCover::Forest.roughness_length_m();
                        }
                    }
                }
            }
        }
        let (speed, dir, seed) = match preset {
            0 => (3.0, 265.0, 101),
            1 => (10.5, 260.0, 202),
            2 => (11.0, 270.0, 303),
            _ => (10.0, 270.0, 404),
        };
        (heights, z0, speed, dir, seed)
    }

    /// Plan acceptance (`wind_field_single_solve_matches_construct_then_set == 0`):
    /// verifies `WindField::with_layers_and_wind` produces zero differing solved
    /// field words, `WindState`, `max_divergence`, and fingerprint compared to
    /// `WindField::with_layers` followed by `set_mean_wind`, across all four
    /// preset terrains while executing only a single solve.
    #[test]
    fn wind_field_single_solve_matches_construct_then_set() {
        let mut differing_words = 0usize;
        for preset in 0..4 {
            let (heights, z0, speed, dir, seed) = preset_terrain_inputs(preset);
            let single = WindField::with_layers_and_wind(
                24, 24, 12, 240.0, &heights, 20.0, &z0, None, speed, dir, 10.0, seed,
            )
            .expect("single-solve wind field");
            let mut two_step =
                WindField::with_layers(24, 24, 12, 240.0, &heights, 20.0, &z0, None, seed)
                    .expect("two-step wind field");
            two_step
                .set_mean_wind(speed, dir, 10.0)
                .expect("set_mean_wind");

            assert_eq!(single.solve_count(), 1, "preset {preset} must solve once");
            assert_eq!(two_step.solve_count(), 2);
            assert_eq!(single.last_pcg_iterations(), two_step.last_pcg_iterations());
            assert_eq!(
                single.max_divergence().to_bits(),
                two_step.max_divergence().to_bits()
            );
            assert_eq!(single.state(), two_step.state());
            assert_eq!(single.fingerprint(), two_step.fingerprint());
            assert_eq!(single, two_step);

            for (a, b) in single
                .solved
                .cell_vel
                .iter()
                .zip(two_step.solved.cell_vel.iter())
            {
                if a.x.to_bits() != b.x.to_bits()
                    || a.y.to_bits() != b.y.to_bits()
                    || a.z.to_bits() != b.z.to_bits()
                {
                    differing_words += 1;
                }
            }
            for (a, b) in single
                .solved
                .u_star
                .iter()
                .zip(two_step.solved.u_star.iter())
            {
                if a.to_bits() != b.to_bits() {
                    differing_words += 1;
                }
            }
        }
        assert_eq!(differing_words, 0);

        // Error and edge-case validation paths on `with_layers_and_wind`.
        let flat = vec![0.0; 16];
        let z0 = vec![0.03; 16];
        assert!(WindField::with_layers_and_wind(
            4, 4, 6, 100.0, &flat, 20.0, &z0, None, -1.0, 270.0, 10.0, 1
        )
        .is_err());
        assert!(WindField::with_layers_and_wind(
            4,
            4,
            6,
            100.0,
            &flat,
            20.0,
            &z0,
            None,
            5.0,
            f64::NAN,
            10.0,
            1
        )
        .is_err());
        assert!(WindField::with_layers_and_wind(
            4, 4, 6, 100.0, &flat, 20.0, &z0, None, 5.0, 270.0, 0.0, 1
        )
        .is_err());
        let still = WindField::with_layers_and_wind(
            4, 4, 6, 100.0, &flat, 20.0, &z0, None, 0.0, 270.0, 10.0, 1,
        )
        .expect("still air");
        assert_eq!(still.solve_count(), 1);
        assert_eq!(still.last_pcg_iterations(), 0);
    }
}
