#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::unreachable
    )
)]
//! # simbiguity-circuits-wasm
//!
//! A hand-written bridge from JavaScript to [`simbiguity_circuits`]. No
//! `wasm-bindgen`, no generated glue: just `extern "C"` functions over
//! numbers, so you can read the whole contract here and in
//! `site/js/simbiguity.js`.
//!
//! **The contract.**
//! - A circuit lives in a table inside WASM; JS holds a `u32` **handle**
//!   (`0` is never a valid handle).
//! - Nodes and components are `u32` ids in creation order.
//! - Calls that can fail return `i32`: `>= 0` is the answer, `< 0` a status
//!   code from [`status`], with a UTF-8 message at
//!   `circuits_last_error_ptr()/circuits_last_error_len()`.
//! - Bulk results are a `Vec<f64>` in linear memory; JS views it with
//!   `new Float64Array(memory.buffer, ptr, len)`.
//!
//! Every export is an ordinary Rust function, so the bridge is unit-tested
//! natively (`cargo test`) — nothing here is WASM-only.
#![deny(missing_docs)]

pub mod alloc;
pub mod bulb;
mod determinism;
pub use determinism::{circuits_det_probe, circuits_det_replay, circuits_fingerprint};
pub mod issues;
mod slot;
pub mod status;
#[cfg(test)]
mod tests;

pub use bulb::{circuits_add_tungsten_bulb, circuits_bulb_kelvin, circuits_bulb_lumens};

use simbiguity_circuits::{CircuitInput, Component};
use simbiguity_core::Simulation;

use issues::{issue_kind_code, issue_part_index};
use slot::{with_slot, Slot};
use status::{fail, output, ERR_KIND, OK};

/// Numbers per component in [`circuits_results_ptr`]: voltage across,
/// current, power, brightness. `NaN` marks "no value" (a floating part, a
/// component that is not a bulb, or no solution at all).
pub const RESULT_STRIDE: usize = 4;

/// Creates an empty circuit and returns its handle (never `0`).
#[no_mangle]
pub extern "C" fn circuits_new() -> u32 {
    slot::insert_empty()
}

/// Frees a circuit. Its handle is dead afterwards; freeing it again is
/// [`status::ERR_HANDLE`], not undefined behaviour.
#[no_mangle]
pub extern "C" fn circuits_free(h: u32) -> i32 {
    slot::remove(h)
}

/// Adds a node (junction); returns its id.
#[no_mangle]
pub extern "C" fn circuits_node(h: u32) -> i32 {
    with_slot(h, Slot::add_node)
}

/// An ideal battery with `+` at node `plus`; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_battery(h: u32, plus: u32, minus: u32, emf: f64) -> i32 {
    with_slot(h, |s| s.place(Component::battery(emf), plus, minus))
}

/// A full battery that runs down, with `+` at node `plus`; returns its
/// component id. `chemistry` indexes [`simbiguity_circuits::Chemistry::ALL`]:
/// 0 alkaline AA, 1 NiMH AA, 2 9 V alkaline, 3 12 V lead-acid.
/// `capacity_ah` is its capacity in amp-hours.
#[no_mangle]
pub extern "C" fn circuits_add_cell(
    h: u32,
    plus: u32,
    minus: u32,
    chemistry: u32,
    capacity_ah: f64,
) -> i32 {
    let Some(chem) = chemistry_from_code(chemistry) else {
        return fail(
            ERR_KIND,
            slot::fmt_num("unknown chemistry ", chemistry as usize, ""),
        );
    };
    with_slot(h, |s| {
        s.place(Component::cell(chem, capacity_ah, 1.0), plus, minus)
    })
}

/// The chemistry JS means by `code`: its index in
/// [`simbiguity_circuits::Chemistry::ALL`]. `None` for a code past the end.
pub fn chemistry_from_code(code: u32) -> Option<simbiguity_circuits::Chemistry> {
    simbiguity_circuits::Chemistry::ALL
        .get(code as usize)
        .copied()
}

/// A battery's state of charge, `0..=1` (`1` full). `NaN` (with a message
/// in `sb_last_error_*`) for a bad handle or a part that does not run down.
#[no_mangle]
pub extern "C" fn circuits_state_of_charge(h: u32, id: u32) -> f64 {
    let mut out = f64::NAN;
    with_slot(h, |s| {
        let id = match s.part(id) {
            Ok(id) => id,
            Err(e) => return e,
        };
        match s.sim.circuit().component(id).charge() {
            Some(charge) => {
                out = charge.soc;
                OK
            }
            None => fail(
                ERR_KIND,
                slot::fmt_num("component ", id.index(), " is not a battery that runs down"),
            ),
        }
    });
    out
}

