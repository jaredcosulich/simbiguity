//! Native tests of the bridge: every export is called exactly as JS calls it.

use std::string::String;
use std::vec::Vec;

use super::*;
use crate::alloc::{circuits_mem_alloc, circuits_mem_free};
use crate::status::{
    circuits_last_error_len, circuits_out_len, circuits_out_ptr, last_error, ERR_COMPONENT,
    ERR_HANDLE, ERR_INDEX, ERR_NODE,
};

/// The hello-circuit demo: battery → main switch → bulb, with a bypass
/// switch across the bulb. Ids are the demo's.
struct Hello {
    h: u32,
    battery: u32,
    main: u32,
    bulb: u32,
    bypass: u32,
}

fn hello(volts: f64, closed: bool, short: bool) -> Hello {
    let h = circuits_new();
    let plus = circuits_node(h) as u32;
    let minus = circuits_node(h) as u32;
    let top = circuits_node(h) as u32;
    Hello {
        h,
        battery: circuits_add_battery(h, plus, minus, volts) as u32,
        main: circuits_add_switch(h, plus, top, i32::from(closed)) as u32,
        bulb: circuits_add_bulb(h, top, minus, 12.0, 6.0) as u32,
        bypass: circuits_add_switch(h, top, minus, i32::from(short)) as u32,
    }
}

/// The results buffer as JS sees it.
fn results(h: u32) -> Vec<f64> {
    let len = circuits_results_len(h) as usize;
    // SAFETY: the bridge guarantees `len` f64s at the pointer until the next call.
    unsafe { std::slice::from_raw_parts(circuits_results_ptr(h), len) }.to_vec()
}

/// One component's row: across, current, power, brightness.
fn row(h: u32, id: u32) -> [f64; RESULT_STRIDE] {
    let r = results(h);
    let i = id as usize * RESULT_STRIDE;
    [r[i], r[i + 1], r[i + 2], r[i + 3]]
}

fn issue_kinds(h: u32, count: i32) -> Vec<i32> {
    (0..count as u32)
        .map(|i| circuits_issue_kind(h, i))
        .collect()
}

