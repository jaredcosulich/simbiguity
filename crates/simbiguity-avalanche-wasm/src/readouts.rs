//! JSON telemetry readouts and longitudinal centerline profile formatter for
//! `simbiguity-avalanche-wasm`.

use std::fmt::Write;
use std::string::String;

use simbiguity_avalanche::{
    impact_pressure_pa, optical_density, slab_factor_of_safety, voellmy_terminal_velocity,
    AvalancheField, DEG_TO_RAD,
};
use simbiguity_core::Simulation;
use simbiguity_math::float::sqrt;

use crate::presets::{PresetKind, CELL_SIZE_M, CHALET_POSITIONS, GRID_N};

/// Writes a compact JSON telemetry document into `out`, including peak speed,
/// dynamic impact pressure (kPa), powder-cloud height, chalet protection status,
/// analytical Voellmy terminal speed, and a 32-point centerline profile.
pub(crate) fn format_readouts(
    kind: PresetKind,
    field: &AvalancheField,
    slab_depth_m: f64,
    berm_count: usize,
    out: &mut String,
) {
    out.clear();
    let st = field.state();
    let p = &st.params;

    let mut powder_peak_h = 0.0_f64;
    let mut powder_peak_rho = 0.0_f64;
    for i in 0..st.powder_density.len() {
        if st.powder_height[i] > powder_peak_h {
            powder_peak_h = st.powder_height[i];
        }
        if st.powder_density[i] > powder_peak_rho {
            powder_peak_rho = st.powder_density[i];
        }
    }
    let powder_peak_opt = optical_density(powder_peak_rho, st.powder_params.optical_kappa);

    // Count how many valley chalets experience significant flow depth (> 0.25 m).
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

    // 32-point longitudinal centerline profile along z = 256 m (iz = GRID_N / 2).
    let iz = GRID_N / 2;
    for k in 0..32 {
        if k > 0 {
            out.push(',');
        }
        let ix = (k * 2).min(GRID_N - 1);
        let idx = iz * GRID_N + ix;
        let x_m = (ix as f64 + 0.5) * CELL_SIZE_M;
        let bed = st.bed[idx];
        let depth = st.depth[idx];
        let ph = st.powder_height[idx];
        let speed = if depth > 1.0e-4 {
            sqrt(st.qx[idx] * st.qx[idx] + st.qz[idx] * st.qz[idx]) / depth
        } else {
            0.0
        };
        let kpa = impact_pressure_pa(p.density, speed) * 1.0e-3;
        let _ = write!(
            out,
            "[{:.0},{:.1},{:.2},{:.1},{:.1},{:.1}]",
            x_m, bed, depth, ph, speed, kpa
        );
    }
    out.push_str("]}");
}
