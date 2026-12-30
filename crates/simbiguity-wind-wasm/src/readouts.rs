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

/// Samples horizontal steady (or instantaneous when `instantaneous` is true)
/// wind speed at 10 m AGL above `(x, z)`.
#[inline]
fn sample_speed_10m(wf: &WindField, x: f64, z: f64, instantaneous: bool) -> f64 {
    let h = wf.terrain_height_at(x, z);
    let pos = Vec3::new(x, h + 10.0, z);
    let v = if instantaneous {
        wf.wind_at(pos)
    } else {
        wf.mean_wind_at(pos)
    };
    sqrt(v.x * v.x + v.z * v.z)
}

/// Appends comma-separated steady horizontal speeds (m/s) along
/// [`PROFILE_HEIGHTS_M`] above `(x, z)` directly into `out` without allocating.
fn write_vertical_profile(wf: &WindField, x: f64, z: f64, out: &mut String) {
    let h = wf.terrain_height_at(x, z);
    for (i, &agl) in PROFILE_HEIGHTS_M.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let v = wf.mean_wind_at(Vec3::new(x, h + agl, z));
        let u = sqrt(v.x * v.x + v.z * v.z);
        let _ = write!(out, "{u:.2}");
    }
}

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

    let u_upwind = sample_speed_10m(wf, x_upwind, mid_z, false);
    let u_center = sample_speed_10m(wf, x_center, mid_z, false);
    let u_downwind = sample_speed_10m(wf, x_downwind, mid_z, false);
    let u_inst_center = sample_speed_10m(wf, x_center, mid_z, true);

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
    write_vertical_profile(wf, x_center, mid_z, out);
    out.push_str("],\"profile_downwind\":[");
    write_vertical_profile(wf, x_downwind, mid_z, out);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::{build_preset_terrain, build_wind_field};

    /// Verifies `format_readouts` writes complete JSON into a pre-reserved
    /// buffer without reallocating and handles zero-wind (still-air) ratios.
    #[test]
    fn format_readouts_reuses_buffer_and_handles_still_air() {
        let terrain = build_preset_terrain(SceneKind::WindOverRidge, 0.03);
        let mut wf =
            build_wind_field(SceneKind::WindOverRidge, &terrain, 11.0, 270.0).expect("ridge field");

        let mut buf = String::with_capacity(1024);
        let ptr_before = buf.as_ptr();
        let cap_before = buf.capacity();
        format_readouts(&wf, SceneKind::WindOverRidge, 0.03, 0.35, &mut buf);
        assert_eq!(buf.as_ptr(), ptr_before);
        assert_eq!(buf.capacity(), cap_before);
        assert!(buf.contains("\"scene\":\"ridge\""));
        assert!(buf.contains("\"profile_center\":["));
        assert!(buf.contains("\"profile_downwind\":["));
        assert!(buf.ends_with("]}"));

        // Still air exercises zero-upwind fallback paths without NaN.
        wf.set_mean_wind(0.0, 270.0, 10.0).expect("still air");
        format_readouts(&wf, SceneKind::WindOverRidge, 0.03, 0.0, &mut buf);
        assert!(buf.contains("\"speed_up_pct\":0.0"));
        assert!(buf.contains("\"lee_ratio\":1.00"));
        assert!(!buf.contains("NaN"));
    }
}
