//! Finney (2002) minimum-travel-time (MTT) incremental grid propagation with
//! elliptical wavelets, slope-aware surface distances, and wind-driven ember
//! spotting.
//!
//! References:
//! - Finney, M. A. (2002). *Fire growth using minimum travel time methods*.
//!   Canadian Journal of Forest Research, 32(8), 1420–1424.
//! - Albini, F. A. (1979). *Spot fire distance from burning trees — a
//!   predictive model*. USDA Forest Service GTR-INT-56.

use alloc::collections::BinaryHeap;
use alloc::vec;
use alloc::vec::Vec;
use core::cmp::Ordering;

use simbiguity_math::float::sqrt;

use crate::ellipse::FireEllipse;
use crate::rothermel::{spread_2d_from_base, FuelModel, FuelMoisture, RothermelBase, SpreadResult};

pub use crate::spotting::{SPOTTING_FLAME_THRESHOLD_M, SPOTTING_WIND_THRESHOLD_M_S};

/// 48-neighbor coprime stencil `(dx, dz)` within Chebyshev radius 4.
///
/// Covers angles `0°, 14.0°, 18.4°, 26.6°, 33.7°, 36.9°, 45.0°` in every
/// octant (maximum angular gap 14.0°), eliminating teardrop facet artifacts on
/// elongated wind-driven Anderson (1983) ellipses (`LB > 3`) and keeping
/// still-air circles isotropic within ~1%.
pub(crate) const STENCIL_48: [(i32, i32); 48] = [
    // Radius 1 (8)
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
    // Radius 2 coprime (8)
    (2, 1),
    (2, -1),
    (-2, 1),
    (-2, -1),
    (1, 2),
    (1, -2),
    (-1, 2),
    (-1, -2),
    // Radius 3 coprime (16)
    (3, 1),
    (3, -1),
    (-3, 1),
    (-3, -1),
    (1, 3),
    (1, -3),
    (-1, 3),
    (-1, -3),
    (3, 2),
    (3, -2),
    (-3, 2),
    (-3, -2),
    (2, 3),
    (2, -3),
    (-2, 3),
    (-2, -3),
    // Radius 4 coprime (16)
    (4, 1),
    (4, -1),
    (-4, 1),
    (-4, -1),
    (1, 4),
    (1, -4),
    (-1, 4),
    (-1, -4),
    (4, 3),
    (4, -3),
    (-4, 3),
    (-4, -3),
    (3, 4),
    (3, -4),
    (-3, 4),
    (-3, -4),
];

/// Precomputed `(ux, uz, horiz_cells)` for every ray of [`STENCIL_48`].
pub(crate) const STENCIL_UNIT: [(f64, f64, f64); 48] = {
    const S2: f64 = core::f64::consts::SQRT_2;
    const S5: f64 = 2.236_067_977_499_79;
    const S10: f64 = 3.162_277_660_168_379_5;
    const S13: f64 = 3.605_551_275_463_989;
    const S17: f64 = 4.123_105_625_617_661;
    const S25: f64 = 5.0;
    [
        (1.0, 0.0, 1.0),
        (-1.0, 0.0, 1.0),
        (0.0, 1.0, 1.0),
        (0.0, -1.0, 1.0),
        (1.0 / S2, 1.0 / S2, S2),
        (1.0 / S2, -1.0 / S2, S2),
        (-1.0 / S2, 1.0 / S2, S2),
        (-1.0 / S2, -1.0 / S2, S2),
        (2.0 / S5, 1.0 / S5, S5),
        (2.0 / S5, -1.0 / S5, S5),
        (-2.0 / S5, 1.0 / S5, S5),
        (-2.0 / S5, -1.0 / S5, S5),
        (1.0 / S5, 2.0 / S5, S5),
        (1.0 / S5, -2.0 / S5, S5),
        (-1.0 / S5, 2.0 / S5, S5),
        (-1.0 / S5, -2.0 / S5, S5),
        (3.0 / S10, 1.0 / S10, S10),
        (3.0 / S10, -1.0 / S10, S10),
        (-3.0 / S10, 1.0 / S10, S10),
        (-3.0 / S10, -1.0 / S10, S10),
        (1.0 / S10, 3.0 / S10, S10),
        (1.0 / S10, -3.0 / S10, S10),
        (-1.0 / S10, 3.0 / S10, S10),
        (-1.0 / S10, -3.0 / S10, S10),
        (3.0 / S13, 2.0 / S13, S13),
        (3.0 / S13, -2.0 / S13, S13),
        (-3.0 / S13, 2.0 / S13, S13),
        (-3.0 / S13, -2.0 / S13, S13),
        (2.0 / S13, 3.0 / S13, S13),
        (2.0 / S13, -3.0 / S13, S13),
        (-2.0 / S13, 3.0 / S13, S13),
        (-2.0 / S13, -3.0 / S13, S13),
        (4.0 / S17, 1.0 / S17, S17),
        (4.0 / S17, -1.0 / S17, S17),
        (-4.0 / S17, 1.0 / S17, S17),
        (-4.0 / S17, -1.0 / S17, S17),
        (1.0 / S17, 4.0 / S17, S17),
        (1.0 / S17, -4.0 / S17, S17),
        (-1.0 / S17, 4.0 / S17, S17),
        (-1.0 / S17, -4.0 / S17, S17),
        (4.0 / S25, 3.0 / S25, S25),
        (4.0 / S25, -3.0 / S25, S25),
        (-4.0 / S25, 3.0 / S25, S25),
        (-4.0 / S25, -3.0 / S25, S25),
        (3.0 / S25, 4.0 / S25, S25),
        (3.0 / S25, -4.0 / S25, S25),
        (-3.0 / S25, 4.0 / S25, S25),
        (-3.0 / S25, -4.0 / S25, S25),
    ]
};

