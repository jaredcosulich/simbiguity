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

/// Register-friendly hoisted rock stratigraphy table for hot stream-power loops.
struct StrataTable {
    uniform: Option<(u8, f64)>,
    top: [f64; 16],
    k: [f64; 16],
    code: [u8; 16],
    n_strata: usize,
    use_inline_table: bool,
    k_scale: f64,
}

impl StrataTable {
    fn from_layers(layers: &Layers, k_scale: f64) -> StrataTable {
        let strata = layers.strata();
        let uniform = if strata.len() == 1 {
            let l = &strata[0];
            Some((l.rock.code(), l.erodibility * k_scale))
        } else {
            None
        };
        let mut top = [f64::INFINITY; 16];
        let mut k = [0.0f64; 16];
        let mut code = [0u8; 16];
        let use_inline_table = uniform.is_none() && strata.len() <= 16;
        let n_strata = strata.len().min(16);
        if use_inline_table {
            for (idx, l) in strata.iter().enumerate() {
                top[idx] = l.top_elevation;
                k[idx] = l.erodibility * k_scale;
                code[idx] = l.rock.code();
            }
        }
        StrataTable {
            uniform,
            top,
            k,
            code,
            n_strata,
            use_inline_table,
            k_scale,
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn code_at(&self, h: f64, layers: &Layers) -> u8 {
        if let Some((c, _)) = self.uniform {
            c
        } else if self.use_inline_table {
            let mut c = self.code[self.n_strata - 1];
            for idx in 0..self.n_strata {
                if h <= self.top[idx] {
                    c = self.code[idx];
                    break;
                }
            }
            c
        } else {
            layers.at_elevation(h).0
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn lookup_at(&self, h: f64, layers: &Layers) -> (u8, f64, usize) {
        if let Some((c, k)) = self.uniform {
            (c, k, 0)
        } else if self.use_inline_table {
            let mut found = self.n_strata - 1;
            for idx in 0..self.n_strata {
                if h <= self.top[idx] {
                    found = idx;
                    break;
                }
            }
            (self.code[found], self.k[found], found)
        } else {
            let (c, layer) = layers.at_elevation(h);
            (c, layer.erodibility * self.k_scale, 0)
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn code_after_incision(
        &self,
        h_new: f64,
        prev_code: u8,
        prev_idx: usize,
        layers: &Layers,
    ) -> u8 {
        if self.uniform.is_some() {
            prev_code
        } else if self.use_inline_table {
            let lo_ok = prev_idx == 0 || h_new > self.top[prev_idx - 1];
            if lo_ok && h_new <= self.top[prev_idx] {
                prev_code
            } else {
                self.code_at(h_new, layers)
            }
        } else {
            layers.at_elevation(h_new).0
        }
    }
}

/// Specialized Braun–Willett implicit step for the canonical linear fluvial
/// law (`m = 0.5, n = 1.0`) with uniform uplift, preserving exact scalar
/// floating-point evaluation order.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn step_stream_power_linear_uniform(
    heights: &mut [f64],
    layer_index: &mut [u8],
    flow: &FlowWorkspace,
    layers: &Layers,
    table: &StrataTable,
    cell_size: f64,
    uniform_u: f64,
    dt_years: f64,
) {
    let stack = &flow.stack;
    let receiver = &flow.receiver;
    let receiver_dist = &flow.receiver_dist;
    let area_cells = &flow.area_cells;
    let u_dt = uniform_u * dt_years;

    for &i_u32 in stack {
        let i = i_u32 as usize;
        let r = receiver[i] as usize;
        let hi = heights[i];

        if r == i {
            layer_index[i] = table.code_at(hi, layers);
            continue;
        }

        let (code, k, stratum_idx) = table.lookup_at(hi, layers);
        let h0 = hi + u_dt;
        let hr = heights[r];

        if h0 <= hr || k <= 0.0 {
            heights[i] = h0;
            layer_index[i] = code;
            continue;
        }

        let d_ir = receiver_dist[i] * cell_size;
        let a_m = float::sqrt(area_cells[i]) * cell_size;
        let alpha = (k * a_m * dt_years) / d_ir;
        let h_new = (h0 + alpha * hr) / (1.0 + alpha);

        heights[i] = h_new;
        layer_index[i] = table.code_after_incision(h_new, code, stratum_idx, layers);
    }
}

/// General Braun–Willett implicit step supporting arbitrary `(m, n)` exponents
/// and optional spatially varying per-cell uplift.
#[allow(clippy::too_many_arguments)]
fn step_stream_power_general(
    heights: &mut [f64],
    layer_index: &mut [u8],
    flow: &FlowWorkspace,
    layers: &Layers,
    table: &StrataTable,
    cell_size: f64,
    params: &StreamPowerParams,
    uplift_field: Option<&[f64]>,
    dt_years: f64,
) {
    let cell_area = cell_size * cell_size;
    let m = params.m;
    let n_exp = params.n;
    let is_m_half = float::abs(m - 0.5) < 1e-12;
    let is_n_one = float::abs(n_exp - 1.0) < 1e-12;
    let cell_area_m = if is_m_half {
        cell_size
    } else {
        float::powf(cell_area, m)
    };

    let stack = &flow.stack;
    let receiver = &flow.receiver;
    let receiver_dist = &flow.receiver_dist;
    let area_cells = &flow.area_cells;

    for &i_u32 in stack {
        let i = i_u32 as usize;
        let r = receiver[i] as usize;
        let hi = heights[i];

        if r == i {
            layer_index[i] = table.code_at(hi, layers);
            continue;
        }

        let (code, k, stratum_idx) = table.lookup_at(hi, layers);
        let u_i = match uplift_field {
            Some(field) => field[i],
            None => params.uplift_rate,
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
        layer_index[i] = table.code_after_incision(h_new, code, stratum_idx, layers);
    }
}

/// Advances `heights` by `dt_years` using Braun & Willett's (2013) implicit
/// O(n) stream-power scheme over the routed drainage tree in `flow`.
///
/// Also writes each cell's exposed rock-layer code into `layer_index`.
/// Boundary cells (`flow.receiver[i] == i`) are held pinned at base level.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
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

    let table = StrataTable::from_layers(layers, params.erodibility_scale);

    #[cfg(not(target_arch = "wasm32"))]
    {
        let is_m_half = float::abs(params.m - 0.5) < 1e-12;
        let is_n_one = float::abs(params.n - 1.0) < 1e-12;
        if is_m_half && is_n_one && uplift_field.is_none() {
            step_stream_power_linear_uniform(
                heights,
                layer_index,
                flow,
                layers,
                &table,
                cell_size,
                params.uplift_rate,
                dt_years,
            );
            return;
        }
    }

    step_stream_power_general(
        heights,
        layer_index,
        flow,
        layers,
        &table,
        cell_size,
        params,
        uplift_field,
        dt_years,
    );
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
    use alloc::vec;
    use alloc::vec::Vec;

    use crate::layers::{RockKind, RockLayer};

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

    /// `StrataTable` matches `Layers::at_elevation` across uniform, small
    /// multi-stratum, and `> 16`-stratum fallback stacks, including when
    /// incision crosses a stratum boundary.
    #[test]
    fn strata_table_matches_layers_across_uniform_small_and_deep_stacks() {
        let mut many_strata = Vec::new();
        for idx in 0..18 {
            let kind = if idx % 2 == 0 {
                RockKind::Granite
            } else {
                RockKind::Soil
            };
            let top = if idx == 17 {
                f64::INFINITY
            } else {
                (idx as f64 + 1.0) * 10.0
            };
            many_strata.push(RockLayer::from_catalog(kind, top));
        }
        let stacks = [
            Layers::uniform(RockKind::Sandstone),
            Layers::sedimentary_stack(),
            Layers::new(many_strata).unwrap(),
        ];

        for layers in &stacks {
            let table = StrataTable::from_layers(layers, 1.5);
            for h in [0.0, 12.0, 55.0, 165.0, 400.0] {
                let (exp_code, exp_layer) = layers.at_elevation(h);
                assert_eq!(table.code_at(h, layers), exp_code);
                let (got_code, got_k, idx) = table.lookup_at(h, layers);
                assert_eq!(got_code, exp_code);
                assert_eq!(got_k.to_bits(), (exp_layer.erodibility * 1.5).to_bits());
                assert_eq!(
                    table.code_after_incision(h - 20.0, got_code, idx, layers),
                    layers.at_elevation(h - 20.0).0
                );
            }
        }
    }

    /// `step_stream_power_linear_uniform` produces bit-for-bit identical
    /// elevations and layer indices to `step_stream_power_general` on both
    /// uniform and stratified grids, and `step_stream_power` handles zero `dt`
    /// and spatially varying uplift fields.
    #[test]
    fn linear_uniform_fast_path_matches_general_solver_bit_for_bit() {
        let size = 9usize;
        let mut init = vec![0.0; size * size];
        for y in 1..(size - 1) {
            for x in 1..(size - 1) {
                let dx = x.min(size - 1 - x) as f64;
                let dy = y.min(size - 1 - y) as f64;
                init[y * size + x] = 35.0 * dx.min(dy);
            }
        }
        let mut ws = FlowWorkspace::new(size, size);
        ws.route_d8(&init);

        let params = StreamPowerParams::default();
        for layers in [
            Layers::uniform(RockKind::Sandstone),
            Layers::sedimentary_stack(),
        ] {
            let table = StrataTable::from_layers(&layers, params.erodibility_scale);
            let mut h_fast = init.clone();
            let mut l_fast = vec![0u8; size * size];
            step_stream_power_linear_uniform(
                &mut h_fast,
                &mut l_fast,
                &ws,
                &layers,
                &table,
                25.0,
                params.uplift_rate,
                5_000.0,
            );

            let mut h_gen = init.clone();
            let mut l_gen = vec![0u8; size * size];
            step_stream_power_general(
                &mut h_gen, &mut l_gen, &ws, &layers, &table, 25.0, &params, None, 5_000.0,
            );

            assert_eq!(h_fast, h_gen);
            assert_eq!(l_fast, l_gen);
        }

        // Zero dt is a no-op; custom uplift field routes through general solver.
        let layers = Layers::uniform(RockKind::Sandstone);
        let mut h_noop = init.clone();
        let mut l_noop = vec![0u8; size * size];
        step_stream_power(
            &mut h_noop,
            &mut l_noop,
            &ws,
            &layers,
            25.0,
            &params,
            None,
            0.0,
        );
        assert_eq!(h_noop, init);

        let uplift = vec![2.0e-3; size * size];
        let mut h_nl = init.clone();
        let mut l_nl = vec![0u8; size * size];
        let nl_params = StreamPowerParams {
            m: 0.4,
            n: 1.2,
            ..params
        };
        step_stream_power(
            &mut h_nl,
            &mut l_nl,
            &ws,
            &layers,
            25.0,
            &nl_params,
            Some(&uplift),
            1_000.0,
        );
        assert_ne!(h_nl, init);
    }
}
