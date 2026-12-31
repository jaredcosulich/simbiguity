//! Deterministic JSON readout formatting for the Hurricanes showcase, including
//! storm scalars, coastal surge breakdown, and radial `V(r)` / `p(r)` profile
//! samples for the profile canvas chart.

use std::fmt::Write;
use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_hurricanes::{coriolis_parameter, HollandVortex, Storm, M_S_TO_KNOTS};
use simbiguity_math::{float, Vec2};

use crate::presets::{CameraMode, PresetKind, TOWN_POS_PHYS_M};

/// Number of radial profile samples emitted from `0` to `240 km`.
const PROFILE_SAMPLES: usize = 49;

/// Writes the live telemetry JSON into `out`.
#[allow(clippy::too_many_arguments)]
pub fn format_readouts(
    preset: PresetKind,
    camera_mode: CameraMode,
    storm: &Storm,
    sst_c: f64,
    outflow_c: f64,
    landfall_steered: bool,
    out: &mut String,
) {
    out.clear();
    let st = storm.state();
    let cat = storm.category();
    let f = coriolis_parameter(st.lat_deg);
    let vmax_kt = st.vmax_m_s * M_S_TO_KNOTS;
    let pi_kt = st.potential_intensity_m_s * M_S_TO_KNOTS;
    let forward_speed = float::sqrt(
        st.translation_m_s.x * st.translation_m_s.x + st.translation_m_s.y * st.translation_m_s.y,
    );

    // Eye wind sampled at 0.08 * R_m inside the calm eye.
    let eye_probe = Vec2::new(st.center_m.x + 0.08 * st.rmax_m, st.center_m.y);
    let eye_vec = storm.wind_at(eye_probe);
    let eye_wind_ms = float::sqrt(eye_vec.x * eye_vec.x + eye_vec.y * eye_vec.y);

    // Coastal surge at the marked coastal town.
    let surge = storm.surge_at(TOWN_POS_PHYS_M);
    let town_wind_vec = storm.wind_at(TOWN_POS_PHYS_M);
    let town_wind_ms =
        float::sqrt(town_wind_vec.x * town_wind_vec.x + town_wind_vec.y * town_wind_vec.y);

    let vortex = storm.vortex();

    let _ = write!(
        out,
        concat!(
            "{{\"preset\":\"{}\",",
            "\"cameraMode\":\"{}\",",
            "\"category\":\"{}\",",
            "\"categoryNumber\":{},",
            "\"centralPressureHpa\":{:.2},",
            "\"ambientPressureHpa\":{:.2},",
            "\"vmaxMs\":{:.2},",
            "\"vmaxKt\":{:.1},",
            "\"potentialIntensityMs\":{:.2},",
            "\"potentialIntensityKt\":{:.1},",
            "\"rmaxKm\":{:.1},",
            "\"hollandB\":{:.2},",
            "\"latDeg\":{:.1},",
            "\"coriolisF\":{:.6e},",
            "\"sstC\":{:.1},",
            "\"outflowC\":{:.1},",
            "\"enthalpyDk\":{:.1},",
            "\"forwardSpeedMs\":{:.2},",
            "\"overLand\":{},",
            "\"landfallSteered\":{},",
            "\"hoursOverLand\":{:.2},",
            "\"elapsedHours\":{:.2},",
            "\"centerXKm\":{:.1},",
            "\"centerYKm\":{:.1},",
            "\"eyeWindMs\":{:.2},",
            "\"surgeTotalM\":{:.2},",
            "\"surgeInverseBarometerM\":{:.2},",
            "\"surgeWindSetupM\":{:.2},",
            "\"surgeTownWindMs\":{:.2},",
            "\"radialProfile\":["
        ),
        preset.slug(),
        camera_mode.as_str(),
        cat.label(),
        cat.number(),
        st.central_pressure_hpa,
        storm.config().ambient_pressure_hpa,
        st.vmax_m_s,
        vmax_kt,
        st.potential_intensity_m_s,
        pi_kt,
        st.rmax_m * 0.001,
        st.holland_b,
        st.lat_deg,
        f,
        sst_c,
        outflow_c,
        storm.environment().enthalpy_disequilibrium_j_kg,
        forward_speed,
        st.over_land,
        landfall_steered,
        st.hours_over_land,
        st.time_s / 3600.0,
        st.center_m.x * 0.001,
        st.center_m.y * 0.001,
        eye_wind_ms,
        surge.total_m,
        surge.inverse_barometer_m,
        surge.wind_setup_m,
        town_wind_ms,
    );

    let dp_hpa = vortex.pressure_deficit_hpa();
    let dp_pa = dp_hpa * 100.0;
    let b_over_rho = vortex.b / vortex.air_density;
    let f_abs = float::abs(vortex.coriolis_parameter());

    for i in 0..PROFILE_SAMPLES {
        let r_km = (i as f64) * 5.0; // 0 .. 240 km in 5 km steps
        let (v_ms, p_hpa) =
            eval_radial_profile_sample(&vortex, dp_hpa, dp_pa, b_over_rho, f_abs, r_km * 1000.0);
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"rKm\":{:.1},\"vMs\":{:.2},\"pHpa\":{:.2}}}",
            r_km, v_ms, p_hpa
        );
    }
    out.push_str("]}");
}

