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
