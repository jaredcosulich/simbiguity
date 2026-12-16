//! Chart builders (`simbiguity-plot`) for population time series, phase-plane
//! orbits, and Mendelian cumulative ratio convergence.

use std::string::String;
use std::vec::Vec;

use simbiguity_plot::json::labels_json;
use simbiguity_plot::{flip_winding, Axes, Chart, Series};
use simbiguity_render::{Command, CommandBuffer, Mesh, Program};

/// Number of points retained in a rolling or season chart series.
pub(crate) const SERIES_CAPACITY: usize = 720;

/// Built chart geometry, commands, and JSON tick labels.
pub(crate) struct ChartOutput {
    pub meshes: Vec<Mesh>,
    pub commands: Vec<u32>,
    pub labels: String,
}

/// Renders one or more `(Series, rgba)` pairs over `axes_bounds = (x_min, x_max, y_min, y_max)`
/// into a `width × height` WebGL2 command buffer.
#[inline(never)]
pub(crate) fn render_series_chart(
    series: &[(&Series, [f32; 4])],
    axes_bounds: (f64, f64, f64, f64),
    width: f64,
    height: f64,
) -> ChartOutput {
    let (x_min, x_max, y_min, y_max) = axes_bounds;
    let axes = Axes {
        x_min,
        x_max: if x_max <= x_min { x_min + 1.0 } else { x_max },
        y_min,
        y_max: if y_max <= y_min { y_min + 1.0 } else { y_max },
        px_x: 0.0,
        px_y: 0.0,
        px_w: width,
        px_h: height,
    };
    let chart = Chart {
        axes,
        series: series.to_vec(),
    };
    let mut cmd = CommandBuffer::new();
    cmd.push(&Command::Clear([0.99, 0.99, 0.98, 1.0]));
    cmd.push(&Command::SetProgram(Program::Unlit));
    let (mut meshes, labels) = chart.draw(&mut cmd, 0);
    flip_winding(&mut meshes);
    ChartOutput {
        meshes,
        commands: cmd.words().to_vec(),
        labels: labels_json(&labels),
    }
}

/// Computes `(min, max)` across all `(x, y)` points in `series_list`, padded
/// by `pad_frac` so curves never touch the frame edge.
#[inline(never)]
pub(crate) fn auto_bounds(
    series_list: &[&Series],
    min_x_span: f64,
    min_y_top: f64,
) -> (f64, f64, f64, f64) {
    let mut x_min = f64::INFINITY;
    let mut x_max = f64::NEG_INFINITY;
    let mut y_max = min_y_top;

    for s in series_list {
        for &(x, y) in s.iter() {
            if x < x_min {
                x_min = x;
            }
            if x > x_max {
                x_max = x;
            }
            if y > y_max {
                y_max = y;
            }
        }
    }

    if !x_min.is_finite() || !x_max.is_finite() {
        return (0.0, min_x_span, 0.0, min_y_top);
    }
    let x_hi = x_max.max(x_min + min_x_span);
    (x_min.min(0.0), x_hi, 0.0, y_max * 1.12)
}

/// Computes 2D phase-plane bounds `(x_min, x_max, y_min, y_max)` for an orbit `(x(t), y(t))`.
pub(crate) fn phase_bounds(orbit: &Series, eq_x: f64, eq_y: f64) -> (f64, f64, f64, f64) {
    let mut x_max = (eq_x * 1.6).max(1.0);
    let mut y_max = (eq_y * 1.6).max(1.0);
    for &(x, y) in orbit.iter() {
        if x > x_max {
            x_max = x;
        }
        if y > y_max {
            y_max = y;
        }
    }
    (0.0, x_max * 1.12, 0.0, y_max * 1.12)
}

/// Renders Lotka–Volterra time series (`0`) or phase-plane orbit (`1`).
pub(crate) fn draw_cycles_chart(
    chart_id: u32,
    series_a: &Series,
    series_b: &Series,
    phase_series: &Series,
    eq_marker: &Series,
    eq: (f64, f64),
    size: (f64, f64),
) -> Option<ChartOutput> {
    let (width, height) = size;
    match chart_id {
        0 => {
            let bounds = auto_bounds(&[series_a, series_b], 10.0, 6.0);
            Some(render_series_chart(
                &[
                    (series_a, [0.14, 0.54, 0.34, 1.0]),
                    (series_b, [0.82, 0.34, 0.16, 1.0]),
                ],
                bounds,
                width,
                height,
            ))
        }
        1 => {
            let bounds = phase_bounds(phase_series, eq.0, eq.1);
            Some(render_series_chart(
                &[
                    (phase_series, [0.16, 0.44, 0.76, 1.0]),
                    (eq_marker, [0.82, 0.34, 0.16, 0.85]),
                ],
                bounds,
                width,
                height,
            ))
        }
        _ => None,
    }
}

/// Renders Conservatory garden 90-day time series (`0`) or aphid–ladybird phase plane (`1`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_garden_chart(
    chart_id: u32,
    series_a: &Series,
    series_b: &Series,
    series_c: &Series,
    phase_series: &Series,
    eq_marker: &Series,
    eq: (f64, f64),
    size: (f64, f64),
) -> Option<ChartOutput> {
    let (width, height) = size;
    match chart_id {
        0 => {
            let bounds = auto_bounds(&[series_a, series_b, series_c], 90.0, 80.0);
            Some(render_series_chart(
                &[
                    (series_a, [0.18, 0.58, 0.32, 1.0]),
                    (series_b, [0.84, 0.33, 0.15, 1.0]),
                    (series_c, [0.18, 0.44, 0.78, 1.0]),
                ],
                bounds,
                width,
                height,
            ))
        }
        1 => {
            let bounds = phase_bounds(phase_series, eq.0, eq.1);
            Some(render_series_chart(
                &[
                    (phase_series, [0.18, 0.58, 0.32, 1.0]),
                    (eq_marker, [0.84, 0.33, 0.15, 0.85]),
                ],
                bounds,
                width,
                height,
            ))
        }
        _ => None,
    }
}

/// Renders Mendelian running fraction convergence (`0`) or expected-vs-observed bars (`1`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_cross_chart(
    chart_id: u32,
    series_a: &Series,
    series_b: &Series,
    series_c: &Series,
    phase_series: &Series,
    eq_marker: &Series,
    n_max: f64,
    cats: f64,
    size: (f64, f64),
) -> Option<ChartOutput> {
    let (width, height) = size;
    match chart_id {
        0 => Some(render_series_chart(
            &[
                (series_a, [0.14, 0.54, 0.34, 1.0]),
                (series_b, [0.83, 0.33, 0.15, 1.0]),
                (series_c, [0.14, 0.41, 0.66, 0.85]),
            ],
            (0.0, n_max, 0.0, 1.05),
            width,
            height,
        )),
        1 => Some(render_series_chart(
            &[
                (phase_series, [0.16, 0.44, 0.76, 0.9]),
                (eq_marker, [0.83, 0.33, 0.15, 1.0]),
            ],
            (0.0, cats + 0.8, 0.0, 1.05),
            width,
            height,
        )),
        _ => None,
    }
}
