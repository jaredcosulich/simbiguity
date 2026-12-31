//! Mass-conserving talus slumping (thermal erosion) toward each rock layer's
//! angle of repose, plus steepest-slope measurement.

use simbiguity_math::float;

use crate::layers::Layers;

/// Precomputed `tan(talus_angle)` and critical drop thresholds per rock stratum
/// so the inner talus sweep performs zero trigonometric calls and rejects
/// stable cells with a single `hi - min_nbr <= min_crit_card` check.
struct TalusReposeTable {
    uniform_tan: Option<f64>,
    stratum_tan: [f64; 16],
    stratum_top: [f64; 16],
    n_strata: usize,
    use_inline_table: bool,
    min_crit_card: f64,
}

impl TalusReposeTable {
    fn from_layers(layers: &Layers, cell_size: f64) -> TalusReposeTable {
        let strata = layers.strata();
        let uniform_tan = if strata.len() == 1 {
            Some(float::tan(strata[0].talus_angle))
        } else {
            None
        };
        let mut stratum_tan = [0.0f64; 16];
        let mut stratum_top = [f64::INFINITY; 16];
        let use_inline_table = uniform_tan.is_none() && strata.len() <= 16;
        let n_strata = strata.len().min(16);
        let mut min_tan = f64::INFINITY;
        for (idx, layer) in strata.iter().enumerate() {
            let t = float::tan(layer.talus_angle);
            if t < min_tan {
                min_tan = t;
            }
            if use_inline_table && idx < 16 {
                stratum_tan[idx] = t;
                stratum_top[idx] = layer.top_elevation;
            }
        }
        TalusReposeTable {
            uniform_tan,
            stratum_tan,
            stratum_top,
            n_strata,
            use_inline_table,
            min_crit_card: cell_size * min_tan,
        }
    }

    #[cfg_attr(not(target_arch = "wasm32"), inline(always))]
    fn tan_repose_at(&self, h: f64, layers: &Layers) -> f64 {
        if let Some(t) = self.uniform_tan {
            t
        } else if self.use_inline_table {
            let mut found = self.stratum_tan[self.n_strata - 1];
            for idx in 0..self.n_strata {
                if h <= self.stratum_top[idx] {
                    found = self.stratum_tan[idx];
                    break;
                }
            }
            found
        } else {
            float::tan(layers.at_elevation(h).1.talus_angle)
        }
    }
}

/// Applies accumulated `delta` over rows `dirty_y_min..=dirty_y_max` into
/// `heights` and resets those `delta` entries back to `0.0` for the next sweep.
fn apply_talus_deltas(
    width: usize,
    height: usize,
    pin_boundary: bool,
    dirty_y_min: usize,
    dirty_y_max: usize,
    heights: &mut [f64],
    delta: &mut [f64],
) {
    for y in dirty_y_min..=dirty_y_max {
        let row = y * width;
        if pin_boundary && (y == 0 || y + 1 == height) {
            delta[row..(row + width)].fill(0.0);
            continue;
        }
        if pin_boundary {
            delta[row] = 0.0;
            delta[row + width - 1] = 0.0;
            for x in 1..(width - 1) {
                let i = row + x;
                heights[i] += delta[i];
                delta[i] = 0.0;
            }
        } else {
            for x in 0..width {
                let i = row + x;
                heights[i] += delta[i];
                delta[i] = 0.0;
            }
        }
    }
}

