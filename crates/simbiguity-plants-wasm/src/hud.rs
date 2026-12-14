//! Leaf reflectance & transmittance spectrum plot (`simbiguity-plot`) and JSON
//! botanical readout serialization for [`crate::GardenView`].

use std::string::String;
use std::vec::Vec;

use simbiguity_colour::spectrum::{Spectrum, SAMPLES};
use simbiguity_plants::Plant;
use simbiguity_plot::json::{labels_json, push_fixed, push_sci, push_u64};
use simbiguity_plot::{flip_winding, Axes, Chart, Series};
use simbiguity_render::{Command, CommandBuffer, Mesh, Program};

use crate::fall::FallReadouts;

use crate::roots_sim::RootReadouts;

/// Built spectrum chart geometry, commands and JSON tick labels.
pub(crate) struct ChartOutput {
    pub meshes: Vec<Mesh>,
    pub commands: Vec<u32>,
    pub labels: String,
}

/// Builds the 380–780 nm leaf reflectance `R(λ)` and transmittance `T(λ)`
/// chart using `simbiguity-plot`.
pub(crate) fn build_spectrum_chart(plant: &Plant, width: f64, height: f64) -> ChartOutput {
    let optics = plant.leaf_optics();
    let mut refl = Series::new(SAMPLES);
    let mut trans = Series::new(SAMPLES);
    for i in 0..SAMPLES {
        let nm = Spectrum::wavelength(i);
        refl.push(nm, optics.reflectance.values[i]);
        trans.push(nm, optics.transmittance.values[i]);
    }

    let axes = Axes {
        x_min: 380.0,
        x_max: 780.0,
        y_min: 0.0,
        y_max: 0.82,
        px_x: 0.0,
        px_y: 0.0,
        px_w: width,
        px_h: height,
    };
    let chart = Chart {
        axes,
        series: std::vec![
            (&refl, [0.16, 0.54, 0.28, 1.0]),
            (&trans, [0.85, 0.42, 0.14, 0.85]),
        ],
    };
    let mut cmd = CommandBuffer::new();
    cmd.push(&Command::Clear([0.985, 0.985, 0.975, 1.0]));
    cmd.push(&Command::SetProgram(Program::Unlit));
    let (mut meshes, labels) = chart.draw(&mut cmd, 0);
    flip_winding(&mut meshes);
    ChartOutput {
        meshes,
        commands: cmd.words().to_vec(),
        labels: labels_json(&labels),
    }
}

/// Live wind & modal sway measurements serialized alongside botanical readouts.
pub(crate) struct SwayReadouts {
    pub wind_speed_m_s: f64,
    pub gust_speed_m_s: f64,
    pub trunk_freq_hz: f64,
    pub twig_freq_hz: f64,
    pub max_bend_deg: f64,
    pub sapling_bend_deg: Option<f64>,
    pub grass_mean_bend: f64,
    pub grass_wave_speed_m_s: f64,
}

/// Appends `,"key":<fixed>` to a JSON object body without `core::fmt`.
pub(crate) fn push_kv_fixed(out: &mut String, key: &str, value: f64, decimals: u32) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_fixed(out, value, decimals);
}

/// Appends `,"key":<u64>` to a JSON object body without `core::fmt`.
pub(crate) fn push_kv_u64(out: &mut String, key: &str, value: u64) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":");
    push_u64(out, value);
}

/// Appends `,"key":[r,g,b]` with 3 decimal places per channel.
fn push_rgb3(out: &mut String, key: &str, rgb: [f32; 3]) {
    out.push_str(",\"");
    out.push_str(key);
    out.push_str("\":[");
    push_fixed(out, f64::from(rgb[0]), 3);
    out.push(',');
    push_fixed(out, f64::from(rgb[1]), 3);
    out.push(',');
    push_fixed(out, f64::from(rgb[2]), 3);
    out.push(']');
}

