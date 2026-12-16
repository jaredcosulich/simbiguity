//! Wind-driven glowing ember spotting across fuel breaks (Albini 1979 scaling).

use simbiguity_core::Rng;
use simbiguity_math::float::{clamp_f64, ln, sin_cos, sqrt};

use crate::byram::{fireline_intensity_from_heat_per_area, flame_length};
use crate::mtt::{ensure_cell_cache, CellBurnState, CellSpreadCache};
use crate::rothermel::FuelMoisture;

/// Midflame wind threshold (m/s) above which intense flames can loft embers
/// downwind across fuel breaks.
pub const SPOTTING_WIND_THRESHOLD_M_S: f64 = 2.5;

/// Minimum Byram flame length (m) required to loft glowing firebrands.
pub const SPOTTING_FLAME_THRESHOLD_M: f64 = 1.0;

/// Evaluates whether a newly ignited high-intensity cell lofts a wind-borne
/// glowing ember that ignites a downwind spot fire (Albini 1979 scaling).
///
/// Returns `Some((dst_idx, landing_time_s))` if a spot ignition lands on an
/// unburned, burnable cell whose moisture is below extinction.
#[allow(clippy::too_many_arguments)]
pub(crate) fn try_loft_ember(
    src_idx: usize,
    src_time: f64,
    width: usize,
    height: usize,
    cell_size_m: f64,
    env_epoch: u32,
    fuel_codes: &[u16],
    moisture: &[FuelMoisture],
    wind_x: &[f64],
    wind_z: &[f64],
    dh_dx: &[f64],
    dh_dz: &[f64],
    burn_state: &[CellBurnState],
    cache: &mut [CellSpreadCache],
    rng: &mut Rng,
) -> Option<(usize, f64)> {
    let wx = wind_x[src_idx];
    let wz = wind_z[src_idx];
    let wind_speed = sqrt(wx * wx + wz * wz);
    if wind_speed <= SPOTTING_WIND_THRESHOLD_M_S {
        return None;
    }

    let src_cache = ensure_cell_cache(
        src_idx, env_epoch, fuel_codes, moisture, wind_x, wind_z, dh_dx, dh_dz, cache,
    );
    let intensity = fireline_intensity_from_heat_per_area(
        src_cache.result.heat_per_unit_area_kj_m2,
        src_cache.result.spread_rate_m_s,
    )
    .unwrap_or(0.0);
    let fl = flame_length(intensity).unwrap_or(0.0);
    if fl < SPOTTING_FLAME_THRESHOLD_M {
        return None;
    }

    // Spotting probability grows smoothly with excess wind and flame length.
    let wind_excess = wind_speed - SPOTTING_WIND_THRESHOLD_M_S;
    let p_spot = clamp_f64(0.008 * wind_excess * sqrt(fl), 0.0, 0.25);
    if rng.next_f64() >= p_spot {
        return None;
    }

    // Albini-like mean spotting distance scaling: d_mean ~ 14 * U * sqrt(L).
    let mean_dist_m = (14.0 * wind_speed * sqrt(fl)).min(400.0);
    let u = clamp_f64(rng.next_f64(), 1e-6, 0.995);
    let dist_m = (mean_dist_m * (-ln(1.0 - u))).max(2.0 * cell_size_m);

    // Slight crosswind scatter (±12°).
    let scatter_rad = (rng.next_f64() - 0.5) * 0.42;
    let (s_sc, c_sc) = sin_cos(scatter_rad);
    let dir_x = wx / wind_speed;
    let dir_z = wz / wind_speed;
    let rx = dir_x * c_sc - dir_z * s_sc;
    let rz = dir_x * s_sc + dir_z * c_sc;

    let col = src_idx % width;
    let row = src_idx / width;
    let dst_col_f = col as f64 + (rx * dist_m) / cell_size_m;
    let dst_row_f = row as f64 + (rz * dist_m) / cell_size_m;
    if dst_col_f < 0.0 || dst_row_f < 0.0 {
        return None;
    }
    let dst_col = dst_col_f as usize;
    let dst_row = dst_row_f as usize;
    if dst_col >= width || dst_row >= height {
        return None;
    }
    let dst_idx = dst_row * width + dst_col;
    if burn_state[dst_idx] != CellBurnState::Unburned || fuel_codes[dst_idx] == 0 {
        return None;
    }

    // Landing cell must itself be dry enough to sustain ignition.
    let dst_cache = ensure_cell_cache(
        dst_idx, env_epoch, fuel_codes, moisture, wind_x, wind_z, dh_dx, dh_dz, cache,
    );
    if dst_cache.result.spread_rate_m_s <= 0.0 {
        return None;
    }

    let flight_s = dist_m / wind_speed.max(1.0) + 2.0;
    Some((dst_idx, src_time + flight_s))
}
