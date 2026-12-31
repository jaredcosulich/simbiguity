//! JSON telemetry readouts and longitudinal centerline profile formatter for
//! `simbiguity-avalanche-wasm`.

use std::fmt::Write;
use std::string::String;

use simbiguity_avalanche::{
    impact_pressure_pa, optical_density, slab_factor_of_safety, voellmy_terminal_velocity,
    AvalancheField, AvalancheState, DEG_TO_RAD, DRY_DEPTH_EPS, GRAVITY,
};
use simbiguity_core::Simulation;
use simbiguity_math::float::{clamp_f64, sqrt};

use crate::presets::{PresetKind, CELL_SIZE_M, CHALET_POSITIONS, GRID_N};

/// Tracks a point-mass dry Coulomb block (Savage-Hutter 1989, §4) sliding from
/// the initial slab's centre of mass down the centerline bed profile.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BlockTracker {
    pub(crate) initial_com_x_m: f64,
    pub(crate) block_x_m: f64,
    pub(crate) block_v_mps: f64,
}

impl BlockTracker {
    /// Initializes the block at the field's current centre of mass.
    pub(crate) fn from_field(field: &AvalancheField) -> Self {
        let (com_x, com_v) = centre_of_mass_summary(field.state());
        Self {
            initial_com_x_m: com_x,
            block_x_m: com_x,
            block_v_mps: com_v,
        }
    }

    /// Resets the reference origin and block state to the field's current centre of mass.
    pub(crate) fn reset_to_field(&mut self, field: &AvalancheField) {
        *self = Self::from_field(field);
    }

    /// Advances the dry Coulomb block along the centerline bed slope over `dt_s`
    /// seconds with exact stick-stop clamping when `|g sin θ| <= μ g cos θ`.
    pub(crate) fn step(&mut self, field: &AvalancheField, dt_s: f64) {
        let st = field.state();
        if !dt_s.is_finite() || dt_s <= 0.0 || st.total_volume_m3 <= 0.0 {
            return;
        }
        step_coulomb_block(
            &mut self.block_x_m,
            &mut self.block_v_mps,
            &st.bed,
            st.width,
            st.height,
            st.cell_size,
            st.params.mu,
            dt_s,
        );
    }
}

/// Computes `(center_of_mass_x_m, center_of_mass_vx_mps)` from the mobile depth
/// and downslope momentum fields.
pub(crate) fn centre_of_mass_summary(st: &AvalancheState) -> (f64, f64) {
    let w = st.width;
    let dx = st.cell_size;
    let mut sum_h = 0.0_f64;
    let mut sum_hx = 0.0_f64;
    let mut sum_qx = 0.0_f64;

    let mut ix = 0usize;
    for (&hi, &qxi) in st.depth.iter().zip(st.qx.iter()) {
        if hi > DRY_DEPTH_EPS {
            sum_h += hi;
            sum_hx += hi * ((ix as f64 + 0.5) * dx);
            sum_qx += qxi;
        }
        ix += 1;
        if ix == w {
            ix = 0;
        }
    }

    if sum_h <= 0.0 {
        (0.0, 0.0)
    } else {
        (sum_hx / sum_h, sum_qx / sum_h)
    }
}

/// Integrates a dry Coulomb sliding block along the centerline bed profile:
/// `dv/dt = g (sin θ − μ cos θ)` while moving, with exact stick-stop arrest.
#[allow(clippy::too_many_arguments)]
pub(crate) fn step_coulomb_block(
    block_x: &mut f64,
    block_v: &mut f64,
    bed: &[f64],
    width: usize,
    height: usize,
    dx: f64,
    mu: f64,
    dt_s: f64,
) {
    let row_start = (height / 2) * width;
    let Some(bed_row) = bed.get(row_start..row_start + width) else {
        return;
    };
    let min_x = 0.5 * dx;
    let max_x = (width as f64 - 0.5) * dx;
    let substeps = (dt_s / 0.02) as usize + 1;
    let sub_dt = dt_s / (substeps as f64);

    for _ in 0..substeps {
        let ix = clamp_f64(*block_x / dx - 0.5, 0.0, (width - 1) as f64) as usize;
        let kl = ix.saturating_sub(1);
        let kr = (ix + 1).min(width - 1);
        let (Some(&bl), Some(&br)) = (bed_row.get(kl), bed_row.get(kr)) else {
            break;
        };
        let bx = (br - bl) / (((kr - kl).max(1) as f64) * dx);
        let cos_t = 1.0 / sqrt(1.0 + bx * bx);
        let sin_t = -bx * cos_t;
        let v_pre = *block_v + GRAVITY * sin_t * sub_dt;
        let j_coulomb = mu * GRAVITY * cos_t * sub_dt;
        let v_new = if v_pre.abs() <= j_coulomb {
            0.0
        } else if v_pre > 0.0 {
            v_pre - j_coulomb
        } else {
            v_pre + j_coulomb
        };
        let next_x = *block_x + 0.5 * (*block_v + v_new) * sub_dt;
        if next_x <= min_x || next_x >= max_x {
            *block_x = clamp_f64(next_x, min_x, max_x);
            *block_v = 0.0;
        } else {
            *block_x = next_x;
            *block_v = v_new;
        }
    }
}

