//! Behavioural success and error-status coverage for every `#[no_mangle]`
//! export of `simbiguity-circuits-view-wasm` (67 exports across core 3D view,
//! memory, meshes, probes, puzzle, sandbox, determinism, and status).

use simbiguity_circuits_view_wasm::memory::{circuits_view_mem_alloc, circuits_view_mem_free};
use simbiguity_circuits_view_wasm::meshes::{
    circuits_view_mesh_count, circuits_view_mesh_indices_len, circuits_view_mesh_indices_ptr,
    circuits_view_mesh_vertices_len, circuits_view_mesh_vertices_ptr, circuits_view_vertex_stride,
};
use simbiguity_circuits_view_wasm::probes::{
    circuits_view_add_probe, circuits_view_probe_samples_len, circuits_view_probe_samples_ptr,
};
use simbiguity_circuits_view_wasm::puzzle::{
    circuits_view_out_len, circuits_view_out_ptr, circuits_view_puzzle_goal_count,
    circuits_view_puzzle_goal_status, circuits_view_puzzle_goal_text,
    circuits_view_puzzle_issue_text, circuits_view_puzzle_level_count,
    circuits_view_puzzle_level_title, circuits_view_puzzle_load, circuits_view_puzzle_load_share,
    circuits_view_puzzle_part_cell, circuits_view_puzzle_pick_cell, circuits_view_puzzle_place,
    circuits_view_puzzle_redo, circuits_view_puzzle_remove, circuits_view_puzzle_reset,
    circuits_view_puzzle_share, circuits_view_puzzle_undo,
};
use simbiguity_circuits_view_wasm::sandbox::{
    circuits_view_sandbox_issue_text, circuits_view_sandbox_load_share, circuits_view_sandbox_new,
    circuits_view_sandbox_part_cell, circuits_view_sandbox_part_info,
    circuits_view_sandbox_pick_cell, circuits_view_sandbox_place, circuits_view_sandbox_redo,
    circuits_view_sandbox_remove, circuits_view_sandbox_reset, circuits_view_sandbox_set_value,
    circuits_view_sandbox_share, circuits_view_sandbox_undo,
};
use simbiguity_circuits_view_wasm::status::{
    circuits_view_abi_version, circuits_view_last_error_len, circuits_view_last_error_ptr,
    last_error, ABI_VERSION, ERR_HANDLE, ERR_INDEX, OK,
};
use simbiguity_circuits_view_wasm::{
    circuits_view_advance, circuits_view_commands_ptr, circuits_view_det_probe,
    circuits_view_det_replay, circuits_view_encode, circuits_view_fingerprint, circuits_view_free,
    circuits_view_new, circuits_view_new_from_layout, circuits_view_orbit,
    circuits_view_part_count, circuits_view_part_kind, circuits_view_pick, circuits_view_readouts,
    circuits_view_readouts_ptr, circuits_view_replace_bulb, circuits_view_seek,
    circuits_view_set_camera, circuits_view_set_volts, circuits_view_toggle,
    circuits_view_toggle_part, circuits_view_zoom, READOUT_COUNT,
};
use std::ffi::CString;

fn read_out() -> String {
    let len = circuits_view_out_len() as usize;
    if len == 0 {
        return String::new();
    }
    let bytes = unsafe { core::slice::from_raw_parts(circuits_view_out_ptr(), len) };
    String::from_utf8(bytes.to_vec()).expect("valid UTF-8 out buffer")
}

fn read_last_error_abi() -> String {
    let len = circuits_view_last_error_len() as usize;
    let bytes = unsafe { core::slice::from_raw_parts(circuits_view_last_error_ptr(), len) };
    String::from_utf8(bytes.to_vec()).expect("valid UTF-8 error buffer")
}

