//! Implicit O(n) stream-power river incision solver (Braun & Willett 2013)
//! for the detachment-limited landscape evolution equation:
//!
//! `∂h/∂t = U − K · A^m · S^n`
//!
//! Because cells are visited in downstream-to-upstream topological order
//! (`FlowWorkspace::stack`), each cell's receiver elevation `h_r^{t+Δt}` is
//! already known when solving for `h_i^{t+Δt}`. The implicit update is
//! unconditionally stable even for thousand-year time steps, has an exact O(1)
//! closed form for `n = 1`, and uses bracketed Newton–Raphson for general
//! `n > 0`.

use simbiguity_math::float;

use crate::flow::FlowWorkspace;
use crate::layers::Layers;

/// Parameters for the stream-power incision law `∂h/∂t = U − K · A^m · S^n`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StreamPowerParams {
    /// Drainage-area exponent `m` (dimensionless; default `0.5`).
    pub m: f64,
    /// Local-slope exponent `n` (dimensionless; default `1.0`, giving concavity
    /// ratio `m / n = 0.5`).
    pub n: f64,
    /// Uniform tectonic uplift rate `U` in `m/yr` (ignored when a per-cell
    /// uplift field is supplied).
    pub uplift_rate: f64,
    /// Dimensionless multiplier applied to catalog rock erodibility `K`
    /// (captures effective rainfall / climate factor; default `1.0`).
    pub erodibility_scale: f64,
}

impl Default for StreamPowerParams {
    fn default() -> StreamPowerParams {
        StreamPowerParams {
            m: 0.5,
            n: 1.0,
            uplift_rate: 1.0e-3,
            erodibility_scale: 1.0,
        }
    }
}

/// Advances `heights` by `dt_years` using Braun & Willett's (2013) implicit
/// O(n) stream-power scheme over the routed drainage tree in `flow`.
///
/// Also writes each cell's exposed rock-layer code into `layer_index`.
/// Boundary cells (`flow.receiver[i] == i`) are held pinned at base level.
#[allow(clippy::too_many_arguments)]
pub fn step_stream_power(
    heights: &mut [f64],
    layer_index: &mut [u8],
    flow: &FlowWorkspace,
    layers: &Layers,
    cell_size: f64,
    params: &StreamPowerParams,
    uplift_field: Option<&[f64]>,
    dt_years: f64,
) {
    if dt_years <= 0.0 {
        return;
    }

    let cell_area = cell_size * cell_size;
    let m = params.m;
    let n_exp = params.n;
    let is_m_half = float::abs(m - 0.5) < 1e-12;
    let is_n_one = float::abs(n_exp - 1.0) < 1e-12;
    let k_scale = params.erodibility_scale;
    let uniform_u = params.uplift_rate;

    // Precompute `cell_area^m` once so `A^m = area_cells^m * cell_area^m`.
    let cell_area_m = if is_m_half {
        cell_size
    } else {
        float::powf(cell_area, m)
    };

    // Fast path for single uniform rock stratum (avoids per-cell stratum loop).
    let uniform_layer = if layers.strata().len() == 1 {
        let l = &layers.strata()[0];
        Some((l.rock.code(), l.erodibility * k_scale))
    } else {
        None
    };

    let stack = &flow.stack;
    let receiver = &flow.receiver;
    let receiver_dist = &flow.receiver_dist;
    let area_cells = &flow.area_cells;

    for &i_u32 in stack {
        let i = i_u32 as usize;
        let r = receiver[i] as usize;

        if r == i {
            // Base-level boundary outlet: keep elevation fixed, update rock code.
            let code = match uniform_layer {
                Some((c, _)) => c,
                None => layers.at_elevation(heights[i]).0,
            };
            layer_index[i] = code;
            continue;
        }

        let hi = heights[i];
        let (code, k) = match uniform_layer {
            Some(pair) => pair,
            None => {
                let (c, layer) = layers.at_elevation(hi);
                (c, layer.erodibility * k_scale)
            }
        };

        let u_i = match uplift_field {
            Some(field) => field[i],
            None => uniform_u,
        };
        let h0 = hi + u_i * dt_years;
        let hr = heights[r];

        if h0 <= hr || k <= 0.0 {
            heights[i] = h0;
            layer_index[i] = code;
            continue;
        }

        let d_ir = receiver_dist[i] * cell_size;
        let a_m = if is_m_half {
            float::sqrt(area_cells[i]) * cell_area_m
        } else {
            float::powf(area_cells[i], m) * cell_area_m
        };

        let h_new = if is_n_one {
            let alpha = (k * a_m * dt_years) / d_ir;
            (h0 + alpha * hr) / (1.0 + alpha)
        } else {
            let coeff = k * a_m * dt_years / float::powf(d_ir, n_exp);
            solve_implicit_nonlinear(h0, hr, coeff, n_exp)
        };

        heights[i] = h_new;
        layer_index[i] = if uniform_layer.is_some() {
            code
        } else {
            layers.at_elevation(h_new).0
        };
    }
}

