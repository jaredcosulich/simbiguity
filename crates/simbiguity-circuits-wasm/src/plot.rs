//! Chart plotting exports for the circuits WASM bridge: push time-series
//! points, build draw commands, meshes and JSON axis labels for the last 5 s.

use crate::slot::with_slot;
use crate::status::OK;

/// Adds a point to the chart's first line (drawn red): value `v` at the
/// circuit's current time.
#[no_mangle]
pub extern "C" fn circuits_plot_push(h: u32, v: f64) -> i32 {
    with_slot(h, |s| {
        s.chart_series.push(s.sim.time().0, v);
        OK
    })
}

/// Adds a point to the chart's optional second line (drawn blue): value `v`
/// at the circuit's current time.
#[no_mangle]
pub extern "C" fn circuits_plot_push2(h: u32, v: f64) -> i32 {
    with_slot(h, |s| {
        s.chart_series2.push(s.sim.time().0, v);
        OK
    })
}

/// Builds the chart: the last 5 seconds of the plotted lines on a
/// `width` x `height` pixel area, with the y axis running from `y_min` to
/// `y_max`. The results (draw commands, meshes and axis labels) are kept for
/// the `circuits_plot_*` readers below.
#[no_mangle]
pub extern "C" fn circuits_plot_draw(
    h: u32,
    width: f64,
    height: f64,
    y_min: f64,
    y_max: f64,
) -> i32 {
    with_slot(h, |s| {
        let t_max = s.sim.time().0;
        let t_min = (t_max - 5.0).max(0.0);
        let axes = simbiguity_plot::Axes {
            x_min: t_min,
            x_max: t_min + 5.0,
            y_min,
            y_max,
            px_x: 0.0,
            px_y: 0.0,
            px_w: width,
            px_h: height,
        };
        let series_list = if s.chart_series2.is_empty() {
            vec![(&s.chart_series, [1.0, 0.0, 0.0, 1.0])]
        } else {
            vec![
                (&s.chart_series, [1.0, 0.0, 0.0, 1.0]),
                (&s.chart_series2, [0.0, 0.5, 1.0, 1.0]),
            ]
        };
        let chart = simbiguity_plot::Chart {
            axes,
            series: series_list,
        };

        let mut cmd = simbiguity_render::CommandBuffer::new();
        // Clear the plot canvas and bind the flat-colour program before
        // `Chart::draw` writes its projection uniforms.
        cmd.push(&simbiguity_render::Command::Clear([0.11, 0.12, 0.14, 1.0]));
        cmd.push(&simbiguity_render::Command::SetProgram(
            simbiguity_render::Program::Unlit,
        ));
        let (mut meshes, labels) = chart.draw(&mut cmd, 0);
        simbiguity_plot::flip_winding(&mut meshes);

        s.chart_meshes = meshes;
        s.chart_commands = cmd.words().to_vec();

        s.chart_labels = simbiguity_plot::json::labels_json(&labels);

        OK
    })
}

/// Pointer to the chart's draw-command words from the last
/// [`circuits_plot_draw`], for the WebGL executor to replay.
#[no_mangle]
pub extern "C" fn circuits_plot_commands_ptr(h: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_slot(h, |s| {
        ptr = s.chart_commands.as_ptr();
        OK
    });
    ptr
}

/// How many `u32` words are at [`circuits_plot_commands_ptr`].
#[no_mangle]
pub extern "C" fn circuits_plot_commands_len(h: u32) -> i32 {
    with_slot(h, |s| s.chart_commands.len() as i32)
}

/// How many meshes (lines, axes, ...) the last chart draw made.
#[no_mangle]
pub extern "C" fn circuits_plot_mesh_count(h: u32) -> i32 {
    with_slot(h, |s| s.chart_meshes.len() as i32)
}

/// Pointer to chart mesh `i`'s vertex data (`f32`s), or null if there is no
/// such mesh.
#[no_mangle]
pub extern "C" fn circuits_plot_mesh_vertices_ptr(h: u32, i: u32) -> *const f32 {
    let mut ptr = core::ptr::null();
    with_slot(h, |s| {
        if let Some(m) = s.chart_meshes.get(i as usize) {
            ptr = m.vertices.as_ptr();
        }
        OK
    });
    ptr
}

/// How many `f32`s are in chart mesh `i`'s vertex data (0 if no such mesh).
#[no_mangle]
pub extern "C" fn circuits_plot_mesh_vertices_len(h: u32, i: u32) -> i32 {
    with_slot(h, |s| {
        if let Some(m) = s.chart_meshes.get(i as usize) {
            m.vertices.len() as i32
        } else {
            0
        }
    })
}

/// Pointer to chart mesh `i`'s vertex indices (`u32`s), or null if there
/// is no such mesh.
#[no_mangle]
pub extern "C" fn circuits_plot_mesh_indices_ptr(h: u32, i: u32) -> *const u32 {
    let mut ptr = core::ptr::null();
    with_slot(h, |s| {
        if let Some(m) = s.chart_meshes.get(i as usize) {
            ptr = m.indices.as_ptr();
        }
        OK
    });
    ptr
}

/// How many indices chart mesh `i` has (0 if no such mesh).
#[no_mangle]
pub extern "C" fn circuits_plot_mesh_indices_len(h: u32, i: u32) -> i32 {
    with_slot(h, |s| {
        if let Some(m) = s.chart_meshes.get(i as usize) {
            m.indices.len() as i32
        } else {
            0
        }
    })
}

/// Pointer to the chart's axis labels as UTF-8 JSON: an array of
/// `[text, x, y]` entries giving each label and its pixel position.
#[no_mangle]
pub extern "C" fn circuits_plot_labels_ptr(h: u32) -> *const u8 {
    let mut ptr = core::ptr::null();
    with_slot(h, |s| {
        ptr = s.chart_labels.as_ptr();
        OK
    });
    ptr
}

/// Length in bytes of the labels JSON at [`circuits_plot_labels_ptr`].
#[no_mangle]
pub extern "C" fn circuits_plot_labels_len(h: u32) -> i32 {
    with_slot(h, |s| s.chart_labels.len() as i32)
}
