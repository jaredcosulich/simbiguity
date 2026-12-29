//! The sandbox board in 3D: an open 16 x 12 grid with no level or goals,
//! where any part (including resistors, capacitors and inductors) can be
//! placed, tuned and shared.
//!
//! Like the puzzle board, every edit rebuilds the circuit and its 3D view,
//! and text results are left at [`crate::puzzle::circuits_view_out_ptr`].

#![allow(clippy::not_unsafe_ptr_arg_deref)]
use super::slot::{insert, with_view, Slot};
use crate::part_codes::{part_kind_code, part_kind_from_code, wire_step};
use crate::sandbox_core;
use crate::status::{fail, ERR_HANDLE, ERR_INDEX, OK};
use core::ffi::CStr;
use simbiguity_circuits_puzzle::level_format::{LevelSolutionPart, LevelSolutionWire};
use simbiguity_circuits_puzzle::share::{decode_share_v2, encode_share_v2};
use simbiguity_circuits_puzzle::{PartKind, SandboxSession};

fn update_view(slot: &mut Slot) {
    if let Some(session) = &slot.sandbox {
        slot.view = sandbox_core::build_sandbox_view(session);
    }
}

/// Creates an empty sandbox board and returns its handle.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_new() -> u32 {
    let session = SandboxSession::new();
    let view = sandbox_core::build_sandbox_view(&session);
    let h = insert(view);
    with_view(h, |slot| {
        slot.sandbox = Some(session);
        OK
    });
    h
}

/// Places a part (kind code from [`crate::part_codes`]) at grid cell
/// `(x, z)`, turned `rot` degrees (undoable). A wire runs one cell in the
/// direction `rot` points. New parts start with textbook values: a 9 V
/// battery, a 9 V 3 W bulb, a 100 ohm resistor, a 0.01 F capacitor and a
/// 0.01 H inductor. Returns `-1` for an unknown kind or a non-sandbox handle.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_place(h: u32, kind: i32, x: i32, z: i32, rot: i32) -> i32 {
    with_view(h, |slot| {
        let Some(session) = &mut slot.sandbox else {
            return fail(-1, "no sandbox session");
        };
        let Some(k) = part_kind_from_code(kind) else {
            return fail(-1, "unknown part kind");
        };
        if k == PartKind::Wire {
            let (dx, dy) = wire_step(rot);
            session.place(LevelSolutionWire {
                points: vec![(x, z), (x + dx, z + dy)],
            });
            session.update_sim();
        } else {
            session.place_part(LevelSolutionPart {
                kind: k,
                x,
                y: z,
                rot,
                v1: sandbox_core::default_part_value(k),
                cell: None,
            });
        }
        update_view(slot);
        OK
    })
}

/// Removes the part at cell `(x, z)`, or else a wire touching it (undoable).
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_remove(h: u32, x: i32, z: i32) -> i32 {
    with_view(h, |slot| {
        let Some(session) = &mut slot.sandbox else {
            return fail(-1, "no sandbox session");
        };
        if session.remove(x, z) {
            update_view(slot);
        }
        OK
    })
}

/// Changes the value of the part at cell `(x, z)` to `v1`: volts for a
/// battery, ohms for a resistor, rated volts for a bulb, farads for a
/// capacitor, henries for an inductor (undoable).
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_set_value(h: u32, x: i32, z: i32, v1: f64) -> i32 {
    with_view(h, |slot| {
        let Some(session) = &mut slot.sandbox else {
            return fail(-1, "no sandbox session");
        };
        if session.set_value(x, z, v1) {
            update_view(slot);
        }
        OK
    })
}

/// Undoes the last edit to the sandbox board, if any.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_undo(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.sandbox {
            session.undo();
            update_view(slot);
        }
        OK
    })
}

/// Re-applies the most recently undone edit, if any.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_redo(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.sandbox {
            session.redo();
            update_view(slot);
        }
        OK
    })
}

/// Clears the whole board (undoable).
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_reset(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.sandbox {
            session.reset();
            update_view(slot);
        }
        OK
    })
}