/// Burn status of a single grid cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CellBurnState {
    /// Fuel has not yet ignited (or cell is non-burnable).
    Unburned = 0,
    /// Active flaming front is currently passing through this cell.
    Burning = 1,
    /// Flaming residence has completed and the cell is charred/burned out.
    Burned = 2,
}

/// Min-heap entry for Dijkstra / MTT arrival scheduling with deterministic
/// tie-breaking by cell index.
#[derive(Debug, Clone, Copy)]
pub(crate) struct HeapEntry {
    pub arrival_s: f64,
    pub cell: usize,
}

impl PartialEq for HeapEntry {
    fn eq(&self, other: &Self) -> bool {
        self.arrival_s.to_bits() == other.arrival_s.to_bits() && self.cell == other.cell
    }
}

impl Eq for HeapEntry {}

impl PartialOrd for HeapEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for HeapEntry {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .arrival_s
            .total_cmp(&self.arrival_s)
            .then_with(|| other.cell.cmp(&self.cell))
    }
}

/// Cached local Rothermel + elliptical spread properties for one cell,
/// lazily populated and invalidated by `env_epoch`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CellSpreadCache {
    pub epoch: u32,
    pub result: SpreadResult,
    pub ellipse: FireEllipse,
    pub head_dir_x: f64,
    pub head_dir_z: f64,
}

impl CellSpreadCache {
    pub(crate) const EMPTY: Self = Self {
        epoch: 0,
        result: SpreadResult::ZERO,
        ellipse: FireEllipse {
            head_rate_m_s: 0.0,
            back_rate_m_s: 0.0,
            flank_rate_m_s: 0.0,
            length_to_breadth: 1.0,
            head_to_back: 1.0,
            eccentricity: 0.0,
            semi_major_m_s: 0.0,
            semi_minor_m_s: 0.0,
            focal_offset_m_s: 0.0,
        },
        head_dir_x: 1.0,
        head_dir_z: 0.0,
    };
}

/// Computes central-difference terrain slope gradient `(dh/dx, dh/dz)` for
/// every cell in a `width × height` heightfield.
pub(crate) fn compute_gradients(
    width: usize,
    height: usize,
    cell_size_m: f64,
    heights: &[f64],
) -> (Vec<f64>, Vec<f64>) {
    let n = width * height;
    let mut dh_dx = vec![0.0; n];
    let mut dh_dz = vec![0.0; n];
    let inv_dx = 1.0 / cell_size_m;

    for row in 0..height {
        let r_prev = row.saturating_sub(1);
        let r_next = (row + 1).min(height - 1);
        let dz_span = (r_next - r_prev) as f64;
        for col in 0..width {
            let c_prev = col.saturating_sub(1);
            let c_next = (col + 1).min(width - 1);
            let dx_span = (c_next - c_prev) as f64;
            let idx = row * width + col;
            if dx_span > 0.0 {
                dh_dx[idx] = (heights[row * width + c_next] - heights[row * width + c_prev])
                    * (inv_dx / dx_span);
            }
            if dz_span > 0.0 {
                dh_dz[idx] = (heights[r_next * width + col] - heights[r_prev * width + col])
                    * (inv_dx / dz_span);
            }
        }
    }
    (dh_dx, dh_dz)
}

/// Checks whether a stencil step `(dx, dz)` from `(col, row)` is blocked by a
/// non-burnable firebreak cell along the supercover segment.
#[inline]
pub(crate) fn segment_is_clear(
    width: usize,
    fuel_codes: &[u16],
    col: usize,
    row: usize,
    dx: i32,
    dz: i32,
) -> bool {
    let ax = dx.abs();
    let az = dz.abs();
    if ax + az <= 1 {
        return true;
    }
    if ax == 1 && az == 1 {
        let c1 = (col as i32 + dx) as usize;
        let r1 = (row as i32 + dz) as usize;
        return fuel_codes[row * width + c1] != 0 || fuel_codes[r1 * width + col] != 0;
    }
    let steps = ax.max(az) * 2;
    let c0 = col as f64 + 0.5;
    let r0 = row as f64 + 0.5;
    let dxf = dx as f64;
    let dzf = dz as f64;
    let inv_steps = 1.0 / (steps as f64);
    for s in 1..steps {
        let t = (s as f64) * inv_steps;
        let mc = (c0 + dxf * t) as usize;
        let mr = (r0 + dzf * t) as usize;
        if fuel_codes[mr * width + mc] == 0 {
            return false;
        }
    }
    true
}