/// Core 3D view exports, memory alloc/free, meshes, status, and determinism
/// exports behave accurately on valid handles and reject invalid handles and
/// out-of-range indices with diagnostic errors.
#[test]
fn core_view_memory_meshes_and_determinism_exports() {
    assert_eq!(circuits_view_abi_version(), ABI_VERSION);
    assert!(circuits_view_vertex_stride() >= 6);

    // Memory alloc/free round-trip and null-free safety.
    let mem = circuits_view_mem_alloc(32);
    assert!(!mem.is_null());
    unsafe {
        mem.write_bytes(0x5A, 32);
        assert_eq!(*mem.add(31), 0x5A);
        circuits_view_mem_free(mem, 32);
        circuits_view_mem_free(core::ptr::null_mut(), 0);
    }

    // Core 3D view lifecycle + computed readouts + camera + frame encode + pick.
    let h = circuits_view_new(12.0, 1);
    assert_ne!(h, 0);
    assert!(circuits_view_part_count(h) >= 3);
    assert_eq!(circuits_view_part_kind(h, 0), 1); // battery
    assert_eq!(circuits_view_part_kind(h, 999), 0); // past end -> 0
    assert_eq!(circuits_view_toggle(h), 0);
    assert_eq!(circuits_view_toggle(h), 1);
    assert_eq!(circuits_view_toggle_part(h, 1), 0);
    assert_eq!(circuits_view_toggle_part(h, 1), 1);
    assert_eq!(circuits_view_toggle_part(h, 999), 0);
    assert_eq!(circuits_view_set_volts(h, 24.0), OK);
    assert_eq!(circuits_view_replace_bulb(h), OK);
    assert_eq!(circuits_view_set_volts(h, 12.0), OK);
    assert_eq!(circuits_view_seek(h, 1.5), OK);
    assert_eq!(circuits_view_advance(h, 0.05), OK);
    assert_eq!(circuits_view_set_camera(h, 45.0, 25.0, 10.0), OK);
    assert_eq!(circuits_view_orbit(h, 15.0, -5.0), OK);
    assert_eq!(circuits_view_zoom(h, 0.8), OK);

    assert_eq!(circuits_view_readouts(h), READOUT_COUNT as i32);
    let rptr = circuits_view_readouts_ptr(h);
    assert!(!rptr.is_null());
    let readouts = unsafe { core::slice::from_raw_parts(rptr, READOUT_COUNT) };
    assert!((readouts[1] - 12.0).abs() < 1e-9);
    assert!((readouts[10] - 60.0).abs() < 1e-9);

    let words = circuits_view_encode(h, 320, 200);
    assert!(words > 2);
    assert!(!circuits_view_commands_ptr(h).is_null());
    let picked = circuits_view_pick(h, 1.0, 1.0, 320.0, 200.0);
    assert!(picked >= 0);

    // Meshes: valid indices + OOB error status + error message.
    let mc = circuits_view_mesh_count(h);
    assert!(mc > 0);
    assert!(!circuits_view_mesh_vertices_ptr(h, 0).is_null());
    assert!(circuits_view_mesh_vertices_len(h, 0) > 0);
    assert!(!circuits_view_mesh_indices_ptr(h, 0).is_null());
    assert!(circuits_view_mesh_indices_len(h, 0) > 0);

    assert!(circuits_view_mesh_vertices_ptr(h, mc as u32).is_null());
    assert_eq!(circuits_view_mesh_vertices_len(h, mc as u32), ERR_INDEX);
    assert!(circuits_view_mesh_indices_ptr(h, mc as u32).is_null());
    assert_eq!(circuits_view_mesh_indices_len(h, mc as u32), ERR_INDEX);
    assert!(!read_last_error_abi().is_empty());

    // Determinism exports: live fingerprint, invalid fingerprint, probe, replay.
    let fp1 = circuits_view_fingerprint(h);
    assert_ne!(fp1, 0);
    assert_eq!(circuits_view_fingerprint(0), 0);
    assert_eq!(circuits_view_fingerprint(999_999), 0);

    let p1 = circuits_view_det_probe(0, 7, 10);
    let p2 = circuits_view_det_probe(0, 7, 10);
    assert_ne!(p1, 0);
    assert_eq!(p1, p2);
    assert_eq!(
        circuits_view_det_replay(0, 7, 6, 4),
        circuits_view_det_probe(0, 7, 10)
    );

    // Packed layout valid & invalid calls.
    let layout = [2u32, 1, 2, 0, 1, 0, 0, 0, 0];
    let lh = circuits_view_new_from_layout(layout.as_ptr(), layout.len() as u32);
    assert_ne!(lh, 0);
    assert_eq!(circuits_view_free(lh), OK);
    assert_eq!(circuits_view_new_from_layout(core::ptr::null(), 4), 0);
    assert!(read_last_error_abi().contains("invalid layout"));

    // Error paths on invalid/freed handle for every core export.
    assert_eq!(circuits_view_free(h), OK);
    assert_eq!(circuits_view_free(h), ERR_HANDLE);
    assert_eq!(circuits_view_toggle(h), ERR_HANDLE);
    assert_eq!(circuits_view_toggle_part(h, 0), ERR_HANDLE);
    assert_eq!(circuits_view_part_count(h), ERR_HANDLE);
    assert_eq!(circuits_view_part_kind(h, 0), ERR_HANDLE);
    assert_eq!(circuits_view_set_volts(h, 5.0), ERR_HANDLE);
    assert_eq!(circuits_view_replace_bulb(h), ERR_HANDLE);
    assert_eq!(circuits_view_advance(h, 0.01), ERR_HANDLE);
    assert_eq!(circuits_view_seek(h, 0.0), ERR_HANDLE);
    assert_eq!(circuits_view_set_camera(h, 0.0, 0.0, 8.0), ERR_HANDLE);
    assert_eq!(circuits_view_orbit(h, 1.0, 1.0), ERR_HANDLE);
    assert_eq!(circuits_view_zoom(h, 1.1), ERR_HANDLE);
    assert_eq!(circuits_view_encode(h, 100, 100), ERR_HANDLE);
    assert!(circuits_view_commands_ptr(h).is_null());
    assert_eq!(circuits_view_pick(h, 0.0, 0.0, 100.0, 100.0), ERR_HANDLE);
    assert_eq!(circuits_view_readouts(h), ERR_HANDLE);
    assert!(circuits_view_readouts_ptr(h).is_null());
    assert_eq!(circuits_view_mesh_count(h), ERR_HANDLE);
    assert!(circuits_view_mesh_vertices_ptr(h, 0).is_null());
    assert_eq!(circuits_view_mesh_vertices_len(h, 0), ERR_HANDLE);
    assert!(circuits_view_mesh_indices_ptr(h, 0).is_null());
    assert_eq!(circuits_view_mesh_indices_len(h, 0), ERR_HANDLE);
    assert_eq!(read_last_error_abi(), last_error());
    assert!(last_error().contains("no 3D view"));
}

