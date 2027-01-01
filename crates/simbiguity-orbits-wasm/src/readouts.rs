//! JSON readout formatting for the sidebar telemetry and charts.

use std::fmt::Write as _;
use std::string::String;

use crate::presets::{PresetKind, ScaleMode};

/// Telemetry snapshot formatted to JSON for the browser sidebar & charts.
#[derive(Debug, Clone)]
pub struct OrbitsReadoutData<'a> {
    /// Active preset.
    pub preset: PresetKind,
    /// Active scale mode.
    pub scale_mode: ScaleMode,
    /// Active integrator name.
    pub integrator_name: &'static str,
    /// Elapsed simulation time in days.
    pub elapsed_days: f64,
    /// Configured time rate (days per real second).
    pub days_per_sec: f64,
    /// Relative mechanical energy error `|ΔE / E₀|`.
    pub rel_energy_err: f64,
    /// Relative angular momentum magnitude error `|ΔL / L₀|`.
    pub rel_ang_mom_err: f64,
    /// Mercury instantaneous speed (`km/s`).
    pub mercury_speed_km_s: f64,
    /// Mercury perihelion speed (`km/s`).
    pub mercury_peri_km_s: f64,
    /// Mercury aphelion speed (`km/s`).
    pub mercury_aph_km_s: f64,
    /// Relative spread across the 12 equal-time Mercury wedges.
    pub equal_area_spread: f64,
    /// Hohmann Δv1 (`km/s`).
    pub hohmann_dv1_km_s: f64,
    /// Hohmann Δv2 (`km/s`).
    pub hohmann_dv2_km_s: f64,
    /// Hohmann total Δv (`km/s`).
    pub hohmann_total_km_s: f64,
    /// Hohmann transfer duration (`days`).
    pub hohmann_time_days: f64,
    /// Hohmann remaining days to arrival.
    pub hohmann_remaining_days: f64,
    /// Spacecraft heliocentric radius (`AU`).
    pub craft_radius_au: f64,
    /// Spacecraft heliocentric speed (`km/s`).
    pub craft_speed_km_s: f64,
    /// Spacecraft transfer phase label.
    pub craft_status: &'static str,
    /// Number of bound L4/L5 Trojans.
    pub trojans_bound: usize,
    /// Total L4/L5 Trojans seeded.
    pub trojans_total: usize,
    /// Max angular deviation from 60° ahead/behind Jupiter (deg).
    pub trojans_max_dev_deg: f64,
    /// Number of L1 particles that escaped (> 0.1 AU from L1).
    pub l1_escaped: usize,
    /// Total L1 particles seeded.
    pub l1_total: usize,
    /// Sun–Earth L1 distance (`km`) for reference readout.
    pub sun_earth_l1_km: f64,
    /// Jupiter mass ratio `μ`.
    pub jupiter_mu: f64,
    /// Neptune–Pluto period ratio (`T_Pluto / T_Neptune`).
    pub neptune_pluto_ratio: f64,
    /// Current resonant angle `φ = 3λ♇ − 2λ♆ − ϖ♇` (deg).
    pub resonance_angle_deg: f64,
    /// Libration half-amplitude (deg).
    pub resonance_half_amp_deg: f64,
    /// Libration classification (`"Librating"` or `"Circulating"`).
    pub resonance_status: &'static str,
    /// Minimum Neptune–Pluto distance observed (`AU`).
    pub neptune_pluto_min_au: f64,
    /// Sampled resonance series `(year, phi_deg)` for chart rendering.
    pub resonance_series: &'a [(f64, f64)],
    /// Sampled integrator showdown series `(year, yoshida_err, leapfrog_err, rk4_err)`.
    pub showdown_series: &'a [(f64, f64, f64, f64)],
    /// Kozai preset initial planet inclination `i₀` (deg).
    pub kozai_init_incl_deg: f64,
    /// Kozai preset live planet osculating eccentricity `e`.
    pub kozai_eccentricity: f64,
    /// Kozai preset live planet osculating inclination `i` (deg).
    pub kozai_inclination_deg: f64,
    /// Kozai preset live conserved quantity `√(1 − e²)·cos i`.
    pub kozai_constant: f64,
    /// Kozai preset relative drift of `√(1 − e²)·cos i` from initial value.
    pub kozai_constant_drift: f64,
    /// Kozai preset analytical quadrupole peak eccentricity `e_max = √(1 − (5/3) cos² i₀)`.
    pub kozai_predicted_e_max: f64,
    /// Kozai preset maximum eccentricity observed so far in this run.
    pub kozai_observed_e_max: f64,
    /// Sampled Kozai history `(year, eccentricity, inclination_deg)` for chart rendering.
    pub kozai_series: &'a [(f64, f64, f64)],
}