/// Solves `h - h0 + coeff * (h - hr)^n = 0` for `h ∈ [hr, h0]` using Newton–
/// Raphson safeguarded by the monotone bracket `[hr, h0]`.
fn solve_implicit_nonlinear(h0: f64, hr: f64, coeff: f64, n: f64) -> f64 {
    let mut lo = hr;
    let mut hi = h0;
    let mut h = 0.5 * (lo + hi);
    for _ in 0..16 {
        let diff = (h - hr).max(0.0);
        let diff_n = float::powf(diff, n);
        let f = (h - h0) + coeff * diff_n;
        if float::abs(f) <= 1e-12 * (1.0 + float::abs(h0)) {
            break;
        }
        if f > 0.0 {
            hi = h;
        } else {
            lo = h;
        }
        let df = 1.0
            + coeff
                * n
                * if diff > 1e-30 {
                    float::powf(diff, n - 1.0)
                } else {
                    0.0
                };
        let next = h - f / df;
        if next > lo && next < hi {
            h = next;
        } else {
            h = 0.5 * (lo + hi);
        }
    }
    h
}

/// Estimates the slope–area scaling exponent `θ_fit` (`S ∝ A^θ_fit`) by
/// ordinary least squares on `(ln A, ln S)` over interior fluvial cells whose
/// drainage area exceeds `min_area_cells` and whose slope is positive.
///
/// At detachment-limited steady state with `D = 0`, `θ_fit = −m / n` (e.g.
/// `−0.5` for `m = 0.5, n = 1.0`).
pub fn measure_slope_area_exponent(
    heights: &[f64],
    flow: &FlowWorkspace,
    cell_size: f64,
    min_area_cells: f64,
) -> f64 {
    let w = flow.width;
    let h = flow.height;
    let cell_area = cell_size * cell_size;

    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    let mut sum_xx = 0.0;
    let mut sum_xy = 0.0;
    let mut count = 0.0;

    for y in 1..h.saturating_sub(1) {
        for x in 1..w.saturating_sub(1) {
            let i = y * w + x;
            let r = flow.receiver[i] as usize;
            if r == i {
                continue;
            }
            let a_cells = flow.area_cells[i];
            if a_cells < min_area_cells {
                continue;
            }
            let d = flow.receiver_dist[i] * cell_size;
            let slope = (heights[i] - heights[r]) / d;
            if slope <= 1e-12 {
                continue;
            }
            let lx = float::ln(a_cells * cell_area);
            let ly = float::ln(slope);
            sum_x += lx;
            sum_y += ly;
            sum_xx += lx * lx;
            sum_xy += lx * ly;
            count += 1.0;
        }
    }

    if count < 2.0 {
        return 0.0;
    }
    let denom = count * sum_xx - sum_x * sum_x;
    if float::abs(denom) <= 1e-24 {
        return 0.0;
    }
    (count * sum_xy - sum_x * sum_y) / denom
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Safeguarded Newton–Raphson nonlinear stream-power solver converges
    /// inside `[hr, h0]` to machine residual across sublinear, linear,
    /// superlinear, stiff, and degenerate slope-exponent regimes.
    #[test]
    fn solve_implicit_nonlinear_converges_across_exponents_and_regimes() {
        let h_lin = solve_implicit_nonlinear(100.0, 20.0, 3.5, 1.0);
        let expected_lin = (100.0 + 3.5 * 20.0) / 4.5;
        assert!((h_lin - expected_lin).abs() < 1e-10);

        let cases = [
            (100.0, 20.0, 2.5, 0.5),
            (100.0, 20.0, 0.05, 1.5),
            (100.0, 20.0, 0.02, 2.0),
            (50.0, 10.0, 50.0, 0.5),
            (50.0, 10.0, 1.0e3, 2.0),
        ];
        for (h0, hr, coeff, n) in cases {
            let h = solve_implicit_nonlinear(h0, hr, coeff, n);
            assert!(h >= hr && h <= h0, "root {h} outside [{hr}, {h0}]");
            let residual = (h - h0) + coeff * float::powf((h - hr).max(0.0), n);
            assert!(
                float::abs(residual) < 1e-9 * (1.0 + float::abs(h0)),
                "residual {residual} too large for (h0={h0}, hr={hr}, coeff={coeff}, n={n})"
            );
        }

        assert!((solve_implicit_nonlinear(42.0, 10.0, 1e-12, 1.5) - 42.0).abs() < 1e-8);
        assert!((solve_implicit_nonlinear(10.0, 10.0, 5.0, 1.5) - 10.0).abs() < 1e-12);
    }
}
