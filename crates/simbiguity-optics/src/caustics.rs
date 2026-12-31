//! Pool-floor caustics: sunlight refracted through a wavy water surface.
//!
//! Each wave crest acts as a small curved lens that bends sunlight inward via
//! Snell's law (`n₁ sin θ₁ = n₂ sin θ₂`), focusing energy into bright filaments
//! on the floor while troughs spread light thin. Because the refractive index
//! of water is `n ≈ 1.333`, a small spherical bump of radius `R` focuses
//! parallel overhead sunlight at a focal depth of
//!
//! ```text
//! f = n · R / (n − 1)
//! ```
//!
//! (`f ≈ 1.00 m` for `R = 0.25 m`).
//!
//! ## Method
//!
//! [`caustic_irradiance`] refracts each vertex of the surface height grid onto
//! the horizontal floor at `y = −depth` (y-up coordinates, matching
//! `simbiguity-math` and `simbiguity-sky`), computes Fresnel transmission loss
//! at every surface quad, and scatters each quad's transmitted power into the
//! floor grid with adaptive bilinear subdivision. Because every quad's weights
//! sum to unity and rays wrap seamlessly at the tile boundary, total floor
//! power equals total transmitted power to machine precision.

use alloc::vec;
use alloc::vec::Vec;
use simbiguity_math::{float, Vec3};

use crate::caustics_refract::caustic_channels_multi_into;
use crate::error::{positive, OpticsError};

/// Refractive index of fresh water at 20 °C for visible light.
pub const WATER_REFRACTIVE_INDEX: f64 = 1.333;

pub use crate::spectral::{
    caustic_irradiance_grid_rgb, caustic_irradiance_grid_rgb_into, caustic_irradiance_rgb,
    water_dispersion_indices, SpectralCausticMap, WATER_DISPERSION_RGB,
};

/// Irradiance map on a horizontal floor lit by sunlight refracted through a
/// water surface.
#[derive(Debug, Clone, PartialEq)]
pub struct CausticMap {
    /// Columns along +x.
    pub width: usize,
    /// Rows along +z.
    pub height: usize,
    /// Horizontal grid spacing in metres.
    pub cell_size: f64,
    /// Floor irradiance per cell (row-major, `j * width + i`), relative to
    /// unit incident beam irradiance (`I₀ = 1`) above the water.
    pub irradiance: Vec<f64>,
    /// Floor irradiance a completely flat surface would produce under the same
    /// sun direction and refractive index (`sun_dir.y * T(sun_dir.y)`).
    pub flat_irradiance: f64,
    /// Total sunlight power intercepted by the surface grid (`I₀ = 1`), in
    /// watts per unit beam irradiance (m²).
    pub incident_power: f64,
    /// Total sunlight power transmitted across the air–water surface after
    /// Fresnel reflection loss, in watts per unit beam irradiance (m²).
    pub transmitted_power: f64,
}

impl CausticMap {
    /// Floor irradiance at grid cell `(i, j)`, or `0.0` if out of bounds.
    pub fn irradiance_at(&self, i: usize, j: usize) -> f64 {
        if i >= self.width || j >= self.height {
            return 0.0;
        }
        self.irradiance[j * self.width + i]
    }

    /// Irradiance ratio at `(i, j)` relative to a flat still surface: `1.0`
    /// everywhere when the water is still, `> 1.0` on bright caustic bands,
    /// and `< 1.0` in dark troughs.
    pub fn ratio(&self, i: usize, j: usize) -> f64 {
        if self.flat_irradiance <= 0.0 {
            return 0.0;
        }
        self.irradiance_at(i, j) / self.flat_irradiance
    }

    /// Mean irradiance ratio across the floor (`1.0` for a flat surface).
    pub fn mean_ratio(&self) -> f64 {
        if self.irradiance.is_empty() || self.flat_irradiance <= 0.0 {
            return 0.0;
        }
        let sum: f64 = self.irradiance.iter().copied().sum();
        (sum / self.irradiance.len() as f64) / self.flat_irradiance
    }

    /// Maximum irradiance ratio anywhere on the floor.
    pub fn peak_ratio(&self) -> f64 {
        if self.flat_irradiance <= 0.0 {
            return 0.0;
        }
        let peak = self.irradiance.iter().copied().fold(0.0_f64, f64::max);
        peak / self.flat_irradiance
    }

    /// Total light power landing on the floor (`Σ irradiance · cell_size²`).
    /// By energy conservation this equals [`Self::transmitted_power`].
    pub fn total_floor_power(&self) -> f64 {
        let sum: f64 = self.irradiance.iter().copied().sum();
        sum * self.cell_size * self.cell_size
    }
}