/// Writes `data` as compact JSON into `out`.
pub fn format_readouts(data: &OrbitsReadoutData<'_>, out: &mut String) {
    out.clear();
    let _ = write!(
        out,
        "{{\"preset\":\"{}\",\"scaleMode\":\"{}\",\"scaleLabel\":\"{}\",\"integrator\":\"{}\",\
         \"elapsedDays\":{:.3},\"elapsedYears\":{:.4},\"daysPerSec\":{:.2},\
         \"relEnergyErr\":{:.6e},\"relAngMomErr\":{:.6e},\
         \"mercurySpeedKmS\":{:.3},\"mercuryPeriKmS\":{:.3},\"mercuryAphKmS\":{:.3},\
         \"equalAreaSpread\":{:.6e},\
         \"hohmannDv1KmS\":{:.3},\"hohmannDv2KmS\":{:.3},\"hohmannTotalKmS\":{:.3},\
         \"hohmannTimeDays\":{:.2},\"hohmannRemainingDays\":{:.2},\
         \"craftRadiusAu\":{:.4},\"craftSpeedKmS\":{:.3},\"craftStatus\":\"{}\",\
         \"trojansBound\":{},\"trojansTotal\":{},\"trojansMaxDevDeg\":{:.2},\
         \"l1Escaped\":{},\"l1Total\":{},\"sunEarthL1Km\":{:.0},\"jupiterMu\":{:.6e},\
         \"neptunePlutoRatio\":{:.4},\"resonanceAngleDeg\":{:.2},\
         \"resonanceHalfAmpDeg\":{:.2},\"resonanceStatus\":\"{}\",\
         \"neptunePlutoMinAu\":{:.3},\
         \"kozaiInitInclDeg\":{:.2},\"kozaiEccentricity\":{:.4},\
         \"kozaiInclinationDeg\":{:.2},\"kozaiConstant\":{:.4},\
         \"kozaiConstantDrift\":{:.4e},\"kozaiPredictedEMax\":{:.4},\
         \"kozaiObservedEMax\":{:.4},\"resonanceSeries\":[",
        data.preset.slug(),
        if data.scale_mode == ScaleMode::Orrery {
            "orrery"
        } else {
            "true"
        },
        data.scale_mode.label(),
        data.integrator_name,
        data.elapsed_days,
        data.elapsed_days / 365.25,
        data.days_per_sec,
        data.rel_energy_err,
        data.rel_ang_mom_err,
        data.mercury_speed_km_s,
        data.mercury_peri_km_s,
        data.mercury_aph_km_s,
        data.equal_area_spread,
        data.hohmann_dv1_km_s,
        data.hohmann_dv2_km_s,
        data.hohmann_total_km_s,
        data.hohmann_time_days,
        data.hohmann_remaining_days,
        data.craft_radius_au,
        data.craft_speed_km_s,
        data.craft_status,
        data.trojans_bound,
        data.trojans_total,
        data.trojans_max_dev_deg,
        data.l1_escaped,
        data.l1_total,
        data.sun_earth_l1_km,
        data.jupiter_mu,
        data.neptune_pluto_ratio,
        data.resonance_angle_deg,
        data.resonance_half_amp_deg,
        data.resonance_status,
        data.neptune_pluto_min_au,
        data.kozai_init_incl_deg,
        data.kozai_eccentricity,
        data.kozai_inclination_deg,
        data.kozai_constant,
        data.kozai_constant_drift,
        data.kozai_predicted_e_max,
        data.kozai_observed_e_max,
    );

    for (i, &(yr, phi)) in data.resonance_series.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{yr:.1},{phi:.2}]");
    }
    out.push_str("],\"showdownSeries\":[");
    for (i, &(yr, ey, el, er)) in data.showdown_series.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{yr:.2},{ey:.3e},{el:.3e},{er:.3e}]");
    }
    out.push_str("],\"kozaiSeries\":[");
    for (i, &(yr, e, inc_deg)) in data.kozai_series.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "[{yr:.1},{e:.4},{inc_deg:.2}]");
    }
    out.push_str("]}");
}
