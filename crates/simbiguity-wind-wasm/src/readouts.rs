//! JSON telemetry and vertical boundary-layer profile serialization for
//! `simbiguity-wind-wasm`.

use std::fmt::Write as _;
use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_math::float::sqrt;
use simbiguity_math::Vec3;
use simbiguity_wind::{log_law_speed, WindField, SIGMA_U_OVER_USTAR};

use crate::presets::{SceneKind, WORLD_SPAN_M};

/// Sample heights above ground (m) for the live vertical wind-profile chart.
pub const PROFILE_HEIGHTS_M: [f64; 10] = [0.5, 1.5, 3.0, 6.0, 10.0, 18.0, 30.0, 50.0, 80.0, 120.0];

/// Formats physical readouts and vertical wind profiles at upwind/valley,
/// crest/center, and downwind/lee/forest probes as JSON into `out`.
pub(crate) fn format_readouts(
    wf: &WindField,
    kind: SceneKind,
    roughness_m: f64,
    grass_mean_bend: f64,
    out: &mut String,
) {
    out.clear();
    let st = wf.state();
    let mid_z = WORLD_SPAN_M * 0.5;
    let x_upwind = WORLD_SPAN_M * 0.14;
    let x_center = WORLD_SPAN_M * 0.50;
    let x_downwind = WORLD_SPAN_M * 0.78;

    let sample_speed_10 = |x: f64| -> f64 {
        let h = wf.terrain_height_at(x, mid_z);
        let v = wf.mean_wind_at(Vec3::new(x, h + 10.0, mid_z));
        sqrt(v.x * v.x + v.z * v.z)
    };
    let sample_inst_10 = |x: f64| -> f64 {
        let h = wf.terrain_height_at(x, mid_z);
        let v = wf.wind_at(Vec3::new(x, h + 10.0, mid_z));
        sqrt(v.x * v.x + v.z * v.z)
    };

    let u_upwind = sample_speed_10(x_upwind);
    let u_center = sample_speed_10(x_center);
    let u_downwind = sample_speed_10(x_downwind);
    let u_inst_center = sample_inst_10(x_center);

    let speed_up_pct = if u_upwind > 1e-4 {
        ((u_center - u_upwind) / u_upwind) * 100.0
    } else {
        0.0
    };
    let lee_ratio = if u_upwind > 1e-4 {
        u_downwind / u_upwind
    } else {
        1.0
    };

    let u_star_up = wf.friction_velocity_at(x_upwind, mid_z);
    let u_star_down = wf.friction_velocity_at(x_downwind, mid_z);
    let z0_up = wf.roughness_at(x_upwind, mid_z);
    let gust_center = wf.gust_envelope_at(Vec3::new(
        x_center,
        wf.terrain_height_at(x_center, mid_z) + 10.0,
        mid_z,
    ));

    let prof_center = wf.profile_at(x_center, mid_z, &PROFILE_HEIGHTS_M);
    let prof_downwind = wf.profile_at(x_downwind, mid_z, &PROFILE_HEIGHTS_M);

    let _ = write!(
        out,
        "{{\"scene\":\"{}\",\"elapsed_s\":{:.2},\"mean_speed_m_s\":{:.2},\"from_deg\":{:.1},\"roughness_m\":{:.4},\"u_star_m_s\":{:.3},\"u_star_down_m_s\":{:.3},\"upwind_10m_m_s\":{:.2},\"center_10m_m_s\":{:.2},\"center_inst_m_s\":{:.2},\"downwind_10m_m_s\":{:.2},\"speed_up_pct\":{:.1},\"lee_ratio\":{:.2},\"sigma_u_over_ustar\":{:.2},\"gust_envelope\":{:.3},\"grass_bend_pct\":{:.1},\"max_divergence\":{:.3e},\"profile_z\":[",
        kind.slug(),
        st.elapsed_s,
        st.mean_speed_m_s,
        st.from_deg,
        roughness_m,
        u_star_up,
        u_star_down,
        u_upwind,
        u_center,
        u_inst_center,
        u_downwind,
        speed_up_pct,
        lee_ratio,
        SIGMA_U_OVER_USTAR,
        gust_center,
        grass_mean_bend * 100.0,
        st.max_divergence,
    );

    for (i, &z) in PROFILE_HEIGHTS_M.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{z:.1}");
    }
    out.push_str("],\"profile_center\":[");
    for (i, &u) in prof_center.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{u:.2}");
    }
    out.push_str("],\"profile_downwind\":[");
    for (i, &u) in prof_downwind.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "{u:.2}");
    }
    out.push_str("],\"profile_log_law\":[");
    for (i, &z) in PROFILE_HEIGHTS_M.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let u = log_law_speed(z, u_star_up, z0_up, 0.0);
        let _ = write!(out, "{u:.2}");
    }
    out.push_str("]}");
}
