//! Exact per-cell visual input change detection, dirty-rectangle mapping, and
//! per-visual input fingerprints for incremental avalanche scene updates.

use std::vec;
use std::vec::Vec;

use simbiguity_avalanche::{AvalancheField, AvalancheState};
use simbiguity_core::Simulation;

use crate::powder_mesh::for_each_powder_peak;
use crate::presets::{CELL_SIZE_M, CHALET_POSITIONS, GRID_N, HORIZ_SCALE, WORLD_SPAN_M};

#[inline]
fn norm_bits(v: f64) -> u64 {
    if v == 0.0 {
        0
    } else {
        v.to_bits()
    }
}

#[inline(never)]
fn fnv_mix(hash: &mut u64, bits: u64) {
    *hash ^= bits;
    *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
}

fn fnv_mix_f64(hash: &mut u64, v: f64) {
    fnv_mix(hash, norm_bits(v));
}

#[inline]
fn extend_bounds(bounds: &mut (usize, usize, usize, usize), ix: usize, iz: usize) {
    bounds.0 = bounds.0.min(ix);
    bounds.1 = bounds.1.max(ix);
    bounds.2 = bounds.2.min(iz);
    bounds.3 = bounds.3.max(iz);
}

/// Exact 64-bit fingerprint over the terrain elevations and snowpack thicknesses
/// sampled by `build_chalets_mesh_into` at every valley chalet position.
#[inline(never)]
pub(crate) fn chalets_fingerprint(field: &AvalancheField) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &(cx_m, cz_m) in CHALET_POSITIONS {
        let s = field.sample_at(cx_m, cz_m);
        fnv_mix_f64(&mut hash, s.bed_m);
        fnv_mix_f64(&mut hash, s.snowpack_m);
    }
    hash
}

/// Exact 64-bit fingerprint over the 5×5 block peak powder cells that feed
/// `build_powder_cloud_mesh_into`.
#[inline(never)]
pub(crate) fn powder_mesh_fingerprint(field: &AvalancheField) -> u64 {
    let st = field.state();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for_each_powder_peak(field, &mut |_, _, idx, best_rho, best_ch| {
        fnv_mix(&mut hash, idx as u64);
        fnv_mix_f64(&mut hash, best_rho);
        fnv_mix_f64(&mut hash, best_ch);
        fnv_mix_f64(&mut hash, st.bed[idx]);
        fnv_mix_f64(&mut hash, st.snowpack[idx]);
        fnv_mix_f64(&mut hash, st.depth[idx]);
    });
    hash
}

/// Exact 64-bit fingerprint over every active powder cell (`powder_density > 0.10`)
/// read by `update_powder_medium`.
#[inline(never)]
pub(crate) fn powder_medium_fingerprint(field: &AvalancheField) -> u64 {
    let st = field.state();
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for idx in 0..(GRID_N * GRID_N) {
        let rho = st.powder_density[idx];
        if rho > 0.10 {
            fnv_mix(&mut hash, idx as u64);
            fnv_mix_f64(&mut hash, rho);
            fnv_mix_f64(&mut hash, st.powder_height[idx]);
            fnv_mix_f64(&mut hash, st.bed[idx]);
            fnv_mix_f64(&mut hash, st.depth[idx]);
        }
    }
    hash
}

/// Summary of which visual stages must re-run after an avalanche state update.
pub(crate) struct VisualDiff {
    /// Whether any heightfield/clipmap input changed.
    pub(crate) terrain_changed: bool,
    /// Whether the clipmap must do a full invalidate + rebuild (e.g. bed/border
    /// change or explicit user-input invalidation).
    pub(crate) terrain_full_rebuild: bool,
    /// Inclusive grid cell bounds `(min_ix, max_ix, min_iz, max_iz)` for
    /// localized clipmap updates.
    pub(crate) h_bounds: (usize, usize, usize, usize),
    /// Whether any terrain texture input changed.
    pub(crate) tex_changed: bool,
    /// Whether the entire terrain texture must be re-baked (bed change or full
    /// invalidation).
    pub(crate) tex_full_rebuild: bool,
    /// Inclusive grid cell bounds `(min_ix, max_ix, min_iz, max_iz)` for
    /// localized terrain texture re-baking.
    pub(crate) t_bounds: (usize, usize, usize, usize),
    /// Whether the powder cloud mesh inputs changed.
    pub(crate) powder_mesh_changed: bool,
    /// Whether the valley chalets mesh inputs changed.
    pub(crate) chalets_mesh_changed: bool,
    /// Whether the volumetric powder fog inputs changed.
    pub(crate) powder_medium_changed: bool,
}

