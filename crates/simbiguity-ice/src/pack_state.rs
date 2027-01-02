//! Parameters, forcing, input, and observable state types for [`crate::IcePack`].

use alloc::vec::Vec;

use crate::growth::SEAWATER_DENSITY_REF;

/// Standard polar air density, kg/m³.
pub const DEFAULT_AIR_DENSITY: f64 = 1.3;

/// Standard air-ice drag coefficient `C_a` (dimensionless).
pub const DEFAULT_AIR_DRAG: f64 = 1.2e-3;

/// Standard water-ice drag coefficient `C_w` (dimensionless).
pub const DEFAULT_WATER_DRAG: f64 = 5.5e-3;

/// Default Ekman turning angle to the right of the wind (Northern Hemisphere), degrees.
pub const DEFAULT_EKMAN_ANGLE_DEG: f64 = 25.0;

/// Default Thorndike/Hibler ridge thickness multiplier (`h_ridge = 5 · h_thin`).
pub const DEFAULT_RIDGE_FACTOR: f64 = 5.0;

/// Physical parameters for [`crate::IcePack`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackParams {
    /// Grid cell spacing `Δx = Δy`, metres (`> 0`).
    pub cell_size_m: f64,
    /// Air density `ρ_a`, kg/m³ (`> 0`).
    pub rho_air: f64,
    /// Air–ice drag coefficient `C_a` (`> 0`).
    pub c_air: f64,
    /// Seawater density `ρ_w`, kg/m³ (`> 0`).
    pub rho_water: f64,
    /// Water–ice drag coefficient `C_w` (`> 0`).
    pub c_water: f64,
    /// Ekman drift turning angle, degrees (`-90..=90`, positive = right of wind).
    pub ekman_angle_deg: f64,
    /// Ridge thickness multiplication factor (`> 1.0`, default `5.0`).
    pub ridge_factor: f64,
    /// Surface seawater salinity used for lead refreezing point, psu (`>= 0`).
    pub salinity_psu: f64,
    /// Deterministic RNG seed.
    pub seed: u64,
}

impl Default for PackParams {
    fn default() -> Self {
        Self {
            cell_size_m: 500.0,
            rho_air: DEFAULT_AIR_DENSITY,
            c_air: DEFAULT_AIR_DRAG,
            rho_water: SEAWATER_DENSITY_REF,
            c_water: DEFAULT_WATER_DRAG,
            ekman_angle_deg: DEFAULT_EKMAN_ANGLE_DEG,
            ridge_factor: DEFAULT_RIDGE_FACTOR,
            salinity_psu: 35.0,
            seed: 42,
        }
    }
}

/// Wind and thermodynamic forcing applied to [`crate::IcePack`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackForcing {
    /// Uniform wind speed in `+x` (m/s).
    pub wind_u: f64,
    /// Uniform wind speed in `+y` (m/s).
    pub wind_v: f64,
    /// Linear wind divergence gradient along `x`, `(m/s)` across half the
    /// domain width (`> 0` diverges outward to open leads, `< 0` converges
    /// inward to build pressure ridges).
    pub wind_divergence_x: f64,
    /// Air temperature for lead refreezing, °C.
    pub air_temp_c: f64,
    /// Whether open leads thermodynamically refreeze during `step`.
    pub refreeze_leads: bool,
}

impl Default for PackForcing {
    fn default() -> Self {
        Self {
            wind_u: 10.0,
            wind_v: 0.0,
            wind_divergence_x: 0.0,
            air_temp_c: -15.0,
            refreeze_leads: true,
        }
    }
}

/// Inputs accepted by [`crate::IcePack`] via [`simbiguity_core::Simulation::apply`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PackInput {
    /// Replaces active wind and lead-refreezing forcing.
    Forcing(PackForcing),
}

/// Observable state of the 2D sea-ice pack, exposed by [`simbiguity_core::Simulation::state`].
#[derive(Debug, Clone, PartialEq)]
pub struct PackState {
    /// Grid width (columns).
    pub width: usize,
    /// Grid height (rows).
    pub height: usize,
    /// Grid cell spacing `Δx = Δy`, metres.
    pub cell_size_m: f64,
    /// Elapsed simulated time, seconds.
    pub elapsed_s: f64,
    /// Ice concentration `A ∈ [0, 1]` per cell (row-major `y * width + x`).
    pub concentration: Vec<f64>,
    /// Mean ice thickness `h >= 0` (metres over ice-covered area) per cell.
    /// Cell ice volume per unit area is `V = A · h`.
    pub thickness: Vec<f64>,
    /// Accumulated pressure-ridge thickness excess per cell, metres.
    pub ridge_thickness: Vec<f64>,
    /// Ice volume per unit area `V = A · h` (metres) per cell.
    pub volume: Vec<f64>,
    /// Land/coast mask (`true` = coastal barrier blocking ice drift).
    pub land: Vec<bool>,
}