/// Explains the board's first circuit problem (a short circuit, a blown
/// bulb, ...) in the shared text buffer and returns `1`; returns `0` and
/// leaves empty text if there is none.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_issue_text(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(msg) = slot
            .sandbox
            .as_ref()
            .and_then(sandbox_core::sandbox_issue_message)
        {
            super::puzzle::set_out(msg.into());
            return 1;
        }
        super::puzzle::set_out("".into());
        0
    })
}

/// Writes a share code for the whole board (wires, parts and their values)
/// to the shared text buffer.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_share(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &slot.sandbox {
            let code = encode_share_v2(session);
            super::puzzle::set_out(code);
            OK
        } else {
            fail(-1, "no session")
        }
    })
}

/// Replaces the board with the one in share code `s_ptr` (a NUL-terminated
/// string). The undo history starts fresh.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_load_share(h: u32, s_ptr: *const core::ffi::c_char) -> i32 {
    if s_ptr.is_null() {
        return fail(-1, "null share code pointer");
    }
    let code = unsafe { CStr::from_ptr(s_ptr) }.to_str().unwrap_or("");
    with_view(h, |slot| match decode_share_v2(code) {
        Ok(mut session) => {
            session.update_sim();
            slot.sandbox = Some(session);
            update_view(slot);
            OK
        }
        Err(_e) => fail(-1, "Failed to load share"),
    })
}

/// Finds the board grid cell under a pixel; the same as
/// [`crate::puzzle::circuits_view_puzzle_pick_cell`].
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_pick_cell(
    h: u32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    out_x: *mut i32,
    out_z: *mut i32,
) -> i32 {
    super::puzzle::circuits_view_puzzle_pick_cell(h, x, y, width, height, out_x, out_z)
}

/// Writes the grid cell of component `cid_plus_1 - 1` to `out_x`/`out_z`
/// and returns `1`; returns `0` if there is no such component. The id is
/// shifted by one so that `0` can mean "nothing picked".
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_part_cell(
    h: u32,
    cid_plus_1: u32,
    out_x: *mut i32,
    out_z: *mut i32,
) -> i32 {
    if out_x.is_null() || out_z.is_null() {
        return fail(-2, "null output pointer");
    }
    with_view(h, |s| {
        if let Some(session) = &s.sandbox {
            if cid_plus_1 == 0 {
                return fail(-1, "part id 0 is invalid");
            }
            if let Some((x, z)) = sandbox_core::part_cell(session, cid_plus_1 as usize - 1) {
                unsafe {
                    *out_x = x;
                    *out_z = z;
                }
                return 1;
            }
        }
        0
    })
}

/// Reads out component `cid_plus_1 - 1` for an info panel: writes its set
/// value to `out_v1`, the current through it (amps) to `out_current`, and
/// the voltage across it to `out_voltage` (worked out as power / current,
/// so 0 when no current flows). Returns its part kind code, `0` if there is
/// no such component, or a negative status code (with `last_error` set) on
/// a bad handle, non-sandbox handle, `cid_plus_1 == 0`, or null pointer.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_part_info(
    h: u32,
    cid_plus_1: u32,
    out_v1: *mut f64,
    out_voltage: *mut f64,
    out_current: *mut f64,
) -> i32 {
    if out_v1.is_null() || out_voltage.is_null() || out_current.is_null() {
        return fail(-2, "null output pointer");
    }
    with_view(h, |s| {
        let Some(session) = &s.sandbox else {
            return fail(ERR_HANDLE, "no sandbox session");
        };
        if cid_plus_1 == 0 {
            return fail(ERR_INDEX, "part id 0 is invalid");
        }
        let Some(info) = sandbox_core::part_info(session, cid_plus_1 as usize - 1) else {
            return 0;
        };
        unsafe {
            *out_v1 = info.v1;
            *out_voltage = info.voltage;
            *out_current = info.current;
        }
        part_kind_code(info.kind)
    })
}