/// Evaluates or retrieves the cached Rothermel + ellipse properties for `idx`.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn ensure_cell_cache(
    idx: usize,
    env_epoch: u32,
    fuel_codes: &[u16],
    moisture: &[FuelMoisture],
    wind_x: &[f64],
    wind_z: &[f64],
    dh_dx: &[f64],
    dh_dz: &[f64],
    cache: &mut [CellSpreadCache],
) -> CellSpreadCache {
    let existing = cache[idx];
    if existing.epoch == env_epoch {
        return existing;
    }
    let code = fuel_codes[idx];
    if code == 0 {
        let empty = CellSpreadCache {
            epoch: env_epoch,
            ..CellSpreadCache::EMPTY
        };
        cache[idx] = empty;
        return empty;
    }
    let model = FuelModel::by_code(code).unwrap_or(&crate::rothermel::NON_BURNABLE_FUEL);
    let base = RothermelBase::evaluate(model, moisture[idx]);
    let (result, head_dir_x, head_dir_z) =
        spread_2d_from_base(&base, wind_x[idx], wind_z[idx], dh_dx[idx], dh_dz[idx]);
    let ellipse =
        FireEllipse::from_head_and_wind(result.spread_rate_m_s, result.effective_wind_m_s);
    let computed = CellSpreadCache {
        epoch: env_epoch,
        result,
        ellipse,
        head_dir_x,
        head_dir_z,
    };
    cache[idx] = computed;
    computed
}

/// Relaxes all 48 stencil neighbors of a burning cell `src_idx`, pushing any
/// improved arrival times into `frontier`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn relax_neighbors(
    src_idx: usize,
    src_time: f64,
    width: usize,
    height: usize,
    cell_size_m: f64,
    env_epoch: u32,
    heights: &[f64],
    fuel_codes: &[u16],
    moisture: &[FuelMoisture],
    wind_x: &[f64],
    wind_z: &[f64],
    dh_dx: &[f64],
    dh_dz: &[f64],
    burn_state: &[CellBurnState],
    arrival_s: &mut [f64],
    cache: &mut [CellSpreadCache],
    frontier: &mut BinaryHeap<HeapEntry>,
) {
    let src_cache = ensure_cell_cache(
        src_idx, env_epoch, fuel_codes, moisture, wind_x, wind_z, dh_dx, dh_dz, cache,
    );
    if src_cache.result.spread_rate_m_s <= 0.0 {
        return;
    }

    let col = src_idx % width;
    let row = src_idx / width;
    let h_src = heights[src_idx];

    for (k, &(dx, dz)) in STENCIL_48.iter().enumerate() {
        let nc = col as i32 + dx;
        let nr = row as i32 + dz;
        if nc < 0 || nr < 0 || nc >= width as i32 || nr >= height as i32 {
            continue;
        }
        let dst_col = nc as usize;
        let dst_row = nr as usize;
        let dst_idx = dst_row * width + dst_col;
        if burn_state[dst_idx] != CellBurnState::Unburned {
            continue;
        }
        if fuel_codes[dst_idx] == 0 {
            continue;
        }
        if !segment_is_clear(width, fuel_codes, col, row, dx, dz) {
            continue;
        }

        let dst_cache = ensure_cell_cache(
            dst_idx, env_epoch, fuel_codes, moisture, wind_x, wind_z, dh_dx, dh_dz, cache,
        );
        if dst_cache.result.spread_rate_m_s <= 0.0 {
            continue;
        }

        let (ux, uz, horiz_cells) = STENCIL_UNIT[k];
        let horiz_m = horiz_cells * cell_size_m;
        let dh = heights[dst_idx] - h_src;
        let dist_m = sqrt(horiz_m * horiz_m + dh * dh);

        let cos_src = ux * src_cache.head_dir_x + uz * src_cache.head_dir_z;
        let cos_dst = ux * dst_cache.head_dir_x + uz * dst_cache.head_dir_z;
        let rate_src = src_cache.ellipse.rate_for_cos(cos_src);
        let rate_dst = dst_cache.ellipse.rate_for_cos(cos_dst);
        if rate_src <= 1e-12 || rate_dst <= 1e-12 {
            continue;
        }

        let dt_edge = 0.5 * dist_m * (1.0 / rate_src + 1.0 / rate_dst);
        let cand_time = src_time + dt_edge;
        if cand_time < arrival_s[dst_idx] {
            arrival_s[dst_idx] = cand_time;
            frontier.push(HeapEntry {
                arrival_s: cand_time,
                cell: dst_idx,
            });
        }
    }
}