impl PackState {
    /// Total ice volume summed over all ocean cells (`Σ A·h`, in cell-area·m).
    pub fn total_ice_volume(&self) -> f64 {
        let mut sum = 0.0;
        for (i, &v) in self.volume.iter().enumerate() {
            if !self.land[i] {
                sum += v;
            }
        }
        sum
    }

    /// Mean open-water (lead) fraction `1 − mean(A)` across all ocean cells.
    pub fn open_water_fraction(&self) -> f64 {
        let mut open = 0.0;
        let mut count = 0usize;
        for (i, &a) in self.concentration.iter().enumerate() {
            if !self.land[i] {
                open += (1.0 - a).clamp(0.0, 1.0);
                count += 1;
            }
        }
        if count == 0 {
            0.0
        } else {
            open / (count as f64)
        }
    }

    /// Maximum pressure-ridge thickness excess across the grid, metres.
    pub fn max_ridge_thickness_m(&self) -> f64 {
        let mut m = 0.0_f64;
        for (i, &r) in self.ridge_thickness.iter().enumerate() {
            if !self.land[i] && r > m {
                m = r;
            }
        }
        m
    }

    /// Mean ice thickness across ocean cells that contain ice, metres.
    pub fn mean_thickness_m(&self) -> f64 {
        let mut sum_v = 0.0;
        let mut sum_a = 0.0;
        for i in 0..self.volume.len() {
            if !self.land[i] {
                sum_v += self.volume[i];
                sum_a += self.concentration[i];
            }
        }
        if sum_a > 1e-12 {
            sum_v / sum_a
        } else {
            0.0
        }
    }

    /// Point query: mean ice thickness (metres) at cell `(x, y)` (clamped).
    #[inline]
    pub fn thickness_at(&self, x: usize, y: usize) -> f64 {
        let cx = x.min(self.width.saturating_sub(1));
        let cy = y.min(self.height.saturating_sub(1));
        self.thickness[cy * self.width + cx]
    }

    /// Point query: ice concentration (`0..=1`) at cell `(x, y)` (clamped).
    #[inline]
    pub fn concentration_at(&self, x: usize, y: usize) -> f64 {
        let cx = x.min(self.width.saturating_sub(1));
        let cy = y.min(self.height.saturating_sub(1));
        self.concentration[cy * self.width + cx]
    }
}

/// Cell-center coordinate in metres along one grid axis.
#[inline]
fn cell_center_m(index: usize, cell_size_m: f64) -> f64 {
    (index as f64 + 0.5) * cell_size_m
}

impl PackState {
    /// First pass of [`PackState::volume_moments`]: accumulates total ocean
    /// ice volume and unnormalized first moments `(total, sum_x, sum_y)`.
    fn first_volume_moments(&self) -> (f64, f64, f64) {
        let dx = self.cell_size_m;
        let mut total = 0.0_f64;
        let mut sum_x = 0.0_f64;
        let mut sum_y = 0.0_f64;

        for y in 0..self.height {
            let row = y * self.width;
            let py = cell_center_m(y, dx);
            for x in 0..self.width {
                let idx = row + x;
                if self.land[idx] {
                    continue;
                }
                let v = self.volume[idx];
                total += v;
                sum_x += v * cell_center_m(x, dx);
                sum_y += v * py;
            }
        }
        (total, sum_x, sum_y)
    }

    /// Second pass of [`PackState::volume_moments`]: computes central
    /// variances `(var_x, var_y)` around `(cx, cy)` for positive `total`.
    fn central_volume_variance(&self, cx: f64, cy: f64, total: f64) -> (f64, f64) {
        let dx = self.cell_size_m;
        let mut m2_x = 0.0_f64;
        let mut m2_y = 0.0_f64;

        for y in 0..self.height {
            let row = y * self.width;
            let dy = cell_center_m(y, dx) - cy;
            let dy2 = dy * dy;
            for x in 0..self.width {
                let idx = row + x;
                if self.land[idx] {
                    continue;
                }
                let v = self.volume[idx];
                let dxi = cell_center_m(x, dx) - cx;
                m2_x += v * dxi * dxi;
                m2_y += v * dy2;
            }
        }
        (m2_x / total, m2_y / total)
    }

