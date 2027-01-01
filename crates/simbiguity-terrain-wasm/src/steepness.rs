//! Channel steepness (`k_s = S · √A`) and steady-state reference (`U / K`)
//! readout calculation for eroded landscapes.

use simbiguity_core::Simulation;
use simbiguity_math::float;
use simbiguity_terrain::{EvolutionMode, LandscapeSim};

/// Minimum contributing area (in cells) included in the channel-steepness
/// readout average (`A >= 4` cells).
pub(crate) const CHANNEL_MIN_AREA_CELLS: f64 = 4.0;

/// Returns `true` when a cell's single-rock equilibrium elevations straddle a
/// hard-under-soft stratigraphic contact `z_c` (`h_eq_above <= z_c < h_eq_below`).
///
/// At such a contact the river is pinned on the lithologic step (Filippov
/// sliding mode) with an intermediate slope between the two strata's `U / K`
/// values rather than obeying either stratum's `k_s = U / K` alone.
fn is_contact_pinned(
    layers: &simbiguity_terrain::Layers,
    hr: f64,
    d_ir: f64,
    sqrt_a: f64,
    uplift: f64,
    k_scale: f64,
) -> bool {
    let strata = layers.strata();
    if strata.len() <= 1 || uplift <= 0.0 || k_scale <= 0.0 {
        return false;
    }
    let factor = (uplift * d_ir) / (k_scale * sqrt_a);
    for (below, above) in strata.iter().zip(strata.iter().skip(1)) {
        let z_c = below.top_elevation;
        let k_below = below.erodibility;
        let k_above = above.erodibility;
        if z_c.is_finite() && k_below > 0.0 && k_above > k_below {
            let h_eq_below = hr + factor / k_below;
            let h_eq_above = hr + factor / k_above;
            if h_eq_above <= z_c && z_c < h_eq_below {
                return true;
            }
        }
    }
    false
}

/// Computes `(k_s, u_over_k, contact_pinned)` for a single interior cell `i`,
/// returning `None` when `i` is an outlet, has drainage area below
/// `min_area_cells`, or lacks a positive downstream slope.
#[allow(clippy::too_many_arguments)]
fn channel_cell_sample(
    heights: &[f64],
    receiver: &[u32],
    receiver_dist: &[f64],
    area_cells: &[f64],
    layers: &simbiguity_terrain::Layers,
    cell_size: f64,
    uplift: f64,
    k_scale: f64,
    min_area_cells: f64,
    i: usize,
) -> Option<(f64, f64, bool)> {
    let r = *receiver.get(i)? as usize;
    if r == i {
        return None;
    }
    let a_cells = *area_cells.get(i)?;
    if a_cells < min_area_cells {
        return None;
    }
    let d_ir = *receiver_dist.get(i)? * cell_size;
    if d_ir <= 0.0 {
        return None;
    }
    let hi = *heights.get(i)?;
    let hr = *heights.get(r)?;
    let slope = (hi - hr) / d_ir;
    if slope <= 1e-12 {
        return None;
    }
    let sqrt_a = float::sqrt(a_cells) * cell_size;
    let ks = slope * sqrt_a;

    let (_, layer) = layers.at_elevation(hi);
    let k_eff = layer.erodibility * k_scale;
    let u_over_k = if k_eff > 0.0 { uplift / k_eff } else { 0.0 };
    let pinned = is_contact_pinned(layers, hr, d_ir, sqrt_a, uplift, k_scale);
    Some((ks, u_over_k, pinned))
}

