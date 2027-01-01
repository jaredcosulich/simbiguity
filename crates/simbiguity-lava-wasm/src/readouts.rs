//! Compact JSON readout formatter for the 3D lava sidebar and rheology chart.

use std::fmt::Write as _;
use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_lava::{
    effective_viscosity, yield_stress, yield_thickness, LavaFlow, LavaParams, H_DRY,
};
use simbiguity_math::float::{ln, sin, sqrt};

use crate::presets::{SceneKind, CELL_SIZE_M, GRID_N};

/// Reference flank slope (8 degrees) used for critical yield-thickness readouts.
const REF_SLOPE_RAD: f64 = 8.0 * core::f64::consts::PI / 180.0;

/// Computes the flow front's representative temperature (K) among the farthest
/// wet cells from `(origin_x, origin_z)`.
fn front_temperature(flow: &LavaFlow, origin_x: f64, origin_z: f64) -> f64 {
    let st = flow.state();
    let runout = st.runout_distance_m(origin_x, origin_z, 0.05);
    if runout <= 1.0 {
        return st.max_temperature();
    }
    let threshold_r = runout * 0.85;
    let mut sum_t = 0.0_f64;
    let mut count = 0usize;
    for iz in 0..GRID_N {
        let wz = (iz as f64 + 0.5) * CELL_SIZE_M;
        let dz = wz - origin_z;
        for ix in 0..GRID_N {
            let idx = iz * GRID_N + ix;
            if st.thickness()[idx] >= 0.05 {
                let wx = (ix as f64 + 0.5) * CELL_SIZE_M;
                let dx = wx - origin_x;
                if sqrt(dx * dx + dz * dz) >= threshold_r {
                    sum_t += st.temperature()[idx];
                    count += 1;
                }
            }
        }
    }
    if count == 0 {
        st.max_temperature()
    } else {
        sum_t / count as f64
    }
}

/// Classifies the current flow regime for display in the sidebar HUD.
fn lava_regime_label(max_speed: f64, max_thickness: f64, vent_open: bool) -> &'static str {
    if max_speed < 0.015 && max_thickness > H_DRY {
        "Stalled (frozen below yield depth)"
    } else if !vent_open {
        "Cooling & slowing (vent closed)"
    } else {
        "Channelled flow with levées"
    }
}

/// Extracts `(runout_m, max_thickness_m, front_temp_k)` for the optional
/// secondary comparison flow.
fn compare_metrics(kind: SceneKind, secondary: Option<&LavaFlow>) -> (f64, f64, f64) {
    if let Some(sec) = secondary {
        let (vx2, vz2) = kind.secondary_vent();
        let ox2 = (vx2 as f64 + 0.5) * CELL_SIZE_M;
        let oz2 = (vz2 as f64 + 0.5) * CELL_SIZE_M;
        let sst = sec.state();
        (
            sst.runout_distance_m(ox2, oz2, 0.05),
            sst.max_thickness(),
            front_temperature(sec, ox2, oz2),
        )
    } else {
        (0.0, 0.0, 0.0)
    }
}

/// Precomputes the static 29-point basalt and andesite log10(viscosity) vs T
/// JSON suffix once so live ticks do not re-evaluate 58 viscosity curves.
pub(crate) fn build_rheology_curves_json() -> String {
    let mut out = String::with_capacity(512);
    let basalt_ref = LavaParams::basalt();
    let andesite_ref = LavaParams::andesite();
    const N_PTS: usize = 29;

    let _ = write!(out, "\"curve_t\":[");
    for i in 0..N_PTS {
        if i > 0 {
            out.push(',');
        }
        let t = 1050.0 + (i as f64) * 15.0;
        let _ = write!(out, "{t:.0}");
    }
    let _ = write!(out, "],\"curve_log_mu_basalt\":[");
    for i in 0..N_PTS {
        if i > 0 {
            out.push(',');
        }
        let t = 1050.0 + (i as f64) * 15.0;
        let lm = (ln(effective_viscosity(t, &basalt_ref)) / core::f64::consts::LN_10).min(9.0);
        let _ = write!(out, "{lm:.3}");
    }
    let _ = write!(out, "],\"curve_log_mu_andesite\":[");
    for i in 0..N_PTS {
        if i > 0 {
            out.push(',');
        }
        let t = 1050.0 + (i as f64) * 15.0;
        let lm = (ln(effective_viscosity(t, &andesite_ref)) / core::f64::consts::LN_10).min(9.0);
        let _ = write!(out, "{lm:.3}");
    }
    out.push_str("]}");
    out
}

