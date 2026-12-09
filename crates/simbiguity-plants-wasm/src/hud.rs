//! Leaf reflectance & transmittance spectrum plot (`simbiguity-plot`) and JSON
//! botanical readout serialization for [`crate::GardenView`].

use std::fmt::Write;
use std::string::String;
use std::vec::Vec;

use simbiguity_colour::spectrum::{Spectrum, SAMPLES};
use simbiguity_plants::Plant;
use simbiguity_plot::json::labels_json;
use simbiguity_plot::{flip_winding, Axes, Chart, Series};
use simbiguity_render::{Command, CommandBuffer, Mesh, Program};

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

/// Writes the live botanical, optical, and wind-sway measurements as a compact JSON object.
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
) {
    out.clear();
    let optics = plant.leaf_optics();
    let season = plant.season_state();
    let pig = season.pigments;
    let sapling_json = match sway.sapling_bend_deg {
        Some(deg) => std::format!("{deg:.1}"),
        None => String::from("null"),
    };
    let _ = write!(
        out,
        "{{\"scene\":\"{}\",\"species\":\"{}\",\"speciesName\":\"{}\",\"competition\":\"{}\",\
         \"neighbours\":{},\"ageYears\":{},\"heightM\":{:.2},\"crownWidthM\":{:.2},\
         \"aspectRatio\":{:.2},\"trunkRadiusCm\":{:.1},\"branchCount\":{},\"leafCount\":{},\
         \"pipeResidual\":{:.2e},\"dayOfYear\":{:.0},\"temperatureC\":{:.1},\
         \"leafFraction\":{:.2},\"chlA\":{:.1},\"chlB\":{:.1},\"carotenoid\":{:.1},\
         \"anthocyanin\":{:.1},\"peakNm\":{:.0},\"transmissionDiffuse\":{:.2},\
         \"reflectanceRgb\":[{:.3},{:.3},{:.3}],\"transmittanceRgb\":[{:.3},{:.3},{:.3}],\
         \"sunElevationDeg\":{:.1},\"sunAzimuthDeg\":{:.1},\"sunHour\":{:.2},\
         \"windSpeedMs\":{:.1},\"gustSpeedMs\":{:.1},\"trunkFreqHz\":{:.2},\
         \"twigFreqHz\":{:.2},\"maxBendDeg\":{:.1},\"saplingBendDeg\":{},\
         \"grassMeanBend\":{:.2},\"grassWaveSpeedMs\":{:.1}}}",
        scene_slug,
        plant.species().kind.slug(),
        plant.species().kind.name(),
        competition_slug,
        neighbour_count,
        plant.age_years(),
        plant.height(),
        plant.crown_width(),
        plant.aspect_ratio(),
        plant.trunk_radius() * 100.0,
        plant.branches().len(),
        plant.leaves().len(),
        plant.max_pipe_area_residual(),
        season.day_of_year,
        season.temperature_c,
        season.leaf_fraction,
        pig.chl_a,
        pig.chl_b,
        pig.carotenoid,
        pig.anthocyanin,
        optics.peak_visible_nm,
        optics.transmission_diffuse,
        optics.reflectance_rgb[0],
        optics.reflectance_rgb[1],
        optics.reflectance_rgb[2],
        optics.transmittance_rgb[0],
        optics.transmittance_rgb[1],
        optics.transmittance_rgb[2],
        sun_elevation_deg,
        sun_azimuth_deg,
        sun_hour_utc,
        sway.wind_speed_m_s,
        sway.gust_speed_m_s,
        sway.trunk_freq_hz,
        sway.twig_freq_hz,
        sway.max_bend_deg,
        sapling_json,
        sway.grass_mean_bend,
        sway.grass_wave_speed_m_s,
    );
}
