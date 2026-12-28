//! Behavioural success and error-status coverage for every `#[no_mangle]`
//! export of `simbiguity-circuits-wasm` (61 exports across core circuit
//! builder/solver, cells, tungsten bulbs, probes, chart plotting, memory alloc,
//! determinism, and status).

use simbiguity_circuits_wasm::alloc::{circuits_mem_alloc, circuits_mem_free};
use simbiguity_circuits_wasm::status::{
    circuits_abi_version, circuits_last_error_len, circuits_last_error_ptr, circuits_out_len,
    circuits_out_ptr, last_error, ABI_VERSION, ERR_COMPONENT, ERR_HANDLE, ERR_INDEX, ERR_KIND,
    ERR_NODE, OK,
};
use simbiguity_circuits_wasm::{
    circuits_add_battery, circuits_add_bjt, circuits_add_bulb, circuits_add_capacitor,
    circuits_add_cell, circuits_add_cell_at, circuits_add_diode, circuits_add_inductor,
    circuits_add_led, circuits_add_opamp, circuits_add_resistor, circuits_add_signal,
    circuits_add_switch, circuits_add_tungsten_bulb, circuits_add_vcvs, circuits_add_wire,
    circuits_bulb_brightness, circuits_bulb_kelvin, circuits_bulb_lumens, circuits_det_probe,
    circuits_det_replay, circuits_fingerprint, circuits_free, circuits_has_solution,
    circuits_issue_kind, circuits_issue_message, circuits_issue_part, circuits_new, circuits_node,
    circuits_plot_commands_len, circuits_plot_commands_ptr, circuits_plot_draw,
    circuits_plot_labels_len, circuits_plot_labels_ptr, circuits_plot_mesh_count,
    circuits_plot_mesh_indices_len, circuits_plot_mesh_indices_ptr,
    circuits_plot_mesh_vertices_len, circuits_plot_mesh_vertices_ptr, circuits_plot_push,
    circuits_plot_push2, circuits_replace_bulb, circuits_results_len, circuits_results_ptr,
    circuits_set_integrator, circuits_set_value, circuits_sim_add_probe,
    circuits_sim_probe_samples_len, circuits_sim_probe_samples_ptr, circuits_sim_time,
    circuits_solve, circuits_state_of_charge, circuits_step, circuits_toggle, RESULT_STRIDE,
};

fn read_last_error_abi() -> String {
    let len = circuits_last_error_len() as usize;
    let bytes = unsafe { core::slice::from_raw_parts(circuits_last_error_ptr(), len) };
    String::from_utf8(bytes.to_vec()).expect("valid UTF-8 last_error")
}

fn read_out_abi() -> String {
    let len = circuits_out_len() as usize;
    let bytes = unsafe { core::slice::from_raw_parts(circuits_out_ptr(), len) };
    String::from_utf8(bytes.to_vec()).expect("valid UTF-8 out")
}

