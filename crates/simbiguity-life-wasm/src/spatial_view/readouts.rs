//! JSON readout formatting and spatial wave/migration telemetry estimators.

use std::string::String;

use simbiguity_life::{fisher_wave_speed, SpatialPopulations};
use simbiguity_math::float::sqrt;

use crate::readouts::{push_kv_bool, push_kv_f, push_kv_str};

use super::presets::{grazing_peak_z, PointBaseline, SpatialPreset, SPATIAL_NX, SPATIAL_NZ};

/// Estimates the diagonal Fisher–KPP wave front radius (0.5 density crossing).
pub(crate) fn estimate_front_radius(sim: &SpatialPopulations) -> f64 {
    let Some(prey) = sim.species_slice(0) else {
        return 0.0;
    };
    let g = sim.grid();
    let n = g.nx.min(g.nz);
    let step_dist = g.cell_size * sqrt(2.0);
    let mut prev_u = prey[0];
    for i in 1..n {
        let u = prey[i * g.nx + i];
        if prev_u >= 0.5 && u < 0.5 {
            let frac = (prev_u - 0.5) / (prev_u - u).max(1e-9);
            return ((i - 1) as f64 + frac) * step_dist;
        }
        prev_u = u;
    }
    if prev_u >= 0.5 {
        (n as f64) * step_dist
    } else {
        0.0
    }
}

/// Computes the world-space Z center of mass of the prey herd.
pub(crate) fn prey_center_z(sim: &SpatialPopulations) -> f64 {
    let Some(prey) = sim.species_slice(0) else {
        return 0.0;
    };
    let g = sim.grid();
    let mut num = 0.0;
    let mut den = 0.0;
    for iz in 0..g.nz {
        let wz = g.origin_z + (iz as f64 + 0.5) * g.cell_size;
        let row = iz * g.nx;
        for ix in 0..g.nx {
            let u = prey[row + ix];
            num += u * wz;
            den += u;
        }
    }
    if den > 1e-12 {
        num / den
    } else {
        g.depth() * 0.5
    }
}

/// Formats live JSON readouts for the Spatial Landscape tab into `out`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_spatial_readouts(
    out: &mut String,
    preset: SpatialPreset,
    sim: &SpatialPopulations,
    point: &PointBaseline,
    diffusion: f64,
    advection: f64,
    stochastic: bool,
    min_spatial_prey: f64,
    min_point_prey: f64,
    measured_wave_speed: f64,
) {
    out.clear();
    let mean_prey = sim.mean_density(0);
    let mean_pred = sim.mean_density(1);
    let total_prey = sim.total(0);
    let total_pred = sim.total(1);
    let point_prey = point.u;
    let point_pred = point.v;
    let refuge_cells = sim.refuge_mask().iter().filter(|&&b| b).count();
    let refuge_pct = 100.0 * (refuge_cells as f64) / (sim.grid().len() as f64);

    let g = sim.grid();
    let valley_prey =
        sim.population_in_circle(g.width() * 0.5, g.depth() * 0.5, g.width() * 0.22, 0);
    let herd_z = prey_center_z(sim);
    let grazing_z = grazing_peak_z(g, sim.time());
    let expected_speed = fisher_wave_speed(1.0, diffusion);
    let refuge_ratio = if min_spatial_prey > 0.0 {
        min_spatial_prey / min_point_prey.max(1e-4)
    } else {
        1.0
    };

    let status = spatial_status(preset, refuge_cells, grazing_z, g.depth());

    out.push_str("{\"scene\":\"spatial\"");
    push_kv_str(out, "preset", preset.slug());
    push_kv_f(out, "time", sim.time(), 1);
    push_kv_f(out, "grid_nx", SPATIAL_NX as f64, 0);
    push_kv_f(out, "grid_nz", SPATIAL_NZ as f64, 0);
    push_kv_f(out, "diffusion", diffusion, 2);
    push_kv_f(out, "advection", advection, 2);
    push_kv_bool(out, "stochastic", stochastic);
    push_kv_f(out, "mean_prey", mean_prey, 3);
    push_kv_f(out, "mean_predators", mean_pred, 3);
    push_kv_f(out, "total_prey", total_prey, 1);
    push_kv_f(out, "total_predators", total_pred, 1);
    push_kv_f(out, "point_prey", point_prey, 3);
    push_kv_f(out, "point_predators", point_pred, 3);
    push_kv_f(out, "min_spatial_prey", min_spatial_prey, 3);
    push_kv_f(out, "min_point_prey", min_point_prey, 3);
    push_kv_f(out, "refuge_ratio", refuge_ratio, 2);
    push_kv_f(out, "refuge_pct", refuge_pct, 1);
    push_kv_f(out, "valley_prey", valley_prey, 1);
    push_kv_f(out, "expected_wave_speed", expected_speed, 2);
    push_kv_f(out, "measured_wave_speed", measured_wave_speed, 2);
    push_kv_f(out, "herd_z", herd_z, 1);
    push_kv_f(out, "grazing_z", grazing_z, 1);
    push_kv_str(out, "status", status);
    out.push('}');
}

fn spatial_status(
    preset: SpatialPreset,
    refuge_cells: usize,
    grazing_z: f64,
    depth: f64,
) -> &'static str {
    match preset {
        SpatialPreset::Invasion => {
            "Fisher–KPP invasion front advancing at ~2√(rD) across open meadow"
        }
        SpatialPreset::Spirals => {
            "Spatial spirals & patches — local booms stay out of phase globally"
        }
        SpatialPreset::Refuge => {
            if refuge_cells > 0 {
                "Prey refuge active — rabbits persist inside sanctuary and re-seed meadow"
            } else {
                "No refuge painted — paint a sanctuary to shelter prey from foxes"
            }
        }
        SpatialPreset::Migration => {
            if grazing_z >= depth * 0.5 {
                "Summer highlands — herd migrating north toward lush grazing"
            } else {
                "Winter valley — herd migrating south toward lowland pasture"
            }
        }
    }
}