/// Unpolarised Fresnel transmittance `T = 1 − R` across a smooth dielectric
/// boundary from medium `n1` into medium `n2` at incidence angle cosine
/// `cos_i = cos θᵢ`.
///
/// Returns `0.0` at grazing or negative incidence (`cos_i ≤ 0`), under total
/// internal reflection, or if any input is non-positive / non-finite.
pub fn fresnel_transmittance(cos_i: f64, n1: f64, n2: f64) -> f64 {
    if !cos_i.is_finite() || !n1.is_finite() || !n2.is_finite() {
        return 0.0;
    }
    if cos_i <= 0.0 || n1 <= 0.0 || n2 <= 0.0 {
        return 0.0;
    }
    let cos_i = float::clamp_f64(cos_i, 0.0, 1.0);
    fresnel_transmittance_unchecked(cos_i, n1, n2)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
pub(crate) fn fresnel_transmittance_unchecked(cos_i: f64, n1: f64, n2: f64) -> f64 {
    let eta = n1 / n2;
    let sin_t2 = eta * eta * (1.0 - cos_i * cos_i).max(0.0);
    if sin_t2 >= 1.0 {
        return 0.0;
    }
    let cos_t = float::sqrt((1.0 - sin_t2).max(0.0));
    let rs_den = n1 * cos_i + n2 * cos_t;
    let rp_den = n2 * cos_i + n1 * cos_t;
    if rs_den == 0.0 || rp_den == 0.0 {
        return 0.0;
    }
    let rs = (n1 * cos_i - n2 * cos_t) / rs_den;
    let rp = (n2 * cos_i - n1 * cos_t) / rp_den;
    let reflectance = 0.5 * (rs * rs + rp * rp);
    float::clamp_f64(1.0 - reflectance, 0.0, 1.0)
}

/// Paraxial focal depth below a convex spherical air–water bump of radius of
/// curvature `radius` metres and refractive index `n_water`:
/// `f = n_water · radius / (n_water − 1)`.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] if `radius ≤ 0`, `n_water ≤ 1`, or either
/// is non-finite.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn water_lens_focal_depth(radius: f64, n_water: f64) -> Result<f64, OpticsError> {
    let r = positive(radius, "lens radius")?;
    if !n_water.is_finite() || n_water <= 1.0 {
        return Err(OpticsError::InvalidParameter("water refractive index"));
    }
    Ok(n_water * r / (n_water - 1.0))
}

/// Builds a smooth single-bump spherical-cap water lens height field on a
/// `width × height` grid (`cell_size` metres per cell) with radius of curvature
/// `radius` metres and half-width `aperture` metres (`aperture < radius`).
///
/// Outside the circular aperture the surface is flat (`0.0`); inside it rises
/// as a spherical cap `√(R² − r²) − √(R² − a²)`.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] if grid dimensions are `< 2` or geometric
/// parameters are invalid.
pub fn water_lens_heights(
    width: usize,
    height: usize,
    cell_size: f64,
    radius: f64,
    aperture: f64,
) -> Result<Vec<f64>, OpticsError> {
    if width < 2 || height < 2 {
        return Err(OpticsError::InvalidParameter("grid dimensions"));
    }
    let cell = positive(cell_size, "cell size")?;
    let r = positive(radius, "lens radius")?;
    let a = positive(aperture, "lens aperture")?;
    if a >= r {
        return Err(OpticsError::InvalidParameter("lens aperture"));
    }
    let count = width
        .checked_mul(height)
        .ok_or(OpticsError::InvalidParameter("grid dimensions"))?;
    let mut out = vec![0.0; count];
    let cx = 0.5 * (width as f64 - 1.0) * cell;
    let cz = 0.5 * (height as f64 - 1.0) * cell;
    let r2 = r * r;
    let a2 = a * a;
    let base = float::sqrt(r2 - a2);
    for j in 0..height {
        let dz = j as f64 * cell - cz;
        let row = j * width;
        for i in 0..width {
            let dx = i as f64 * cell - cx;
            let d2 = dx * dx + dz * dz;
            if d2 < a2 {
                out[row + i] = float::sqrt(r2 - d2) - base;
            }
        }
    }
    Ok(out)
}