/// Probe exports attach current and node-voltage probes, record flat
/// `[t, v]` samples as the 3D view advances, and reject bad handles and
/// out-of-range targets with diagnostic messages.
#[test]
fn probe_exports_record_samples_and_reject_invalid_targets() {
    let h = circuits_view_new(12.0, 1);
    assert_ne!(h, 0);

    let p_cur = circuits_view_add_probe(h, 1, 0, 16);
    let p_volt = circuits_view_add_probe(h, 0, 0, 16);
    assert!(p_cur >= 0);
    assert!(p_volt >= 0);

    // Trigger a solve step via set_volts so the simulation records a sample.
    assert_eq!(circuits_view_set_volts(h, 12.0), OK);
    let ptr = circuits_view_probe_samples_ptr(h, p_cur as u32);
    let len = circuits_view_probe_samples_len();
    assert!(!ptr.is_null());
    assert!(len >= 2 && len % 2 == 0, "expected sample pairs, got {len}");
    let samples = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    assert!(
        (samples[1].abs() - 0.5).abs() < 1e-6,
        "12 V / 24 ohm bulb draws 0.5 A, got {}",
        samples[1]
    );

    // Error paths: invalid component id, invalid node id, invalid handle.
    assert_eq!(circuits_view_add_probe(h, 1, 999, 16), -1);
    assert!(last_error().contains("bad component id"));
    assert_eq!(circuits_view_add_probe(h, 0, 999, 16), -1);
    assert!(last_error().contains("bad node id"));

    assert_eq!(circuits_view_free(h), OK);
    assert_eq!(circuits_view_add_probe(h, 1, 0, 16), ERR_HANDLE);
    assert!(circuits_view_probe_samples_ptr(h, 0).is_null());
    assert!(last_error().contains("no 3D view"));
}

