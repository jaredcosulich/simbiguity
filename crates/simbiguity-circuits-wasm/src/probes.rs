//! Simulation clock and oscilloscope probe exports for the circuits WASM
//! bridge.

use crate::slot::with_slot;
use crate::status::OK;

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
        } else if let Ok(id) = s.part(target_id) {
            part_probe(probe_type, id)
        } else {
            return -1;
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
