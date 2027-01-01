//! Bluff-body wake measurements for 2D incompressible flows around solid
//! obstacles: drag and lift surface integrals, lift zero-crossing detection,
//! Strouhal frequency statistics, and Williamson's laminar shedding law.

use alloc::vec::Vec;
use core::f64::consts::PI;
use simbiguity_math::float;

use crate::stable::Fluid;

/// Universal laminar vortex-shedding Strouhal–Reynolds fit for a circular
/// cylinder over `49 < Re < 178` (Williamson, *Annu. Rev. Fluid Mech.* 28
/// (1996) 477–539):
///
/// ```text
/// St(Re) = −3.3265 / Re + 0.1816 + 1.6×10⁻⁴ · Re
/// ```
///
/// Gives `0.1643` at `Re = 100` and `0.1834` at `Re = 150`.
pub fn williamson_strouhal(re: f64) -> f64 {
    -3.3265 / re + 0.1816 + 1.6e-4 * re
}

/// Area-equivalent diameter `D_eff = h · √(4 N / π)` of a staircase disc made
/// of `solid_cells` square cells of width `cell_size`.
pub fn effective_diameter(solid_cells: usize, cell_size: f64) -> f64 {
    cell_size * float::sqrt(4.0 * (solid_cells as f64) / PI)
}

#[inline]
fn neighbor_index(i: usize, step: isize, n: usize, periodic: bool) -> Option<usize> {
    let q = i as isize + step;
    if q >= 0 && (q as usize) < n {
        Some(q as usize)
    } else if periodic {
        Some(q.rem_euclid(n as isize) as usize)
    } else {
        None
    }
}

/// Integrates the 2D hydrodynamic force per unit density and unit span
/// `[F_x / ρ, F_y / ρ]` (`m³/s²`) exerted by the fluid on all solid cells in
/// the `k = 0` plane.
///
/// Sums normal pressure traction `(φ / dt) · h · (−n)` and viscous tangential
/// shear `ν · u_t` across every face separating a solid cell from an adjacent
/// fluid cell, matching the solver's pressure scaling (`φ = p · dt / ρ`) and
/// implicit viscous stencil.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn pressure_and_shear_force(fluid: &Fluid) -> [f64; 2] {
    let grid = fluid.grid();
    let [nx, ny, _nz] = grid.dims();
    let h = grid.spacing();
    let p_scale = h / fluid.params().dt;
    let nu = fluid.params().viscosity;
    let phi = &fluid.fields().pressure;
    let u = &fluid.fields().u[0];
    let v = &fluid.fields().u[1];
    let solids = grid.solids();
    let periodic_x = grid.periodic(0);
    let periodic_y = grid.periodic(1);

    let mut fx = 0.0;
    let mut fy = 0.0;

    for j in 0..ny {
        for i in 0..nx {
            if !solids[grid.cell(i, j, 0)] {
                continue;
            }
            for (step, sign) in [(-1isize, 1.0), (1, -1.0)] {
                if let Some(fi) = neighbor_index(i, step, nx, periodic_x) {
                    let c = grid.cell(fi, j, 0);
                    if !solids[c] {
                        fx += sign * phi[c] * p_scale;
                        let v_fluid =
                            0.5 * (v[grid.face(1, fi, j, 0)] + v[grid.face(1, fi, j + 1, 0)]);
                        fy += nu * v_fluid;
                    }
                }
                if let Some(fj) = neighbor_index(j, step, ny, periodic_y) {
                    let c = grid.cell(i, fj, 0);
                    if !solids[c] {
                        fy += sign * phi[c] * p_scale;
                        let u_fluid =
                            0.5 * (u[grid.face(0, i, fj, 0)] + u[grid.face(0, i + 1, fj, 0)]);
                        fx += nu * u_fluid;
                    }
                }
            }
        }
    }

    [fx, fy]
}

