//! Dispersive RGB spectral pool-floor caustics.
//!
//! Splits sunlight across red (656 nm), green (546 nm), and blue (450 nm)
//! wavelengths using fresh water's Cauchy refractive indices
//! ([`WATER_DISPERSION_RGB`]). Each channel independently runs the
//! energy-conserving Snell/Fresnel splatting kernel in [`crate::caustics`]
//! sharing one scratch buffer, conserving per-channel transmitted power to
//! machine precision.

use alloc::vec::Vec;
use simbiguity_math::{float, Vec3};

use crate::caustics::validate_grid_inputs;
use crate::caustics_refract::caustic_channels_multi_into;
use crate::error::OpticsError;

/// Cauchy dispersion refractive indices `[n_R, n_G, n_B]` of fresh water at
/// 20 °C for red (656 nm), green (546 nm), and blue (450 nm) primaries.
///
/// Shorter wavelengths refract more strongly (`n_B > n_G > n_R`), so blue
/// sunlight focuses slightly shallower than red and intense caustic filaments
/// show warm red-gold and cool cyan-blue spectral fringes.
pub const WATER_DISPERSION_RGB: [f64; 3] = [1.331, 1.335, 1.340];

/// Returns RGB refractive indices `[n_R, n_G, n_B]` for fresh water with
/// dispersion scaled by `exaggeration` around the green primary (`n_G = 1.335`):
/// `0.0` gives achromatic water (`[1.335, 1.335, 1.335]`), `1.0` matches
/// physical [`WATER_DISPERSION_RGB`], and values up to `3.0` exaggerate the
/// prismatic fringes for visual clarity.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] if `exaggeration` is non-finite, negative,
/// or produces any refractive index below `1.0`.
pub fn water_dispersion_indices(exaggeration: f64) -> Result<[f64; 3], OpticsError> {
    if !exaggeration.is_finite() || exaggeration < 0.0 {
        return Err(OpticsError::InvalidParameter("dispersion exaggeration"));
    }
    let n_g = WATER_DISPERSION_RGB[1];
    let n_r = n_g + (WATER_DISPERSION_RGB[0] - n_g) * exaggeration;
    let n_b = n_g + (WATER_DISPERSION_RGB[2] - n_g) * exaggeration;
    if !n_r.is_finite() || !n_b.is_finite() || n_r < 1.0 || n_b < 1.0 {
        return Err(OpticsError::InvalidParameter("water refractive index"));
    }
    Ok([n_r, n_g, n_b])
}

/// Dispersive RGB caustic irradiance map on a horizontal floor lit by sunlight
/// refracted through a water surface at three primary wavelengths.
///
/// Each channel (`0 = R`, `1 = G`, `2 = B`) is computed independently with its
/// own refractive index `refractive_indices[c]` and conserves its own
/// Fresnel-transmitted power to machine precision.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpectralCausticMap {
    /// Columns along +x.
    pub width: usize,
    /// Rows along +z.
    pub height: usize,
    /// Horizontal grid spacing in metres.
    pub cell_size: f64,
    /// Refractive indices `[n_R, n_G, n_B]` used for each spectral channel.
    pub refractive_indices: [f64; 3],
    /// Per-channel floor irradiance grids `[R, G, B]` (each row-major,
    /// `j * width + i`), relative to unit incident beam irradiance (`I₀ = 1`).
    pub channels: [Vec<f64>; 3],
    /// Flat-surface floor irradiance for each channel `[R, G, B]`.
    pub flat_irradiance: [f64; 3],
    /// Total sunlight power intercepted by the surface grid (`I₀ = 1`) for
    /// each channel `[R, G, B]`, in m².
    pub incident_power: [f64; 3],
    /// Total sunlight power transmitted across the air–water interface after
    /// Fresnel reflection loss for each channel `[R, G, B]`, in m².
    pub transmitted_power: [f64; 3],
}