/// Writes the live botanical, optical, wind-sway, and root-uptake measurements as a compact JSON object.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_readouts_json(
    out: &mut String,
    plant: &Plant,
    scene_slug: &str,
    competition_slug: &str,
    neighbour_count: usize,
    sun_elevation_deg: f64,
    sun_azimuth_deg: f64,
    sun_hour_utc: f64,
    sway: &SwayReadouts,
    fall: &FallReadouts,
    roots: &RootReadouts,
) {
    out.clear();
    let optics = plant.leaf_optics();
    let season = plant.season_state();
    let pig = season.pigments;
    out.push_str("{\"scene\":\"");
    out.push_str(scene_slug);
    out.push_str("\",\"species\":\"");
    out.push_str(plant.species().kind.slug());
    out.push_str("\",\"speciesName\":\"");
    out.push_str(plant.species().kind.name());
    out.push_str("\",\"competition\":\"");
    out.push_str(competition_slug);
    out.push('"');
    push_kv_u64(out, "neighbours", neighbour_count as u64);
    push_kv_u64(out, "ageYears", u64::from(plant.age_years()));
    push_kv_fixed(out, "heightM", plant.height(), 2);
    push_kv_fixed(out, "crownWidthM", plant.crown_width(), 2);
    push_kv_fixed(out, "aspectRatio", plant.aspect_ratio(), 2);
    push_kv_fixed(out, "trunkRadiusCm", plant.trunk_radius() * 100.0, 1);
    push_kv_u64(out, "branchCount", plant.branches().len() as u64);
    push_kv_u64(out, "leafCount", plant.leaves().len() as u64);
    out.push_str(",\"pipeResidual\":");
    push_sci(out, plant.max_pipe_area_residual(), 2);
    push_kv_fixed(out, "dayOfYear", season.day_of_year, 0);
    push_kv_fixed(out, "temperatureC", season.temperature_c, 1);
    push_kv_fixed(out, "leafFraction", season.leaf_fraction, 2);
    push_kv_fixed(out, "chlA", pig.chl_a, 1);
    push_kv_fixed(out, "chlB", pig.chl_b, 1);
    push_kv_fixed(out, "carotenoid", pig.carotenoid, 1);
    push_kv_fixed(out, "anthocyanin", pig.anthocyanin, 1);
    push_kv_fixed(out, "peakNm", optics.peak_visible_nm, 0);
    push_kv_fixed(
        out,
        "transmissionDiffuse",
        f64::from(optics.transmission_diffuse),
        2,
    );
    push_rgb3(out, "reflectanceRgb", optics.reflectance_rgb);
    push_rgb3(out, "transmittanceRgb", optics.transmittance_rgb);
    push_kv_fixed(out, "sunElevationDeg", sun_elevation_deg, 1);
    push_kv_fixed(out, "sunAzimuthDeg", sun_azimuth_deg, 1);
    push_kv_fixed(out, "sunHour", sun_hour_utc, 2);
    push_kv_fixed(out, "windSpeedMs", sway.wind_speed_m_s, 1);
    push_kv_fixed(out, "gustSpeedMs", sway.gust_speed_m_s, 1);
    push_kv_fixed(out, "trunkFreqHz", sway.trunk_freq_hz, 2);
    push_kv_fixed(out, "twigFreqHz", sway.twig_freq_hz, 2);
    push_kv_fixed(out, "maxBendDeg", sway.max_bend_deg, 1);
    out.push_str(",\"saplingBendDeg\":");
    match sway.sapling_bend_deg {
        Some(deg) => push_fixed(out, deg, 1),
        None => out.push_str("null"),
    }
    push_kv_fixed(out, "grassMeanBend", sway.grass_mean_bend, 2);
    push_kv_fixed(out, "grassWaveSpeedMs", sway.grass_wave_speed_m_s, 1);
    if fall.active {
        out.push_str(",\"fallActive\":true,\"fallMode\":\"");
        out.push_str(fall.mode_slug);
        out.push('"');
        push_kv_u64(out, "fallLeafCount", fall.leaf_count as u64);
        push_kv_u64(out, "fallSamaraCount", fall.samara_count as u64);
        push_kv_u64(out, "fallAirborne", fall.airborne_count as u64);
        push_kv_fixed(out, "fallMeanDriftM", fall.mean_drift_m, 2);
        push_kv_fixed(out, "fallBallisticM", fall.ballistic_m, 1);
        push_kv_fixed(out, "fallSamaraDescentMs", fall.samara_descent_m_s, 2);
        out.push_str(",\"probeKind\":\"");
        out.push_str(fall.probe_kind_slug);
        out.push_str("\",\"probeRegime\":\"");
        out.push_str(fall.probe_regime_slug);
        out.push('"');
        push_kv_fixed(out, "probeIStar", fall.probe_i_star, 2);
        push_kv_fixed(out, "probeDescentMs", fall.probe_descent_m_s, 2);
        push_kv_fixed(out, "probeDriftM", fall.probe_drift_m, 2);
        push_kv_fixed(out, "probeRevolutions", fall.probe_revolutions, 1);
        out.push_str(",\"compareRegime\":\"");
        out.push_str(fall.compare_regime_slug);
        out.push('"');
        push_kv_fixed(out, "compareIStar", fall.compare_i_star, 2);
        push_kv_fixed(out, "compareRevolutions", fall.compare_revolutions, 1);
    }
    out.push_str(",\"rootMode\":\"");
    out.push_str(roots.mode_slug);
    out.push('"');
    push_kv_fixed(out, "rootDays", roots.age_days, 1);
    push_kv_fixed(out, "rootTotalLengthM", roots.total_length_m, 2);
    push_kv_fixed(out, "taprootLengthM", roots.taproot_length_m, 2);
    push_kv_fixed(out, "rootMaxDepthM", roots.max_depth_m, 2);
    push_kv_fixed(out, "rootCentroidShiftCm", roots.centroid_shift_cm, 1);
    push_kv_fixed(out, "soilPotentialMpa", roots.mean_potential_mpa, 2);
    push_kv_fixed(out, "uptakeLDay", roots.uptake_l_day, 2);
    push_kv_fixed(out, "demandLDay", roots.demand_l_day, 2);
    push_kv_fixed(out, "uptakeFraction", roots.uptake_fraction, 3);
    push_kv_fixed(out, "wiltingFraction", roots.wilting_fraction, 3);
    push_kv_fixed(out, "droughtLevel", roots.drought_level, 2);
    push_kv_u64(out, "competingPlants", u64::from(roots.competing_plants));
    push_kv_u64(out, "rootSegments", roots.segment_count as u64);
    push_kv_u64(out, "rootActiveTips", roots.active_tips as u64);
    out.push('}');
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the hoisted JSON key-value and RGB array helpers serialize
    /// fixed-point numbers, unsigned counts, and 3-channel colours identically
    /// to the original `write!` output without linking `core::fmt`.
    #[test]
    fn json_field_helpers_format_fixed_u64_and_rgb3() {
        let mut out = String::from("{\"ok\":true");
        push_kv_u64(&mut out, "leaves", 42);
        push_kv_fixed(&mut out, "heightM", 12.346, 2);
        push_rgb3(&mut out, "reflectanceRgb", [0.1, 0.5, 1.0]);
        out.push('}');
        assert_eq!(
            out,
            "{\"ok\":true,\"leaves\":42,\"heightM\":12.35,\"reflectanceRgb\":[0.100,0.500,1.000]}"
        );
    }
}
