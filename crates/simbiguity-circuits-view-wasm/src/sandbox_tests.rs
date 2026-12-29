//! Native tests for the sandbox WASM bridge exports and pure `sandbox_core`
//! helpers, including live electrical readouts through `part_info`.

use crate::puzzle::{circuits_view_out_len, circuits_view_out_ptr};
use crate::sandbox::*;
use crate::sandbox_core;
use crate::status::{last_error, ERR_HANDLE, ERR_INDEX, OK};
use crate::{circuits_view_free, circuits_view_new};
use simbiguity_circuits_puzzle::level_format::{LevelSolutionPart, LevelSolutionWire};
use simbiguity_circuits_puzzle::{PartKind, SandboxSession};
use std::ffi::CString;

fn out_string() -> std::string::String {
    let len = circuits_view_out_len() as usize;
    if len == 0 {
        return std::string::String::new();
    }
    // SAFETY: `circuits_view_out_ptr`/`len` describe the UTF-8 output buffer.
    let bytes = unsafe { std::slice::from_raw_parts(circuits_view_out_ptr(), len) };
    std::string::String::from_utf8(bytes.to_vec()).unwrap()
}

fn read_part_info(h: u32, cid_plus_1: u32) -> (i32, f64, f64, f64) {
    let mut v1 = -1.0;
    let mut voltage = -1.0;
    let mut current = -1.0;
    let kind = circuits_view_sandbox_part_info(h, cid_plus_1, &mut v1, &mut voltage, &mut current);
    (kind, v1, voltage, current)
}

fn build_battery_bulb_bridge() -> u32 {
    let h = circuits_view_sandbox_new();
    assert_ne!(h, 0);
    // 9 V battery at (0, 0) rot 90 (terminals (0, 0) and (0, 1))
    assert_eq!(circuits_view_sandbox_place(h, 1, 0, 0, 90), OK);
    // 9 V / 3 W bulb at (1, 0) rot 90 (terminals (1, 0) and (1, 1))
    assert_eq!(circuits_view_sandbox_place(h, 3, 1, 0, 90), OK);
    // Two horizontal wires closing the loop: (0, 0)->(1, 0) and (0, 1)->(1, 1)
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 0, 0), OK);
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 1, 0), OK);
    h
}

/// The circuits sandbox WASM bridge creates a live handle, places and
/// removes parts, rejects an unknown handle, and cleanly executes value
/// edits, undo/redo, reset, issue text, and share-link round-trips.
#[test]
fn test_sandbox_lifecycle() {
    let h = circuits_view_sandbox_new();
    assert_ne!(h, 0);

    let res = circuits_view_sandbox_place(h, 1, 0, 0, 0);
    assert_eq!(res, OK);

    let res = circuits_view_sandbox_place(999, 1, 0, 0, 0);
    assert_ne!(res, OK);

    let res = circuits_view_sandbox_remove(h, 0, 0);
    assert_eq!(res, OK);

    assert_eq!(circuits_view_sandbox_set_value(h, 0, 0, 10.0), OK);
    assert_eq!(circuits_view_sandbox_undo(h), OK);
    assert_eq!(circuits_view_sandbox_redo(h), OK);
    assert_eq!(circuits_view_sandbox_reset(h), OK);
    assert_eq!(circuits_view_sandbox_issue_text(h), 0);
    assert_eq!(circuits_view_sandbox_share(h), OK);
    assert!(!out_string().is_empty());

    let s = "v2:0,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,0";
    let c_str = CString::new(s).unwrap();
    assert_eq!(circuits_view_sandbox_load_share(h, c_str.as_ptr()), -1);
    assert!(last_error().contains("Failed to load share"));

    assert_eq!(circuits_view_free(h), OK);
}