/// Formats live lava telemetry and basalt/andesite log-viscosity curves as JSON
/// into `out`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn format_readouts(
    out: &mut String,
    kind: SceneKind,
    lava_code: u32,
    effusion_rate: f64,
    eruption_temp: f64,
    vent_open: bool,
    primary: &LavaFlow,
    secondary: Option<&LavaFlow>,
    rheology_curves_json: &str,
) {
    out.clear();
    let st = primary.state();
    let params = primary.params();
    let (vx, vz) = kind.primary_vent();
    let ox = (vx as f64 + 0.5) * CELL_SIZE_M;
    let oz = (vz as f64 + 0.5) * CELL_SIZE_M;

    let core_temp = st.max_temperature();
    let front_temp = front_temperature(primary, ox, oz);
    let eval_temp = if core_temp > 0.0 {
        core_temp
    } else {
        eruption_temp
    };
    let front_eval = if front_temp > 0.0 {
        front_temp
    } else {
        eval_temp
    };

    let mu_core = effective_viscosity(eval_temp, params);
    let mu_front = effective_viscosity(front_eval, params);
    let tau_core = yield_stress(eval_temp, params);
    let tau_front = yield_stress(front_eval, params);
    let hc_front = yield_thickness(tau_front, params.density, sin(REF_SLOPE_RAD));
    let runout_m = st.runout_distance_m(ox, oz, 0.05);
    let max_h = st.max_thickness();
    let max_speed = st.max_speed();
    let crust_pct = st.mean_crust_fraction() * 100.0;
    let stored_m3 = st.stored_volume_m3();
    let input_m3 = st.initial_volume_m3() + st.vent_input_volume_m3();
    let vol_err_pct = if input_m3 > 1.0e-9 {
        ((stored_m3 - input_m3) / input_m3) * 100.0
    } else {
        0.0
    };

    let (compare_runout_m, compare_max_h, compare_temp) = compare_metrics(kind, secondary);
    let lava_slug = if lava_code == 1 { "andesite" } else { "basalt" };
    let lava_label = if kind == SceneKind::Compare {
        "Basalt vs Andesite"
    } else if lava_code == 1 {
        "Andesite"
    } else {
        "Basalt"
    };
    let regime = lava_regime_label(max_speed, max_h, vent_open);

    let _ = write!(
        out,
        "{{\"scene\":\"{}\",\"lava\":\"{}\",\"lava_label\":\"{}\",\"vent_open\":{},\"is_compare\":{},",
        kind.slug(),
        lava_slug,
        lava_label,
        if vent_open { "true" } else { "false" },
        if secondary.is_some() { "true" } else { "false" },
    );
    let _ = write!(
        out,
        "\"elapsed_s\":{:.1},\"effusion_m3_s\":{:.1},\"eruption_temp_k\":{:.0},\"regime\":\"{}\",",
        st.time(),
        effusion_rate,
        eruption_temp,
        regime,
    );
    let _ = write!(
        out,
        "\"core_temp_k\":{:.0},\"front_temp_k\":{:.0},\"mu_core_pa_s\":{:.1},\"mu_front_pa_s\":{:.1},",
        core_temp, front_temp, mu_core, mu_front,
    );
    let _ = write!(
        out,
        "\"tau_core_pa\":{:.0},\"tau_front_pa\":{:.0},\"hc_front_m\":{:.2},\"runout_m\":{:.1},",
        tau_core,
        tau_front,
        if hc_front.is_finite() {
            hc_front.min(99.9)
        } else {
            99.9
        },
        runout_m,
    );
    let _ = write!(
        out,
        "\"max_thickness_m\":{:.2},\"max_speed_m_s\":{:.3},\"crust_pct\":{:.1},\"stored_m3\":{:.1},\"vol_err_pct\":{:.6},",
        max_h, max_speed, crust_pct, stored_m3, vol_err_pct,
    );
    let _ = write!(
        out,
        "\"compare_runout_m\":{:.1},\"compare_max_thickness_m\":{:.2},\"compare_front_temp_k\":{:.0},",
        compare_runout_m, compare_max_h, compare_temp,
    );
    out.push_str(rheology_curves_json);
}