/// Computes the pool-floor caustic irradiance map for a **square** `N × N`
/// water height field (`heights.len() == N * N`, `N >= 2`).
///
/// `sun_dir` points **toward** the sun in simbiguity's y-up convention
/// (the same convention as `simbiguity_sky::SolarPosition::toward`, so
/// `sun_dir.y > 0` for a sun above the horizon). `depth` is the floor depth
/// below `y = 0` in metres; `n_water` is the water's refractive index
/// (typically [`WATER_REFRACTIVE_INDEX`] = `1.333`).
///
/// # Errors
/// [`OpticsError::InvalidParameter`] if `heights` is not a square grid of at
/// least `2 × 2` finite values, `cell_size ≤ 0`, `depth ≤ 0`, `n_water < 1`,
/// or `sun_dir` is zero or at/below the horizon.
pub fn caustic_irradiance(
    heights: &[f64],
    cell_size: f64,
    sun_dir: Vec3,
    depth: f64,
    n_water: f64,
) -> Result<CausticMap, OpticsError> {
    let n = float::round(float::sqrt(heights.len() as f64)) as usize;
    if n < 2 || n.checked_mul(n) != Some(heights.len()) {
        return Err(OpticsError::InvalidParameter("square height grid"));
    }
    caustic_irradiance_grid(heights, n, n, cell_size, sun_dir, depth, n_water)
}

/// Validates common pool-floor caustic grid arguments and returns normalized
/// `(cell_size, depth, unit_sun_dir)`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn validate_grid_inputs(
    heights_len: usize,
    width: usize,
    height: usize,
    cell_size: f64,
    sun_dir: Vec3,
    depth: f64,
    n_vals: &[f64],
) -> Result<(f64, f64, Vec3), OpticsError> {
    if width < 2 || height < 2 || width.checked_mul(height) != Some(heights_len) {
        return Err(OpticsError::InvalidParameter("grid dimensions"));
    }
    let cell = positive(cell_size, "cell size")?;
    let depth = positive(depth, "depth")?;
    for &n_c in n_vals {
        if !n_c.is_finite() || n_c < 1.0 {
            return Err(OpticsError::InvalidParameter("water refractive index"));
        }
    }
    let sun = sun_dir
        .normalize()
        .ok_or(OpticsError::InvalidParameter("sun direction"))?;
    if !sun.is_finite() || sun.y <= 0.0 {
        return Err(OpticsError::InvalidParameter("sun direction"));
    }
    Ok((cell, depth, sun))
}