impl SpectralCausticMap {
    /// Floor irradiance `[R, G, B]` at grid cell `(i, j)`, or `[0.0; 3]` if
    /// out of bounds.
    pub fn irradiance_at(&self, i: usize, j: usize) -> [f64; 3] {
        if i >= self.width || j >= self.height {
            return [0.0; 3];
        }
        let idx = j * self.width + i;
        [
            self.channels[0][idx],
            self.channels[1][idx],
            self.channels[2][idx],
        ]
    }

    /// Per-channel irradiance ratio `[R, G, B]` at `(i, j)` relative to a flat
    /// still surface: `[1.0, 1.0, 1.0]` when still, diverging on dispersive
    /// caustic fringes.
    pub fn ratio_rgb(&self, i: usize, j: usize) -> [f64; 3] {
        let irr = self.irradiance_at(i, j);
        let mut out = [0.0; 3];
        for c in 0..3 {
            out[c] = if self.flat_irradiance[c] > 0.0 {
                irr[c] / self.flat_irradiance[c]
            } else {
                0.0
            };
        }
        out
    }

    /// Mean irradiance ratio across the floor for each channel `[R, G, B]`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn mean_ratio_rgb(&self) -> [f64; 3] {
        let mut out = [0.0; 3];
        for (c, slot) in out.iter_mut().enumerate() {
            if self.channels[c].is_empty() || self.flat_irradiance[c] <= 0.0 {
                continue;
            }
            let sum: f64 = self.channels[c].iter().copied().sum();
            *slot = (sum / self.channels[c].len() as f64) / self.flat_irradiance[c];
        }
        out
    }

    /// Maximum irradiance ratio anywhere on the floor for each channel `[R, G, B]`.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn peak_ratio_rgb(&self) -> [f64; 3] {
        let mut out = [0.0; 3];
        for (c, slot) in out.iter_mut().enumerate() {
            if self.flat_irradiance[c] <= 0.0 {
                continue;
            }
            let peak = self.channels[c].iter().copied().fold(0.0_f64, f64::max);
            *slot = peak / self.flat_irradiance[c];
        }
        out
    }

    /// Total light power landing on the floor (`Σ irradiance · cell_size²`) for
    /// each channel `[R, G, B]`. By energy conservation this equals
    /// [`Self::transmitted_power`] per channel.
    #[cfg_attr(target_arch = "wasm32", inline(never))]
    pub fn total_floor_power_rgb(&self) -> [f64; 3] {
        let cell_area = self.cell_size * self.cell_size;
        let mut out = [0.0; 3];
        for (c, slot) in out.iter_mut().enumerate() {
            let sum: f64 = self.channels[c].iter().copied().sum();
            *slot = sum * cell_area;
        }
        out
    }
}

/// Computes a dispersive RGB pool-floor caustic map for a **square** `N × N`
/// water height field (`heights.len() == N * N`, `N >= 2`) using refractive
/// indices `n_rgb = [n_R, n_G, n_B]` (typically [`WATER_DISPERSION_RGB`]).
///
/// Each channel independently conserves total transmitted power to machine
/// precision; with equal indices `[n, n, n]` every channel reproduces
/// [`crate::caustic_irradiance`] identically.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] if `heights` is not a square grid of at
/// least `2 × 2` finite values, `cell_size ≤ 0`, `depth ≤ 0`, any channel in
/// `n_rgb` is non-finite or `< 1`, or `sun_dir` is zero or at/below the
/// horizon.
pub fn caustic_irradiance_rgb(
    heights: &[f64],
    cell_size: f64,
    sun_dir: Vec3,
    depth: f64,
    n_rgb: [f64; 3],
) -> Result<SpectralCausticMap, OpticsError> {
    let n = float::round(float::sqrt(heights.len() as f64)) as usize;
    if n < 2 || n.checked_mul(n) != Some(heights.len()) {
        return Err(OpticsError::InvalidParameter("square height grid"));
    }
    caustic_irradiance_grid_rgb(heights, n, n, cell_size, sun_dir, depth, n_rgb)
}

