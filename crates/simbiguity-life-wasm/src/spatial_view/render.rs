//! RGBA landscape rasterization and `simbiguity-plot` chart builders for `SpatialView`.

use simbiguity_life::{LifeError, SpatialPopulations, SpeciesRole};
use simbiguity_math::float::sqrt;
use simbiguity_plot::Series;

use crate::charts::{auto_bounds, render_series_chart, ChartOutput};

use super::presets::{SpatialPreset, SPATIAL_NX};

#[allow(clippy::manual_clamp)]
fn clamp01_f32(x: f32) -> f32 {
    if x < 0.0 {
        0.0
    } else if x > 1.0 {
        1.0
    } else {
        x
    }
}

fn blend_rgb(rgb: &mut [f32; 3], target: [f32; 3], alpha: f32) {
    if alpha > 0.005 {
        rgb[0] += (target[0] - rgb[0]) * alpha;
        rgb[1] += (target[1] - rgb[1]) * alpha;
        rgb[2] += (target[2] - rgb[2]) * alpha;
    }
}

/// Renders the 2D habitat, refuge sanctuary, rabbit density (emerald), and
/// fox density (warm orange) into `rgba` (`nx × nz × 4` bytes).
pub(crate) fn render_rgba(sim: &SpatialPopulations, rgba: &mut [u8]) {
    let g = sim.grid();
    let prey = sim.species_slice(0).unwrap_or(&[]);
    let pred = sim.species_slice(1).unwrap_or(&[]);
    let habitat = sim.habitat();
    let refuge = sim.refuge_mask();
    let has_pred = sim
        .species()
        .get(1)
        .is_some_and(|s| s.role == SpeciesRole::Predator);

    for iz in 0..g.nz {
        let canvas_row = (g.nz - 1 - iz) * g.nx;
        let sim_row = iz * g.nx;
        for ix in 0..g.nx {
            let idx = sim_row + ix;
            let cell = habitat[idx];
            let mut rgb = if cell.is_barrier() {
                [66.0_f32, 74.0, 84.0]
            } else if refuge[idx] {
                if is_refuge_edge(refuge, g.nx, g.nz, ix, iz) {
                    [35.0, 112.0, 148.0]
                } else {
                    [200.0, 226.0, 236.0]
                }
            } else {
                let k = clamp01_f32((cell.carrying_capacity / 1.4) as f32);
                [236.0 - 44.0 * k, 228.0 - 10.0 * k, 204.0 - 42.0 * k]
            };

            let u = prey.get(idx).copied().unwrap_or(0.0) as f32;
            let v = if has_pred {
                pred.get(idx).copied().unwrap_or(0.0) as f32
            } else {
                0.0
            };

            blend_rgb(&mut rgb, [26.0, 148.0, 82.0], clamp01_f32(u / 1.05) * 0.85);
            blend_rgb(&mut rgb, [228.0, 76.0, 34.0], clamp01_f32(v / 0.85) * 0.90);

            let px = (canvas_row + ix) * 4;
            rgba[px] = (clamp01_f32(rgb[0] / 255.0) * 255.0) as u8;
            rgba[px + 1] = (clamp01_f32(rgb[1] / 255.0) * 255.0) as u8;
            rgba[px + 2] = (clamp01_f32(rgb[2] / 255.0) * 255.0) as u8;
            rgba[px + 3] = 255;
        }
    }
}

fn is_refuge_edge(refuge: &[bool], nx: usize, nz: usize, ix: usize, iz: usize) -> bool {
    if ix == 0 || iz == 0 || ix + 1 == nx || iz + 1 == nz {
        return true;
    }
    let idx = iz * nx + ix;
    !refuge[idx - 1] || !refuge[idx + 1] || !refuge[idx - nx] || !refuge[idx + nx]
}

/// Builds Spatial chart `0` (spatial vs point-model populations over time)
/// or `1` (wave transect / migration track / spatial-vs-point phase plane).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_spatial_chart(
    preset: SpatialPreset,
    sim: &SpatialPopulations,
    series_spatial_prey: &Series,
    series_spatial_pred: &Series,
    series_point_prey: &Series,
    series_secondary_a: &Series,
    series_secondary_b: &Series,
    chart_id: u32,
    size: (f64, f64),
) -> Result<ChartOutput, LifeError> {
    let (width, height) = size;
    match chart_id {
        0 => {
            let bounds = auto_bounds(
                &[series_spatial_prey, series_spatial_pred, series_point_prey],
                10.0,
                1.0,
            );
            Ok(render_series_chart(
                &[
                    (series_spatial_prey, [0.14, 0.54, 0.34, 1.0]),
                    (series_spatial_pred, [0.84, 0.33, 0.15, 1.0]),
                    (series_point_prey, [0.16, 0.44, 0.76, 0.85]),
                ],
                bounds,
                width,
                height,
            ))
        }
        1 => match preset {
            SpatialPreset::Invasion => {
                let transect = build_invasion_transect(sim);
                Ok(render_series_chart(
                    &[(&transect, [0.14, 0.54, 0.34, 1.0])],
                    (0.0, sim.grid().width() * 1.42, 0.0, 1.15),
                    width,
                    height,
                ))
            }
            SpatialPreset::Migration => {
                let bounds = auto_bounds(
                    &[series_secondary_a, series_secondary_b],
                    10.0,
                    sim.grid().depth(),
                );
                Ok(render_series_chart(
                    &[
                        (series_secondary_a, [0.14, 0.54, 0.34, 1.0]),
                        (series_secondary_b, [0.84, 0.33, 0.15, 0.9]),
                    ],
                    (bounds.0, bounds.1, 0.0, sim.grid().depth()),
                    width,
                    height,
                ))
            }
            SpatialPreset::Spirals | SpatialPreset::Refuge => {
                let bounds = auto_bounds(&[series_secondary_a, series_secondary_b], 0.8, 0.8);
                Ok(render_series_chart(
                    &[
                        (series_secondary_a, [0.14, 0.54, 0.34, 1.0]),
                        (series_secondary_b, [0.16, 0.44, 0.76, 0.75]),
                    ],
                    bounds,
                    width,
                    height,
                ))
            }
        },
        _ => Err(LifeError::InvalidParameter("chart index must be 0 or 1")),
    }
}

fn build_invasion_transect(sim: &SpatialPopulations) -> Series {
    let mut s = Series::new(SPATIAL_NX + 4);
    if let Some(prey) = sim.species_slice(0) {
        let g = sim.grid();
        let n = g.nx.min(g.nz);
        let step_dist = g.cell_size * sqrt(2.0);
        for i in 0..n {
            s.push(i as f64 * step_dist, prey[i * g.nx + i]);
        }
    }
    s
}