/// Verifies `circuits_view_sandbox_part_info` on a 9 V battery, 9 V/3 W bulb,
/// and two connecting wires: the bulb reads kind 3, 9.0 V rated, 1/3 A within
/// 1e-5 A, and 9.0 V across; the battery, wires, and boards with more than 6
/// components also report accurate metadata without panicking.
#[test]
fn part_info() {
    let h = build_battery_bulb_bridge();

    // Wire 0: (0,0)->(1,0) at cid_plus_1 = 1
    let (w0_kind, w0_v1, w0_v, w0_i) = read_part_info(h, 1);
    assert_eq!(w0_kind, 4);
    assert_eq!(w0_v1, 0.0);
    assert!(
        (w0_i.abs() - 0.33333).abs() < 1e-5,
        "wire 0 current should be 1/3 A, got {w0_i}"
    );
    assert!(
        w0_v.abs() < 1e-4,
        "ideal wire voltage should be ~0 V, got {w0_v}"
    );

    // Wire 1: (0,1)->(1,1) at cid_plus_1 = 2
    let (w1_kind, w1_v1, _, w1_i) = read_part_info(h, 2);
    assert_eq!(w1_kind, 4);
    assert_eq!(w1_v1, 0.0);
    assert!(
        (w1_i.abs() - 0.33333).abs() < 1e-5,
        "wire 1 current should be 1/3 A, got {w1_i}"
    );

    // Battery at cid_plus_1 = 3
    let (b_kind, b_v1, b_v, b_i) = read_part_info(h, 3);
    assert_eq!(b_kind, 1);
    assert_eq!(b_v1, 9.0);
    assert!(
        (b_i - 0.33333).abs() < 1e-5,
        "battery current should be 0.33333 +- 1e-5 A, got {b_i}"
    );
    assert!(
        (b_v - 9.0).abs() < 1e-4,
        "battery voltage should be 9.0 +- 1e-4 V, got {b_v}"
    );

    // Bulb at cid_plus_1 = 4
    let (bulb_kind, bulb_v1, bulb_v, bulb_i) = read_part_info(h, 4);
    assert_eq!(bulb_kind, 3);
    assert_eq!(bulb_v1, 9.0);
    assert!(
        (bulb_i - 0.33333).abs() < 1e-5,
        "bulb current should be 0.33333 +- 1e-5 A, got {bulb_i}"
    );
    assert!(
        (bulb_v - 9.0).abs() < 1e-4,
        "bulb voltage should be 9.0 +- 1e-4 V, got {bulb_v}"
    );

    // Grow board past 6 components to prove part_info never indexes a 6-part fallback view.
    for x in 4..8 {
        assert_eq!(circuits_view_sandbox_place(h, 5, x, 0, 0), OK);
    }
    let (extra_kind, extra_v1, extra_v, extra_i) = read_part_info(h, 8);
    assert_eq!(extra_kind, 5);
    assert_eq!(extra_v1, 100.0);
    assert_eq!(extra_v, 0.0);
    assert_eq!(extra_i, 0.0);

    assert_eq!(circuits_view_free(h), OK);
}

/// Verifies `part_info` tracks `set_value` edits (100 ohm to 220 ohm) and
/// restores the exact 100 ohm value and Ohm's law current on `undo` and `redo`.
#[test]
fn part_info_reflects_set_value_and_undo() {
    let h = circuits_view_sandbox_new();
    assert_eq!(circuits_view_sandbox_place(h, 1, 0, 0, 90), OK); // 9 V battery
    assert_eq!(circuits_view_sandbox_place(h, 5, 1, 0, 90), OK); // 100 ohm resistor
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 0, 0), OK);
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 1, 0), OK);

    // Default 100 ohm resistor at cid_plus_1 = 4 -> 9 V / 100 ohm = 0.09 A
    let (kind, v1, v, i) = read_part_info(h, 4);
    assert_eq!(kind, 5);
    assert_eq!(v1, 100.0);
    assert!((i - 0.09).abs() < 1e-6, "expected 0.09 A, got {i}");
    assert!((v - 9.0).abs() < 1e-4, "expected 9.0 V, got {v}");

    // Change resistor to 220 ohm -> 9 V / 220 ohm
    assert_eq!(circuits_view_sandbox_set_value(h, 1, 0, 220.0), OK);
    let (_, v1_220, v_220, i_220) = read_part_info(h, 4);
    assert_eq!(v1_220, 220.0);
    assert!(
        (i_220 - (9.0 / 220.0)).abs() < 1e-6,
        "expected 9/220 A, got {i_220}"
    );
    assert!((v_220 - 9.0).abs() < 1e-4, "expected 9.0 V, got {v_220}");

    // Undo restores exact 100 ohm and 0.09 A
    assert_eq!(circuits_view_sandbox_undo(h), OK);
    let (_, v1_undo, _, i_undo) = read_part_info(h, 4);
    assert_eq!(v1_undo, 100.0);
    assert!(
        (i_undo - 0.09).abs() < 1e-6,
        "expected 0.09 A, got {i_undo}"
    );

    // Redo restores 220 ohm
    assert_eq!(circuits_view_sandbox_redo(h), OK);
    let (_, v1_redo, _, _) = read_part_info(h, 4);
    assert_eq!(v1_redo, 220.0);

    assert_eq!(circuits_view_free(h), OK);
}

