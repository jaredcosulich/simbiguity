//! Probes: a meter clipped onto the 3D circuit.
//!
//! A probe records one quantity over time, either the current through a
//! part or the voltage at a node, so the page can draw a live graph (an
//! oscilloscope trace) beside the 3D view.

use crate::slot::with_view;
use crate::status::{fail, OK};
use simbiguity_circuits::sim::{Probe, ProbeId};
use simbiguity_circuits::{Circuit, ComponentId, NodeId};

static mut LAST_PROBE_SAMPLES: std::vec::Vec<f64> = std::vec::Vec::new();

/// The probe JS asks for: the current through part `target` when
/// `is_current`, otherwise the voltage at node `target`. A target that does
/// not exist in `circuit` is an error naming which kind of id was wrong.
pub fn probe_for(
    circuit: &Circuit,
    is_current: bool,
    target: usize,
) -> Result<Probe, &'static str> {
    if is_current {
        if target >= circuit.parts().len() {
            return Err("bad component id");
        }
        Ok(Probe::Current(ComponentId::from_index(target)))
    } else {
        if target >= circuit.node_count() {
            return Err("bad node id");
        }
        Ok(Probe::NodeVoltage(NodeId::from_index(target)))
    }
}

/// Lays `(time, value)` samples out flat as `[t0, v0, t1, v1, …]`, the
/// shape a JS `Float64Array` view reads in one go.
pub fn flatten_samples(samples: impl IntoIterator<Item = (f64, f64)>) -> std::vec::Vec<f64> {
    samples.into_iter().flat_map(|(t, v)| [t, v]).collect()
}

/// Records a probe on the view's simulation: the current through part
/// `target_id` when `is_current != 0`, otherwise the voltage at node
/// `target_id`. Keeps the last `capacity` samples; returns the probe id.
#[no_mangle]
pub extern "C" fn circuits_view_add_probe(
    h: u32,
    is_current: u32,
    target_id: u32,
    capacity: u32,
) -> i32 {
    with_view(h, |s| {
        match probe_for(s.view.circuit(), is_current != 0, target_id as usize) {
            Ok(probe) => s.view.sim_mut().add_probe(probe, capacity as usize).0 as i32,
            Err(message) => fail(-1, message),
        }
    })
}

/// Flattens probe `probe_id`'s samples to `[t0, v0, t1, v1, …]` and returns
/// their address; [`circuits_view_probe_samples_len`] gives the count of `f64`s.
#[allow(static_mut_refs)]
#[no_mangle]
pub extern "C" fn circuits_view_probe_samples_ptr(h: u32, probe_id: u32) -> *const f64 {
    let mut ptr = core::ptr::null();
    with_view(h, |s| {
        let flat = flatten_samples(s.view.sim().probe_samples(ProbeId(probe_id as usize)));
        unsafe {
            LAST_PROBE_SAMPLES = flat;
            ptr = LAST_PROBE_SAMPLES.as_ptr();
        }
        OK
    });
    ptr
}

/// Number of `f64`s at the last [`circuits_view_probe_samples_ptr`].
#[allow(static_mut_refs)]
#[no_mangle]
pub extern "C" fn circuits_view_probe_samples_len() -> i32 {
    unsafe { LAST_PROBE_SAMPLES.len() as i32 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simbiguity_circuits_view::CircuitView;

    /// The hello circuit: a battery, a switch and a bulb in one loop.
    fn hello() -> CircuitView {
        CircuitView::new(12.0, true)
    }

    /// Asking for the current through a real part gives an ammeter on
    /// exactly that part.
    #[test]
    fn a_current_probe_names_its_part() {
        let view = hello();
        assert_eq!(
            probe_for(view.circuit(), true, 0),
            Ok(Probe::Current(ComponentId::from_index(0)))
        );
    }

    /// Asking for the voltage at a real node gives a voltmeter on that node.
    #[test]
    fn a_voltage_probe_names_its_node() {
        let view = hello();
        assert_eq!(
            probe_for(view.circuit(), false, 1),
            Ok(Probe::NodeVoltage(NodeId::from_index(1)))
        );
    }

    /// One past the last part is refused, and the message says it was the
    /// part id (not the node id) that was wrong.
    #[test]
    fn a_missing_part_is_refused() {
        let view = hello();
        let parts = view.circuit().parts().len();
        assert_eq!(
            probe_for(view.circuit(), true, parts),
            Err("bad component id")
        );
    }

    /// One past the last node is refused with the node message, so the page
    /// can tell the learner which id to fix.
    #[test]
    fn a_missing_node_is_refused() {
        let view = hello();
        let nodes = view.circuit().node_count();
        assert_eq!(probe_for(view.circuit(), false, nodes), Err("bad node id"));
    }

    /// Samples interleave time and value in order: `(0, 1.5), (0.1, 2.5)`
    /// becomes `[0, 1.5, 0.1, 2.5]`, twice as many numbers as samples.
    #[test]
    fn samples_flatten_time_then_value() {
        assert_eq!(
            flatten_samples([(0.0, 1.5), (0.1, 2.5)]),
            [0.0, 1.5, 0.1, 2.5]
        );
    }

    /// A probe with no samples yet flattens to nothing, so the graph draws
    /// an empty trace rather than garbage.
    #[test]
    fn no_samples_flatten_to_nothing() {
        assert!(flatten_samples([]).is_empty());
    }
}
