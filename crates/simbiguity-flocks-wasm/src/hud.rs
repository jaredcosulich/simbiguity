//! Order-parameter chart rendering (`simbiguity-plot`) and JSON readout
//! serialization for [`crate::FlocksView`].

use std::string::String;
use std::vec::Vec;

use simbiguity_core::Simulation;
use simbiguity_flocks::{Flock, PredatorMode, SpeciesKind, VicsekSim};
use simbiguity_plot::json::{labels_json, push_fixed, push_u64};
use simbiguity_plot::{flip_winding, Axes, Chart, Series};
use simbiguity_render::{Command, CommandBuffer, Mesh, Program};

/// Number of samples kept in the live order-parameter plot.
pub(crate) const CHART_SAMPLES: usize = 360;

/// Built chart geometry, commands and JSON tick labels.
pub(crate) struct ChartOutput {
    pub meshes: Vec<Mesh>,
    pub commands: Vec<u32>,
    pub labels: String,
}

/// Builds the `simbiguity-plot` chart for a `width × height` canvas.
///
/// For Vicsek scenes (`x_range = Some((0.0, TAU))`), the x-axis is angular
/// noise `η ∈ [0, 2π]` plotting `φ(η)` against noise; for boids scenes
/// (`x_range = None`), the x-axis is step count plotting `φ(t)`.
pub(crate) fn build_chart(
    phi_series: &Series,
    guide_series: &Series,
    step_count: u64,
    x_range: Option<(f64, f64)>,
    width: f64,
    height: f64,
) -> ChartOutput {
    let (x_min, x_max) = match x_range {
        Some(bounds) => bounds,
        None => {
            let hi = (step_count as f64).max(60.0);
            ((hi - CHART_SAMPLES as f64).max(0.0), hi)
        }
    };
    let axes = Axes {
        x_min,
        x_max,
        y_min: 0.0,
        y_max: 1.05,
        px_x: 0.0,
        px_y: 0.0,
        px_w: width,
        px_h: height,
    };
    let chart = Chart {
        axes,
        series: std::vec![
            (phi_series, [0.16, 0.56, 0.88, 1.0]),
            (guide_series, [0.85, 0.45, 0.16, 0.55]),
        ],
    };
    let mut cmd = CommandBuffer::new();
    cmd.push(&Command::Clear([0.98, 0.98, 0.99, 1.0]));
    cmd.push(&Command::SetProgram(Program::Unlit));
    let (mut meshes, labels) = chart.draw(&mut cmd, 0);
    flip_winding(&mut meshes);
    ChartOutput {
        meshes,
        commands: cmd.words().to_vec(),
        labels: labels_json(&labels),
    }
}

/// Sweeps angular noise `η ∈ [0, 2π]` to measure the Vicsek phase-transition
/// curve `φ(η)` for the `simbiguity-plot` chart.
pub(crate) fn compute_vicsek_phase_curve(seed: u64) -> Series {
    const SAMPLES: usize = 17;
    let mut series = Series::new(SAMPLES);
    for idx in 0..SAMPLES {
        let eta = core::f64::consts::TAU * (idx as f64) / ((SAMPLES - 1) as f64);
        if let Ok(mut sim) = VicsekSim::standard(100, eta, seed.wrapping_add(idx as u64)) {
            for _ in 0..140 {
                sim.step_once();
            }
            series.push(eta, sim.order_parameter());
        }
    }
    series
}

/// Extracted numeric readout fields for either boids or Vicsek.
pub(crate) struct ReadoutSnapshot {
    pub count: usize,
    pub species_name: &'static str,
    pub mean_speed: f64,
    pub agitation: f64,
    pub pred_active: bool,
    pub pred_mode: &'static str,
    pub noise: f64,
    pub k_nbrs: usize,
    pub wind_ms: f64,
    pub heading_deg: f64,
}

impl ReadoutSnapshot {
    /// Extracts readout metrics from a boids [`Flock`].
    pub(crate) fn from_flock(flock: &Flock) -> ReadoutSnapshot {
        let s = flock.state();
        let species_name = match s.species.kind {
            SpeciesKind::Starling => "starling",
            SpeciesKind::Sardine => "sardine",
            SpeciesKind::Midge => "midge",
        };
        let pred_mode = match s.predator.mode {
            PredatorMode::Pursue => "pursue",
            PredatorMode::Steered => "steered",
        };
        let heading_deg = s
            .boids
            .first()
            .map(|b| simbiguity_math::float::atan2(b.velocity.x, b.velocity.z).to_degrees())
            .unwrap_or(0.0);
        ReadoutSnapshot {
            count: s.boids.len(),
            species_name,
            mean_speed: s.mean_speed(),
            agitation: s.mean_agitation(),
            pred_active: s.predator.active,
            pred_mode,
            noise: s.species.wander_noise,
            k_nbrs: if s.boids.len() <= 1 {
                0
            } else {
                s.species.topological_k
            },
            wind_ms: s.wind.length(),
            heading_deg,
        }
    }

    /// Extracts readout metrics from a [`VicsekSim`].
    pub(crate) fn from_vicsek(v: &VicsekSim) -> ReadoutSnapshot {
        ReadoutSnapshot {
            count: v.agents().len(),
            species_name: "vicsek",
            mean_speed: v.state().speed,
            agitation: 0.0,
            pred_active: false,
            pred_mode: "none",
            noise: v.noise(),
            k_nbrs: 0,
            wind_ms: 0.0,
            heading_deg: 0.0,
        }
    }
}

/// Serializes readout JSON into `out` and returns its UTF-8 byte slice.
pub(crate) fn write_readouts_json<'a>(
    out: &'a mut String,
    scene_slug: &str,
    step_count: u64,
    elapsed_s: f64,
    phi: f64,
    snap: &ReadoutSnapshot,
) -> &'a [u8] {
    out.clear();
    out.push_str("{\"scene\":\"");
    out.push_str(scene_slug);
    out.push_str("\",\"species\":\"");
    out.push_str(snap.species_name);
    out.push_str("\",\"count\":");
    push_u64(out, snap.count as u64);
    out.push_str(",\"steps\":");
    push_u64(out, step_count);
    out.push_str(",\"time_s\":");
    push_fixed(out, elapsed_s, 2);
    out.push_str(",\"order_phi\":");
    push_fixed(out, phi, 4);
    out.push_str(",\"mean_speed\":");
    push_fixed(out, snap.mean_speed, 2);
    out.push_str(",\"agitation\":");
    push_fixed(out, snap.agitation, 3);
    out.push_str(",\"predator_active\":");
    out.push_str(if snap.pred_active { "true" } else { "false" });
    out.push_str(",\"predator_mode\":\"");
    out.push_str(snap.pred_mode);
    out.push_str("\",\"noise\":");
    push_fixed(out, snap.noise, 3);
    out.push_str(",\"topological_k\":");
    push_u64(out, snap.k_nbrs as u64);
    out.push_str(",\"wind_ms\":");
    push_fixed(out, snap.wind_ms, 2);
    out.push_str(",\"heading_deg\":");
    push_fixed(out, snap.heading_deg, 1);
    out.push('}');
    out.as_bytes()
}