/// Computes a dispersive RGB pool-floor caustic map for a rectangular
/// `width × height` water height field (row-major, `j * width + i`).
///
/// See [`caustic_irradiance_rgb`] for conventions and invariants.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] for invalid dimensions, non-finite
/// heights, non-positive spacing/depth, any `n_rgb[c] < 1`, or invalid sun
/// direction.
pub fn caustic_irradiance_grid_rgb(
    heights: &[f64],
    width: usize,
    height: usize,
    cell_size: f64,
    sun_dir: Vec3,
    depth: f64,
    n_rgb: [f64; 3],
) -> Result<SpectralCausticMap, OpticsError> {
    let mut out = SpectralCausticMap::default();
    let mut scratch = Vec::new();
    caustic_irradiance_grid_rgb_into(
        heights,
        width,
        height,
        cell_size,
        sun_dir,
        depth,
        n_rgb,
        &mut out,
        &mut scratch,
    )?;
    Ok(out)
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
fn ensure_f64_len(buf: &mut Vec<f64>, len: usize) {
    if buf.len() != len {
        buf.resize(len, 0.0);
    }
}

/// Computes a dispersive RGB pool-floor caustic map into caller-owned `out` and
/// `scratch` buffers with zero heap allocations once sized.
///
/// Traces each surface cell's finite-difference normal and sunlight geometry
/// once for all three spectral channels while preserving exact per-channel
/// accumulation order.
///
/// # Errors
/// [`OpticsError::InvalidParameter`] for invalid dimensions, non-finite
/// heights, non-positive spacing/depth, any `n_rgb[c] < 1`, or invalid sun
/// direction.
#[cfg_attr(target_arch = "wasm32", inline(never))]
#[allow(clippy::too_many_arguments)]
pub fn caustic_irradiance_grid_rgb_into(
    heights: &[f64],
    width: usize,
    height: usize,
    cell_size: f64,
    sun_dir: Vec3,
    depth: f64,
    n_rgb: [f64; 3],
    out: &mut SpectralCausticMap,
    scratch: &mut Vec<f64>,
) -> Result<(), OpticsError> {
    let (cell, depth, sun) = validate_grid_inputs(
        heights.len(),
        width,
        height,
        cell_size,
        sun_dir,
        depth,
        &n_rgb,
    )?;

    let count = heights.len();
    for ch in &mut out.channels {
        ensure_f64_len(ch, count);
    }
    let achromatic = n_rgb[0] == n_rgb[1] && n_rgb[1] == n_rgb[2];
    let needed = if achromatic { width * 8 } else { width * 24 };
    if scratch.len() < needed {
        ensure_f64_len(scratch, needed);
    }

    let [c0, c1, c2] = &mut out.channels;
    let mut chans: [&mut [f64]; 3] = [c0.as_mut_slice(), c1.as_mut_slice(), c2.as_mut_slice()];
    let n_ch = if achromatic { 1 } else { 3 };
    let mut summary = caustic_channels_multi_into(
        heights,
        width,
        height,
        cell,
        sun,
        depth,
        &n_rgb[..n_ch],
        &mut chans[..n_ch],
        &mut scratch[..needed],
    )?;
    if achromatic {
        c1[..count].copy_from_slice(&c0[..count]);
        c2[..count].copy_from_slice(&c0[..count]);
        summary.flat_irradiance = [summary.flat_irradiance[0]; 3];
        summary.incident_power = [summary.incident_power[0]; 3];
        summary.transmitted_power = [summary.transmitted_power[0]; 3];
    }

    out.width = width;
    out.height = height;
    out.cell_size = cell;
    out.refractive_indices = n_rgb;
    out.flat_irradiance = summary.flat_irradiance;
    out.incident_power = summary.incident_power;
    out.transmitted_power = summary.transmitted_power;
    Ok(())
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use core::f64::consts::TAU;

    use super::*;
    use crate::caustics::{
        caustic_irradiance, water_lens_focal_depth, water_lens_heights, WATER_REFRACTIVE_INDEX,
    };

    /// Total floor power equals Fresnel-transmitted power for R, G, and B
    /// channels independently on a wavy water surface under oblique sunlight.
    #[test]
    fn spectral_caustics_conserves_power_per_channel() {
        let n = 64;
        let cell = 0.015;
        let mut heights = vec![0.0_f64; n * n];
        for j in 0..n {
            let v = j as f64 / n as f64;
            for i in 0..n {
                let u = i as f64 / n as f64;
                heights[j * n + i] = 0.005 * float::sin(TAU * 3.0 * u) * float::cos(TAU * 2.0 * v)
                    + 0.003 * float::sin(TAU * 5.0 * (u + v));
            }
        }
        let sun = Vec3::new(0.28, 0.91, 0.30);
        let map = caustic_irradiance_rgb(&heights, cell, sun, 1.0, WATER_DISPERSION_RGB)
            .unwrap_or_else(|e| panic!("{e}"));

        let floors = map.total_floor_power_rgb();
        for (c, &floor_power) in floors.iter().enumerate() {
            let ratio = floor_power / map.transmitted_power[c];
            assert!(
                float::abs(ratio - 1.0) <= 1e-6,
                "channel {c} power ratio {ratio} deviated from 1.0"
            );
            assert!(
                float::abs(ratio - 1.0) <= 1e-11,
                "channel {c} should conserve power to machine precision, got ratio {ratio}"
            );
        }
        // Higher refractive index (blue) has slightly higher Fresnel reflection -> slightly lower transmitted power
        assert!(map.transmitted_power[0] > map.transmitted_power[1]);
        assert!(map.transmitted_power[1] > map.transmitted_power[2]);
    }

    /// Blue sunlight (`n_B = 1.340`) refracts more strongly than red
    /// (`n_R = 1.331`), focusing shallower below a `R = 0.25 m` spherical
    /// water bump both analytically (`f(n_R) - f(n_B) ≈ 0.020 m`) and in the
    /// full RGB caustic depth sweep.
    #[test]
    fn blue_focuses_shallower_than_red_in_water() {
        let radius = 0.25;
        let f_r = water_lens_focal_depth(radius, WATER_DISPERSION_RGB[0])
            .unwrap_or_else(|e| panic!("{e}"));
        let f_g = water_lens_focal_depth(radius, WATER_DISPERSION_RGB[1])
            .unwrap_or_else(|e| panic!("{e}"));
        let f_b = water_lens_focal_depth(radius, WATER_DISPERSION_RGB[2])
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(f_b < f_g && f_g < f_r, "expected f_B < f_G < f_R");
        let analytic_sep = f_r - f_b;
        assert!(
            (0.0195..=0.030).contains(&analytic_sep),
            "expected analytic focal separation ~0.020 m, got {analytic_sep:.6} m"
        );

        // Depth sweep over a spherical water lens confirms blue peaks shallower than red
        let n = 64;
        let cell = 0.008;
        let heights =
            water_lens_heights(n, n, cell, radius, 0.075).unwrap_or_else(|e| panic!("{e}"));
        let mut best_r = (0.0_f64, 0.0_f64);
        let mut best_b = (0.0_f64, 0.0_f64);
        for k in 0..=40 {
            let depth = 0.90 + k as f64 * 0.005;
            let map = caustic_irradiance_rgb(&heights, cell, Vec3::Y, depth, WATER_DISPERSION_RGB)
                .unwrap_or_else(|e| panic!("{e}"));
            let peaks = map.peak_ratio_rgb();
            if peaks[0] > best_r.1 {
                best_r = (depth, peaks[0]);
            }
            if peaks[2] > best_b.1 {
                best_b = (depth, peaks[2]);
            }
        }
        let measured_sep = best_r.0 - best_b.0;
        assert!(
            best_b.0 < best_r.0,
            "blue peak depth ({:.3} m) must be shallower than red ({:.3} m)",
            best_b.0,
            best_r.0
        );
        assert!(
            float::abs(measured_sep - 0.025) <= 0.005 + 1e-12,
            "measured focal separation {measured_sep:.6} m deviated from 0.025 ± 0.005 m (best_r={:.3}, best_b={:.3})",
            best_r.0,
            best_b.0
        );
    }

    /// Equal refractive indices `[n, n, n]` reproduce scalar `caustic_irradiance`
    /// identically across all three RGB channels.
    #[test]
    fn achromatic_spectral_matches_scalar_caustics() {
        let n = 32;
        let cell = 0.02;
        let heights = water_lens_heights(n, n, cell, 0.25, 0.07).unwrap_or_else(|e| panic!("{e}"));
        let sun = Vec3::new(0.15, 0.96, 0.20);
        let scalar = caustic_irradiance(&heights, cell, sun, 1.0, WATER_REFRACTIVE_INDEX)
            .unwrap_or_else(|e| panic!("{e}"));
        let spectral =
            caustic_irradiance_rgb(&heights, cell, sun, 1.0, [WATER_REFRACTIVE_INDEX; 3])
                .unwrap_or_else(|e| panic!("{e}"));

        for c in 0..3 {
            assert_eq!(spectral.channels[c], scalar.irradiance);
            assert_eq!(spectral.flat_irradiance[c], scalar.flat_irradiance);
            assert_eq!(spectral.incident_power[c], scalar.incident_power);
            assert_eq!(spectral.transmitted_power[c], scalar.transmitted_power);
        }
    }

    /// `water_dispersion_indices` maps `0.0` to achromatic green, `1.0` to
    /// `WATER_DISPERSION_RGB`, scales linearly for `> 1`, and rejects invalid inputs.
    #[test]
    fn water_dispersion_indices_scales_and_rejects_invalid() {
        let mono = water_dispersion_indices(0.0).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(mono, [WATER_DISPERSION_RGB[1]; 3]);

        let phys = water_dispersion_indices(1.0).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(phys, WATER_DISPERSION_RGB);

        let prism = water_dispersion_indices(3.0).unwrap_or_else(|e| panic!("{e}"));
        assert!(prism[0] < phys[0] && prism[1] == phys[1] && prism[2] > phys[2]);

        assert!(matches!(
            water_dispersion_indices(-0.1),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            water_dispersion_indices(f64::NAN),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            water_dispersion_indices(1000.0),
            Err(OpticsError::InvalidParameter(_))
        ));
    }

    /// `SpectralCausticMap` accessors and `caustic_irradiance_grid_rgb` handle
    /// rectangular grids, OOB queries, zero-flat fallback, and invalid arguments.
    #[test]
    fn spectral_caustic_map_accessors_and_error_validation() {
        let flat = vec![0.0_f64; 8 * 4];
        let rect =
            caustic_irradiance_grid_rgb(&flat, 8, 4, 0.02, Vec3::Y, 1.0, WATER_DISPERSION_RGB)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(rect.irradiance_at(8, 0), [0.0; 3]);
        assert_eq!(rect.irradiance_at(0, 4), [0.0; 3]);
        let r00 = rect.ratio_rgb(0, 0);
        let means = rect.mean_ratio_rgb();
        let peaks = rect.peak_ratio_rgb();
        for c in 0..3 {
            assert!(float::abs(r00[c] - 1.0) < 1e-12);
            assert!(float::abs(means[c] - 1.0) < 1e-12);
            assert!(float::abs(peaks[c] - 1.0) < 1e-12);
        }

        // Non-square grid rejected by caustic_irradiance_rgb
        assert!(matches!(
            caustic_irradiance_rgb(&flat, 0.02, Vec3::Y, 1.0, WATER_DISPERSION_RGB),
            Err(OpticsError::InvalidParameter(_))
        ));
        // Invalid refractive index, depth, cell size, and sun direction rejected
        assert!(matches!(
            caustic_irradiance_grid_rgb(&flat, 8, 4, 0.02, Vec3::Y, 1.0, [0.9, 1.335, 1.34]),
            Err(OpticsError::InvalidParameter(_))
        ));
        assert!(matches!(
            caustic_irradiance_grid_rgb(&flat, 8, 4, 0.02, Vec3::X, 1.0, WATER_DISPERSION_RGB),
            Err(OpticsError::InvalidParameter(_))
        ));

        let empty = SpectralCausticMap {
            width: 0,
            height: 0,
            cell_size: 0.01,
            refractive_indices: WATER_DISPERSION_RGB,
            channels: [Vec::new(), Vec::new(), Vec::new()],
            flat_irradiance: [0.0; 3],
            incident_power: [0.0; 3],
            transmitted_power: [0.0; 3],
        };
        assert_eq!(empty.ratio_rgb(0, 0), [0.0; 3]);
        assert_eq!(empty.mean_ratio_rgb(), [0.0; 3]);
        assert_eq!(empty.peak_ratio_rgb(), [0.0; 3]);
    }

    /// `caustic_irradiance_grid_rgb_into` reuses caller-owned buffers across
    /// dispersive, achromatic, and resized grids and matches the allocating
    /// `caustic_irradiance_grid_rgb` API bit-for-bit.
    #[test]
    fn caustic_irradiance_grid_rgb_into_reuses_buffers_and_matches_allocating_api() {
        let mut out = SpectralCausticMap::default();
        let mut scratch = Vec::new();
        let sun = Vec3::new(0.22, 0.94, -0.18);

        // 1. Dispersive 32x32 wavy grid matches allocating API bit-for-bit.
        let n = 32;
        let cell = 0.015;
        let heights = water_lens_heights(n, n, cell, 0.25, 0.07).unwrap_or_else(|e| panic!("{e}"));
        caustic_irradiance_grid_rgb_into(
            &heights,
            n,
            n,
            cell,
            sun,
            1.0,
            WATER_DISPERSION_RGB,
            &mut out,
            &mut scratch,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let expected =
            caustic_irradiance_grid_rgb(&heights, n, n, cell, sun, 1.0, WATER_DISPERSION_RGB)
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(out, expected);

        let cap_r = out.channels[0].capacity();
        let cap_scratch = scratch.capacity();

        // 2. Repeated dispersive call reuses existing capacities without reallocating.
        caustic_irradiance_grid_rgb_into(
            &heights,
            n,
            n,
            cell,
            sun,
            1.1,
            WATER_DISPERSION_RGB,
            &mut out,
            &mut scratch,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(out.channels[0].capacity(), cap_r);
        assert_eq!(scratch.capacity(), cap_scratch);

        // 3. Achromatic indices reuse buffers and copy channel 0 identically.
        let mono = [WATER_REFRACTIVE_INDEX; 3];
        caustic_irradiance_grid_rgb_into(
            &heights,
            n,
            n,
            cell,
            sun,
            1.0,
            mono,
            &mut out,
            &mut scratch,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let expected_mono = caustic_irradiance_grid_rgb(&heights, n, n, cell, sun, 1.0, mono)
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(out, expected_mono);

        // 4. Invalid arguments return InvalidParameter.
        assert!(matches!(
            caustic_irradiance_grid_rgb_into(
                &heights,
                n,
                n,
                cell,
                Vec3::X,
                1.0,
                WATER_DISPERSION_RGB,
                &mut out,
                &mut scratch,
            ),
            Err(OpticsError::InvalidParameter(_))
        ));
    }
}