/// Verifies `circuits_view_sandbox_share` followed by `circuits_view_sandbox_load_share`
/// rebuilds the simulation immediately so `part_info` returns the live 1/3 A readout.
#[test]
fn part_info_survives_share_and_load_share_round_trip() {
    let h1 = build_battery_bulb_bridge();
    assert_eq!(circuits_view_sandbox_share(h1), OK);
    let code = out_string();
    assert!(!code.is_empty(), "share code should be non-empty");

    let h2 = circuits_view_sandbox_new();
    let c_code = CString::new(code).unwrap();
    assert_eq!(circuits_view_sandbox_load_share(h2, c_code.as_ptr()), OK);

    let (kind, v1, voltage, current) = read_part_info(h2, 4);
    assert_eq!(kind, 3);
    assert_eq!(v1, 9.0);
    assert!(
        (current - 0.33333).abs() < 1e-5,
        "reloaded bulb current should be 1/3 A, got {current}"
    );
    assert!(
        (voltage - 9.0).abs() < 1e-4,
        "reloaded bulb voltage should be 9.0 V, got {voltage}"
    );

    assert_eq!(circuits_view_free(h1), OK);
    assert_eq!(circuits_view_free(h2), OK);
}

/// Verifies `part_info` reports 0 A and 0 V on open and shorted circuits without
/// NaN or panic, and recovers 1/3 A after undoing a short-circuit wire.
#[test]
fn part_info_handles_open_and_short_circuits() {
    let h = circuits_view_sandbox_new();
    assert_eq!(circuits_view_sandbox_place(h, 1, 0, 0, 90), OK);
    assert_eq!(circuits_view_sandbox_place(h, 3, 1, 0, 90), OK);
    // Only top wire placed -> open circuit
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 0, 0), OK);

    let (kind, v1, v, i) = read_part_info(h, 3);
    assert_eq!(kind, 3);
    assert_eq!(v1, 9.0);
    assert_eq!(v, 0.0);
    assert_eq!(i, 0.0);

    // Complete the loop, then place a shorting wire directly across the battery (0,0)->(0,1)
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 1, 0), OK);
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 0, 90), OK);
    assert_eq!(circuits_view_sandbox_issue_text(h), 1);
    assert!(out_string().contains("Short Circuit"));

    // With 3 wires + 2 parts, bulb is cid_plus_1 = 5; shorted circuit has no DC solution
    let (s_kind, s_v1, s_v, s_i) = read_part_info(h, 5);
    assert_eq!(s_kind, 3);
    assert_eq!(s_v1, 9.0);
    assert_eq!(s_v, 0.0);
    assert_eq!(s_i, 0.0);

    // Undo the shorting wire -> bulb returns to 1/3 A at cid_plus_1 = 4
    assert_eq!(circuits_view_sandbox_undo(h), OK);
    let (r_kind, _, r_v, r_i) = read_part_info(h, 4);
    assert_eq!(r_kind, 3);
    assert!((r_i - 0.33333).abs() < 1e-5, "expected 1/3 A, got {r_i}");
    assert!((r_v - 9.0).abs() < 1e-4, "expected 9.0 V, got {r_v}");

    assert_eq!(circuits_view_free(h), OK);
}