/// Core lifecycle, all component placement exports, solver, stepper, result
/// buffer, issue exports, tungsten bulbs, and error statuses on bad handles,
/// unknown nodes, unknown components, and wrong component kinds.
#[test]
fn core_components_solver_issues_and_errors() {
    assert_eq!(circuits_abi_version(), ABI_VERSION);

    // Alloc / free round-trip and null-free safety.
    let buf = circuits_mem_alloc(24);
    assert!(!buf.is_null());
    unsafe {
        buf.write_bytes(0xCC, 24);
        assert_eq!(*buf.add(23), 0xCC);
        circuits_mem_free(buf, 24);
        circuits_mem_free(core::ptr::null_mut(), 0);
    }

    // Build an Ohm's-law DC circuit (12 V battery + closed switch + 12 V/6 W bulb).
    let h = circuits_new();
    assert_ne!(h, 0);
    let n_plus = circuits_node(h) as u32;
    let n_mid = circuits_node(h) as u32;
    let n_gnd = circuits_node(h) as u32;
    let n_aux = circuits_node(h) as u32;

    let bat = circuits_add_battery(h, n_plus, n_gnd, 12.0) as u32;
    let sw = circuits_add_switch(h, n_plus, n_mid, 1) as u32;
    let bulb = circuits_add_bulb(h, n_mid, n_gnd, 12.0, 6.0) as u32;
    assert_eq!(circuits_solve(h), 0);
    assert_eq!(circuits_has_solution(h), 1);
    assert_eq!(circuits_results_len(h), 3 * RESULT_STRIDE as i32);
    let rptr = circuits_results_ptr(h);
    assert!(!rptr.is_null());
    let rows = unsafe { core::slice::from_raw_parts(rptr, 3 * RESULT_STRIDE) };
    assert!((rows[bulb as usize * RESULT_STRIDE + 1] - 0.5).abs() < 1e-6);
    assert!((circuits_bulb_brightness(h, bulb) - 1.0).abs() < 1e-6);
    assert!((circuits_bulb_kelvin(h, bulb) - 2800.0).abs() < 1.0);
    assert!(circuits_bulb_lumens(h, bulb) > 90.0);

    // Toggle switch & set_value & replace_bulb.
    assert_eq!(circuits_toggle(h, sw), 0);
    assert_eq!(circuits_toggle(h, sw), 1);
    assert_eq!(circuits_set_value(h, bat, 24.0), OK);
    let issues = circuits_solve(h);
    assert!(issues >= 1);
    let blown_idx = (0..issues as u32)
        .find(|&i| circuits_issue_kind(h, i) == 6)
        .expect("overvoltage should emit blown-bulb issue kind 6");
    assert_eq!(circuits_issue_part(h, blown_idx), bulb as i32);
    let msg_len = circuits_issue_message(h, blown_idx);
    assert!(msg_len > 0);
    assert_eq!(read_out_abi().len(), msg_len as usize);
    assert!(read_out_abi().contains("blew"));
    assert_eq!(circuits_set_value(h, bat, 12.0), OK);
    assert_eq!(circuits_replace_bulb(h, bulb), OK);
    assert_eq!(circuits_solve(h), 0);

    // Test remaining component constructors on a fresh handle.
    let h2 = circuits_new();
    let a = circuits_node(h2) as u32;
    let b = circuits_node(h2) as u32;
    let c = circuits_node(h2) as u32;
    let d = circuits_node(h2) as u32;
    let cell = circuits_add_cell(h2, a, b, 0, 2.0);
    assert_eq!(cell, 0);
    assert_eq!(circuits_state_of_charge(h2, cell as u32), 1.0);
    let flat_cell = circuits_add_cell_at(h2, a, b, 1, 2.0, 0.1);
    assert_eq!(flat_cell, 1);
    assert!((circuits_state_of_charge(h2, flat_cell as u32) - 0.1).abs() < 1e-12);
    assert_eq!(circuits_add_resistor(h2, a, b, 100.0), 2);
    assert_eq!(circuits_add_tungsten_bulb(h2, a, b, 12.0, 6.0), 3);
    assert_eq!(circuits_add_capacitor(h2, a, b, 1e-3), 4);
    assert_eq!(circuits_add_inductor(h2, a, c, 1e-3), 5);
    assert_eq!(circuits_add_diode(h2, c, b, 1e-14, 1.0), 6);
    assert_eq!(circuits_add_led(h2, c, b, 0.02, 1e-14, 1.0), 7);
    assert_eq!(circuits_add_bjt(h2, c, d, b, 0, 1e-14, 100.0, 1.0), 8);
    assert_eq!(circuits_add_signal(h2, d, b, 0, 1.0, 60.0, 0.0, 0.0), 9);
    assert_eq!(circuits_add_vcvs(h2, c, b, a, b, 2.0), 10);
    assert_eq!(circuits_add_opamp(h2, a, b, d, 100.0, 12.0), 11);
    assert_eq!(circuits_add_wire(h2, c, c), 12);
    assert_eq!(circuits_set_integrator(h2, 0), OK);
    assert_eq!(circuits_set_integrator(h2, 1), OK);
    assert!(circuits_step(h2, 0.01) >= 0);

    // Unknown-node, unknown-component, wrong-kind, and OOB issue errors.
    assert_eq!(circuits_add_battery(h, 99, n_gnd, 9.0), ERR_NODE);
    assert_eq!(circuits_add_cell(h, n_plus, n_gnd, 99, 1.0), ERR_KIND);
    assert_eq!(circuits_add_cell(h, 99, n_gnd, 0, 1.0), ERR_NODE);
    assert_eq!(
        circuits_add_cell_at(h, n_plus, n_gnd, 1, 2.0, 1.5),
        ERR_KIND
    );
    assert_eq!(
        circuits_add_cell_at(h, n_plus, n_gnd, 1, 2.0, f64::NAN),
        ERR_KIND
    );
    assert_eq!(
        circuits_add_cell_at(h, n_plus, n_gnd, 99, 1.0, 0.5),
        ERR_KIND
    );
    assert_eq!(circuits_add_cell_at(h, 99, n_gnd, 0, 1.0, 0.5), ERR_NODE);
    assert_eq!(circuits_add_resistor(h, 99, n_gnd, 10.0), ERR_NODE);
    assert_eq!(circuits_add_bulb(h, 99, n_gnd, 9.0, 3.0), ERR_NODE);
    assert_eq!(circuits_add_tungsten_bulb(h, 99, n_gnd, 9.0, 3.0), ERR_NODE);
    assert_eq!(
        circuits_add_bjt(h, 99, n_mid, n_gnd, 0, 1e-14, 100.0, 1.0),
        ERR_NODE
    );
    assert_eq!(
        circuits_add_signal(h, 99, n_gnd, 0, 1.0, 50.0, 0.0, 0.0),
        ERR_NODE
    );
    assert_eq!(
        circuits_add_vcvs(h, 99, n_gnd, n_plus, n_aux, 1.0),
        ERR_NODE
    );
    assert_eq!(
        circuits_add_opamp(h, 99, n_gnd, n_aux, 10.0, 12.0),
        ERR_NODE
    );
    assert_eq!(circuits_add_diode(h, 99, n_gnd, 1e-14, 1.0), ERR_NODE);
    assert_eq!(circuits_add_led(h, 99, n_gnd, 0.02, 1e-14, 1.0), ERR_NODE);
    assert_eq!(circuits_add_capacitor(h, 99, n_gnd, 1e-3), ERR_NODE);
    assert_eq!(circuits_add_inductor(h, 99, n_gnd, 1e-3), ERR_NODE);
    assert_eq!(circuits_add_switch(h, 99, n_gnd, 1), ERR_NODE);
    assert_eq!(circuits_add_wire(h, 99, n_gnd), ERR_NODE);
    assert!(circuits_state_of_charge(h, bat).is_nan());
    assert!(circuits_bulb_brightness(h, bat).is_nan());
    assert!(circuits_bulb_kelvin(h, bat).is_nan());
    assert!(circuits_bulb_lumens(h, bat).is_nan());
    assert_eq!(circuits_toggle(h, bat), ERR_KIND);
    assert_eq!(circuits_toggle(h, 99), ERR_COMPONENT);
    assert_eq!(circuits_set_value(h, 99, 1.0), ERR_COMPONENT);
    assert_eq!(circuits_replace_bulb(h, bat), ERR_KIND);
    assert_eq!(circuits_issue_kind(h, 99), ERR_INDEX);
    assert_eq!(circuits_issue_part(h, 99), ERR_INDEX);
    assert_eq!(circuits_issue_message(h, 99), ERR_INDEX);
    assert!(!read_last_error_abi().is_empty());
    assert_eq!(read_last_error_abi(), last_error());

    // Freed-handle error checks for all core exports.
    assert_eq!(circuits_free(h), OK);
    assert_eq!(circuits_free(h2), OK);
    assert_eq!(circuits_free(h), ERR_HANDLE);
    assert_eq!(circuits_node(h), ERR_HANDLE);
    assert_eq!(circuits_add_battery(h, 0, 1, 9.0), ERR_HANDLE);
    assert_eq!(circuits_add_cell(h, 0, 1, 0, 1.0), ERR_HANDLE);
    assert_eq!(circuits_add_cell_at(h, 0, 1, 0, 1.0, 0.5), ERR_HANDLE);
    assert!(circuits_state_of_charge(h, 0).is_nan());
    assert_eq!(circuits_add_resistor(h, 0, 1, 10.0), ERR_HANDLE);
    assert_eq!(circuits_add_bulb(h, 0, 1, 9.0, 3.0), ERR_HANDLE);
    assert_eq!(circuits_add_tungsten_bulb(h, 0, 1, 9.0, 3.0), ERR_HANDLE);
    assert_eq!(
        circuits_add_bjt(h, 0, 1, 2, 0, 1e-14, 100.0, 1.0),
        ERR_HANDLE
    );
    assert_eq!(
        circuits_add_signal(h, 0, 1, 0, 1.0, 50.0, 0.0, 0.0),
        ERR_HANDLE
    );
    assert_eq!(circuits_add_vcvs(h, 0, 1, 0, 1, 1.0), ERR_HANDLE);
    assert_eq!(circuits_add_opamp(h, 0, 1, 2, 10.0, 12.0), ERR_HANDLE);
    assert_eq!(circuits_add_diode(h, 0, 1, 1e-14, 1.0), ERR_HANDLE);
    assert_eq!(circuits_add_led(h, 0, 1, 0.02, 1e-14, 1.0), ERR_HANDLE);
    assert_eq!(circuits_add_capacitor(h, 0, 1, 1e-3), ERR_HANDLE);
    assert_eq!(circuits_add_inductor(h, 0, 1, 1e-3), ERR_HANDLE);
    assert_eq!(circuits_add_switch(h, 0, 1, 1), ERR_HANDLE);
    assert_eq!(circuits_add_wire(h, 0, 1), ERR_HANDLE);
    assert_eq!(circuits_toggle(h, 0), ERR_HANDLE);
    assert_eq!(circuits_set_value(h, 0, 5.0), ERR_HANDLE);
    assert_eq!(circuits_replace_bulb(h, 0), ERR_HANDLE);
    assert_eq!(circuits_solve(h), ERR_HANDLE);
    assert_eq!(circuits_step(h, 0.01), ERR_HANDLE);
    assert_eq!(circuits_has_solution(h), ERR_HANDLE);
    assert!(circuits_bulb_brightness(h, 0).is_nan());
    assert!(circuits_bulb_kelvin(h, 0).is_nan());
    assert!(circuits_bulb_lumens(h, 0).is_nan());
    assert!(circuits_results_ptr(h).is_null());
    assert_eq!(circuits_results_len(h), ERR_HANDLE);
    assert_eq!(circuits_issue_kind(h, 0), ERR_HANDLE);
    assert_eq!(circuits_issue_part(h, 0), ERR_HANDLE);
    assert_eq!(circuits_issue_message(h, 0), ERR_HANDLE);
    assert_eq!(circuits_set_integrator(h, 0), ERR_HANDLE);
    assert!(read_last_error_abi().contains("no circuit with handle"));
}