/// Runs up to `iterations` talus-relaxation sweeps without computing the final
/// `max_slope_angle`, exiting early once a sweep moves no mass. Returns the
/// number of sweeps that moved material.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(crate) fn relax_talus_sweeps(
    width: usize,
    height: usize,
    cell_size: f64,
    layers: &Layers,
    rate: f64,
    iterations: usize,
    pin_boundary: bool,
    heights: &mut [f64],
    delta: &mut [f64],
) -> usize {
    if width < 3 || height < 3 || iterations == 0 || rate <= 0.0 {
        return 0;
    }

    let rate = rate.clamp(0.0, 0.5);
    let diag_dist = cell_size * core::f64::consts::SQRT_2;
    let repose = TalusReposeTable::from_layers(layers, cell_size);
    let min_crit_card = repose.min_crit_card;

    let mut delta_clean = false;
    let mut moved_sweeps = 0usize;
    let mut scan_y_min = 1usize;
    let mut scan_y_max = height - 2;

    for _ in 0..iterations {
        let mut any_moved = false;
        let mut dirty_y_min = height;
        let mut dirty_y_max = 0usize;

        for y in scan_y_min..=scan_y_max {
            let row = y * width;
            let above = &heights[(row - width)..row];
            let curr = &heights[row..(row + width)];
            let below = &heights[(row + width)..(row + 2 * width)];

            for x in 1..(width - 1) {
                let hi = curr[x];
                let a0 = above[x - 1];
                let a1 = above[x];
                let a2 = above[x + 1];
                let c0 = curr[x - 1];
                let c2 = curr[x + 1];
                let b0 = below[x - 1];
                let b1 = below[x];
                let b2 = below[x + 1];

                // Fast lower-bound reject: if even the steepest drop to any
                // neighbour cannot exceed the softest stratum's cardinal
                // critical drop, no neighbour can have positive excess.
                let min_nbr = a0.min(a1).min(a2).min(c0).min(c2).min(b0).min(b1).min(b2);
                if hi - min_nbr <= min_crit_card {
                    continue;
                }

                let tan_repose = repose.tan_repose_at(hi, layers);
                let crit_card = cell_size * tan_repose;
                let crit_diag = diag_dist * tan_repose;

                let e0 = (hi - a0) - crit_diag;
                let e1 = (hi - a1) - crit_card;
                let e2 = (hi - a2) - crit_diag;
                let e3 = (hi - c0) - crit_card;
                let e4 = (hi - c2) - crit_card;
                let e5 = (hi - b0) - crit_diag;
                let e6 = (hi - b1) - crit_card;
                let e7 = (hi - b2) - crit_diag;

                let max_excess = e0.max(e1).max(e2).max(e3).max(e4).max(e5).max(e6).max(e7);
                if max_excess <= 0.0 {
                    continue;
                }

                let excess = [e0, e1, e2, e3, e4, e5, e6, e7];
                let mut total_excess = 0.0;
                for &ex in &excess {
                    if ex > 0.0 {
                        total_excess += ex;
                    }
                }

                if total_excess > 1e-12 {
                    if !any_moved {
                        if !delta_clean {
                            delta.fill(0.0);
                        }
                        any_moved = true;
                    }
                    if y - 1 < dirty_y_min {
                        dirty_y_min = y - 1;
                    }
                    if y + 1 > dirty_y_max {
                        dirty_y_max = y + 1;
                    }
                    let i = row + x;
                    let moved = rate * max_excess;
                    delta[i] -= moved;
                    let scale = moved / total_excess;
                    let nbrs = [
                        i - width - 1,
                        i - width,
                        i - width + 1,
                        i - 1,
                        i + 1,
                        i + width - 1,
                        i + width,
                        i + width + 1,
                    ];
                    for k in 0..8 {
                        if excess[k] > 0.0 {
                            delta[nbrs[k]] += excess[k] * scale;
                        }
                    }
                }
            }
        }

        if !any_moved {
            break;
        }
        moved_sweeps += 1;

        apply_talus_deltas(
            width,
            height,
            pin_boundary,
            dirty_y_min,
            dirty_y_max,
            heights,
            delta,
        );
        delta_clean = true;
        // On the next sweep only rows within 1 cell of a modified row can
        // newly exceed the angle of repose.
        scan_y_min = dirty_y_min.saturating_sub(1).max(1);
        scan_y_max = (dirty_y_max + 1).min(height - 2);
    }

    moved_sweeps
}

