//! Soil moisture diffusion (`simbiguity-moisture`) and alpine snow retention
//! (`simbiguity-snow`) helpers for the outdoor landscape demo.

use std::vec;
use std::vec::Vec;

use simbiguity_math::float::{exp, floor};
use simbiguity_math::Vec3;
use simbiguity_moisture::{
    evaporation_flux_m_per_s, AmbientAir, SheetMaterial, BOLTZMANN_K_SQUARED, DIFFUSIVITY_STEEPNESS,
};
use simbiguity_snow::{is_snow_temperature, slope_retention, RAIN_SNOW_THRESHOLD_C};

/// Resolution of the `simbiguity-moisture` porous soil capillary sheet (`32 × 32`).
const MOISTURE_GRID: usize = 32;

#[inline(never)]
pub(crate) fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

#[inline(never)]
pub(crate) fn bilerp_grid_f64(buf: &[f64], m: usize, gx: f64, gy: f64) -> f64 {
    let x0 = floor(gx) as usize;
    let y0 = floor(gy) as usize;
    let x1 = (x0 + 1).min(m - 1);
    let y1 = (y0 + 1).min(m - 1);
    let tx = gx - x0 as f64;
    let ty = gy - y0 as f64;
    let a = buf[y0 * m + x0] + (buf[y0 * m + x1] - buf[y0 * m + x0]) * tx;
    let b = buf[y1 * m + x0] + (buf[y1 * m + x1] - buf[y1 * m + x0]) * tx;
    a + (b - a) * ty
}

/// Steps Hall & Hoff exponential capillary Richards diffusion and Magnus–Tetens
/// evaporation calibrated by `simbiguity-moisture` (`SheetMaterial::porous`,
/// `AmbientAir`, `evaporation_flux_m_per_s`) over a `32 × 32` soil loam grid,
/// then upsamples to `n × n`.
#[inline(never)]
pub(crate) fn simulate_soil_moisture(
    heights: &[f64],
    flow: &[f32],
    n: usize,
    rain: f64,
    is_hills: bool,
) -> Vec<f32> {
    let m = MOISTURE_GRID;
    let mut out = vec![0.42f32; n * n];
    if !is_hills {
        let uniform = (0.18 + 0.65 * rain) as f32;
        out.fill(uniform);
        return out;
    }

    let cell_m = 2.0e-3;
    let thick_m = 0.5e-3;
    let theta_sat = 0.45;
    let Ok(mat) = SheetMaterial::porous(theta_sat, 0.35e-3, 0.40, thick_m) else {
        return out;
    };
    let rh = (0.35 + 0.55 * rain).clamp(0.20, 0.96);
    let Ok(air) = AmbientAir::new(14.0, rh) else {
        return out;
    };

    // Calibrated Hall & Hoff base diffusivity D0 = S^2 / (theta_sat^2 * K(B)^2)
    // and Magnus-Tetens pore evaporation rate from `simbiguity-moisture`.
    let d0 = (mat.sorptivity * mat.sorptivity) / (theta_sat * theta_sat * BOLTZMANN_K_SQUARED);
    let evap_rate = evaporation_flux_m_per_s(air) / mat.thickness;
    let dt = 1.5;
    let inv_dx2 = 1.0 / (cell_m * cell_m);

    let mut theta = vec![0.0f64; m * m];
    for my in 0..m {
        let sy = (my * (n - 1)) / (m - 1);
        for mx in 0..m {
            let sx = (mx * (n - 1)) / (m - 1);
            let si = sy * n + sx;
            let h = heights[si];
            let f = f64::from(flow[si]);
            // Low valleys (32..88 m) and drainage channels collect runoff;
            // exposed high ridges (> 130 m) stay dry.
            let basin = 1.0 - clamp01((h - 32.0) / 72.0);
            let recharge = (rain * (0.06 + 0.88 * basin + 0.75 * f) + 0.25 * f).clamp(0.0, 1.35);
            if recharge > 0.04 {
                theta[my * m + mx] = (theta_sat * recharge * 1.15).min(theta_sat);
            }
        }
    }

    let mut next = vec![0.0f64; m * m];
    for _ in 0..6 {
        for my in 0..m {
            let row = my * m;
            let ym = my.saturating_sub(1) * m;
            let yp = (my + 1).min(m - 1) * m;
            for mx in 0..m {
                let i = row + mx;
                let t = theta[i];
                let d_eff = d0 * exp(DIFFUSIVITY_STEEPNESS * clamp01(t / theta_sat));
                let alpha = (d_eff * dt * inv_dx2).min(0.20);
                let avg = 0.25
                    * (theta[row + mx.saturating_sub(1)]
                        + theta[row + (mx + 1).min(m - 1)]
                        + theta[ym + mx]
                        + theta[yp + mx]);
                let diffused = t + 4.0 * alpha * (avg - t);
                let sat = clamp01(diffused / theta_sat);
                next[i] = (diffused - evap_rate * sat * dt).max(0.0).min(theta_sat);
            }
        }
        core::mem::swap(&mut theta, &mut next);
    }

    let scale = (m - 1) as f64 / (n - 1) as f64;
    for iz in 0..n {
        let fy = iz as f64 * scale;
        for ix in 0..n {
            let cap_m = clamp01(bilerp_grid_f64(&theta, m, ix as f64 * scale, fy) / theta_sat);
            let si = iz * n + ix;
            let h = heights[si];
            let ridge_dry = clamp01((h - 118.0) / 58.0);
            let valley_pool = (1.0 - clamp01((h - 28.0) / 42.0)) * rain * rain;
            let combined = (0.20 + cap_m * 0.46 + valley_pool * 0.48 + f64::from(flow[si]) * 0.24
                - ridge_dry * (0.48 - 0.14 * rain))
                .clamp(0.04, 1.0);
            out[si] = combined as f32;
        }
    }
    out
}