/// Summarizes peak powder height, peak optical opacity, hit chalet count,
/// and peak chalet impact pressure (kPa) for telemetry output.
fn summarize_powder_and_chalets(field: &AvalancheField) -> (f64, f64, usize, f64) {
    let st = field.state();
    let mut powder_peak_h = 0.0_f64;
    let mut powder_peak_rho = 0.0_f64;
    for (&ph, &pr) in st.powder_height.iter().zip(st.powder_density.iter()) {
        if ph > powder_peak_h {
            powder_peak_h = ph;
        }
        if pr > powder_peak_rho {
            powder_peak_rho = pr;
        }
    }
    let powder_peak_opt = optical_density(powder_peak_rho, st.powder_params.optical_kappa);

    let mut chalets_hit = 0usize;
    let mut chalet_max_kpa = 0.0_f64;
    for &(cx, cz) in CHALET_POSITIONS {
        let s = field.sample_at(cx, cz);
        if s.depth_m > 0.25 {
            chalets_hit += 1;
        }
        let kpa = s.impact_pressure_pa * 1.0e-3;
        if kpa > chalet_max_kpa {
            chalet_max_kpa = kpa;
        }
    }
    (powder_peak_h, powder_peak_opt, chalets_hit, chalet_max_kpa)
}

/// Appends the 32-point longitudinal centerline profile array items to `out`.
fn write_centerline_profile(st: &AvalancheState, out: &mut String) {
    let iz = GRID_N / 2;
    let row_start = iz * GRID_N;
    let (Some(bed_row), Some(depth_row), Some(ph_row), Some(qx_row), Some(qz_row)) = (
        st.bed.get(row_start..row_start + GRID_N),
        st.depth.get(row_start..row_start + GRID_N),
        st.powder_height.get(row_start..row_start + GRID_N),
        st.qx.get(row_start..row_start + GRID_N),
        st.qz.get(row_start..row_start + GRID_N),
    ) else {
        return;
    };
    let density = st.params.density;
    for k in 0..32 {
        if k > 0 {
            out.push(',');
        }
        let ix = (k * 2).min(GRID_N - 1);
        let x_m = (ix as f64 + 0.5) * CELL_SIZE_M;
        let bed = bed_row[ix];
        let depth = depth_row[ix];
        let ph = ph_row[ix];
        let speed = if depth > 1.0e-4 {
            let qx = qx_row[ix];
            let qz = qz_row[ix];
            sqrt(qx * qx + qz * qz) / depth
        } else {
            0.0
        };
        let kpa = impact_pressure_pa(density, speed) * 1.0e-3;
        let _ = write!(
            out,
            "[{:.0},{:.1},{:.2},{:.1},{:.1},{:.1}]",
            x_m, bed, depth, ph, speed, kpa
        );
    }
}

/// Writes a compact JSON telemetry document into `out`, including peak speed,
/// dynamic impact pressure (kPa), centre of mass and Savage-Hutter block-sliding
/// prediction, powder-cloud height, chalet protection status, analytical Voellmy
/// terminal speed, and a 32-point centerline profile.
pub(crate) fn format_readouts(
    kind: PresetKind,
    field: &AvalancheField,
    slab_depth_m: f64,
    berm_count: usize,
    tracker: &BlockTracker,
    out: &mut String,
) {
    out.clear();
    let st = field.state();
    let p = &st.params;
    let (com_x, com_v) = centre_of_mass_summary(st);
    let (powder_peak_h, powder_peak_opt, chalets_hit, chalet_max_kpa) =
        summarize_powder_and_chalets(field);

    let crown_slope_rad = 38.0 * DEG_TO_RAD;
    let crown_fs = slab_factor_of_safety(
        p.weak_layer_cohesion_pa,
        p.density,
        slab_depth_m,
        crown_slope_rad,
        p.weak_layer_friction_deg,
    );
    let analytic_v = voellmy_terminal_velocity(p.mu, p.xi, slab_depth_m, crown_slope_rad);

    let _ = write!(
        out,
        concat!(
            "{{\"preset\":\"{}\",\"elapsedS\":{:.2},\"peakSpeedMps\":{:.2},",
            "\"peakImpactKpa\":{:.1},\"totalVolumeM3\":{:.0},\"initialVolumeM3\":{:.0},",
            "\"entrainedVolumeM3\":{:.0},\"frontDistanceM\":{:.1},",
            "\"centerOfMassXM\":{:.1},\"centerOfMassSpeedMps\":{:.2},",
            "\"blockPredictedXM\":{:.1},\"blockPredictedSpeedMps\":{:.2},",
            "\"initialCenterXM\":{:.1},",
            "\"powderPeakHeightM\":{:.1},\"powderPeakOptical\":{:.2},",
            "\"crownFactorOfSafety\":{:.2},\"analyticTerminalMps\":{:.1},",
            "\"mu\":{:.3},\"xi\":{:.0},\"slabDepthM\":{:.2},",
            "\"entrainmentOn\":{},\"bermCount\":{},\"chaletsHit\":{},",
            "\"chaletMaxImpactKpa\":{:.1},\"isArrested\":{},\"profile\":["
        ),
        kind.slug(),
        st.elapsed_s,
        st.peak_speed_mps,
        st.peak_impact_pa * 1.0e-3,
        st.total_volume_m3,
        st.initial_volume_m3,
        st.entrained_volume_m3,
        st.front_x_m,
        com_x,
        com_v,
        tracker.block_x_m,
        tracker.block_v_mps,
        tracker.initial_com_x_m,
        powder_peak_h,
        powder_peak_opt,
        crown_fs.min(9.99),
        analytic_v,
        p.mu,
        p.xi,
        slab_depth_m,
        if p.entrainment_rate > 0.0 {
            "true"
        } else {
            "false"
        },
        berm_count,
        chalets_hit,
        chalet_max_kpa,
        if st.is_arrested { "true" } else { "false" },
    );

    write_centerline_profile(st, out);
    out.push_str("]}");
}