/// A resistor of `ohms`; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_resistor(h: u32, a: u32, b: u32, ohms: f64) -> i32 {
    with_slot(h, |s| s.place(Component::Resistor { r: ohms }, a, b))
}

/// A bulb rated `watts` at `volts`; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_bulb(h: u32, a: u32, b: u32, volts: f64, watts: f64) -> i32 {
    with_slot(h, |s| s.place(Component::bulb(volts, watts), a, b))
}

/// A bipolar junction transistor with collector `c`, base `b` and emitter `e`;
/// returns its component id. `is_pnp` non-zero means PNP, otherwise NPN.
/// `saturation_amps` is its saturation current Is (amps); `beta_f` and
/// `beta_r` are its forward and reverse current gains.
#[no_mangle]
pub extern "C" fn circuits_add_bjt(
    h: u32,
    c: u32,
    b: u32,
    e: u32,
    is_pnp: u32,
    saturation_amps: f64,
    beta_f: f64,
    beta_r: f64,
) -> i32 {
    let polarity = if is_pnp != 0 {
        simbiguity_circuits::component::Polarity::Pnp
    } else {
        simbiguity_circuits::component::Polarity::Npn
    };
    with_slot(h, |s| {
        s.place_3(
            Component::Bjt {
                polarity,
                saturation_amps,
                beta_f,
                beta_r,
            },
            c,
            b,
            e,
        )
    })
}

/// A signal generator (an AC voltage source) between nodes `a` and `b`;
/// returns its component id. `waveform` is 0 sine, 1 square, 2 triangle;
/// `amplitude` is zero-to-peak volts, `frequency` is in hertz, `phase` in
/// radians, and `offset` is a DC voltage added on top.
#[no_mangle]
pub extern "C" fn circuits_add_signal(
    h: u32,
    a: u32,
    b: u32,
    waveform: u32,
    amplitude: f64,
    frequency: f64,
    phase: f64,
    offset: f64,
) -> i32 {
    with_slot(h, |s| {
        s.place(
            Component::SignalSource {
                waveform: waveform as u8,
                amplitude,
                frequency,
                phase,
                offset,
            },
            a,
            b,
        )
    })
}

/// A voltage-controlled voltage source: it holds the voltage between
/// `out_plus` and `out_minus` at `gain` times the voltage between
/// `ctrl_plus` and `ctrl_minus`. Returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_vcvs(
    h: u32,
    out_plus: u32,
    out_minus: u32,
    ctrl_plus: u32,
    ctrl_minus: u32,
    gain: f64,
) -> i32 {
    with_slot(h, |s| {
        s.place_4(
            Component::Vcvs { gain },
            out_plus,
            out_minus,
            ctrl_plus,
            ctrl_minus,
        )
    })
}

/// An operational amplifier with inputs `ctrl_plus` and `ctrl_minus` and
/// output `out`; returns its component id. `gain` is its voltage gain for
/// small inputs, and the output smoothly levels off at `v_sat` volts.
#[no_mangle]
pub extern "C" fn circuits_add_opamp(
    h: u32,
    ctrl_plus: u32,
    ctrl_minus: u32,
    out: u32,
    gain: f64,
    v_sat: f64,
) -> i32 {
    with_slot(h, |s| {
        s.place_3(Component::OpAmp { gain, v_sat }, ctrl_plus, ctrl_minus, out)
    })
}

/// How much simulated time (seconds) the circuit's simulation has run.
/// Returns 0 for a bad handle.
#[no_mangle]
pub extern "C" fn circuits_sim_time(h: u32) -> f64 {
    let mut out = 0.0;
    with_slot(h, |s| {
        out = s.sim.time().0;
        OK
    });
    out
}