/// Verifies every error and boundary path of `circuits_view_sandbox_part_info`:
/// invalid handle, freed handle, non-sandbox handle, zero part id, null output
/// pointers, and out-of-range component ids.
#[test]
fn part_info_rejects_invalid_handles_indices_and_null_pointers() {
    let mut v1 = 42.0;
    let mut voltage = 43.0;
    let mut current = 44.0;

    // Unknown handle -> ERR_HANDLE + error message
    let rc = circuits_view_sandbox_part_info(999_999, 1, &mut v1, &mut voltage, &mut current);
    assert_eq!(rc, ERR_HANDLE);
    assert!(!last_error().is_empty());

    // Non-sandbox 3D view handle -> ERR_HANDLE + "no sandbox session"
    let plain_view = circuits_view_new(12.0, 1);
    let rc = circuits_view_sandbox_part_info(plain_view, 1, &mut v1, &mut voltage, &mut current);
    assert_eq!(rc, ERR_HANDLE);
    assert!(
        last_error().contains("no sandbox session"),
        "unexpected error: {}",
        last_error()
    );
    assert_eq!(circuits_view_free(plain_view), OK);

    // Valid sandbox handle: cid_plus_1 == 0 -> ERR_INDEX + non-empty error
    let h = circuits_view_sandbox_new();
    let rc = circuits_view_sandbox_part_info(h, 0, &mut v1, &mut voltage, &mut current);
    assert_eq!(rc, ERR_INDEX);
    assert!(
        last_error().contains("part id 0"),
        "unexpected error: {}",
        last_error()
    );

    // Null output pointers -> negative status (-2) + non-empty error
    assert_eq!(
        circuits_view_sandbox_part_info(h, 1, core::ptr::null_mut(), &mut voltage, &mut current),
        -2
    );
    assert!(last_error().contains("null output pointer"));
    assert_eq!(
        circuits_view_sandbox_part_info(h, 1, &mut v1, core::ptr::null_mut(), &mut current),
        -2
    );
    assert!(last_error().contains("null output pointer"));
    assert_eq!(
        circuits_view_sandbox_part_info(h, 1, &mut v1, &mut voltage, core::ptr::null_mut()),
        -2
    );
    assert!(last_error().contains("null output pointer"));

    // Out-of-range id on empty board returns 0 and leaves outputs untouched
    assert_eq!(
        circuits_view_sandbox_part_info(h, 1, &mut v1, &mut voltage, &mut current),
        0
    );
    assert_eq!((v1, voltage, current), (42.0, 43.0, 44.0));

    // Out-of-range id on populated board returns 0
    assert_eq!(circuits_view_sandbox_place(h, 1, 0, 0, 90), OK);
    assert_eq!(
        circuits_view_sandbox_part_info(h, 99, &mut v1, &mut voltage, &mut current),
        0
    );

    // Freed handle -> ERR_HANDLE + non-empty error
    assert_eq!(circuits_view_free(h), OK);
    assert_eq!(
        circuits_view_sandbox_part_info(h, 1, &mut v1, &mut voltage, &mut current),
        ERR_HANDLE
    );
    assert!(!last_error().is_empty());
}

/// Verifies `sandbox_core::sandbox_level` produces an empty 16x12 sandbox shell
/// and `sandbox_core::default_part_value` returns the documented textbook values
/// for every `PartKind`.
#[test]
fn sandbox_core_level_and_default_values() {
    let level = sandbox_core::sandbox_level();
    assert_eq!(level.id, "sandbox");
    assert_eq!(level.grid, (16, 12));
    assert!(level.fixed_parts.is_empty());
    assert!(level.goals.is_empty());

    assert_eq!(sandbox_core::default_part_value(PartKind::Battery), 9.0);
    assert_eq!(sandbox_core::default_part_value(PartKind::Bulb), 9.0);
    assert_eq!(sandbox_core::default_part_value(PartKind::Resistor), 100.0);
    assert_eq!(sandbox_core::default_part_value(PartKind::Capacitor), 0.01);
    assert_eq!(sandbox_core::default_part_value(PartKind::Inductor), 0.01);
    assert_eq!(sandbox_core::default_part_value(PartKind::Switch), 0.0);
    assert_eq!(sandbox_core::default_part_value(PartKind::Wire), 0.0);
}