    /// Volume-weighted spatial moments over all ocean cells:
    /// `(total_volume, centroid_x_m, centroid_y_m, variance_x_m2, variance_y_m2)`.
    ///
    /// Cell `(x, y)` is centered at `((x + 0.5) · cell_size_m, (y + 0.5) · cell_size_m)`.
    /// Returns all zeros when total ocean ice volume is non-positive.
    pub fn volume_moments(&self) -> (f64, f64, f64, f64, f64) {
        let (total, sum_x, sum_y) = self.first_volume_moments();
        if total <= 0.0 {
            return (0.0, 0.0, 0.0, 0.0, 0.0);
        }
        let cx = sum_x / total;
        let cy = sum_y / total;
        let (var_x, var_y) = self.central_volume_variance(cx, cy, total);
        (total, cx, cy, var_x, var_y)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    fn empty_state(width: usize, height: usize, cell_size_m: f64) -> PackState {
        let len = width * height;
        PackState {
            width,
            height,
            cell_size_m,
            elapsed_s: 0.0,
            concentration: vec![0.0; len],
            thickness: vec![0.0; len],
            ridge_thickness: vec![0.0; len],
            volume: vec![0.0; len],
            land: vec![false; len],
        }
    }

    /// Verifies `PackState::volume_moments` returns all zeros on an ice-free grid.
    #[test]
    fn volume_moments_returns_zeros_when_empty() {
        let state = empty_state(4, 4, 500.0);
        assert_eq!(state.volume_moments(), (0.0, 0.0, 0.0, 0.0, 0.0));
    }

    /// Verifies a single occupied cell yields its exact cell-center coordinates
    /// and zero spatial variance.
    #[test]
    fn volume_moments_single_cell_matches_cell_center() {
        let mut state = empty_state(6, 5, 500.0);
        let idx = 3 * 6 + 2;
        state.volume[idx] = 0.75;

        let (total, cx, cy, var_x, var_y) = state.volume_moments();
        assert!((total - 0.75).abs() < 1e-12);
        assert!((cx - 2.5 * 500.0).abs() < 1e-12);
        assert!((cy - 3.5 * 500.0).abs() < 1e-12);
        assert!(var_x.abs() < 1e-12);
        assert!(var_y.abs() < 1e-12);
    }

    /// Verifies two equal-mass cells separated along x and y yield the exact
    /// midpoint centroid and `(Δ/2)²` variance on each axis.
    #[test]
    fn volume_moments_two_point_masses_match_exact_centroid_and_variance() {
        let dx = 250.0;
        let mut state = empty_state(10, 10, dx);
        state.volume[2 * 10 + 1] = 1.0;
        state.volume[6 * 10 + 5] = 1.0;

        let (total, cx, cy, var_x, var_y) = state.volume_moments();
        assert!((total - 2.0).abs() < 1e-12);
        assert!((cx - 3.5 * dx).abs() < 1e-12);
        assert!((cy - 4.5 * dx).abs() < 1e-12);
        let expected_var = (2.0 * dx) * (2.0 * dx);
        assert!((var_x - expected_var).abs() < 1e-9);
        assert!((var_y - expected_var).abs() < 1e-9);
    }

    /// Verifies `PackState::volume_moments` excludes land cells even if they
    /// hold non-zero volume values.
    #[test]
    fn volume_moments_ignores_land_cells() {
        let dx = 500.0;
        let mut state = empty_state(5, 5, dx);
        state.volume[6] = 2.0;
        state.volume[4 * 5 + 4] = 100.0;
        state.land[4 * 5 + 4] = true;

        let (total, cx, cy, var_x, var_y) = state.volume_moments();
        assert!((total - 2.0).abs() < 1e-12);
        assert!((cx - 1.5 * dx).abs() < 1e-12);
        assert!((cy - 1.5 * dx).abs() < 1e-12);
        assert!(var_x.abs() < 1e-12);
        assert!(var_y.abs() < 1e-12);
    }
}