/// Computes `(mean_ks, mean_u_over_k)` in metres across interior fluvial cells
/// with drainage area `A >= min_area_cells` cells.
///
/// For each included cell `i` draining to `r != i` with positive local slope
/// `S = (h_i - h_r) / d_ir`, `k_s = S · √A` and the steady-state target for
/// the cell's exposed rock layer and uplift rate is `U / (K(h_i) · k_scale)`.
/// Cells pinned on a hard-under-soft stratigraphic contact are excluded when
/// single-stratum channel cells are available. Returns `(0.0, 0.0)` in storm
/// mode or when no qualifying channel cells exist.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn compute_channel_steepness(sim: &LandscapeSim, min_area_cells: f64) -> (f64, f64) {
    let params = sim.params();
    if params.mode == EvolutionMode::Storm {
        return (0.0, 0.0);
    }

    let st = sim.state();
    let flow = sim.flow_workspace();
    let layers = sim.layers();
    let w = st.width;
    let h = st.height;
    let cell_size = st.cell_size;
    let uplift = params.stream_power.uplift_rate;
    let k_scale = params.stream_power.erodibility_scale;

    let mut sum_ks = 0.0;
    let mut sum_u_over_k = 0.0;
    let mut count = 0usize;
    let mut all_ks = 0.0;
    let mut all_u_over_k = 0.0;
    let mut all_count = 0usize;

    for y in 1..h.saturating_sub(1) {
        let row = y * w;
        for x in 1..w.saturating_sub(1) {
            let i = row + x;
            if let Some((ks, u_over_k, pinned)) = channel_cell_sample(
                &st.heights,
                &flow.receiver,
                &flow.receiver_dist,
                &flow.area_cells,
                layers,
                cell_size,
                uplift,
                k_scale,
                min_area_cells,
                i,
            ) {
                all_ks += ks;
                all_u_over_k += u_over_k;
                all_count += 1;
                if !pinned {
                    sum_ks += ks;
                    sum_u_over_k += u_over_k;
                    count += 1;
                }
            }
        }
    }

    if count > 0 {
        let inv = 1.0 / count as f64;
        return (sum_ks * inv, sum_u_over_k * inv);
    }
    if all_count > 0 {
        let inv = 1.0 / all_count as f64;
        return (all_ks * inv, all_u_over_k * inv);
    }
    (0.0, 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_terrain::{LandscapeParams, LandscapePreset, Layers, RockKind};

    /// Storm-mode landscapes do not evolve under stream power, so channel
    /// steepness and reference `U/K` both return `(0.0, 0.0)`.
    #[test]
    fn storm_mode_returns_zero_channel_steepness() {
        let mut sim = LandscapeSim::preset(LandscapePreset::StormSlope, 24, 9).unwrap();
        sim.step_storm(5.0);
        sim.refresh_masks();
        assert_eq!(
            compute_channel_steepness(&sim, CHANNEL_MIN_AREA_CELLS),
            (0.0, 0.0)
        );
    }

    /// A flat landscape with zero relief has no positively sloped channel
    /// cells, so `compute_channel_steepness` cleanly returns `(0.0, 0.0)`.
    #[test]
    fn flat_landscape_returns_zero_channel_steepness() {
        let heights = vec![0.0; 16 * 16];
        let mut sim = LandscapeSim::from_heights(
            16,
            16,
            50.0,
            heights,
            Layers::uniform(RockKind::Sandstone),
            LandscapeParams::default(),
            1,
        )
        .unwrap();
        sim.refresh_masks();
        assert_eq!(
            compute_channel_steepness(&sim, CHANNEL_MIN_AREA_CELLS),
            (0.0, 0.0)
        );
    }

    /// `channel_cell_sample` filters out outlets, low-area cells, and flat/
    /// non-positive slopes, and returns exact `(S·√A, U/(K·k_scale))` for a
    /// qualifying fluvial cell.
    #[test]
    fn channel_cell_sample_filters_and_computes_exact_ks_and_u_over_k() {
        let layers = Layers::uniform(RockKind::Sandstone);
        let k = RockKind::Sandstone.erodibility();
        let uplift = 1.0e-3;
        let k_scale = 2.0;
        let cell_size = 100.0;

        // Outlet (r == i) is skipped.
        assert_eq!(
            channel_cell_sample(
                &[10.0, 0.0],
                &[0, 1],
                &[0.0, 1.0],
                &[9.0, 9.0],
                &layers,
                cell_size,
                uplift,
                k_scale,
                4.0,
                0,
            ),
            None
        );
        // Area below threshold is skipped.
        assert_eq!(
            channel_cell_sample(
                &[10.0, 0.0],
                &[1, 1],
                &[1.0, 0.0],
                &[3.0, 9.0],
                &layers,
                cell_size,
                uplift,
                k_scale,
                4.0,
                0,
            ),
            None
        );
        // Non-positive slope is skipped.
        assert_eq!(
            channel_cell_sample(
                &[10.0, 10.0],
                &[1, 1],
                &[1.0, 0.0],
                &[9.0, 9.0],
                &layers,
                cell_size,
                uplift,
                k_scale,
                4.0,
                0,
            ),
            None
        );
        // Valid cell: slope = 15/100 = 0.15, sqrt(A) = sqrt(9)*100 = 300 -> k_s = 45 m.
        let (ks, u_over_k, pinned) = channel_cell_sample(
            &[15.0, 0.0],
            &[1, 1],
            &[1.0, 0.0],
            &[9.0, 9.0],
            &layers,
            cell_size,
            uplift,
            k_scale,
            4.0,
            0,
        )
        .unwrap();
        assert!((ks - 45.0).abs() < 1e-12);
        assert!((u_over_k - uplift / (k * k_scale)).abs() < 1e-12);
        assert!(!pinned);
    }

    /// `is_contact_pinned` identifies cells whose single-stratum equilibria
    /// bracket a hard-under-soft stratigraphic contact (such as the 40 m
    /// Granite/Limestone boundary in `Layers::sedimentary_stack`) and returns
    /// `false` on uniform rock or strictly interior strata.
    #[test]
    fn contact_pinning_detects_hard_under_soft_boundary_only() {
        let uniform = Layers::uniform(RockKind::Sandstone);
        assert!(!is_contact_pinned(
            &uniform, 35.0, 100.0, 200.0, 1.4e-4, 3.2
        ));

        let stack = Layers::sedimentary_stack();
        // Granite U/K = 29.17 m, Limestone U/K = 7.29 m, d/sqrt(A) = 0.5 ->
        // dh_granite = 14.58 m, dh_limestone = 3.65 m.
        // At hr = 30 m: h_eq_above = 33.65 <= 40 < h_eq_below = 44.58 -> pinned!
        assert!(is_contact_pinned(&stack, 30.0, 100.0, 200.0, 1.4e-4, 3.2));
        // At hr = 10 m: h_eq_below = 24.58 < 40 -> strictly inside Granite.
        assert!(!is_contact_pinned(&stack, 10.0, 100.0, 200.0, 1.4e-4, 3.2));
        // At hr = 45 m: h_eq_above = 48.65 > 40 -> strictly inside Limestone.
        assert!(!is_contact_pinned(&stack, 45.0, 100.0, 200.0, 1.4e-4, 3.2));
    }

    /// A uniform-sandstone geological landscape evolved to steady state with
    /// diffusion and talus disabled reports `k_s` matching exact `U / K`.
    #[test]
    fn uniform_steady_state_landscape_matches_exact_u_over_k() {
        let mut sim = LandscapeSim::new(24, 24, 50.0, 7).unwrap();
        {
            let p = sim.params_mut();
            p.stream_power.m = 0.5;
            p.stream_power.n = 1.0;
            p.stream_power.uplift_rate = 1.0e-3;
            p.stream_power.erodibility_scale = 1.0;
            p.diffusivity = 0.0;
            p.talus_enabled = false;
        }
        sim.erode_years(20_000_000.0, 400);
        sim.refresh_masks();

        let (ks, u_over_k) = compute_channel_steepness(&sim, CHANNEL_MIN_AREA_CELLS);
        let expected = 1.0e-3 / RockKind::Sandstone.erodibility();
        assert!((u_over_k - expected).abs() / expected < 1e-12);
        assert!(
            (ks - u_over_k).abs() / u_over_k < 1e-4,
            "expected k_s ≈ {u_over_k:.4} m, got {ks:.4} m"
        );
    }
}
