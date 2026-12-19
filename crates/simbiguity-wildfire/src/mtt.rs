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
use core::cmp::Ordering;

use simbiguity_math::float::sqrt;
use simbiguity_math::F64x2;

use crate::ellipse::FireEllipse;
pub(crate) use crate::mtt_stencil::{
    compute_gradients, segment_is_clear, STENCIL_48, STENCIL_UNIT,
};
use crate::rothermel::{spread_2d_from_base, FuelModel, FuelMoisture, RothermelBase, SpreadResult};

pub use crate::spotting::{SPOTTING_FLAME_THRESHOLD_M, SPOTTING_WIND_THRESHOLD_M_S};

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

/// Evaluates or retrieves the cached Rothermel + ellipse properties for `idx`.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline)]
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

/// Populates `cache[idx]` on cache miss, reusing `hint_cache` whenever
/// `(fuel, moisture, wind, slope)` match `hint_idx` bit-for-bit.
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn fill_cell_cache_with_hint(
    idx: usize,
    hint_idx: usize,
    hint_cache: &CellSpreadCache,
    env_epoch: u32,
    fuel_codes: &[u16],
    moisture: &[FuelMoisture],
    wind_x: &[f64],
    wind_z: &[f64],
    dh_dx: &[f64],
    dh_dz: &[f64],
    cache: &mut [CellSpreadCache],
) {
    if fuel_codes[idx] == fuel_codes[hint_idx]
        && moisture[idx] == moisture[hint_idx]
        && wind_x[idx].to_bits() == wind_x[hint_idx].to_bits()
        && wind_z[idx].to_bits() == wind_z[hint_idx].to_bits()
        && dh_dx[idx].to_bits() == dh_dx[hint_idx].to_bits()
        && dh_dz[idx].to_bits() == dh_dz[hint_idx].to_bits()
    {
        cache[idx] = *hint_cache;
    } else {
        let _ = ensure_cell_cache(
            idx, env_epoch, fuel_codes, moisture, wind_x, wind_z, dh_dx, dh_dz, cache,
        );
    }
}

#[derive(Clone, Copy)]
struct RayCandidate {
    dst_idx: usize,
    ux: f64,
    uz: f64,
    hc: f64,
    h_dst: f64,
    head_x: f64,
    head_z: f64,
    head_rate: f64,
    ecc: f64,
}