/// Probe, clock, plot, and determinism exports return accurate computed
/// values on live handles and proper error codes / null pointers / zero
/// fingerprints on bad handles and out-of-range targets.
#[test]
fn probes_plot_and_determinism_behaviour_and_errors() {
    let h = circuits_new();
    let n_src = circuits_node(h) as u32;
    let n_mid = circuits_node(h) as u32;
    let n_gnd = circuits_node(h) as u32;
    assert_eq!(circuits_add_battery(h, n_src, n_gnd, 10.0), 0);
    let r = circuits_add_resistor(h, n_src, n_mid, 1000.0) as u32;
    let c = circuits_add_capacitor(h, n_mid, n_gnd, 1e-3) as u32;

    assert_eq!(circuits_sim_time(h), 0.0);
    let p_v = circuits_sim_add_probe(h, 0, n_mid, 32);
    let p_i = circuits_sim_add_probe(h, 1, r, 32);
    let p_q = circuits_sim_add_probe(h, 2, c, 32);
    assert_eq!((p_v, p_i, p_q), (0, 1, 2));

    // Missing node / component probe targets return -1 and set last_error.
    assert_eq!(circuits_sim_add_probe(h, 0, 99, 16), -1);
    assert!(last_error().contains("no node 99"));
    assert_eq!(circuits_sim_add_probe(h, 1, 99, 16), -1);
    assert!(last_error().contains("no component 99"));

    // Step RC circuit -> time advances and probe records monotonically rising samples.
    for _ in 0..5 {
        assert_eq!(circuits_step(h, 0.1), 0);
    }
    assert!((circuits_sim_time(h) - 0.5).abs() < 1e-9);
    let sptr = circuits_sim_probe_samples_ptr(h, p_v as u32);
    let slen = circuits_sim_probe_samples_len();
    assert!(!sptr.is_null());
    assert_eq!(slen, 10);
    let samples = unsafe { core::slice::from_raw_parts(sptr, slen as usize) };
    assert!(
        samples[9] > samples[1],
        "capacitor voltage should charge up"
    );

    // Plot push/push2/draw/commands/meshes/labels + OOB mesh bounds.
    assert_eq!(circuits_plot_push(h, 1.0), OK);
    assert_eq!(circuits_plot_push2(h, 2.5), OK);
    assert_eq!(circuits_plot_draw(h, 320.0, 200.0, 0.0, 10.0), OK);
    let cmd_len = circuits_plot_commands_len(h);
    assert!(cmd_len > 0);
    let cptr = circuits_plot_commands_ptr(h);
    assert!(!cptr.is_null());
    let words = unsafe { core::slice::from_raw_parts(cptr, cmd_len as usize) };
    // Command buffer starts with SBRC header + Clear (op 1) + SetProgram(Unlit) (op 3).
    assert!(words.len() >= 10);
    assert_eq!(words[2] & 0xFF, 1, "plot buffer should start with Clear");
    assert_eq!(
        words[7] & 0xFF,
        3,
        "plot buffer should bind Unlit program after Clear"
    );
    let mc = circuits_plot_mesh_count(h);
    assert!(mc > 0);
    assert!(!circuits_plot_mesh_vertices_ptr(h, 0).is_null());
    assert!(circuits_plot_mesh_vertices_len(h, 0) > 0);
    assert!(!circuits_plot_mesh_indices_ptr(h, 0).is_null());
    assert!(circuits_plot_mesh_indices_len(h, 0) > 0);
    assert!(circuits_plot_mesh_vertices_ptr(h, mc as u32 + 5).is_null());
    assert_eq!(circuits_plot_mesh_vertices_len(h, mc as u32 + 5), 0);
    assert!(circuits_plot_mesh_indices_ptr(h, mc as u32 + 5).is_null());
    assert_eq!(circuits_plot_mesh_indices_len(h, mc as u32 + 5), 0);
    let lptr = circuits_plot_labels_ptr(h);
    let llen = circuits_plot_labels_len(h);
    assert!(!lptr.is_null() && llen > 2);
    let lbytes = unsafe { core::slice::from_raw_parts(lptr, llen as usize) };
    let lstr = core::str::from_utf8(lbytes).expect("labels JSON UTF-8");
    assert!(lstr.starts_with('['));

    // Determinism exports: live fingerprint, invalid fingerprint, probe, replay.
    let fp = circuits_fingerprint(h);
    assert_ne!(fp, 0);
    assert_eq!(circuits_fingerprint(0), 0);
    assert_eq!(circuits_fingerprint(999_999), 0);
    let d1 = circuits_det_probe(2, 3, 10);
    let d2 = circuits_det_probe(2, 3, 10);
    assert_ne!(d1, 0);
    assert_eq!(d1, d2);
    assert_eq!(circuits_det_replay(2, 3, 5, 5), d1);

    // Freed-handle error checks for probes and plot exports.
    assert_eq!(circuits_free(h), OK);
    assert_eq!(circuits_sim_time(h), 0.0);
    assert_eq!(circuits_sim_add_probe(h, 0, 0, 16), ERR_HANDLE);
    assert!(circuits_sim_probe_samples_ptr(h, 0).is_null());
    assert_eq!(circuits_plot_push(h, 1.0), ERR_HANDLE);
    assert_eq!(circuits_plot_push2(h, 1.0), ERR_HANDLE);
    assert_eq!(circuits_plot_draw(h, 100.0, 100.0, 0.0, 1.0), ERR_HANDLE);
    assert!(circuits_plot_commands_ptr(h).is_null());
    assert_eq!(circuits_plot_commands_len(h), ERR_HANDLE);
    assert_eq!(circuits_plot_mesh_count(h), ERR_HANDLE);
    assert!(circuits_plot_mesh_vertices_ptr(h, 0).is_null());
    assert_eq!(circuits_plot_mesh_vertices_len(h, 0), ERR_HANDLE);
    assert!(circuits_plot_mesh_indices_ptr(h, 0).is_null());
    assert_eq!(circuits_plot_mesh_indices_len(h, 0), ERR_HANDLE);
    assert!(circuits_plot_labels_ptr(h).is_null());
    assert_eq!(circuits_plot_labels_len(h), ERR_HANDLE);
    assert!(read_last_error_abi().contains("no circuit with handle"));
}