struct GridDiff {
    terrain_changed: bool,
    terrain_full_rebuild: bool,
    h_bounds: (usize, usize, usize, usize),
    tex_changed: bool,
    tex_full_rebuild: bool,
    t_bounds: (usize, usize, usize, usize),
}

impl VisualDiff {
    /// Converts inclusive dirty grid bounds `(min_ix, max_ix, min_iz, max_iz)`
    /// into render-space `(min_x, min_z, max_x, max_z)` expanded by one bilinear
    /// cell margin so every clipmap sample touching a changed cell is covered.
    #[inline(never)]
    pub(crate) fn render_dirty_rect(&self) -> (f64, f64, f64, f64) {
        let (min_ix, max_ix, min_iz, max_iz) = self.h_bounds;
        let half = 0.5 * WORLD_SPAN_M;
        let wx_lo = if min_ix == 0 {
            0.0
        } else {
            ((min_ix as f64 - 0.5) * CELL_SIZE_M).max(0.0)
        };
        let wx_hi = if max_ix + 1 >= GRID_N {
            WORLD_SPAN_M
        } else {
            ((max_ix as f64 + 1.5) * CELL_SIZE_M).min(WORLD_SPAN_M)
        };
        let wz_lo = if min_iz == 0 {
            0.0
        } else {
            ((min_iz as f64 - 0.5) * CELL_SIZE_M).max(0.0)
        };
        let wz_hi = if max_iz + 1 >= GRID_N {
            WORLD_SPAN_M
        } else {
            ((max_iz as f64 + 1.5) * CELL_SIZE_M).min(WORLD_SPAN_M)
        };
        (
            (wx_lo - half) * HORIZ_SCALE,
            (wz_lo - half) * HORIZ_SCALE,
            (wx_hi - half) * HORIZ_SCALE,
            (wz_hi - half) * HORIZ_SCALE,
        )
    }
}

/// Cached per-cell snapshots and per-visual fingerprints used to skip unchanged
/// visual rebuilds and limit moving-avalanche updates to dirty regions.
pub(crate) struct VisualInputCache {
    bed: Vec<f64>,
    depth: Vec<f64>,
    snowpack: Vec<f64>,
    qx: Vec<f64>,
    qz: Vec<f64>,
    dirty_tex_cells: Vec<bool>,
    chalets_fp: u64,
    powder_mesh_fp: u64,
    powder_medium_fp: u64,
    clump_time_s: f64,
    force_dirty: bool,
}

impl VisualInputCache {
    /// Captures the initial visual-input snapshot for `field`.
    #[cfg(test)]
    pub(crate) fn capture(field: &AvalancheField) -> Self {
        Self::capture_with_clump_time(field, field.state().elapsed_s)
    }

    /// Captures the initial visual-input snapshot for `field` with an explicit
    /// flow-ripple phase `clump_time_s`.
    pub(crate) fn capture_with_clump_time(field: &AvalancheField, clump_time_s: f64) -> Self {
        let st = field.state();
        Self {
            bed: st.bed.clone(),
            depth: st.depth.clone(),
            snowpack: st.snowpack.clone(),
            qx: st.qx.clone(),
            qz: st.qz.clone(),
            dirty_tex_cells: vec![false; GRID_N * GRID_N],
            chalets_fp: chalets_fingerprint(field),
            powder_mesh_fp: powder_mesh_fingerprint(field),
            powder_medium_fp: powder_medium_fingerprint(field),
            clump_time_s,
            force_dirty: false,
        }
    }

    /// Returns the active flow-ripple time phase (frozen once the avalanche arrests).
    #[inline]
    pub(crate) fn clump_time_s(&self) -> f64 {
        self.clump_time_s
    }

    /// Marks all visuals dirty so the next [`Self::diff_and_update`] performs a
    /// full rebuild (used after interactive user inputs such as slab release or
    /// berm placement).
    pub(crate) fn invalidate(&mut self) {
        self.force_dirty = true;
    }

    /// Returns the per-cell dirty mask computed by the most recent
    /// [`Self::diff_and_update`] call.
    #[inline]
    pub(crate) fn dirty_tex_cells(&self) -> &[bool] {
        &self.dirty_tex_cells
    }

    fn advance_clump_time(&mut self, st: &AvalancheState) -> bool {
        let next_clump_time = if !st.is_arrested {
            st.elapsed_s
        } else {
            self.clump_time_s
        };
        let changed = norm_bits(next_clump_time) != norm_bits(self.clump_time_s);
        self.clump_time_s = next_clump_time;
        changed
    }