/// Every puzzle export is verified for both behavioural success (loading,
/// editing, undo/redo/reset, goals, issues, share round-trip, picking, cell
/// lookup, level titles) and error statuses (bad handle, non-puzzle handle,
/// null pointers, invalid indices, invalid kind, bad share code).
#[test]
fn puzzle_exports_behaviour_and_error_statuses() {
    assert_eq!(circuits_view_puzzle_level_count(), 8);
    assert_eq!(circuits_view_puzzle_level_title(0), OK);
    assert!(!read_out().is_empty());
    assert_eq!(circuits_view_puzzle_level_title(99), -1);
    assert!(last_error().contains("level not found"));

    // Null & invalid level load.
    assert_eq!(circuits_view_puzzle_load(core::ptr::null()), 0);
    assert!(last_error().contains("null level id"));
    let bad_lvl = CString::new("999").unwrap();
    assert_eq!(circuits_view_puzzle_load(bad_lvl.as_ptr()), 0);
    assert!(last_error().contains("failed to load level"));

    // Valid puzzle load + manipulation + share round-trip.
    let lvl1 = CString::new("1").unwrap();
    let h = circuits_view_puzzle_load(lvl1.as_ptr());
    assert_ne!(h, 0);

    let gc = circuits_view_puzzle_goal_count(h);
    assert!(gc >= 1);
    assert_eq!(circuits_view_puzzle_goal_text(h, 0), OK);
    assert!(!read_out().is_empty());
    assert_eq!(circuits_view_puzzle_goal_text(h, gc as u32 + 5), -1);
    assert!(last_error().contains("goal not found"));

    assert_eq!(circuits_view_puzzle_goal_status(h, 0), 0);
    assert_eq!(
        circuits_view_puzzle_goal_status(h, gc as u32 + 5),
        ERR_INDEX
    );
    assert!(last_error().contains("goal not found"));

    assert_eq!(circuits_view_puzzle_issue_text(h), 1);
    assert!(!read_out().is_empty());

    // Place valid parts/wires, undo/redo/remove/reset, and reject invalid kind.
    assert_eq!(circuits_view_puzzle_place(h, 4, 1, 1, 0), OK);
    assert_eq!(circuits_view_puzzle_place(h, 99, 1, 1, 0), -1);
    assert!(last_error().contains("unsupported puzzle part kind"));
    assert_eq!(circuits_view_puzzle_share(h), OK);
    let share_code = read_out();
    assert!(!share_code.is_empty());

    assert_eq!(circuits_view_puzzle_undo(h), OK);
    assert_eq!(circuits_view_puzzle_redo(h), OK);
    assert_eq!(circuits_view_puzzle_remove(h, 1, 1), OK);
    assert_eq!(circuits_view_puzzle_reset(h), OK);

    // Reload saved share code and test null/corrupt share error paths.
    let c_share = CString::new(share_code).unwrap();
    assert_eq!(circuits_view_puzzle_load_share(h, c_share.as_ptr()), OK);
    assert_eq!(circuits_view_puzzle_load_share(h, core::ptr::null()), -1);
    assert!(last_error().contains("null share code"));
    let bad_share = CString::new("!!!").unwrap();
    assert_eq!(circuits_view_puzzle_load_share(h, bad_share.as_ptr()), -1);
    assert!(!last_error().is_empty());

    // Pick cell & part cell success + null-pointer & cid=0 error paths.
    let mut ox = 0;
    let mut oz = 0;
    assert_eq!(
        circuits_view_puzzle_pick_cell(h, 160.0, 120.0, 320.0, 240.0, &mut ox, &mut oz),
        1
    );
    assert_eq!(
        circuits_view_puzzle_pick_cell(h, 0.0, 0.0, 100.0, 100.0, core::ptr::null_mut(), &mut oz),
        -2
    );
    assert!(last_error().contains("null output pointer"));

    assert_eq!(circuits_view_puzzle_part_cell(h, 1, &mut ox, &mut oz), 1);
    assert_eq!(circuits_view_puzzle_part_cell(h, 999, &mut ox, &mut oz), 0);
    assert_eq!(circuits_view_puzzle_part_cell(h, 0, &mut ox, &mut oz), -1);
    assert!(last_error().contains("part id 0"));
    assert_eq!(
        circuits_view_puzzle_part_cell(h, 1, &mut ox, core::ptr::null_mut()),
        -2
    );
    assert!(last_error().contains("null output pointer"));

    // Non-puzzle handle errors.
    let plain = circuits_view_new(12.0, 0);
    assert_eq!(circuits_view_puzzle_place(plain, 4, 0, 0, 0), -1);
    assert!(last_error().contains("no puzzle session"));
    assert_eq!(circuits_view_puzzle_remove(plain, 0, 0), -1);
    assert_eq!(circuits_view_puzzle_goal_count(plain), -1);
    assert_eq!(circuits_view_puzzle_goal_status(plain, 0), -1);
    assert_eq!(circuits_view_puzzle_share(plain), -1);
    assert_eq!(circuits_view_puzzle_load_share(plain, c_share.as_ptr()), -1);
    assert_eq!(circuits_view_free(plain), OK);

    // Freed handle errors for every puzzle export taking a handle.
    assert_eq!(circuits_view_free(h), OK);
    assert_eq!(circuits_view_puzzle_place(h, 4, 0, 0, 0), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_remove(h, 0, 0), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_undo(h), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_redo(h), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_reset(h), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_goal_count(h), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_goal_text(h, 0), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_goal_status(h, 0), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_issue_text(h), ERR_HANDLE);
    assert_eq!(circuits_view_puzzle_share(h), ERR_HANDLE);
    assert_eq!(
        circuits_view_puzzle_load_share(h, c_share.as_ptr()),
        ERR_HANDLE
    );
    assert_eq!(
        circuits_view_puzzle_pick_cell(h, 0.0, 0.0, 100.0, 100.0, &mut ox, &mut oz),
        ERR_HANDLE
    );
    assert_eq!(
        circuits_view_puzzle_part_cell(h, 1, &mut ox, &mut oz),
        ERR_HANDLE
    );
}