#[derive(Clone, Copy)]
struct SrcRayConsts {
    cell_size_m: f64,
    h_src: f64,
    src_time: f64,
    src_hx: f64,
    src_hz: f64,
    src_ellipse: FireEllipse,
    cell_v: F64x2,
    h_src_v: F64x2,
    src_hx_v: F64x2,
    src_hz_v: F64x2,
    src_head_v: F64x2,
    src_ecc_v: F64x2,
    half_v: F64x2,
    one_v: F64x2,
    src_time_v: F64x2,
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn relax_pair_simd(
    a: RayCandidate,
    b: RayCandidate,
    s: &SrcRayConsts,
    arrival_s: &mut [f64],
    frontier: &mut BinaryHeap<HeapEntry>,
) {
    let ux = F64x2::new(a.ux, b.ux);
    let uz = F64x2::new(a.uz, b.uz);
    let horiz_m = F64x2::new(a.hc, b.hc) * s.cell_v;
    let dh = F64x2::new(a.h_dst, b.h_dst) - s.h_src_v;
    let dist_m = (horiz_m * horiz_m + dh * dh).sqrt();

    let cos_src = ux * s.src_hx_v + uz * s.src_hz_v;
    let cos_dst = ux * F64x2::new(a.head_x, b.head_x) + uz * F64x2::new(a.head_z, b.head_z);
    let rate_src = FireEllipse::rate_for_cos_x2(s.src_head_v, s.src_ecc_v, cos_src);
    let rate_dst = FireEllipse::rate_for_cos_x2(
        F64x2::new(a.head_rate, b.head_rate),
        F64x2::new(a.ecc, b.ecc),
        cos_dst,
    );
    let dt_edge = s.half_v * dist_m * (s.one_v / rate_src + s.one_v / rate_dst);
    let cand_time = s.src_time_v + dt_edge;

    let [rs0, rs1] = rate_src.to_array();
    let [rd0, rd1] = rate_dst.to_array();
    let [t0, t1] = cand_time.to_array();

    if rs0 > 1e-12 && rd0 > 1e-12 && t0 < arrival_s[a.dst_idx] {
        arrival_s[a.dst_idx] = t0;
        frontier.push(HeapEntry {
            arrival_s: t0,
            cell: a.dst_idx,
        });
    }
    if rs1 > 1e-12 && rd1 > 1e-12 && t1 < arrival_s[b.dst_idx] {
        arrival_s[b.dst_idx] = t1;
        frontier.push(HeapEntry {
            arrival_s: t1,
            cell: b.dst_idx,
        });
    }
}

#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
fn relax_single_tail(
    c: RayCandidate,
    s: &SrcRayConsts,
    arrival_s: &mut [f64],
    frontier: &mut BinaryHeap<HeapEntry>,
) {
    let horiz_m = c.hc * s.cell_size_m;
    let dh = c.h_dst - s.h_src;
    let dist_m = sqrt(horiz_m * horiz_m + dh * dh);
    let cos_src = c.ux * s.src_hx + c.uz * s.src_hz;
    let cos_dst = c.ux * c.head_x + c.uz * c.head_z;
    let rate_src = s.src_ellipse.rate_for_cos(cos_src);
    let rate_dst = if c.head_rate <= 0.0 {
        0.0
    } else {
        let cl = simbiguity_math::clamp_f64(cos_dst, -1.0, 1.0);
        c.head_rate * (1.0 - c.ecc) / (1.0 - c.ecc * cl).max(1e-9)
    };
    if rate_src > 1e-12 && rate_dst > 1e-12 {
        let dt_edge = 0.5 * dist_m * (1.0 / rate_src + 1.0 / rate_dst);
        let cand_time = s.src_time + dt_edge;
        if cand_time < arrival_s[c.dst_idx] {
            arrival_s[c.dst_idx] = cand_time;
            frontier.push(HeapEntry {
                arrival_s: cand_time,
                cell: c.dst_idx,
            });
        }
    }
}

/// Relaxes all 48 stencil neighbors of a burning cell `src_idx` using [`F64x2`]
/// SIMD ray pairs streamed through a 1-slot register accumulator, pushing any
/// improved arrival times into `frontier`. Bit-identical to [`relax_neighbors_scalar`].
#[allow(clippy::too_many_arguments)]
#[cfg_attr(not(target_arch = "wasm32"), inline(always))]
pub(crate) fn relax_neighbors(
    src_idx: usize,
    src_time: f64,
    width: usize,
    height: usize,
    cell_size_m: f64,
    env_epoch: u32,
    has_non_burnable: bool,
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
    let interior = col >= 4 && col + 4 < width && row >= 4 && row + 4 < height;
    let w_isize = width as isize;
    let src_consts = SrcRayConsts {
        cell_size_m,
        h_src,
        src_time,
        src_hx: src_cache.head_dir_x,
        src_hz: src_cache.head_dir_z,
        src_ellipse: src_cache.ellipse,
        cell_v: F64x2::splat(cell_size_m),
        h_src_v: F64x2::splat(h_src),
        src_hx_v: F64x2::splat(src_cache.head_dir_x),
        src_hz_v: F64x2::splat(src_cache.head_dir_z),
        src_head_v: F64x2::splat(src_cache.ellipse.head_rate_m_s),
        src_ecc_v: F64x2::splat(src_cache.ellipse.eccentricity),
        half_v: F64x2::splat(0.5),
        one_v: F64x2::splat(1.0),
        src_time_v: F64x2::splat(src_time),
    };

    let mut pending: Option<RayCandidate> = None;

    for (k, &(dx, dz)) in STENCIL_48.iter().enumerate() {
        let dst_idx = if interior && !has_non_burnable {
            (src_idx as isize + dz as isize * w_isize + dx as isize) as usize
        } else {
            let nc = col as i32 + dx;
            let nr = row as i32 + dz;
            if nc < 0 || nr < 0 || nc >= width as i32 || nr >= height as i32 {
                continue;
            }
            let idx = (nr as usize) * width + (nc as usize);
            if has_non_burnable
                && (fuel_codes[idx] == 0 || !segment_is_clear(width, fuel_codes, col, row, dx, dz))
            {
                continue;
            }
            idx
        };
        if burn_state[dst_idx] != CellBurnState::Unburned {
            continue;
        }
        if cache[dst_idx].epoch != env_epoch {
            fill_cell_cache_with_hint(
                dst_idx, src_idx, &src_cache, env_epoch, fuel_codes, moisture, wind_x, wind_z,
                dh_dx, dh_dz, cache,
            );
        }
        let dst = &cache[dst_idx];
        if dst.result.spread_rate_m_s <= 0.0 {
            continue;
        }
        let (ux, uz, hc) = STENCIL_UNIT[k];
        let cand = RayCandidate {
            dst_idx,
            ux,
            uz,
            hc,
            h_dst: heights[dst_idx],
            head_x: dst.head_dir_x,
            head_z: dst.head_dir_z,
            head_rate: dst.ellipse.head_rate_m_s,
            ecc: dst.ellipse.eccentricity,
        };
        if let Some(first) = pending.take() {
            relax_pair_simd(first, cand, &src_consts, arrival_s, frontier);
        } else {
            pending = Some(cand);
        }
    }

    if let Some(last) = pending {
        relax_single_tail(last, &src_consts, arrival_s, frontier);
    }
}

/// Scalar reference twin of [`relax_neighbors`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn relax_neighbors_scalar(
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

        let (ux, uz, horiz_cells) = if simbiguity_math::stencil::HAS_HW_SIMD {
            STENCIL_UNIT[k]
        } else {
            let horiz = sqrt((dx * dx + dz * dz) as f64);
            ((dx as f64) / horiz, (dz as f64) / horiz, horiz)
        };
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