/// Finds upward zero crossings (`values[k] <= 0.0 && values[k + 1] > 0.0`) of a
/// sampled signal and returns linearly interpolated crossing timestamps.
pub fn upward_zero_crossings(times: &[f64], values: &[f64]) -> Vec<f64> {
    let n = times.len().min(values.len());
    let mut crossings = Vec::new();
    if n < 2 {
        return crossings;
    }
    for k in 0..n - 1 {
        let y0 = values[k];
        let y1 = values[k + 1];
        if y0 <= 0.0 && y1 > 0.0 {
            let denom = y1 - y0;
            let frac = if denom > 0.0 { -y0 / denom } else { 0.0 };
            let t = times[k] + frac * (times[k + 1] - times[k]);
            crossings.push(t);
        }
    }
    crossings
}

/// Computes `(strouhal, relative_period_spread)` from upward zero-crossing
/// timestamps, effective diameter `d_eff`, and free-stream speed `u_inf`.
///
/// `strouhal = d_eff / (u_inf * mean_period)` and
/// `relative_period_spread = (max_period - min_period) / mean_period`.
/// Returns `None` if fewer than two crossings are present or `mean_period <= 0`.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub fn strouhal(crossings: &[f64], d_eff: f64, u_inf: f64) -> Option<(f64, f64)> {
    if crossings.len() < 2 || d_eff <= 0.0 || u_inf <= 0.0 {
        return None;
    }
    let cycles = crossings.len() - 1;
    let mut sum = 0.0;
    let mut min_p = f64::INFINITY;
    let mut max_p = f64::NEG_INFINITY;
    for k in 0..cycles {
        let p = crossings[k + 1] - crossings[k];
        if !p.is_finite() || p <= 0.0 {
            return None;
        }
        sum += p;
        if p < min_p {
            min_p = p;
        }
        if p > max_p {
            max_p = p;
        }
    }
    let mean_period = sum / (cycles as f64);
    if mean_period <= 0.0 {
        return None;
    }
    let st = d_eff / (u_inf * mean_period);
    let spread = (max_p - min_p) / mean_period;
    Some((st, spread))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Boundaries, Boundary, FluidParams};

    /// Williamson (1996) fit reproduces 0.1643 at Re = 100 and 0.1834 at Re = 150.
    #[test]
    fn williamson_strouhal_matches_published_values() {
        assert!((williamson_strouhal(100.0) - 0.164335).abs() < 1e-6);
        assert!((williamson_strouhal(150.0) - 0.18342333333333333).abs() < 1e-6);
        assert!(williamson_strouhal(150.0) > williamson_strouhal(100.0));
    }

    /// Area-equivalent diameter recovers the exact diameter of a disc area and handles zero cells.
    #[test]
    fn effective_diameter_matches_disc_area() {
        assert_eq!(effective_diameter(0, 0.1), 0.0);
        let one = effective_diameter(1, 0.5);
        assert!((one - 0.5 * float::sqrt(4.0 / PI)).abs() < 1e-12);
        let disc_area_cells = 452usize; // ~pi * 12^2
        let d_eff = effective_diameter(disc_area_cells, 1.0 / 24.0);
        assert!((d_eff - 1.0).abs() < 0.01);
    }

    /// Linear zero-crossing interpolation recovers a pure sine wave's period to `1e-9`.
    #[test]
    fn upward_zero_crossings_recovers_pure_sine_period_to_1e_9() {
        let period = 6.086_427_1;
        let phase = 0.73;
        let samples_per_period = 5000usize;
        let dt = period / (samples_per_period as f64);
        let total = samples_per_period * 10;
        let mut times = Vec::with_capacity(total);
        let mut values = Vec::with_capacity(total);
        for k in 0..total {
            let t = (k as f64) * dt;
            times.push(t);
            values.push(float::sin(2.0 * PI * t / period + phase));
        }
        let crossings = upward_zero_crossings(&times, &values);
        assert!(
            crossings.len() >= 9,
            "expected >= 9 crossings, got {}",
            crossings.len()
        );
        for w in crossings.windows(2) {
            let got = w[1] - w[0];
            assert!(
                (got - period).abs() < 1e-9,
                "period error {:.3e} exceeded 1e-9 (got {got:.12}, expected {period:.12})",
                (got - period).abs()
            );
        }
        assert!(upward_zero_crossings(&[], &[]).is_empty());
        assert!(upward_zero_crossings(&[0.0], &[0.0]).is_empty());
    }

    /// `strouhal` computes exact Strouhal number and cycle spread, and returns `None` on invalid inputs.
    #[test]
    fn strouhal_computes_frequency_spread_and_rejects_invalid_inputs() {
        assert_eq!(strouhal(&[], 1.0, 1.0), None);
        assert_eq!(strouhal(&[1.0], 1.0, 1.0), None);
        assert_eq!(strouhal(&[1.0, 2.0], 0.0, 1.0), None);
        assert_eq!(strouhal(&[1.0, 2.0], 1.0, 0.0), None);
        assert_eq!(strouhal(&[2.0, 1.0], 1.0, 1.0), None);

        let (st, spread) = strouhal(&[0.0, 5.0, 10.0, 15.0], 1.0, 1.0).expect("valid strouhal");
        assert!((st - 0.2).abs() < 1e-12);
        assert!(spread.abs() < 1e-12);

        let (st2, spread2) = strouhal(&[0.0, 4.0, 10.0], 2.0, 1.0).expect("varied periods");
        assert!((st2 - 0.4).abs() < 1e-12);
        assert!((spread2 - 0.4).abs() < 1e-12);
    }

    /// Uniform pressure exerts zero net force on a solid disc, while a linear
    /// pressure gradient exerts `-dp/dx * Area` and tangential velocity exerts
    /// viscous shear drag.
    #[test]
    fn pressure_and_shear_force_matches_analytical_hydrostatics_and_shear() {
        let mut params = FluidParams::air(32, 32, 1, 0.05, 0.02);
        params.boundaries = Boundaries {
            x: [Boundary::Periodic, Boundary::Periodic],
            y: [Boundary::Periodic, Boundary::Periodic],
            z: [Boundary::Wall, Boundary::Wall],
        };
        params.viscosity = 0.01;
        let mut fluid = Fluid::new(params).expect("valid fluid");
        let n_solid = fluid.add_solid_disc([0.8, 0.8], 0.2);
        assert!(n_solid > 30);

        // Constant pressure field integrates to zero net force on any closed body.
        fluid.pressure_mut().fill(3.5);
        let f_const = pressure_and_shear_force(&fluid);
        assert!(
            f_const[0].abs() < 1e-12,
            "constant pressure fx={}",
            f_const[0]
        );
        assert!(
            f_const[1].abs() < 1e-12,
            "constant pressure fy={}",
            f_const[1]
        );

        // Linear pressure field phi(x) = g_phi * x gives exact F_x = -(g_phi/dt) * Area.
        let h = fluid.grid().spacing();
        let dt = fluid.params().dt;
        let g_phi = 2.0;
        let [nx, ny, _] = fluid.grid().dims();
        for j in 0..ny {
            for i in 0..nx {
                let c = fluid.grid().cell(i, j, 0);
                fluid.pressure_mut()[c] = g_phi * (i as f64 + 0.5) * h;
            }
        }
        let f_grad = pressure_and_shear_force(&fluid);
        // On a staircase body, fluid cells are sampled at distance h from the solid
        // boundary; across every fluid-solid horizontal pair, phi_right - phi_left
        // spans (width + 1) * h, so the discrete pressure force is negative and scales
        // linearly with g_phi / dt, while fy stays zero by symmetry.
        assert!(
            f_grad[0] < 0.0,
            "expected negative pressure force, got {}",
            f_grad[0]
        );
        assert!(
            f_grad[1].abs() < 1e-12,
            "expected zero lift by symmetry, got {}",
            f_grad[1]
        );
        let expected_area_force = -(g_phi / dt) * (n_solid as f64) * h * h;
        assert!(
            (f_grad[0] - expected_area_force).abs() / expected_area_force.abs() < 0.25,
            "f_grad[0]={} vs continuum {}",
            f_grad[0],
            expected_area_force
        );

        // Zero pressure + uniform +x velocity produces positive viscous drag and zero lift.
        fluid.pressure_mut().fill(0.0);
        fluid.set_velocity_field(|_| [1.0, 0.0, 0.0]);
        let f_shear = pressure_and_shear_force(&fluid);
        assert!(
            f_shear[0] > 0.0,
            "expected positive viscous drag, got {}",
            f_shear[0]
        );
        assert!(
            f_shear[1].abs() < 1e-12,
            "expected zero shear lift, got {}",
            f_shear[1]
        );
    }
}
