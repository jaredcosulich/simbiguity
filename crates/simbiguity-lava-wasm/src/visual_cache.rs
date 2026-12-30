//! Exact per-cell visual input change detection and dirty-rectangle mapping
//! for incremental lava mesh, clipmap, texture, and point-light updates.

use std::vec;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_lava::LavaFlow;

use crate::blackbody::BB_MIN_K;
use crate::presets::{CELL_SIZE_M, GRID_N, HORIZ_SCALE};

/// Minimum core temperature (K) that influences the dynamic volcanic point light.
const LIGHT_HOT_MIN_K: f64 = 900.0;

struct FlowVisualSnapshot {
    thickness: Vec<f64>,
    eff_temp: Vec<f64>,
    crust: Vec<f64>,
    any_hot: bool,
    any_light_hot: bool,
}

impl FlowVisualSnapshot {
    fn capture(flow: &LavaFlow) -> Self {
        let st = flow.state();
        let any_hot = st.temperature().iter().any(|&t| t > BB_MIN_K);
        let any_light_hot = st.temperature().iter().any(|&t| t > LIGHT_HOT_MIN_K);
        let eff_temp = if any_hot {
            st.temperature().to_vec()
        } else {
            vec![0.0; st.temperature().len()]
        };
        Self {
            thickness: st.thickness().to_vec(),
            eff_temp,
            crust: st.crust().to_vec(),
            any_hot,
            any_light_hot,
        }
    }
}

/// Summary of which visual-input grid cells changed across primary and
/// optional secondary lava flows on the latest simulation step.
pub(crate) struct VisualDiff {
    pub(crate) thickness_changed: bool,
    pub(crate) h_bounds: (usize, usize, usize, usize),
    pub(crate) tex_changed: bool,
    pub(crate) t_bounds: (usize, usize, usize, usize),
    pub(crate) glow_hot_active: bool,
    pub(crate) light_hot_active: bool,
}

impl VisualDiff {
    /// Converts inclusive thickness dirty-grid bounds `(min_ix, max_ix, min_iz, max_iz)`
    /// into render-space `(min_x, min_z, max_x, max_z)` expanded by one bilinear
    /// cell half-width so every clipmap stencil touching a changed cell is covered.
    pub(crate) fn render_dirty_rect(&self) -> (f64, f64, f64, f64) {
        let (min_ix, max_ix, min_iz, max_iz) = self.h_bounds;
        let domain = (GRID_N as f64) * CELL_SIZE_M;
        let half = 0.5 * domain;
        let wx_lo = if min_ix == 0 {
            0.0
        } else {
            ((min_ix as f64 - 0.5) * CELL_SIZE_M).max(0.0)
        };
        let wx_hi = if max_ix + 1 >= GRID_N {
            domain
        } else {
            ((max_ix as f64 + 1.5) * CELL_SIZE_M).min(domain)
        };
        let wz_lo = if min_iz == 0 {
            0.0
        } else {
            ((min_iz as f64 - 0.5) * CELL_SIZE_M).max(0.0)
        };
        let wz_hi = if max_iz + 1 >= GRID_N {
            domain
        } else {
            ((max_iz as f64 + 1.5) * CELL_SIZE_M).min(domain)
        };
        (
            (wx_lo - half) * HORIZ_SCALE,
            (wz_lo - half) * HORIZ_SCALE,
            (wx_hi - half) * HORIZ_SCALE,
            (wz_hi - half) * HORIZ_SCALE,
        )
    }
}

/// Cached per-cell snapshot of every flow field that feeds visual output
/// (thickness, visually effective temperature, and crust thickness).
pub(crate) struct VisualInputCache {
    primary: FlowVisualSnapshot,
    secondary: Option<FlowVisualSnapshot>,
    dirty_cells: Vec<bool>,
}

impl VisualInputCache {
    /// Captures the initial visual-input snapshot for `primary` and optional
    /// `secondary` flows.
    pub(crate) fn capture(primary: &LavaFlow, secondary: Option<&LavaFlow>) -> Self {
        Self {
            primary: FlowVisualSnapshot::capture(primary),
            secondary: secondary.map(FlowVisualSnapshot::capture),
            dirty_cells: vec![false; GRID_N * GRID_N],
        }
    }

    /// Returns the per-cell dirty mask computed by the most recent
    /// [`Self::diff_and_update`] call.
    pub(crate) fn dirty_cells(&self) -> &[bool] {
        &self.dirty_cells
    }