    #[inline(never)]
    fn apply_force_dirty(&mut self, st: &AvalancheState, fps: (u64, u64, u64)) -> VisualDiff {
        self.force_dirty = false;
        self.bed.copy_from_slice(&st.bed);
        self.depth.copy_from_slice(&st.depth);
        self.snowpack.copy_from_slice(&st.snowpack);
        self.qx.copy_from_slice(&st.qx);
        self.qz.copy_from_slice(&st.qz);
        self.dirty_tex_cells.fill(true);
        self.chalets_fp = fps.0;
        self.powder_mesh_fp = fps.1;
        self.powder_medium_fp = fps.2;
        VisualDiff {
            terrain_changed: true,
            terrain_full_rebuild: true,
            h_bounds: (0, GRID_N - 1, 0, GRID_N - 1),
            tex_changed: true,
            tex_full_rebuild: true,
            t_bounds: (0, GRID_N - 1, 0, GRID_N - 1),
            powder_mesh_changed: true,
            chalets_mesh_changed: true,
            powder_medium_changed: true,
        }
    }

    #[inline(never)]
    fn diff_grid_cells(&mut self, st: &AvalancheState, clump_time_changed: bool) -> GridDiff {
        self.dirty_tex_cells.fill(false);

        let mut terrain_changed = false;
        let mut terrain_full_rebuild = false;
        let mut h_bounds = (GRID_N, 0usize, GRID_N, 0usize);
        let mut tex_changed = false;
        let mut tex_full_rebuild = false;
        let mut t_bounds = (GRID_N, 0usize, GRID_N, 0usize);

        let n = GRID_N;
        for iz in 0..n {
            let row = iz * n;
            let on_z_border = iz == 0 || iz + 1 == n;
            for ix in 0..n {
                let idx = row + ix;
                let bed = st.bed[idx];
                let depth = st.depth[idx];
                let snow = st.snowpack[idx];
                let qx = st.qx[idx];
                let qz = st.qz[idx];

                let bed_diff = bed != self.bed[idx];
                let depth_diff = depth != self.depth[idx];
                let snow_diff = snow != self.snowpack[idx];
                let q_diff = qx != self.qx[idx] || qz != self.qz[idx];

                if bed_diff {
                    self.bed[idx] = bed;
                    terrain_full_rebuild = true;
                    tex_full_rebuild = true;
                }
                if depth_diff {
                    self.depth[idx] = depth;
                }
                if snow_diff {
                    self.snowpack[idx] = snow;
                    if on_z_border || ix == 0 || ix + 1 == n {
                        terrain_full_rebuild = true;
                    }
                }
                if q_diff {
                    self.qx[idx] = qx;
                    self.qz[idx] = qz;
                }

                if bed_diff || depth_diff || snow_diff || (clump_time_changed && depth > 0.08) {
                    terrain_changed = true;
                    extend_bounds(&mut h_bounds, ix, iz);
                }

                if bed_diff
                    || depth_diff
                    || snow_diff
                    || q_diff
                    || (clump_time_changed && depth > 0.04)
                {
                    tex_changed = true;
                    self.dirty_tex_cells[idx] = true;
                    extend_bounds(&mut t_bounds, ix, iz);
                    // `sample_terrain_rgb` samples `snowpack` at `(gx - 0.65, gz)` for crown walls,
                    // so a snowpack change at `ix` also affects stencils whose left corner is `ix + 1`.
                    if snow_diff && ix + 1 < n {
                        self.dirty_tex_cells[idx + 1] = true;
                        t_bounds.1 = t_bounds.1.max(ix + 1);
                    }
                }
            }
        }

        GridDiff {
            terrain_changed,
            terrain_full_rebuild,
            h_bounds,
            tex_changed,
            tex_full_rebuild,
            t_bounds,
        }
    }