/// Attaches a probe that records a value at every step, like an
/// oscilloscope, keeping the last `capacity` samples; returns the probe id.
/// `probe_type` 0 measures the voltage of node `target_id`; other types
/// measure component `target_id` (see [`part_probe`]). Returns `-1` if the
/// target does not exist.
#[no_mangle]
pub extern "C" fn circuits_sim_add_probe(
    h: u32,
    probe_type: u32,
    target_id: u32,
    capacity: u32,
) -> i32 {
    with_slot(h, |s| {
        let probe = if probe_type == 0 {
            if let Ok(id) = s.node(target_id) {
                simbiguity_circuits::sim::Probe::NodeVoltage(id)
            } else {
                return -1;
            }
        } else {
            if let Ok(id) = s.part(target_id) {
                part_probe(probe_type, id)
            } else {
                return -1;
            }
        };
        let id = s.sim.add_probe(probe, capacity as usize);
        id.0 as i32
    })
}

/// The probe JS means by `probe_type` on a component: `1` its current, `3`
/// a battery's state of charge, anything else (`2`) a capacitor's charge.
/// (`0`, a node voltage, targets a node, not a component.)
pub fn part_probe(
    probe_type: u32,
    id: simbiguity_circuits::ComponentId,
) -> simbiguity_circuits::sim::Probe {
    use simbiguity_circuits::sim::Probe;
    match probe_type {
        1 => Probe::Current(id),
        3 => Probe::StateOfCharge(id),
        _ => Probe::Charge(id),
    }
}

static mut LAST_PROBE_SAMPLES: std::vec::Vec<f64> = std::vec::Vec::new();

/// Copies a probe's recorded samples into a shared buffer and returns a
/// pointer to it. The buffer is flat `[time, value, time, value, ...]`
/// pairs (seconds, then the measured value); read its length with
/// [`circuits_sim_probe_samples_len`].
#[allow(static_mut_refs)]
#[no_mangle]
pub extern "C" fn circuits_sim_probe_samples_ptr(h: u32, probe_id: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with_slot(h, |s| {
        let samples = s
            .sim
            .probe_samples(simbiguity_circuits::sim::ProbeId(probe_id as usize));
        let mut flat = std::vec::Vec::with_capacity(samples.len() * 2);
        for (t, v) in samples {
            flat.push(t);
            flat.push(v);
        }
        unsafe {
            LAST_PROBE_SAMPLES = flat;
            ptr = LAST_PROBE_SAMPLES.as_ptr();
        }
        OK
    });
    ptr
}

/// How many `f64` numbers (twice the number of samples) the last
/// [`circuits_sim_probe_samples_ptr`] call put in the shared buffer.
#[allow(static_mut_refs)]
#[no_mangle]
pub extern "C" fn circuits_sim_probe_samples_len() -> i32 {
    unsafe { LAST_PROBE_SAMPLES.len() as i32 }
}

/// A diode between nodes `a` and `b`: a part that lets current through
/// easily one way and almost not at all the other. Returns its component id.
/// `is` is its saturation current (amps) and `n` its emission coefficient,
/// the two numbers in the Shockley diode equation.
#[no_mangle]
pub extern "C" fn circuits_add_diode(h: u32, a: u32, b: u32, is: f64, n: f64) -> i32 {
    with_slot(h, |s| {
        s.place(
            Component::Diode {
                saturation_amps: is,
                emission: n,
            },
            a,
            b,
        )
    })
}

/// A red LED (light-emitting diode) between nodes `a` and `b`; returns its
/// component id. `rated_amps` is the current it is designed for, and `is`
/// and `n` are its saturation current (amps) and emission coefficient, as
/// for [`circuits_add_diode`].
#[no_mangle]
pub extern "C" fn circuits_add_led(
    h: u32,
    a: u32,
    b: u32,
    rated_amps: f64,
    is: f64,
    n: f64,
) -> i32 {
    with_slot(h, |s| {
        s.place(
            Component::Led {
                color: "red",
                rated_amps,
                saturation_amps: is,
                emission: n,
                blown: false,
            },
            a,
            b,
        )
    })
}

/// A capacitor of `farads`; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_capacitor(h: u32, a: u32, b: u32, farads: f64) -> i32 {
    with_slot(h, |s| s.place(Component::capacitor(farads), a, b))
}

/// An inductor of `henries`; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_inductor(h: u32, a: u32, b: u32, henries: f64) -> i32 {
    with_slot(h, |s| s.place(Component::inductor(henries), a, b))
}

/// A switch, closed when `closed != 0`; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_switch(h: u32, a: u32, b: u32, closed: i32) -> i32 {
    with_slot(h, |s| {
        s.place(
            Component::Switch {
                closed: closed != 0,
            },
            a,
            b,
        )
    })
}