    fn diff_flow(
        snap: &mut FlowVisualSnapshot,
        flow: &LavaFlow,
        dirty_cells: &mut [bool],
        diff: &mut VisualDiff,
    ) {
        let st = flow.state();
        let thick = st.thickness();
        let temp = st.temperature();
        let crust = st.crust();
        let curr_any_hot = temp.iter().any(|&t| t > BB_MIN_K);
        let curr_any_light_hot = temp.iter().any(|&t| t > LIGHT_HOT_MIN_K);

        diff.glow_hot_active |= snap.any_hot || curr_any_hot;
        diff.light_hot_active |= snap.any_light_hot || curr_any_light_hot;

        for iz in 0..GRID_N {
            let row = iz * GRID_N;
            for ix in 0..GRID_N {
                let idx = row + ix;
                let h = thick[idx];
                let et = if curr_any_hot { temp[idx] } else { 0.0 };
                let c = crust[idx];
                let h_diff = h.to_bits() != snap.thickness[idx].to_bits();
                let tc_diff = et.to_bits() != snap.eff_temp[idx].to_bits()
                    || c.to_bits() != snap.crust[idx].to_bits();
                if h_diff {
                    snap.thickness[idx] = h;
                    diff.thickness_changed = true;
                    diff.h_bounds.0 = diff.h_bounds.0.min(ix);
                    diff.h_bounds.1 = diff.h_bounds.1.max(ix);
                    diff.h_bounds.2 = diff.h_bounds.2.min(iz);
                    diff.h_bounds.3 = diff.h_bounds.3.max(iz);
                }
                if h_diff || tc_diff {
                    snap.eff_temp[idx] = et;
                    snap.crust[idx] = c;
                    dirty_cells[idx] = true;
                    diff.tex_changed = true;
                    diff.t_bounds.0 = diff.t_bounds.0.min(ix);
                    diff.t_bounds.1 = diff.t_bounds.1.max(ix);
                    diff.t_bounds.2 = diff.t_bounds.2.min(iz);
                    diff.t_bounds.3 = diff.t_bounds.3.max(iz);
                }
            }
        }
        snap.any_hot = curr_any_hot;
        snap.any_light_hot = curr_any_light_hot;
    }

    /// Compares current flow state against the cached snapshot, updates the
    /// cache in place, populates [`Self::dirty_cells`], and returns a
    /// [`VisualDiff`] describing which visual stages must re-run.
    pub(crate) fn diff_and_update(
        &mut self,
        primary: &LavaFlow,
        secondary: Option<&LavaFlow>,
    ) -> VisualDiff {
        self.dirty_cells.fill(false);
        let mut diff = VisualDiff {
            thickness_changed: false,
            h_bounds: (GRID_N, 0, GRID_N, 0),
            tex_changed: false,
            t_bounds: (GRID_N, 0, GRID_N, 0),
            glow_hot_active: false,
            light_hot_active: false,
        };
        Self::diff_flow(&mut self.primary, primary, &mut self.dirty_cells, &mut diff);
        if let (Some(sec_snap), Some(sec)) = (self.secondary.as_mut(), secondary) {
            Self::diff_flow(sec_snap, sec, &mut self.dirty_cells, &mut diff);
        }
        diff
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_flows, SceneKind};
    use simbiguity_core::Seconds;

    /// Verifies `VisualInputCache::diff_and_update` reports zero dirty cells
    /// when flows have not stepped and marks changed bounds after an active step.
    #[test]
    fn visual_input_cache_detects_clean_and_dirty_flow_steps() {
        let (mut primary, secondary) =
            build_preset_flows(SceneKind::Channel).expect("channel flows");
        let mut cache = VisualInputCache::capture(&primary, secondary.as_ref());

        let clean = cache.diff_and_update(&primary, secondary.as_ref());
        assert!(!clean.thickness_changed);
        assert!(!clean.tex_changed);
        assert!(cache.dirty_cells().iter().all(|&d| !d));

        primary.step(Seconds(5.0));
        let dirty = cache.diff_and_update(&primary, secondary.as_ref());
        assert!(dirty.thickness_changed);
        assert!(dirty.tex_changed);
        assert!(dirty.glow_hot_active);
        assert!(dirty.light_hot_active);
        assert!(dirty.h_bounds.0 <= dirty.h_bounds.1);
        assert!(dirty.t_bounds.0 <= dirty.t_bounds.1);
        assert!(cache.dirty_cells().iter().any(|&d| d));
    }

    /// Verifies `VisualDiff::render_dirty_rect` covers interior cells with a
    /// bilinear margin and clamps edge cells to the simulation window bounds.
    #[test]
    fn render_dirty_rect_maps_interior_and_boundary_cells() {
        let half_render = 0.5 * (GRID_N as f64) * CELL_SIZE_M * HORIZ_SCALE;
        let full = VisualDiff {
            thickness_changed: true,
            h_bounds: (0, GRID_N - 1, 0, GRID_N - 1),
            tex_changed: true,
            t_bounds: (0, GRID_N - 1, 0, GRID_N - 1),
            glow_hot_active: false,
            light_hot_active: false,
        };
        let (min_x, min_z, max_x, max_z) = full.render_dirty_rect();
        assert!((min_x + half_render).abs() < 1e-12);
        assert!((min_z + half_render).abs() < 1e-12);
        assert!((max_x - half_render).abs() < 1e-12);
        assert!((max_z - half_render).abs() < 1e-12);

        let single = VisualDiff {
            h_bounds: (10, 10, 12, 12),
            ..full
        };
        let (sx0, sz0, sx1, sz1) = single.render_dirty_rect();
        assert!(sx0 < sx1 && sz0 < sz1);
        assert!(sx0 > -half_render && sx1 < half_render);
        assert!(sz0 > -half_render && sz1 < half_render);
    }
}