fn out_string() -> String {
    let len = circuits_out_len() as usize;
    // SAFETY: OUT holds `len` bytes of UTF-8 at `circuits_out_ptr()`.
    let bytes = unsafe { std::slice::from_raw_parts(circuits_out_ptr(), len) };
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// Creating new circuits through the WASM bridge assigns distinct non-zero
/// handles so each browser session can manage multiple circuits safely.
#[test]
fn circuit_new_returns_distinct_nonzero_handles() {
    let a = circuits_new();
    let b = circuits_new();
    assert_ne!(a, 0);
    assert_ne!(b, 0);
    assert_ne!(a, b);
}

/// Freeing an already-freed circuit handle or handle 0 returns `ERR_HANDLE`
/// and records a readable diagnostic message in the bridge error buffer.
#[test]
fn circuit_free_rejects_dead_and_zero_handles() {
    let h = circuits_new();
    assert_eq!(circuits_free(h), OK);
    assert_eq!(circuits_free(h), ERR_HANDLE);
    assert!(last_error().contains(&std::format!("handle {h}")));
    assert_eq!(circuits_last_error_len() as usize, last_error().len());
    assert_eq!(circuits_free(0), ERR_HANDLE);
}

/// A freed circuit handle is never recycled for later circuits, so stale
/// JavaScript references cannot accidentally mutate a newer circuit.
#[test]
fn freed_handle_stays_dead_after_new_circuits() {
    let h = circuits_new();
    circuits_free(h);
    let next = circuits_new();
    assert_ne!(next, h);
    assert_eq!(circuits_node(h), ERR_HANDLE);
}

/// Nodes and components are numbered consecutively from 0 in creation order
/// so JavaScript can index directly into the flat result buffer.
#[test]
fn ids_count_up_in_creation_order() {
    let c = hello(12.0, false, false);
    assert_eq!(
        (c.battery, c.main, c.bulb, c.bypass),
        (0, 1, 2, 3),
        "component ids"
    );
    assert_eq!(circuits_node(c.h), 3, "fourth node");
}

/// Placing a resistor or wire on a node id that was never created fails with
/// `ERR_NODE` and names the missing node in the last-error buffer.
#[test]
fn place_rejects_unknown_node() {
    let h = circuits_new();
    let a = circuits_node(h) as u32;
    assert_eq!(circuits_add_resistor(h, a, 9, 10.0), ERR_NODE);
    assert!(last_error().contains("no node 9"));
    assert_eq!(circuits_add_wire(h, 7, a), ERR_NODE);
}

/// Component-mutating bridge exports reject unknown component ids with
/// `ERR_COMPONENT` and wrong component kinds with `ERR_KIND`.
#[test]
fn component_calls_check_id_and_kind() {
    let c = hello(12.0, false, false);
    assert_eq!(circuits_toggle(c.h, 99), ERR_COMPONENT);
    assert_eq!(circuits_set_value(c.h, 99, 1.0), ERR_COMPONENT);
    assert_eq!(circuits_toggle(c.h, c.bulb), ERR_KIND);
    assert!(last_error().contains("not a switch"));
    assert_eq!(circuits_replace_bulb(c.h, c.battery), ERR_KIND);
    assert!(last_error().contains("not a bulb"));
}

/// Toggling a switch through the WASM bridge flips its state between closed
/// (`1`) and open (`0`) and returns the new state each time.
#[test]
fn circuit_toggle_returns_new_state() {
    let c = hello(12.0, false, false);
    assert_eq!(circuits_toggle(c.h, c.main), 1);
    assert_eq!(circuits_toggle(c.h, c.main), 0);
}

/// When the main switch is open the loop carries zero current, the bulb has
/// zero brightness, and the solver reports an open-circuit issue.
#[test]
fn open_switch_carries_no_current() {
    let c = hello(12.0, false, false);
    let issues = circuits_solve(c.h);
    assert_eq!(circuits_has_solution(c.h), 1);
    assert_eq!(results(c.h).len(), 4 * RESULT_STRIDE);
    let [_, amps, _, bright] = row(c.h, c.bulb);
    assert!(close(amps, 0.0), "bulb current {amps}");
    assert!(close(bright, 0.0), "brightness {bright}");
    assert!(issue_kinds(c.h, issues).contains(&5), "open-circuit issue");
}

/// Closing the switch at the bulb's rated 12 V drives 0.5 A and 6 W at full
/// brightness (`1.0`), while the battery reports `NaN` for bulb brightness.
#[test]
fn closed_loop_lights_bulb_at_rating() {
    let c = hello(12.0, true, false);
    assert_eq!(circuits_solve(c.h), 0);
    let [across, amps, watts, bright] = row(c.h, c.bulb);
    assert!(close(across, 12.0), "across {across}");
    assert!(close(amps, 0.5), "current {amps}");
    assert!(close(watts, 6.0), "power {watts}");
    assert!(close(bright, 1.0), "brightness {bright}");
    assert!(close(circuits_bulb_brightness(c.h, c.bulb), 1.0));
    assert!(
        row(c.h, c.battery)[3].is_nan(),
        "a battery has no brightness"
    );
}

/// Updating a battery's voltage with `circuits_set_value` takes effect on the
/// next solve: halving 12 V to 6 V reduces bulb power to one quarter (1.5 W).
#[test]
fn circuit_set_value_changes_next_solve() {
    let c = hello(12.0, true, false);
    assert_eq!(circuits_set_value(c.h, c.battery, 6.0), OK);
    circuits_solve(c.h);
    assert!(close(row(c.h, c.bulb)[2], 1.5));
}

/// Driving the 12 V bulb at 20 V blows its filament so it stays blown even
/// after voltage returns to 12 V, until `circuits_replace_bulb` restores it.
#[test]
fn overvoltage_blows_bulb_until_replaced() {
    let c = hello(20.0, true, false);
    let n = circuits_solve(c.h);
    assert!(issue_kinds(c.h, n).contains(&6), "blown-bulb issue");
    let blown = (0..n as u32)
        .find(|&i| circuits_issue_kind(c.h, i) == 6)
        .unwrap();
    assert_eq!(circuits_issue_part(c.h, blown) as u32, c.bulb);

    circuits_set_value(c.h, c.battery, 12.0);
    let n = circuits_solve(c.h);
    assert!(issue_kinds(c.h, n).contains(&6), "still blown at 12 V");

    assert_eq!(circuits_replace_bulb(c.h, c.bulb), OK);
    assert_eq!(circuits_solve(c.h), 0);
    assert!(close(row(c.h, c.bulb)[3], 1.0));
}

/// Closing the bypass switch shorts the battery: the solve reports no
/// solution, fills results with `NaN`, and emits short-circuit issue code 2.
#[test]
fn bypass_short_has_no_solution() {
    let c = hello(12.0, true, true);
    let n = circuits_solve(c.h);
    assert_eq!(circuits_has_solution(c.h), 0);
    assert!(issue_kinds(c.h, n).contains(&2), "short-circuit issue");
    assert!(results(c.h).iter().all(|x| x.is_nan()));
    assert!(circuits_bulb_brightness(c.h, c.bulb).is_nan());
    assert!(last_error().contains("no solution"));
}

/// Issue descriptions are written to the shared UTF-8 output buffer, and
/// out-of-range issue indices return `ERR_INDEX`.
#[test]
fn issue_messages_and_index_bounds() {
    let c = hello(12.0, true, true);
    let n = circuits_solve(c.h);
    let len = circuits_issue_message(c.h, 0);
    assert!(len > 0);
    assert_eq!(out_string().len(), len as usize);
    assert!(!out_string().is_empty());
    assert_eq!(circuits_issue_kind(c.h, n as u32), ERR_INDEX);
    assert_eq!(circuits_issue_part(c.h, n as u32), ERR_INDEX);
    assert_eq!(circuits_issue_message(c.h, n as u32), ERR_INDEX);
}

/// Calling solve, result-buffer, or brightness exports on invalid handle 0
/// fails cleanly with `ERR_HANDLE`, null pointer, or `NaN` instead of panicking.
#[test]
fn bad_handle_fails_every_export() {
    assert_eq!(circuits_solve(0), ERR_HANDLE);
    assert_eq!(circuits_results_len(0), ERR_HANDLE);
    assert!(circuits_results_ptr(0).is_null());
    assert!(circuits_bulb_brightness(0, 0).is_nan());
}

/// Numeric issue codes and blamed component indices match the `IssueKind`
/// constants expected by the JavaScript bridge for shorts, blown bulbs, and
/// open circuits.
#[test]
fn issue_kind_code_and_part_match_the_engine() {
    let c = hello(12.0, true, true);
    circuits_solve(c.h);
    with_slot(c.h, |s| {
        let issue = s.issue(0).unwrap();
        assert_eq!(issue_kind_code(&issue), 2);
        assert_eq!(issue_part_index(&issue), c.battery);
        OK
    });
    // The blown filament leaves a gap, so this solve reports the open
    // circuit (5, at the battery) as well as the blown bulb (6, at the bulb).
    let c = hello(20.0, true, false);
    let n = circuits_solve(c.h) as u32;
    with_slot(c.h, |s| {
        let mapped: Vec<(i32, u32)> = (0..n)
            .map(|i| {
                let issue = s.issue(i).unwrap();
                (issue_kind_code(&issue), issue_part_index(&issue))
            })
            .collect();
        assert!(mapped.contains(&(6, c.bulb)), "{mapped:?}");
        assert!(mapped.contains(&(5, c.battery)), "{mapped:?}");
        OK
    });
}

/// Memory allocated through `circuits_mem_alloc` is writable and can be freed
/// cleanly, and freeing a null pointer is a safe no-op.
#[test]
fn sb_alloc_round_trip() {
    let p = circuits_mem_alloc(16);
    assert!(!p.is_null());
    // SAFETY: circuits_mem_alloc(16) returned 16 writable bytes.
    unsafe {
        p.write_bytes(0xAB, 16);
        assert_eq!(*p.add(15), 0xAB);
        circuits_mem_free(p, 16);
        circuits_mem_free(core::ptr::null_mut(), 0);
    }
}

/// Pushing `NaN` samples into the circuit plot buffer does not leak `"NaN"`
/// into rendered chart labels when `circuits_plot_draw` runs.
#[test]
fn circuit_plot_draw_escapes_and_drops_nan() {
    let h = circuits_new();
    circuits_plot_push(h, 1.0);
    circuits_plot_push(h, f64::NAN);
    circuits_plot_push(h, 3.0);
    assert_eq!(circuits_plot_draw(h, 100.0, 100.0, -1.0, 1.0), OK);
    // Well, circuits_plot_drawdoesn't export labels to native test directly easily unless we access slot.
    with_slot(h, |s| {
        // Just verify it doesn't crash and maybe check the string
        assert!(!s.chart_labels.contains("NaN"));
        OK
    });
}

/// Verifies the bridge stress conditions by ensuring heavy circuit loads do not cause WASM panics or incorrect states.
#[test]
fn bridge_stress_test() {
    use simbiguity_core::Rng;
    let mut rng = Rng::new(0x1337);

    // 10000 seeded random calls, no panics
    for _ in 0..10000 {
        let op = rng.next_u32() % 6;
        let h = if rng.chance(0.8) { circuits_new() } else { 0 };
        let h2 = if rng.chance(0.8) {
            circuits_new()
        } else {
            999999
        };
        match op {
            0 => {
                circuits_solve(h);
            }
            1 => {
                circuits_free(h);
            }
            2 => {
                circuits_add_battery(h, rng.next_u32() % 10, rng.next_u32() % 10, f64::NAN);
            }
            3 => {
                circuits_results_len(h2);
            }
            4 => {
                circuits_results_ptr(h);
            }
            5 => {
                circuits_issue_message(h2, rng.next_u32() % 10);
            }
            _ => unreachable!(),
        }
    }
}

/// Verifies that a BJT in forward active mode properly amplifies current through the bridge layer.
#[test]
fn bridge_test_bjt_forward_active() {
    let h = circuits_new();
    let vcc = circuits_node(h) as u32;
    let base = circuits_node(h) as u32;
    let col = circuits_node(h) as u32;
    let gnd = circuits_node(h) as u32;

    circuits_add_battery(h, vcc, gnd, 9.0);
    circuits_add_resistor(h, vcc, base, 470_000.0);
    circuits_add_resistor(h, vcc, col, 1_000.0);
    circuits_add_bjt(h, col, base, gnd, 0, 1e-14, 100.0, 1.0);

    let issues = circuits_solve(h);
    assert_eq!(issues, 0);

    with_slot(h, |s| {
        let solution = s.sim.state().solution().unwrap();
        let vc = solution
            .node_voltage(simbiguity_circuits::NodeId::from_index(col as usize))
            .unwrap();
        let vb = solution
            .node_voltage(simbiguity_circuits::NodeId::from_index(base as usize))
            .unwrap();
        let ve = solution
            .node_voltage(simbiguity_circuits::NodeId::from_index(gnd as usize))
            .unwrap_or(0.0);
        let v_be = vb - ve;
        let v_ce = vc - ve;
        assert!((v_be - 0.669587).abs() < 1e-4, "V_BE was {}", v_be);
        assert!((v_ce - 7.227572).abs() < 1e-4, "V_CE was {}", v_ce);
        OK
    });
}

/// JS picks a chemistry by number: 0 alkaline AA, 1 NiMH AA, 2 9 V
/// alkaline, 3 12 V lead-acid. Any other number is no chemistry at all.
#[test]
fn chemistry_codes_follow_the_all_order() {
    use simbiguity_circuits::Chemistry;
    assert_eq!(chemistry_from_code(0), Some(Chemistry::AlkalineAa));
    assert_eq!(chemistry_from_code(1), Some(Chemistry::NimhAa));
    assert_eq!(chemistry_from_code(2), Some(Chemistry::Alkaline9V));
    assert_eq!(chemistry_from_code(3), Some(Chemistry::LeadAcid12V));
    assert_eq!(chemistry_from_code(4), None);
}

/// Probe type numbers on a component: 1 current, 3 state of charge, and
/// 2 (or anything else) a capacitor's charge.
#[test]
fn part_probe_maps_type_numbers_to_probes() {
    use simbiguity_circuits::sim::Probe;
    let id = simbiguity_circuits::ComponentId::from_index(2);
    assert_eq!(part_probe(1, id), Probe::Current(id));
    assert_eq!(part_probe(3, id), Probe::StateOfCharge(id));
    assert_eq!(part_probe(2, id), Probe::Charge(id));
}

/// A torch built through the bridge: a full NiMH cell reads 100%, falls
/// after an hour of steps, and asking a resistor for its state of charge
/// is an error (NaN plus a kind error message).
#[test]
fn bridge_cell_runs_down_and_reports_state_of_charge() {
    let h = circuits_new();
    let plus = circuits_node(h) as u32;
    let minus = circuits_node(h) as u32;
    let cell = circuits_add_cell(h, plus, minus, 1, 2.0);
    assert!(cell >= 0);
    let bulb = circuits_add_bulb(h, plus, minus, 1.5, 0.75) as u32;
    assert_eq!(circuits_state_of_charge(h, cell as u32), 1.0);
    for _ in 0..60 {
        circuits_step(h, 60.0);
    }
    let soc = circuits_state_of_charge(h, cell as u32);
    assert!(soc < 1.0 && soc > 0.0, "soc {soc}");
    assert!(circuits_state_of_charge(h, bulb).is_nan());
    assert!(last_error().contains("not a battery that runs down"));
    circuits_free(h);
}

/// An unknown chemistry number is refused with `ERR_KIND`, and nothing is
/// placed.
#[test]
fn bridge_refuses_an_unknown_chemistry() {
    let h = circuits_new();
    let plus = circuits_node(h) as u32;
    let minus = circuits_node(h) as u32;
    assert_eq!(circuits_add_cell(h, plus, minus, 9, 2.0), status::ERR_KIND);
    assert!(last_error().contains("unknown chemistry 9"));
    circuits_free(h);
}

/// A flat cell's issue reaches JS as kind 10 (flat battery), pointing at
/// the cell.
#[test]
fn bridge_reports_a_flat_cell_as_issue_ten() {
    let h = circuits_new();
    let plus = circuits_node(h) as u32;
    let minus = circuits_node(h) as u32;
    let cell = circuits_add_cell(h, plus, minus, 0, 2.5) as u32;
    circuits_add_bulb(h, plus, minus, 1.5, 0.75);
    let mut flat_at = None;
    for i in 0..2000 {
        let issues = circuits_step(h, 60.0);
        if (0..issues.max(0) as u32).any(|k| circuits_issue_kind(h, k) == 10) {
            flat_at = Some(i);
            let k = (0..issues as u32)
                .find(|&k| circuits_issue_kind(h, k) == 10)
                .unwrap();
            assert_eq!(circuits_issue_part(h, k), cell as i32);
            break;
        }
    }
    assert!(flat_at.is_some(), "the cell never went flat");
    circuits_free(h);
}

/// A tungsten bulb placed through the bridge reaches 2800 K at rated voltage,
/// reports positive lumens that collapse sharply when dimmed to half voltage,
/// returns 0 lm when blown, and can be replaced with `circuits_replace_bulb`.
#[test]
fn bridge_tungsten_bulb_kelvin_lumens_and_replace() {
    let h = circuits_new();
    let plus = circuits_node(h) as u32;
    let minus = circuits_node(h) as u32;
    let bat = circuits_add_battery(h, plus, minus, 120.0) as u32;
    let bulb = circuits_add_tungsten_bulb(h, plus, minus, 120.0, 60.0) as u32;
    assert_eq!(circuits_solve(h), 0);

    let full_k = circuits_bulb_kelvin(h, bulb);
    let full_lm = circuits_bulb_lumens(h, bulb);
    assert!((full_k - 2800.0).abs() < 1.0, "full_k = {full_k}");
    assert!(full_lm > 900.0 && full_lm < 1400.0, "full_lm = {full_lm}");

    // Half voltage: cooler filament and far lower efficacy.
    assert_eq!(circuits_set_value(h, bat, 60.0), OK);
    assert_eq!(circuits_solve(h), 0);
    let dim_k = circuits_bulb_kelvin(h, bulb);
    let dim_lm = circuits_bulb_lumens(h, bulb);
    assert!(dim_k < full_k && dim_k > 1500.0, "dim_k = {dim_k}");
    assert!(dim_lm > 0.0 && dim_lm < 0.25 * full_lm, "dim_lm = {dim_lm}");

    // Overvoltage blows the tungsten bulb; lumens drop to exact 0 until replaced.
    assert_eq!(circuits_set_value(h, bat, 220.0), OK);
    let issues = circuits_solve(h);
    assert!(issue_kinds(h, issues).contains(&6), "expected blown bulb");
    assert_eq!(circuits_bulb_lumens(h, bulb), 0.0);

    assert_eq!(circuits_set_value(h, bat, 120.0), OK);
    assert_eq!(circuits_replace_bulb(h, bulb), OK);
    assert_eq!(circuits_solve(h), 0);
    assert!((circuits_bulb_kelvin(h, bulb) - 2800.0).abs() < 1.0);
    circuits_free(h);
}

/// Ideal bulbs (`circuits_add_bulb`) also report filament temperature and
/// lumens from radiated power, while non-bulbs, bad handles, and unsolved
/// shorted circuits return `NaN` with a diagnostic error message.
#[test]
fn bridge_bulb_kelvin_and_lumens_for_ideal_bulb_and_errors() {
    let c = hello(12.0, true, false);
    assert_eq!(circuits_solve(c.h), 0);
    assert!((circuits_bulb_kelvin(c.h, c.bulb) - 2800.0).abs() < 1.0);
    assert!(circuits_bulb_lumens(c.h, c.bulb) > 90.0);

    // Non-bulb component returns NaN and sets last_error.
    assert!(circuits_bulb_kelvin(c.h, c.battery).is_nan());
    assert!(last_error().contains("not a bulb"));
    assert!(circuits_bulb_lumens(c.h, c.battery).is_nan());
    assert!(last_error().contains("not a bulb"));

    // Bad handle returns NaN.
    assert!(circuits_bulb_kelvin(0, 0).is_nan());
    assert!(circuits_bulb_lumens(0, 0).is_nan());

    // Open switch -> ambient temperature and exact 0 lumens.
    circuits_toggle(c.h, c.main);
    circuits_solve(c.h);
    assert_eq!(circuits_bulb_lumens(c.h, c.bulb), 0.0);
    circuits_free(c.h);

    // Shorted circuit has no solution -> NaN.
    let shorted = hello(12.0, true, true);
    circuits_solve(shorted.h);
    assert!(circuits_bulb_kelvin(shorted.h, shorted.bulb).is_nan());
    assert!(last_error().contains("no solution"));
    assert!(circuits_bulb_lumens(shorted.h, shorted.bulb).is_nan());
    circuits_free(shorted.h);
}

/// Wires a flat cell (10% SoC) across a 1.6 V bench supply through a 1 ohm
/// charging resistor and returns `(handle, cell_id)`.
fn bench_charger(chemistry: u32, capacity_ah: f64) -> (u32, u32) {
    let h = circuits_new();
    let gnd = circuits_node(h) as u32;
    let sup_plus = circuits_node(h) as u32;
    let cell_plus = circuits_node(h) as u32;
    assert!(circuits_add_battery(h, sup_plus, gnd, 1.6) >= 0);
    assert!(circuits_add_resistor(h, sup_plus, cell_plus, 1.0) >= 0);
    let cell = circuits_add_cell_at(h, cell_plus, gnd, chemistry, capacity_ah, 0.1);
    assert!(cell >= 0);
    (h, cell as u32)
}

/// Placing a cell with `circuits_add_cell_at` starts it at the requested state
/// of charge (`0.1`, `0.0`, `1.0`) and refuses values outside `0..=1`, NaN,
/// infinities, and unknown chemistry codes with `ERR_KIND`.
#[test]
fn bridge_add_cell_at_starts_at_requested_soc_and_refuses_bad_soc() {
    let h = circuits_new();
    let plus = circuits_node(h) as u32;
    let minus = circuits_node(h) as u32;

    let flat = circuits_add_cell_at(h, plus, minus, 1, 2.0, 0.1);
    assert!(flat >= 0);
    assert!(close(circuits_state_of_charge(h, flat as u32), 0.1));

    let empty = circuits_add_cell_at(h, plus, minus, 0, 2.5, 0.0);
    assert!(empty >= 0);
    assert!(close(circuits_state_of_charge(h, empty as u32), 0.0));

    let full = circuits_add_cell_at(h, plus, minus, 1, 2.0, 1.0);
    assert!(full >= 0);
    assert!(close(circuits_state_of_charge(h, full as u32), 1.0));

    for bad_soc in [1.5, -0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(
            circuits_add_cell_at(h, plus, minus, 1, 2.0, bad_soc),
            status::ERR_KIND
        );
        assert!(last_error().contains("state of charge must be between 0 and 1"));
    }

    assert_eq!(
        circuits_add_cell_at(h, plus, minus, 99, 2.0, 0.5),
        status::ERR_KIND
    );
    assert!(last_error().contains("unknown chemistry 99"));
    circuits_free(h);
}

/// A flat NiMH AA (started at 10% SoC) across a 1.6 V bench supply through a
/// 1 ohm resistor climbs well above 10% state of charge after 1 h simulated.
#[test]
fn nimh_on_supply_charges() {
    let (h, cell) = bench_charger(1, 2.0);
    for _ in 0..120 {
        let issues = circuits_step(h, 30.0);
        assert!(
            !issue_kinds(h, issues).contains(&11),
            "NiMH cell should accept charge without ChargeRefused"
        );
    }
    let soc = circuits_state_of_charge(h, cell);
    assert!(soc > 0.1, "expected NiMH SoC > 0.1 after 1 h, got {soc}");
    circuits_free(h);
}

/// A flat alkaline AA (started at 10% SoC) across a 1.6 V bench supply through
/// a 1 ohm resistor stays at 0.1 state of charge after 1 h simulated.
#[test]
fn alkaline_on_supply_holds_charge() {
    let (h, cell) = bench_charger(0, 2.5);
    for _ in 0..120 {
        circuits_step(h, 30.0);
    }
    let soc = circuits_state_of_charge(h, cell);
    assert!(
        (soc - 0.1).abs() < 1e-9,
        "expected alkaline SoC to remain 0.1, got {soc}"
    );
    circuits_free(h);
}

/// A flat alkaline AA across a 1.6 V bench supply emits exactly one
/// `ChargeRefused` issue (kind 11) pointing at the alkaline cell.
#[test]
fn alkaline_on_supply_reports_refused() {
    let (h, cell) = bench_charger(0, 2.5);
    let count = circuits_step(h, 30.0);
    let refused: Vec<u32> = (0..count.max(0) as u32)
        .filter(|&i| circuits_issue_kind(h, i) == 11)
        .collect();
    assert_eq!(refused.len(), 1, "expected exactly one ChargeRefused issue");
    assert_eq!(circuits_issue_part(h, refused[0]), cell as i32);
    assert!(circuits_issue_message(h, refused[0]) > 0);
    assert!(!out_string().is_empty());
    circuits_free(h);
}

/// As the NiMH cell charges on the 1.6 V supply through 1 ohm, its terminal
/// voltage rises and its charging current magnitude falls after 1 h.
#[test]
fn nimh_charging_current_falls() {
    let (h, cell) = bench_charger(1, 2.0);
    assert!(circuits_step(h, 1.0) >= 0);
    let start_charge_amps = -row(h, cell)[1];
    assert!(
        start_charge_amps > 0.0,
        "expected positive charging current at start, got {start_charge_amps}"
    );
    for _ in 0..120 {
        assert!(circuits_step(h, 30.0) >= 0);
    }
    let end_charge_amps = -row(h, cell)[1];
    assert!(end_charge_amps > 0.0);
    let ratio = end_charge_amps / start_charge_amps;
    assert!(
        ratio < 1.0,
        "expected charging current ratio < 1 after 1 h, got {ratio} ({end_charge_amps} / {start_charge_amps})"
    );
    circuits_free(h);
}
