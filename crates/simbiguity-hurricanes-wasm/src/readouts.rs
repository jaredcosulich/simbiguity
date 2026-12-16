//! Deterministic JSON readout formatting for the Hurricanes showcase, including
//! storm scalars, coastal surge breakdown, and radial `V(r)` / `p(r)` profile
//! samples for the profile canvas chart.

use std::fmt::Write;
use std::string::String;

use simbiguity_core::Simulation;
use simbiguity_hurricanes::{coriolis_parameter, Storm, M_S_TO_KNOTS};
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

    for i in 0..PROFILE_SAMPLES {
        let r_km = (i as f64) * 5.0; // 0 .. 240 km in 5 km steps
        let r_m = r_km * 1000.0;
        let v_ms = vortex.surface_reduction * vortex.gradient_wind_at(r_m);
        let p_hpa = vortex.pressure_at(r_m);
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