/// An ideal wire between `a` and `b`; returns its component id.
#[no_mangle]
pub extern "C" fn circuits_add_wire(h: u32, a: u32, b: u32) -> i32 {
    with_slot(h, |s| s.place(Component::Wire, a, b))
}

/// Flips a switch; returns its new state (`1` closed, `0` open). Takes
/// effect at the next [`circuits_solve`].
#[no_mangle]
pub extern "C" fn circuits_toggle(h: u32, id: u32) -> i32 {
    with_slot(h, |s| {
        let id = match s.part(id) {
            Ok(id) => id,
            Err(e) => return e,
        };
        match *s.sim.circuit().component(id) {
            Component::Switch { closed } => {
                s.sim.apply(CircuitInput::ToggleSwitch(id));
                i32::from(!closed)
            }
            _ => fail(
                ERR_KIND,
                slot::fmt_num("component ", id.index(), " is not a switch"),
            ),
        }
    })
}

/// Sets a component's main value (a battery's EMF, a resistor's ohms, a
/// bulb's rated volts, a switch's state). Takes effect at the next solve.
#[no_mangle]
pub extern "C" fn circuits_set_value(h: u32, id: u32, value: f64) -> i32 {
    with_slot(h, |s| match s.part(id) {
        Ok(id) => {
            s.sim.apply(CircuitInput::SetValue(id, value));
            OK
        }
        Err(e) => e,
    })
}

/// Screws a fresh bulb in place of a blown one. Takes effect at the next solve.
#[no_mangle]
pub extern "C" fn circuits_replace_bulb(h: u32, id: u32) -> i32 {
    with_slot(h, |s| {
        let id = match s.part(id) {
            Ok(id) => id,
            Err(e) => return e,
        };
        match s.sim.circuit().component(id) {
            Component::Bulb { .. } | Component::TungstenBulb { .. } => {
                s.sim.apply(CircuitInput::ReplaceBulb(id));
                OK
            }
            _ => fail(
                ERR_KIND,
                slot::fmt_num("component ", id.index(), " is not a bulb"),
            ),
        }
    })
}

/// Solves the circuit; returns how many issues were found (`0` = all good).
/// Blown bulbs stay blown until replaced.
#[no_mangle]
pub extern "C" fn circuits_solve(h: u32) -> i32 {
    with_slot(h, Slot::solve)
}

/// Steps the circuit forward in time by `dt` seconds, solving the transient response.
#[no_mangle]
pub extern "C" fn circuits_step(h: u32, dt: f64) -> i32 {
    with_slot(h, |s| s.step(dt))
}

/// `1` if the last solve produced a solution, `0` if a fatal issue stopped it.
#[no_mangle]
pub extern "C" fn circuits_has_solution(h: u32) -> i32 {
    with_slot(h, |s| i32::from(s.sim.state().solution().is_some()))
}

/// A bulb's brightness `0..=1` from the last solve; `NaN` (with a message
/// in `sb_last_error_*`) for a bad handle, a non-bulb, or no solution.
#[no_mangle]
pub extern "C" fn circuits_bulb_brightness(h: u32, id: u32) -> f64 {
    let mut out = f64::NAN;
    with_slot(h, |s| {
        let id = match s.part(id) {
            Ok(id) => id,
            Err(e) => return e,
        };
        match s.sim.state().solution().map(|sol| sol.brightness(id)) {
            Some(Some(b)) => {
                out = b;
                OK
            }
            Some(None) => fail(
                ERR_KIND,
                slot::fmt_num("component ", id.index(), " is not a bulb"),
            ),
            None => fail(ERR_KIND, "the circuit has no solution"),
        }
    });
    out
}

/// Address of the last solve's results: [`RESULT_STRIDE`] `f64`s per
/// component, in id order. Valid until the next call into this circuit.
#[no_mangle]
pub extern "C" fn circuits_results_ptr(h: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with_slot(h, |s| {
        ptr = s.results.as_ptr();
        OK
    });
    ptr
}

/// Number of `f64`s at [`circuits_results_ptr`] (or a negative status).
#[no_mangle]
pub extern "C" fn circuits_results_len(h: u32) -> i32 {
    with_slot(h, |s| s.results.len() as i32)
}