/// Every sandbox export is verified for both behavioural success (placing a
/// complete battery-resistor circuit, Ohm's law readouts, undo/redo/remove/
/// reset, share round-trip, cell picking and lookup) and error statuses (bad
/// handle, non-sandbox handle, null pointers, bad kind, cid 0, bad share).
#[test]
fn sandbox_exports_behaviour_and_error_statuses() {
    let h = circuits_view_sandbox_new();
    assert_ne!(h, 0);

    // Build 9 V battery + 100 ohm resistor + 2 wires -> I = 0.09 A.
    assert_eq!(circuits_view_sandbox_place(h, 1, 0, 0, 90), OK);
    assert_eq!(circuits_view_sandbox_place(h, 5, 1, 0, 90), OK);
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 0, 0), OK);
    assert_eq!(circuits_view_sandbox_place(h, 4, 0, 1, 0), OK);
    assert_eq!(circuits_view_sandbox_issue_text(h), 0);

    let mut v1 = 0.0;
    let mut voltage = 0.0;
    let mut current = 0.0;
    assert_eq!(
        circuits_view_sandbox_part_info(h, 4, &mut v1, &mut voltage, &mut current),
        5
    );
    assert_eq!(v1, 100.0);
    assert!((current - 0.09).abs() < 1e-6);

    assert_eq!(circuits_view_sandbox_set_value(h, 1, 0, 300.0), OK);
    assert_eq!(
        circuits_view_sandbox_part_info(h, 4, &mut v1, &mut voltage, &mut current),
        5
    );
    assert!((current - 0.03).abs() < 1e-6);

    assert_eq!(circuits_view_sandbox_undo(h), OK);
    assert_eq!(circuits_view_sandbox_redo(h), OK);

    // Share + reload round-trip.
    assert_eq!(circuits_view_sandbox_share(h), OK);
    let share_code = read_out();
    let c_share = CString::new(share_code).unwrap();
    let h2 = circuits_view_sandbox_new();
    assert_eq!(circuits_view_sandbox_load_share(h2, c_share.as_ptr()), OK);
    assert_eq!(circuits_view_free(h2), OK);

    // Pick cell & part cell.
    let mut ox = 0;
    let mut oz = 0;
    assert_eq!(
        circuits_view_sandbox_pick_cell(h, 160.0, 120.0, 320.0, 240.0, &mut ox, &mut oz),
        1
    );
    assert_eq!(circuits_view_sandbox_part_cell(h, 3, &mut ox, &mut oz), 1);
    assert_eq!((ox, oz), (0, 0));

    assert_eq!(circuits_view_sandbox_remove(h, 1, 0), OK);
    assert_eq!(circuits_view_sandbox_reset(h), OK);

    // Error paths on valid sandbox handle.
    assert_eq!(circuits_view_sandbox_place(h, 99, 0, 0, 0), -1);
    assert!(last_error().contains("unknown part kind"));
    assert_eq!(circuits_view_sandbox_load_share(h, core::ptr::null()), -1);
    assert!(last_error().contains("null share code"));
    let bad = CString::new("corrupt").unwrap();
    assert_eq!(circuits_view_sandbox_load_share(h, bad.as_ptr()), -1);
    assert_eq!(
        circuits_view_sandbox_pick_cell(h, 0.0, 0.0, 100.0, 100.0, core::ptr::null_mut(), &mut oz),
        -2
    );
    assert_eq!(circuits_view_sandbox_part_cell(h, 0, &mut ox, &mut oz), -1);
    assert!(last_error().contains("part id 0"));
    assert_eq!(
        circuits_view_sandbox_part_cell(h, 1, core::ptr::null_mut(), &mut oz),
        -2
    );
    assert_eq!(
        circuits_view_sandbox_part_info(h, 0, &mut v1, &mut voltage, &mut current),
        ERR_INDEX
    );
    assert_eq!(
        circuits_view_sandbox_part_info(h, 1, core::ptr::null_mut(), &mut voltage, &mut current),
        -2
    );

    // Non-sandbox handle errors.
    let plain = circuits_view_new(12.0, 0);
    assert_eq!(circuits_view_sandbox_place(plain, 1, 0, 0, 0), -1);
    assert!(last_error().contains("no sandbox session"));
    assert_eq!(circuits_view_sandbox_remove(plain, 0, 0), -1);
    assert_eq!(circuits_view_sandbox_set_value(plain, 0, 0, 1.0), -1);
    assert_eq!(circuits_view_sandbox_share(plain), -1);
    assert_eq!(
        circuits_view_sandbox_part_info(plain, 1, &mut v1, &mut voltage, &mut current),
        ERR_HANDLE
    );
    assert_eq!(circuits_view_free(plain), OK);

    // Freed handle errors for every sandbox export taking a handle.
    assert_eq!(circuits_view_free(h), OK);
    assert_eq!(circuits_view_sandbox_place(h, 1, 0, 0, 0), ERR_HANDLE);
    assert_eq!(circuits_view_sandbox_remove(h, 0, 0), ERR_HANDLE);
    assert_eq!(circuits_view_sandbox_set_value(h, 0, 0, 1.0), ERR_HANDLE);
    assert_eq!(circuits_view_sandbox_undo(h), ERR_HANDLE);
    assert_eq!(circuits_view_sandbox_redo(h), ERR_HANDLE);
    assert_eq!(circuits_view_sandbox_reset(h), ERR_HANDLE);
    assert_eq!(circuits_view_sandbox_issue_text(h), ERR_HANDLE);
    assert_eq!(circuits_view_sandbox_share(h), ERR_HANDLE);
    assert_eq!(
        circuits_view_sandbox_load_share(h, c_share.as_ptr()),
        ERR_HANDLE
    );
    assert_eq!(
        circuits_view_sandbox_pick_cell(h, 0.0, 0.0, 100.0, 100.0, &mut ox, &mut oz),
        ERR_HANDLE
    );
    assert_eq!(
        circuits_view_sandbox_part_cell(h, 1, &mut ox, &mut oz),
        ERR_HANDLE
    );
    assert_eq!(
        circuits_view_sandbox_part_info(h, 1, &mut v1, &mut voltage, &mut current),
        ERR_HANDLE
    );
}
