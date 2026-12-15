//! JSON readout serializer for the interactive Aurora showcase sidebar and
//! altitude-vs-emission spectral profile chart.

use std::fmt::Write as _;
use std::string::String;

use simbiguity_aurora::{AuroraCurtainSim, DipoleField, DEFAULT_ATMOSPHERE_ALT_KM};
use simbiguity_core::Simulation;

use crate::dipole_scene::DipoleBottleState;
use crate::presets::PresetKind;

/// Formats live simulation metrics and altitude spectral profile samples as JSON.
pub(crate) fn format_readouts(
    kind: PresetKind,
    sim: &AuroraCurtainSim,
    dipole_state: &DipoleBottleState,
    out: &mut String,
) {
    out.clear();
    let state = sim.state();
    let model = state.emission_model();
    let (peak_g, peak_r, peak_v) = model.peak_altitudes_km();
    let oval_lat = state.oval_latitude_deg();
    let l_shell = DipoleField::auroral_oval_l_shell(state.kp_index);
    let dipole = DipoleField::earth();
    let loss_cone_deg = dipole
        .loss_cone_angle_rad(l_shell.max(1.5), DEFAULT_ATMOSPHERE_ALT_KM)
        .unwrap_or(0.0)
        * (180.0 / core::f64::consts::PI);
    let b_eq_nt = dipole.equatorial_field_t(l_shell.max(1.5)) * 1e9;
    let power_gw = state.hemispheric_power_gw();
    let energy_drift = dipole_state.relative_energy_drift();
    let total_bounces: u32 = dipole_state
        .particles
        .iter()
        .map(|p| p.mirror_bounces)
        .sum();
    let total_precip: u32 = dipole_state
        .particles
        .iter()
        .map(|p| p.precipitations)
        .sum();

    let _ = write!(
        out,
        concat!(
            "{{\"preset\":\"{}\",",
            "\"timeS\":{:.3},",
            "\"kp\":{:.2},",
            "\"energyKev\":{:.2},",
            "\"ovalLatDeg\":{:.1},",
            "\"lShell\":{:.2},",
            "\"lossConeDeg\":{:.2},",
            "\"bEqNt\":{:.1},",
            "\"powerGw\":{:.1},",
            "\"peakGreenKm\":{:.1},",
            "\"peakRedKm\":{:.1},",
            "\"peakVioletKm\":{:.1},",
            "\"redAboveGreenKm\":{:.1},",
            "\"energyDrift\":{:.3e},",
            "\"mirrorBounces\":{},",
            "\"precipitations\":{},",
            "\"profile\":["
        ),
        kind.slug(),
        state.time_s,
        state.kp_index,
        state.electron_energy_kev,
        oval_lat,
        l_shell,
        loss_cone_deg,
        b_eq_nt,
        power_gw,
        peak_g,
        peak_r,
        peak_v,
        peak_r - peak_g,
        energy_drift,
        total_bounces,
        total_precip,
    );

    // 28 altitude samples from 85 km to 355 km for the live 2D spectral profile chart.
    let n_pts = 28usize;
    for i in 0..n_pts {
        let alt_km = 85.0 + (i as f64) * 10.0;
        let s = model.sample(alt_km, 1.0);
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "[{:.0},{:.4},{:.4},{:.4}]",
            alt_km, s.green_5577, s.red_6300, s.violet_4278
        );
    }
    out.push_str("]}");
}