/// Computes the maximum D8 steepest-descent slope angle (in radians) across
/// interior cells of `heights`.
pub fn max_slope_angle(width: usize, height: usize, cell_size: f64, heights: &[f64]) -> f64 {
    if width < 3 || height < 3 || cell_size <= 0.0 {
        return 0.0;
    }
    let inv_card = 1.0 / cell_size;
    let inv_diag = core::f64::consts::FRAC_1_SQRT_2 / cell_size;
    let mut max_s = 0.0f64;

    for y in 1..(height - 1) {
        let row = y * width;
        for x in 1..(width - 1) {
            let i = row + x;
            let hi = heights[i];
            let candidates = [
                (hi - heights[i - width - 1]) * inv_diag,
                (hi - heights[i - width]) * inv_card,
                (hi - heights[i - width + 1]) * inv_diag,
                (hi - heights[i - 1]) * inv_card,
                (hi - heights[i + 1]) * inv_card,
                (hi - heights[i + width - 1]) * inv_diag,
                (hi - heights[i + width]) * inv_card,
                (hi - heights[i + width + 1]) * inv_diag,
            ];
            for s in candidates {
                if s > max_s {
                    max_s = s;
                }
            }
        }
    }

    float::atan(max_s)
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use crate::layers::{RockKind, RockLayer};

    use super::*;

    /// `TalusReposeTable` matches `tan(layers.at_elevation(h).1.talus_angle)`
    /// across uniform 1-stratum, multi-stratum `<= 16`, and `> 16`-stratum
    /// fallback stacks.
    #[test]
    fn talus_repose_table_matches_layers_across_stack_sizes() {
        let uniform = Layers::uniform(RockKind::Soil);
        let t_uni = TalusReposeTable::from_layers(&uniform, 1.0);
        assert_eq!(
            t_uni.tan_repose_at(15.0, &uniform).to_bits(),
            float::tan(uniform.at_elevation(15.0).1.talus_angle).to_bits()
        );

        let sed = Layers::sedimentary_stack();
        let t_sed = TalusReposeTable::from_layers(&sed, 1.0);
        for h in [0.0, 25.0, 80.0, 300.0] {
            assert_eq!(
                t_sed.tan_repose_at(h, &sed).to_bits(),
                float::tan(sed.at_elevation(h).1.talus_angle).to_bits()
            );
        }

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
        let deep = Layers::new(many_strata).unwrap();
        let t_deep = TalusReposeTable::from_layers(&deep, 1.0);
        assert!(!t_deep.use_inline_table);
        for h in [5.0, 15.0, 165.0, 250.0] {
            assert_eq!(
                t_deep.tan_repose_at(h, &deep).to_bits(),
                float::tan(deep.at_elevation(h).1.talus_angle).to_bits()
            );
        }
    }

    /// `apply_talus_deltas` respects `pin_boundary` and zeroes every dirty row
    /// in `delta` so subsequent sweeps can skip full-grid zeroing.
    #[test]
    fn apply_talus_deltas_handles_pinned_and_unpinned_boundaries() {
        let mut h_pinned = vec![1.0; 9];
        let mut d_pinned = vec![0.5; 9];
        apply_talus_deltas(3, 3, true, 0, 2, &mut h_pinned, &mut d_pinned);
        assert_eq!(h_pinned[0], 1.0);
        assert_eq!(h_pinned[4], 1.5);
        assert!(d_pinned.iter().all(|&v| v == 0.0));

        let mut h_free = vec![1.0; 9];
        let mut d_free = vec![0.5; 9];
        apply_talus_deltas(3, 3, false, 0, 2, &mut h_free, &mut d_free);
        assert!(h_free.iter().all(|&v| (v - 1.5).abs() < 1e-12));
        assert!(d_free.iter().all(|&v| v == 0.0));
    }

    /// `relax_talus_sweeps` returns 0 on degenerate inputs or already-stable
    /// terrain, exits early as soon as a sweep moves no mass, and leaves
    /// `max_slope_angle` consistent with degenerate/steep inputs.
    #[test]
    fn relax_talus_sweeps_early_exits_and_handles_edge_cases() {
        let layers = Layers::uniform(RockKind::Soil);
        let mut small = vec![1.0; 4];
        let mut delta = vec![99.0; 4];
        assert_eq!(
            relax_talus_sweeps(2, 2, 1.0, &layers, 0.3, 5, true, &mut small, &mut delta),
            0
        );
        assert_eq!(max_slope_angle(2, 2, 1.0, &small), 0.0);

        let mut flat = vec![10.0; 25];
        let mut flat_d = vec![7.0; 25];
        assert_eq!(
            relax_talus_sweeps(5, 5, 1.0, &layers, 0.3, 10, true, &mut flat, &mut flat_d),
            0
        );
        assert_eq!(
            relax_talus_sweeps(5, 5, 1.0, &layers, 0.0, 10, true, &mut flat, &mut flat_d),
            0
        );
        assert_eq!(max_slope_angle(5, 5, 0.0, &flat), 0.0);

        let mut spike = vec![0.0; 25];
        spike[12] = 5.0;
        let mut d = vec![123.0; 25];
        let sweeps = relax_talus_sweeps(5, 5, 1.0, &layers, 0.4, 200, true, &mut spike, &mut d);
        assert!(
            sweeps > 0 && sweeps < 200,
            "expected early exit, got {sweeps}"
        );
        assert!(max_slope_angle(5, 5, 1.0, &spike) > 0.0);
    }
}