/// Computes the pool-floor caustic irradiance map for a rectangular
/// `width × height` water height field (row-major, `j * width + i`).
///
/// See [`caustic_irradiance`] for conventions and units.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] for invalid dimensions, non-finite
/// heights, non-positive spacing/depth, `n_water < 1`, or invalid sun
/// direction.
pub fn caustic_irradiance_grid(
    heights: &[f64],
    width: usize,
    height: usize,
    cell_size: f64,
    sun_dir: Vec3,
    depth: f64,
    n_water: f64,
) -> Result<CausticMap, OpticsError> {
    let (cell, depth, sun) = validate_grid_inputs(
        heights.len(),
        width,
        height,
        cell_size,
        sun_dir,
        depth,
        &[n_water],
    )?;

    let mut irradiance = vec![0.0_f64; heights.len()];
    let mut scratch = vec![0.0_f64; width * 8];
    let mut chans = [irradiance.as_mut_slice()];
    let summary = caustic_channels_multi_into(
        heights,
        width,
        height,
        cell,
        sun,
        depth,
        &[n_water],
        &mut chans,
        &mut scratch,
    )?;

    Ok(CausticMap {
        width,
        height,
        cell_size: cell,
        irradiance,
        flat_irradiance: summary.flat_irradiance[0],
        incident_power: summary.incident_power[0],
        transmitted_power: summary.transmitted_power[0],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::f64::consts::TAU;

    /// A completely flat water surface bends every sunlight ray by the same
    /// angle, so floor irradiance ratio must equal `1.0 ± 1e-12` at every cell
    /// for both overhead and oblique sunlight.
    #[test]
    fn flat_surface_gives_uniform_light() {
        let n = 32;
        let heights = vec![0.0; n * n];
        for sun in [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.35, 0.85, -0.25),
            Vec3::new(-0.6, 0.5, 0.4),
        ] {
            let map = caustic_irradiance(&heights, 0.02, sun, 1.0, WATER_REFRACTIVE_INDEX)
                .unwrap_or_else(|e| panic!("{e}"));
            for j in 0..n {
                for i in 0..n {
                    let r = map.ratio(i, j);
                    assert!(
                        (r - 1.0).abs() <= 1e-12,
                        "expected ratio 1.0 at ({i},{j}) for sun {sun:?}, got {r}"
                    );
                }
            }
            assert!((map.mean_ratio() - 1.0).abs() <= 1e-12);
            assert!((map.peak_ratio() - 1.0).abs() <= 1e-12);
        }
    }

    /// At normal incidence (`cos_i = 1.0`) from air (`n1 = 1.0`) into water
    /// (`n2 = 1.333`), unpolarised Fresnel transmittance is
    /// `1 - ((n - 1)/(n + 1))² ≈ 0.9796` within `±1e-3`, decreases toward
    /// grazing angles, and returns `0.0` for TIR or invalid inputs.
    #[test]
    fn normal_incidence_transmittance() {
        let t0 = fresnel_transmittance(1.0, 1.0, WATER_REFRACTIVE_INDEX);
        assert!(
            (t0 - 0.9796).abs() <= 1e-3,
            "expected normal incidence transmittance ~0.9796, got {t0}"
        );
        let t_exact =
            1.0 - ((WATER_REFRACTIVE_INDEX - 1.0) / (WATER_REFRACTIVE_INDEX + 1.0)).powi(2);
        assert!((t0 - t_exact).abs() <= 1e-12);

        let t_oblique = fresnel_transmittance(0.5, 1.0, WATER_REFRACTIVE_INDEX);
        let t_grazing = fresnel_transmittance(0.05, 1.0, WATER_REFRACTIVE_INDEX);
        assert!(t_oblique < t0 && t_grazing < t_oblique && t_grazing > 0.0);

        // Total internal reflection (water to air past critical angle ~48.6 deg)
        assert_eq!(fresnel_transmittance(0.2, WATER_REFRACTIVE_INDEX, 1.0), 0.0);
        // Invalid inputs
        assert_eq!(fresnel_transmittance(0.0, 1.0, WATER_REFRACTIVE_INDEX), 0.0);
        assert_eq!(
            fresnel_transmittance(-0.5, 1.0, WATER_REFRACTIVE_INDEX),
            0.0
        );
        assert_eq!(fresnel_transmittance(1.0, 0.0, WATER_REFRACTIVE_INDEX), 0.0);
        assert_eq!(
            fresnel_transmittance(f64::NAN, 1.0, WATER_REFRACTIVE_INDEX),
            0.0
        );
    }

    /// Waves only redistribute refracted sunlight: total floor power must match
    /// total Fresnel-transmitted power within `<= 1e-9` relative error for
    /// wavy surfaces under overhead and oblique sun and on rectangular grids.
    #[test]
    fn caustic_energy_conserved() {
        let width = 64;
        let height = 48;
        let cell = 0.015;
        let mut heights = vec![0.0; width * height];
        for j in 0..height {
            let v = j as f64 / height as f64;
            for i in 0..width {
                let u = i as f64 / width as f64;
                heights[j * width + i] =
                    0.008 * float::sin(TAU * 3.0 * u) * float::cos(TAU * 2.0 * v)
                        + 0.005 * float::sin(TAU * (2.0 * u + 4.0 * v));
            }
        }

        for sun in [Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.3, 0.9, 0.25)] {
            let map = caustic_irradiance_grid(
                &heights,
                width,
                height,
                cell,
                sun,
                1.0,
                WATER_REFRACTIVE_INDEX,
            )
            .unwrap_or_else(|e| panic!("{e}"));
            let floor_power = map.total_floor_power();
            let rel_err = (floor_power - map.transmitted_power).abs() / map.transmitted_power;
            assert!(
                rel_err <= 1e-9,
                "energy conservation error {rel_err} exceeded 1e-9 (sun {sun:?})"
            );
            assert!(
                map.peak_ratio() > 1.2,
                "expected bright caustic peak, got {}",
                map.peak_ratio()
            );
        }
    }

    /// A spherical-cap water lens of radius `R = 0.25 m` (`n = 1.333`) focuses
    /// parallel overhead sunlight at `f = n·R / (n − 1) ≈ 1.00 m ± 5%`: both
    /// the analytic focal depth and the simulated peak-irradiance depth match
    /// within tolerance, and brightness drops off shallower and deeper.
    #[test]
    fn water_lens_focal_depth() {
        let r = 0.25;
        let analytic_f = super::water_lens_focal_depth(r, WATER_REFRACTIVE_INDEX)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            (analytic_f - 1.0).abs() <= 0.01,
            "expected analytic focal depth ~1.00 m, got {analytic_f}"
        );

        let n = 128;
        let cell = 0.004;
        let aperture = 0.06;
        let heights = water_lens_heights(n, n, cell, r, aperture).unwrap_or_else(|e| panic!("{e}"));
        let sun = Vec3::Y;

        let mut best_depth = 0.0;
        let mut best_peak = 0.0;
        for k in 0..=40 {
            let depth = 0.40 + (k as f64) * 0.03;
            let map = caustic_irradiance(&heights, cell, sun, depth, WATER_REFRACTIVE_INDEX)
                .unwrap_or_else(|e| panic!("{e}"));
            let peak = map.peak_ratio();
            if peak > best_peak {
                best_peak = peak;
                best_depth = depth;
            }
        }

        assert!(
            (best_depth - 1.0).abs() <= 0.05,
            "expected simulated focal peak at 1.00 m ± 5%, got {best_depth:.3} m (peak {best_peak:.2}x)"
        );

        let shallow = caustic_irradiance(&heights, cell, sun, 0.40, WATER_REFRACTIVE_INDEX)
            .unwrap_or_else(|e| panic!("{e}"));
        let deep = caustic_irradiance(&heights, cell, sun, 2.00, WATER_REFRACTIVE_INDEX)
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(
            best_peak > shallow.peak_ratio() * 2.0 && best_peak > deep.peak_ratio() * 2.0,
            "expected sharper focus at {best_depth} m ({best_peak:.2}x) than at 0.4 m ({:.2}x) and 2.0 m ({:.2}x)",
            shallow.peak_ratio(),
            deep.peak_ratio()
        );
    }

    /// Invalid grids, non-finite heights, non-positive spacing/depth, bad
    /// refractive index, and below-horizon sun vectors are all rejected with
    /// `OpticsError::InvalidParameter`.
    #[test]
    fn caustic_irradiance_rejects_invalid_inputs() {
        let flat = vec![0.0; 16];
        assert!(matches!(
            caustic_irradiance(&[0.0; 10], 0.02, Vec3::Y, 1.0, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(&[0.0], 0.02, Vec3::Y, 1.0, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(&flat, 0.0, Vec3::Y, 1.0, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(&flat, 0.02, Vec3::Y, -0.5, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(&flat, 0.02, Vec3::Y, 1.0, 0.8),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance(
                &flat,
                0.02,
                Vec3::new(1.0, 0.0, 0.0),
                1.0,
                WATER_REFRACTIVE_INDEX
            ),
            Err(OpticsError::InvalidParameter(_))
        ));
        let mut bad = flat.clone();
        bad[3] = f64::NAN;
        assert!(matches!(
            caustic_irradiance(&bad, 0.02, Vec3::Y, 1.0, WATER_REFRACTIVE_INDEX),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            water_lens_heights(1, 4, 0.01, 0.25, 0.05),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            water_lens_heights(8, 8, 0.01, 0.25, 0.25),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            super::water_lens_focal_depth(0.25, 1.0),
            Err(OpticsError::InvalidParameter(_))
        ));
    }

    /// `CausticMap` accessors safely return `0.0` for out-of-bounds indices
    /// and degenerate `flat_irradiance`, and an oblique sun shifts a centred
    /// water lens's brightest spot laterally away from the sun.
    #[test]
    fn caustic_map_accessors_and_oblique_sun_shift() {
        let n = 64;
        let cell = 0.01;
        let heights = water_lens_heights(n, n, cell, 0.25, 0.06).unwrap_or_else(|e| panic!("{e}"));
        // Sun at +x (sin θ_i ≈ 0.25): refracted shift at depth 0.9 m is ~-17 cells
        // (well inside the 64-cell tile without wrapping), so the focus moves left of centre.
        let map = caustic_irradiance(
            &heights,
            cell,
            Vec3::new(0.25, 0.968, 0.0),
            0.9,
            WATER_REFRACTIVE_INDEX,
        )
        .unwrap_or_else(|e| panic!("{e}"));

        assert_eq!(map.irradiance_at(n, 0), 0.0);
        assert_eq!(map.irradiance_at(0, n), 0.0);

        let (peak_idx, _) = map
            .irradiance
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap_or((0, &0.0));
        let peak_i = peak_idx % n;
        // Sun is at +x, so refracted light travels toward -x: peak lies left of centre.
        assert!(
            peak_i < n / 2,
            "expected oblique sun peak left of centre, got col {peak_i}"
        );

        let zero_map = CausticMap {
            width: 0,
            height: 0,
            cell_size: 0.01,
            irradiance: Vec::new(),
            flat_irradiance: 0.0,
            incident_power: 0.0,
            transmitted_power: 0.0,
        };
        assert_eq!(zero_map.ratio(0, 0), 0.0);
        assert_eq!(zero_map.mean_ratio(), 0.0);
        assert_eq!(zero_map.peak_ratio(), 0.0);
    }
}