/// Evaluates surface wind speed (`m/s`) and sea-level pressure (`hPa`) at radius
/// `r_m` using a single shared `powf`/`exp` evaluation per radial sample.
#[inline]
pub(crate) fn eval_radial_profile_sample(
    vortex: &HollandVortex,
    dp_hpa: f64,
    dp_pa: f64,
    b_over_rho: f64,
    f_abs: f64,
    r_m: f64,
) -> (f64, f64) {
    if r_m <= 0.0 {
        return (0.0, vortex.central_pressure_hpa);
    }
    let ratio_b = float::powf(vortex.rmax_m / r_m, vortex.b);
    if ratio_b > 700.0 {
        return (0.0, vortex.central_pressure_hpa);
    }
    let exp_neg = float::exp(-ratio_b);
    let p = vortex.central_pressure_hpa + dp_hpa * exp_neg;
    let vg = if dp_pa > 0.0 {
        let half_rf = 0.5 * r_m * f_abs;
        let p_term = b_over_rho * ratio_b * dp_pa * exp_neg;
        (float::sqrt(p_term + half_rf * half_rf) - half_rf).max(0.0)
    } else {
        0.0
    };
    (vortex.surface_reduction * vg, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies `eval_radial_profile_sample` matches `HollandVortex::gradient_wind_at`
    /// and `pressure_at` across center (`r = 0`), deep eye (`ratio_b > 700`), eyewall,
    /// outer bands, and zero-deficit storms.
    #[test]
    fn eval_radial_profile_sample_matches_vortex_methods_across_regimes() {
        let vortex = HollandVortex::new(945.0, 1012.0, 38_000.0, 1.55, 22.0).expect("vortex");
        let dp_hpa = vortex.pressure_deficit_hpa();
        let dp_pa = dp_hpa * 100.0;
        let b_over_rho = vortex.b / vortex.air_density;
        let f_abs = float::abs(vortex.coriolis_parameter());

        for &r_m in &[0.0, 10.0, 5_000.0, 38_000.0, 120_000.0, 240_000.0] {
            let (v_ms, p_hpa) =
                eval_radial_profile_sample(&vortex, dp_hpa, dp_pa, b_over_rho, f_abs, r_m);
            let ref_v = vortex.surface_reduction * vortex.gradient_wind_at(r_m);
            let ref_p = vortex.pressure_at(r_m);
            assert!(
                (v_ms - ref_v).abs() <= 1e-12,
                "r={r_m}: wind {v_ms} != {ref_v}"
            );
            assert!(
                (p_hpa - ref_p).abs() <= 1e-12,
                "r={r_m}: pressure {p_hpa} != {ref_p}"
            );
        }

        // Zero pressure deficit produces zero wind and ambient pressure everywhere.
        let flat = HollandVortex::new(1012.0, 1012.0, 38_000.0, 1.5, 20.0).expect("flat vortex");
        let (v0, p0) = eval_radial_profile_sample(
            &flat,
            0.0,
            0.0,
            flat.b / flat.air_density,
            float::abs(flat.coriolis_parameter()),
            38_000.0,
        );
        assert_eq!(v0, 0.0);
        assert_eq!(p0, 1012.0);
    }
}