/// The kind of issue `i` (codes listed at [`issues::issue_kind_code`]):
/// e.g. 1 invalid value, 2 short circuit, 10 flat battery.
#[no_mangle]
pub extern "C" fn circuits_issue_kind(h: u32, i: u32) -> i32 {
    with_slot(h, |s| match s.issue(i) {
        Ok(issue) => issue_kind_code(&issue),
        Err(e) => e,
    })
}

/// The part issue `i` points at: a component id, or a node id for a
/// floating node.
#[no_mangle]
pub extern "C" fn circuits_issue_part(h: u32, i: u32) -> i32 {
    with_slot(h, |s| match s.issue(i) {
        Ok(issue) => issue_part_index(&issue) as i32,
        Err(e) => e,
    })
}

fn issue_message_text(issue: &simbiguity_circuits::CircuitIssue) -> String {
    use simbiguity_circuits::CircuitIssue;
    match issue {
        CircuitIssue::SolverFailure { message } => {
            let mut s = String::from("internal solver error: ");
            s.push_str(message);
            s
        }
        CircuitIssue::InvalidValue { component } => slot::fmt_num(
            "component ",
            component.index(),
            " has a value that cannot exist (it must be positive and finite)",
        ),
        CircuitIssue::ShortCircuit {
            battery,
            current: None,
        } => slot::fmt_num(
            "battery ",
            battery.index(),
            " is short-circuited: a wire joins its terminals with no resistance, so the current would be unlimited",
        ),
        CircuitIssue::ShortCircuit {
            battery,
            current: Some(amps),
        } => {
            let mut s = slot::fmt_num(
                "battery ",
                battery.index(),
                " is short-circuited: only its internal resistance limits the current (",
            );
            simbiguity_plot::json::push_fixed(&mut s, *amps, 2);
            s.push_str(" A)");
            s
        }
        CircuitIssue::VoltageSourceLoop { battery } => slot::fmt_num(
            "battery ",
            battery.index(),
            " closes a loop made only of batteries and wires, so the loop's voltages cannot all be true at once",
        ),
        CircuitIssue::FloatingNode { node } => slot::fmt_num(
            "node ",
            node.index(),
            " is in a part of the circuit with no battery, so nothing sets its voltage",
        ),
        CircuitIssue::OpenCircuit { battery } => slot::fmt_num(
            "battery ",
            battery.index(),
            " has no complete loop, so no current flows",
        ),
        CircuitIssue::BulbBlown { bulb } => slot::fmt_num(
            "bulb ",
            bulb.index(),
            " blew: it drew more than 1.5× its rated power",
        ),
        CircuitIssue::Inrush { capacitor } => slot::fmt_num(
            "capacitor ",
            capacitor.index(),
            " is connected directly across an ideal battery, which would cause an infinite inrush current",
        ),
        CircuitIssue::InvalidTimeStep => String::from("the time step must be a positive number"),
        CircuitIssue::BatteryDrained { battery } => slot::fmt_num(
            "battery ",
            battery.index(),
            " is flat: it has used up all its charge, so it pushes no current",
        ),
        CircuitIssue::ChargeRefused { battery } => slot::fmt_num(
            "battery ",
            battery.index(),
            " cannot be recharged, but current is being pushed into it",
        ),
    }
}

/// Writes issue `i`'s explanation to `circuits_out_ptr()`; returns its length.
#[no_mangle]
pub extern "C" fn circuits_issue_message(h: u32, i: u32) -> i32 {
    with_slot(h, |s| match s.issue(i) {
        Ok(issue) => output(issue_message_text(&issue)),
        Err(e) => e,
    })
}

/// Sets the integration method (0 = BackwardEuler, 1 = Trapezoidal).
#[no_mangle]
pub extern "C" fn circuits_set_integrator(h: u32, method: i32) -> i32 {
    with_slot(h, |s| {
        let integrator = if method == 1 {
            simbiguity_circuits::component::Integrator::Trapezoidal
        } else {
            simbiguity_circuits::component::Integrator::BackwardEuler
        };
        s.sim = s.sim.clone().with_integrator(integrator);
        OK
    })
}

/// Adds a point to the chart's first line (drawn red): value `v` at the
/// circuit's current time.
#[no_mangle]
pub extern "C" fn circuits_plot_push(h: u32, v: f64) -> i32 {
    with_slot(h, |s| {
        s.chart_series.push(s.time, v);
        OK
    })
}