/// Verifies `sandbox_core::part_cell` and `sandbox_core::part_kind_and_value`
/// index multi-segment wires before placed parts and return `None` past the end.
#[test]
fn sandbox_core_cell_and_metadata_lookup() {
    let mut session = SandboxSession::new();
    assert_eq!(sandbox_core::part_cell(&session, 0), None);
    assert_eq!(sandbox_core::part_kind_and_value(&session, 0), None);

    // Two-segment polyline wire consumes cids 0 and 1
    session.place(LevelSolutionWire {
        points: vec![(1, 2), (2, 2), (2, 3)],
    });
    session.place_part(LevelSolutionPart {
        kind: PartKind::Resistor,
        x: 5,
        y: 6,
        rot: 0,
        v1: 470.0,
        cell: None,
    });

    assert_eq!(sandbox_core::part_cell(&session, 0), Some((1, 2)));
    assert_eq!(sandbox_core::part_cell(&session, 1), Some((2, 2)));
    assert_eq!(sandbox_core::part_cell(&session, 2), Some((5, 6)));
    assert_eq!(sandbox_core::part_cell(&session, 3), None);

    assert_eq!(
        sandbox_core::part_kind_and_value(&session, 0),
        Some((PartKind::Wire, 0.0))
    );
    assert_eq!(
        sandbox_core::part_kind_and_value(&session, 1),
        Some((PartKind::Wire, 0.0))
    );
    assert_eq!(
        sandbox_core::part_kind_and_value(&session, 2),
        Some((PartKind::Resistor, 470.0))
    );
    assert_eq!(sandbox_core::part_kind_and_value(&session, 3), None);
}

/// Verifies `sandbox_core::part_electrical`, `sandbox_core::part_info`,
/// `sandbox_core::sandbox_issue_message`, and `sandbox_core::build_sandbox_view`
/// directly across valid, out-of-range, and faulted sandbox sessions.
#[test]
fn sandbox_core_electrical_issues_and_view() {
    let mut session = SandboxSession::new();
    assert_eq!(sandbox_core::part_electrical(&session, 0), (0.0, 0.0));
    assert_eq!(sandbox_core::part_info(&session, 0), None);
    assert_eq!(sandbox_core::sandbox_issue_message(&session), None);
    let _empty_view = sandbox_core::build_sandbox_view(&session);

    // Build 9 V battery + 9 V/3 W bulb + 2 wires
    session.place_part(LevelSolutionPart {
        kind: PartKind::Battery,
        x: 0,
        y: 0,
        rot: 90,
        v1: 9.0,
        cell: None,
    });
    session.place_part(LevelSolutionPart {
        kind: PartKind::Bulb,
        x: 1,
        y: 0,
        rot: 90,
        v1: 9.0,
        cell: None,
    });
    session.place(LevelSolutionWire {
        points: vec![(0, 0), (1, 0)],
    });
    session.place(LevelSolutionWire {
        points: vec![(0, 1), (1, 1)],
    });
    session.update_sim();

    assert_eq!(sandbox_core::sandbox_issue_message(&session), None);
    let info = sandbox_core::part_info(&session, 3).expect("bulb at cid 3");
    assert_eq!(info.kind, PartKind::Bulb);
    assert_eq!(info.v1, 9.0);
    assert!((info.current - 0.33333).abs() < 1e-5);
    assert!((info.voltage - 9.0).abs() < 1e-4);
    assert_eq!(sandbox_core::part_electrical(&session, 99), (0.0, 0.0));
    let _populated_view = sandbox_core::build_sandbox_view(&session);

    // Short the battery directly -> diagnostic reports Short Circuit
    session.place(LevelSolutionWire {
        points: vec![(0, 0), (0, 1)],
    });
    session.update_sim();
    let msg = sandbox_core::sandbox_issue_message(&session).expect("short circuit issue");
    assert!(msg.contains("Short Circuit"));
    assert_eq!(sandbox_core::part_electrical(&session, 4), (0.0, 0.0));
}