/// Evaluates alpine snow cover fraction (`0..=1`) using `simbiguity-snow`'s
/// rain–snow temperature threshold (`+1 °C`) under a standard `6.5 °C/km`
/// lapse rate and `slope_retention` (shedding snow above `50°`).
pub fn snow_cover_at(elevation_m: f64, normal: Vec3) -> f32 {
    // Sea/valley-datum air temperature +2.15 °C → +1.0 °C freezing snow line
    // around 177 m, giving full snowpack above ~235 m on gentle slopes.
    let air_temp_c = 2.15 - 0.0065 * elevation_m;
    if !is_snow_temperature(air_temp_c) {
        return 0.0;
    }
    let retention = slope_retention(normal);
    if retention <= 0.0 {
        return 0.0;
    }
    let cold_t = ((RAIN_SNOW_THRESHOLD_C - air_temp_c) / 0.38).clamp(0.0, 1.0);
    (cold_t * retention) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Porous soil moisture pools higher in low drainage valleys than on high
    /// exposed ridges, increases after heavy rain, and stays uniform on flat worlds.
    #[test]
    fn simulate_soil_moisture_separates_wet_valley_and_dry_ridge() {
        let n = 16usize;
        let mut heights = vec![0.0; n * n];
        let mut flow = vec![0.0f32; n * n];
        for iz in 0..n {
            for ix in 0..n {
                // Left half: low valley floor with drainage; right half: high ridge.
                let ridge_t = ix as f64 / (n - 1) as f64;
                heights[iz * n + ix] = 28.0 + 150.0 * ridge_t;
                flow[iz * n + ix] = if ix <= 2 { 0.85 } else { 0.0 };
            }
        }
        let wet_rain = simulate_soil_moisture(&heights, &flow, n, 0.95, true);
        let dry_rain = simulate_soil_moisture(&heights, &flow, n, 0.10, true);
        let valley_idx = (n / 2) * n + 1;
        let ridge_idx = (n / 2) * n + (n - 1);

        assert!(wet_rain[valley_idx] > wet_rain[ridge_idx] + 0.35);
        assert!(wet_rain[valley_idx] > dry_rain[valley_idx] + 0.20);

        let flat = simulate_soil_moisture(&heights, &flow, n, 0.80, false);
        assert!(flat.iter().all(|&m| (m - flat[0]).abs() < 1e-6));
    }

    /// Snow accumulates above the lapse-rate freezing elevation on gentle slopes
    /// and sheds cleanly on vertical cliff faces and warm lowlands.
    #[test]
    fn snow_cover_at_follows_lapse_rate_and_sheds_steep_cliffs() {
        assert_eq!(snow_cover_at(50.0, Vec3::Y), 0.0);
        assert!(snow_cover_at(260.0, Vec3::Y) > 0.9);
        let cliff_normal = Vec3::new(0.96, 0.28, 0.0).normalize().unwrap();
        assert_eq!(snow_cover_at(260.0, cliff_normal), 0.0);
    }
}