/// Adds a point to the chart's optional second line (drawn blue): value `v`
/// at the circuit's current time.
#[no_mangle]
pub extern "C" fn circuits_plot_push2(h: u32, v: f64) -> i32 {
    with_slot(h, |s| {
        s.chart_series2.push(s.time, v);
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
        let t_max = s.time;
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
        let (meshes, labels) = chart.draw(&mut cmd, 0);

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

#[cfg(test)]
mod tests_circuits_wasm {
    use super::*;
    /// Verifies that creating a new circuit through WASM yields a valid ID.
    #[test]
    fn test_circuits_wasm_basic() {
        let h = circuits_new();
        assert!(h > 0);
        let n0 = circuits_node(h);
        let n1 = circuits_node(h);
        let _ = circuits_add_battery(h, n1 as u32, n0 as u32, 5.0);
        let _ = circuits_add_resistor(h, n1 as u32, n0 as u32, 10.0);
        let _ = circuits_add_bulb(h, n1 as u32, n0 as u32, 5.0, 1.0);
        let _ = circuits_add_bjt(h, n1 as u32, n0 as u32, n0 as u32, 1, 1e-14, 100.0, 1.0);
        let _ = circuits_add_signal(h, n1 as u32, n0 as u32, 1, 1.0, 1.0, 1.0, 0.0);
        let _ = circuits_add_vcvs(h, n1 as u32, n0 as u32, n1 as u32, n0 as u32, 1.0);
        let _ = circuits_add_opamp(h, n1 as u32, n0 as u32, n1 as u32, 1.0, 10.0);
        let _ = circuits_add_diode(h, n1 as u32, n0 as u32, 1e-14, 1.0);
        let _ = circuits_add_led(h, n1 as u32, n0 as u32, 0.02, 1e-14, 1.0);
        let _ = circuits_add_capacitor(h, n1 as u32, n0 as u32, 1.0);
        let _ = circuits_add_inductor(h, n1 as u32, n0 as u32, 1.0);
        let _ = circuits_add_switch(h, n1 as u32, n0 as u32, 1);
        let _ = circuits_add_wire(h, n1 as u32, n0 as u32);

        let _ = circuits_solve(h);
        let _ = circuits_step(h, 0.01);
        let _ = circuits_has_solution(h);

        let _ = circuits_results_ptr(h);
        let _ = circuits_results_len(h);

        let _ = circuits_set_integrator(h, 1);

        let _ = circuits_issue_kind(h, 0);
        let _ = circuits_issue_part(h, 0);
        let _ = circuits_issue_message(h, 0);

        let _ = circuits_plot_push(h, 1.0);
        let _ = circuits_plot_push2(h, 2.0);
        let _ = circuits_plot_draw(h, 100.0, 100.0, -10.0, 10.0);

        let mc = circuits_plot_mesh_count(h);
        if mc > 0 {
            let _ = circuits_plot_mesh_vertices_ptr(h, 0);
            let _ = circuits_plot_mesh_vertices_len(h, 0);
            let _ = circuits_plot_mesh_indices_ptr(h, 0);
            let _ = circuits_plot_mesh_indices_len(h, 0);
        }
        let _ = circuits_plot_labels_ptr(h);
        let _ = circuits_plot_labels_len(h);

        circuits_free(h);
    }

    /// Verifies bad handles and invalid operations return correct errors.
    #[test]
    fn bad_handles_are_rejected() {
        assert_eq!(circuits_free(0), -1);
        assert_eq!(circuits_free(9999), -1);
        assert_eq!(circuits_node(9999), -1);
        assert_eq!(circuits_add_wire(9999, 0, 1), -1);
        assert_eq!(circuits_add_resistor(9999, 0, 1, 10.0), -1);
        assert_eq!(circuits_solve(9999), -1);
        assert_eq!(circuits_step(9999, 0.1), -1);
        assert!(circuits_bulb_brightness(9999, 0).is_nan());
        assert_eq!(circuits_toggle(9999, 0), -1);
        assert_eq!(circuits_set_value(9999, 0, 1.0), -1);
        assert_eq!(circuits_replace_bulb(9999, 0), -1);
        assert_eq!(circuits_sim_add_probe(9999, 0, 0, 10), -1);
        assert_eq!(circuits_issue_kind(9999, 0), -1);

        let h = circuits_new();
        // Toggle invalid component
        assert_eq!(circuits_toggle(h, 9999), -3);
        circuits_free(h);
    }
}
