//! Feddes potential-driven root water uptake solver and root-zone potential summary.

use alloc::vec;
use alloc::vec::Vec;

use simbiguity_math::Vec3;

use super::retention::{clamp_f64, feddes_alpha};
use super::soil::SoilGrid;
use crate::root_traits::RootTraits;
use crate::types::BranchSegment;

/// Computes per-cell root water uptake (`m³`) into `out` using Feddes stress
/// reduction and water-filling redistribution across extractable cells.
pub(crate) fn compute_uptake_into(
    segments: &[BranchSegment],
    traits: &RootTraits,
    soil: &SoilGrid,
    demand_m3: f64,
    out: &mut [f64],
) -> f64 {
    out.fill(0.0);
    if !(demand_m3.is_finite() && demand_m3 > 0.0) || segments.is_empty() || out.len() != soil.len()
    {
        return 0.0;
    }

    let (root_w, any_root) = accumulate_root_weights(segments, soil);
    if !any_root {
        return 0.0;
    }

    let n = soil.len();
    let psi_slice = soil.water_potential_mpa();
    let theta_slice = soil.water_content();
    let theta_wilt = soil
        .retention()
        .content_from_potential(traits.wilting_potential_mpa);
    let cell_vol = soil.cell_volume();

    let mut weights = vec![0.0; n];
    let mut avail = vec![0.0; n];
    let mut sum_root_w = 0.0;
    let mut sum_alpha_w = 0.0;
    let mut active_cells = Vec::new();

    for i in 0..n {
        let rw = root_w[i];
        if rw <= 0.0 {
            continue;
        }
        let psi = psi_slice[i];
        let alpha = feddes_alpha(
            psi,
            traits.stress_onset_potential_mpa,
            traits.wilting_potential_mpa,
        );
        sum_root_w += rw;
        sum_alpha_w += rw * alpha;
        if alpha <= 0.0 {
            continue;
        }
        let dp = (psi - traits.wilting_potential_mpa).max(0.0);
        let u = rw * alpha * dp;
        let cell_avail = (theta_slice[i] - theta_wilt).max(0.0) * cell_vol;
        if u > 0.0 && cell_avail > 0.0 {
            weights[i] = u;
            avail[i] = cell_avail;
            active_cells.push(i);
        }
    }

    if active_cells.is_empty() || sum_root_w <= 0.0 {
        return 0.0;
    }

    let stress = clamp_f64(sum_alpha_w / sum_root_w, 0.0, 1.0);
    water_fill_demand(demand_m3 * stress, &active_cells, &weights, &avail, out)
}

fn accumulate_root_weights(segments: &[BranchSegment], soil: &SoilGrid) -> (Vec<f64>, bool) {
    let mut root_w = vec![0.0; soil.len()];
    let mut any_root = false;
    for seg in segments {
        let mid = (seg.start + seg.end) * 0.5;
        if let Some(idx) = soil.cell_index(mid) {
            let len = seg.start.distance(seg.end);
            // Fine lateral roots carry slightly higher radial uptake per metre.
            let order_eff = 1.0 + 0.15 * f64::from(seg.order);
            root_w[idx] += len * order_eff;
            any_root = true;
        }
    }
    (root_w, any_root)
}

fn water_fill_demand(
    target_m3: f64,
    active_cells: &[usize],
    weights: &[f64],
    avail: &[f64],
    out: &mut [f64],
) -> f64 {
    let mut remaining = target_m3;
    let mut total_taken = 0.0;
    for _ in 0..4 {
        if remaining <= 1.0e-18 {
            break;
        }
        let mut sum_w = 0.0;
        for &i in active_cells {
            if avail[i] - out[i] > 1.0e-18 {
                sum_w += weights[i];
            }
        }
        if sum_w <= 0.0 {
            break;
        }
        let mut taken_pass = 0.0;
        for &i in active_cells {
            let cap = avail[i] - out[i];
            if cap <= 1.0e-18 {
                continue;
            }
            let share = remaining * (weights[i] / sum_w);
            let take = share.min(cap);
            out[i] += take;
            taken_pass += take;
        }
        total_taken += taken_pass;
        remaining = (remaining - taken_pass).max(0.0);
        if taken_pass <= 1.0e-18 {
            break;
        }
    }
    total_taken
}

/// Computes length-weighted mean soil matric potential (`MPa`) across root segments.
pub(crate) fn mean_root_zone_potential(
    segments: &[BranchSegment],
    origin: Vec3,
    soil: &SoilGrid,
) -> f64 {
    if segments.is_empty() {
        return soil.water_potential_at(origin);
    }
    let mut sum_psi = 0.0;
    let mut sum_len = 0.0;
    for seg in segments {
        let len = seg.start.distance(seg.end);
        let mid = (seg.start + seg.end) * 0.5;
        sum_psi += soil.water_potential_at(mid) * len;
        sum_len += len;
    }
    if sum_len > 0.0 {
        sum_psi / sum_len
    } else {
        soil.water_potential_at(origin)
    }
}