    /// Updates snapshots and fingerprints against `field`, returning a
    /// [`VisualDiff`] indicating which visual stages must re-run.
    pub(crate) fn diff_and_update(&mut self, field: &AvalancheField) -> VisualDiff {
        let st = field.state();
        let clump_time_changed = self.advance_clump_time(st);
        let new_chalets_fp = chalets_fingerprint(field);
        let new_powder_mesh_fp = powder_mesh_fingerprint(field);
        let new_powder_medium_fp = powder_medium_fingerprint(field);

        if self.force_dirty {
            return self.apply_force_dirty(
                st,
                (new_chalets_fp, new_powder_mesh_fp, new_powder_medium_fp),
            );
        }

        let chalets_mesh_changed = new_chalets_fp != self.chalets_fp;
        let powder_mesh_changed = new_powder_mesh_fp != self.powder_mesh_fp;
        let powder_medium_changed = new_powder_medium_fp != self.powder_medium_fp;
        self.chalets_fp = new_chalets_fp;
        self.powder_mesh_fp = new_powder_mesh_fp;
        self.powder_medium_fp = new_powder_medium_fp;

        let grid = self.diff_grid_cells(st, clump_time_changed);
        VisualDiff {
            terrain_changed: grid.terrain_changed,
            terrain_full_rebuild: grid.terrain_full_rebuild,
            h_bounds: grid.h_bounds,
            tex_changed: grid.tex_changed,
            tex_full_rebuild: grid.tex_full_rebuild,
            t_bounds: grid.t_bounds,
            powder_mesh_changed,
            chalets_mesh_changed,
            powder_medium_changed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_field, PresetKind};
    use simbiguity_avalanche::AvalancheInput;
    use simbiguity_core::Seconds;

    /// Verifies an unchanged field produces an all-false `VisualDiff` and `invalidate()`
    /// forces every visual stage and full-rebuild flag to true.
    #[test]
    fn unchanged_field_skips_all_stages_and_invalidate_forces_full_rebuild() {
        let (field, _) = build_preset_field(PresetKind::Dry, 2.6, 2.0).expect("dry");
        let mut cache = VisualInputCache::capture(&field);

        let noop = cache.diff_and_update(&field);
        assert!(!noop.terrain_changed);
        assert!(!noop.tex_changed);
        assert!(!noop.powder_mesh_changed);
        assert!(!noop.chalets_mesh_changed);
        assert!(!noop.powder_medium_changed);

        cache.invalidate();
        let forced = cache.diff_and_update(&field);
        assert!(forced.terrain_changed && forced.terrain_full_rebuild);
        assert!(forced.tex_changed && forced.tex_full_rebuild);
        assert!(forced.powder_mesh_changed);
        assert!(forced.chalets_mesh_changed);
        assert!(forced.powder_medium_changed);
        assert_eq!(forced.h_bounds, (0, GRID_N - 1, 0, GRID_N - 1));
        assert!(cache.dirty_tex_cells().iter().all(|&d| d));
    }

    /// Verifies localized slab movement updates bounded dirty rects while leaving
    /// valley chalets unchanged, and berm addition triggers full terrain/texture rebuilds.
    #[test]
    fn localized_step_tracks_dirty_rect_and_berm_triggers_full_rebuild() {
        let (mut field, _) = build_preset_field(PresetKind::Wet, 2.8, 1.0).expect("wet");
        let mut cache = VisualInputCache::capture(&field);

        field.step(Seconds(0.25));
        let diff = cache.diff_and_update(&field);
        assert!(diff.terrain_changed && !diff.terrain_full_rebuild);
        assert!(diff.tex_changed && !diff.tex_full_rebuild);
        assert!(!diff.chalets_mesh_changed);
        assert!(!diff.powder_mesh_changed);
        assert!(!diff.powder_medium_changed);
        let (x0, z0, x1, z1) = diff.render_dirty_rect();
        assert!(x0 < x1 && z0 < z1);

        // Adding a berm alters `bed`, triggering full terrain + texture rebuilds.
        field.apply(AvalancheInput::AddBerm {
            apex_x: 300.0,
            apex_z: 256.0,
            height_m: 32.0,
            arm_length_m: 100.0,
            half_angle_rad: 0.56,
            width_m: 13.5,
        });
        let berm_diff = cache.diff_and_update(&field);
        assert!(berm_diff.terrain_changed && berm_diff.terrain_full_rebuild);
        assert!(berm_diff.tex_changed && berm_diff.tex_full_rebuild);
    }

    /// Verifies `clump_time_s` freezes once the avalanche clears/arrests and fingerprints
    /// react cleanly to chalet and powder state changes.
    #[test]
    fn clump_time_freezes_when_arrested_and_fingerprints_track_state() {
        let (mut field, _) = build_preset_field(PresetKind::Dry, 2.6, 6.0).expect("dry");
        let fp_p_active = powder_mesh_fingerprint(&field);
        let fp_m_active = powder_medium_fingerprint(&field);
        let fp_c_initial = chalets_fingerprint(&field);

        field.apply(AvalancheInput::ClearFlow);
        let mut cache = VisualInputCache::capture(&field);
        assert!(field.state().is_arrested);
        let t_frozen = cache.clump_time_s();

        field.step(Seconds(0.5));
        let diff = cache.diff_and_update(&field);
        assert_eq!(cache.clump_time_s(), t_frozen);
        assert!(!diff.terrain_changed);
        assert!(!diff.tex_changed);
        assert_ne!(powder_mesh_fingerprint(&field), fp_p_active);
        assert_ne!(powder_medium_fingerprint(&field), fp_m_active);
        assert_eq!(chalets_fingerprint(&field), fp_c_initial);
    }
}
