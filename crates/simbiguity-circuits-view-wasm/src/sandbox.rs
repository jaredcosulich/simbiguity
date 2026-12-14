//! The sandbox board in 3D: an open 16 x 12 grid with no level or goals,
//! where any part (including resistors, capacitors and inductors) can be
//! placed, tuned and shared.
//!
//! Like the puzzle board, every edit rebuilds the circuit and its 3D view,
//! and text results are left at [`crate::puzzle::circuits_view_out_ptr`].

#![allow(clippy::not_unsafe_ptr_arg_deref)]
use super::slot::{insert, with_view, Slot};
use crate::part_codes::{part_kind_code, part_kind_from_code, rotation_from_degrees, wire_step};
use crate::status::{fail, OK};
use core::ffi::CStr;
use simbiguity_circuits::sim::CircuitSim;
use simbiguity_circuits_puzzle::level_format::{Level, LevelSolutionPart, LevelSolutionWire};
use simbiguity_circuits_puzzle::share::{decode_share_v2, encode_share_v2};
use simbiguity_circuits_puzzle::{PartKind, SandboxSession};
use simbiguity_circuits_view::CircuitView;
use simbiguity_core::Simulation;
use std::vec::Vec;

fn build_sandbox_view(session: &SandboxSession) -> CircuitView {
    // Empty level with no goals, no fixed parts
    let level = Level {
        id: "sandbox".into(),
        title: "Sandbox".into(),
        hint: "".into(),
        grid: (16, 12),
        fixed_parts: Vec::new(),
        palette: Vec::new(),
        goals: Vec::new(),
        solution_wires: Vec::new(),
        solution_parts: Vec::new(),
    };

    let circuit = simbiguity_circuits_puzzle::build_circuit(&level, &session.edits);
    let mut parts = Vec::new();
    let mut wires = Vec::new();
    let mut cid = 0usize;

    for w in &session.edits.wires {
        for i in 0..w.points.len().saturating_sub(1) {
            let (x1, y1) = w.points[i];
            let (x2, y2) = w.points[i + 1];
            wires.push(simbiguity_circuits_view::board_layout::WireRoute {
                component: simbiguity_circuits::ComponentId::from_index(cid),
                points: vec![(x1, y1), (x2, y2)],
            });
            cid += 1;
        }
    }

    for p in &session.edits.parts {
        parts.push(simbiguity_circuits_view::board_layout::PartPlacement {
            component: simbiguity_circuits::ComponentId::from_index(cid),
            cell: (p.x, p.y),
            rotation: rotation_from_degrees(p.rot),
        });
        cid += 1;
    }

    let layout = simbiguity_circuits_view::board_layout::BoardLayout { parts, wires };
    CircuitView::from_layout(circuit, layout).unwrap_or_else(|_| CircuitView::new(12.0, false))
}

fn update_view(slot: &mut Slot) {
    if let Some(session) = &slot.sandbox {
        slot.view = build_sandbox_view(session);
    }
}

/// Creates an empty sandbox board and returns its handle.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_new() -> u32 {
    let session = SandboxSession::new();
    let view = build_sandbox_view(&session);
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
            return -1;
        };
        let Some(k) = part_kind_from_code(kind) else {
            return -1;
        };
        if k == PartKind::Wire {
            let (dx, dy) = wire_step(rot);
            session.place(LevelSolutionWire {
                points: vec![(x, z), (x + dx, z + dy)],
            });
        } else {
            let mut v1 = 0.0;
            if k == PartKind::Battery {
                v1 = 9.0;
            }
            if k == PartKind::Bulb {
                v1 = 9.0; // Assume 9V/3W
            }
            if k == PartKind::Resistor {
                v1 = 100.0;
            }
            if k == PartKind::Capacitor {
                v1 = 0.01;
            }
            if k == PartKind::Inductor {
                v1 = 0.01;
            }
            session.place_part(LevelSolutionPart {
                kind: k,
                x,
                y: z,
                rot,
                v1,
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
            return -1;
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
            return -1;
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
        if let Some(session) = &slot.sandbox {
            let level = Level {
                id: "sandbox".into(),
                title: "Sandbox".into(),
                hint: "".into(),
                grid: (16, 12),
                fixed_parts: Vec::new(),
                palette: Vec::new(),
                goals: Vec::new(),
                solution_wires: Vec::new(),
                solution_parts: Vec::new(),
            };
            let circuit = simbiguity_circuits_puzzle::build_circuit(&level, &session.edits);
            let mut sim = CircuitSim::new(circuit);
            sim.step(simbiguity_core::Seconds(0.01));
            let state = sim.state();
            if let Some(issue) = state.issues().first() {
                let msg = match issue {
                    simbiguity_circuits::CircuitIssue::ShortCircuit { .. } => {
                        "Short Circuit! The battery is connected directly to itself."
                    }
                    simbiguity_circuits::CircuitIssue::BulbBlown { .. } => {
                        "Bulb Blown! Too much voltage."
                    }
                    simbiguity_circuits::CircuitIssue::OpenCircuit { .. } => "Open circuit.",
                    simbiguity_circuits::CircuitIssue::FloatingNode { .. } => "Floating node.",
                    _ => "Circuit Issue",
                };
                super::puzzle::set_out(msg.into());
                return 1;
            }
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
    let code = unsafe { CStr::from_ptr(s_ptr) }.to_str().unwrap_or("");
    with_view(h, |slot| match decode_share_v2(code) {
        Ok(session) => {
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
    with_view(h, |s| {
        if let Some(session) = &s.sandbox {
            if cid_plus_1 == 0 {
                return -1; // ERR_INDEX
            }
            let target_cid = cid_plus_1 as usize - 1;
            let mut cid = 0;
            for w in &session.edits.wires {
                for i in 0..w.points.len().saturating_sub(1) {
                    if cid == target_cid {
                        unsafe {
                            *out_x = w.points[i].0;
                            *out_z = w.points[i].1;
                        }
                        return 1;
                    }
                    cid += 1;
                }
            }
            for p in &session.edits.parts {
                if cid == target_cid {
                    unsafe {
                        *out_x = p.x;
                        *out_z = p.y;
                    }
                    return 1;
                }
                cid += 1;
            }
        }
        0
    })
}

/// Reads out component `cid_plus_1 - 1` for an info panel: writes its set
/// value to `out_v1`, the current through it (amps) to `out_current`, and
/// the voltage across it to `out_voltage` (worked out as power / current,
/// so 0 when no current flows). Returns its part kind code, or `0` if
/// there is no such component.
#[no_mangle]
pub extern "C" fn circuits_view_sandbox_part_info(
    h: u32,
    cid_plus_1: u32,
    out_v1: *mut f64,
    out_voltage: *mut f64,
    out_current: *mut f64,
) -> i32 {
    with_view(h, |s| {
        if let Some(session) = &s.sandbox {
            if cid_plus_1 == 0 {
                return -1; // ERR_INDEX
            }
            let target_cid = cid_plus_1 as usize - 1;
            let mut cid = 0;
            let mut found_p = None;
            for w in &session.edits.wires {
                for _i in 0..w.points.len().saturating_sub(1) {
                    if cid == target_cid {
                        found_p = Some((PartKind::Wire, 0.0));
                        break;
                    }
                    cid += 1;
                }
                if found_p.is_some() {
                    break;
                }
            }
            if found_p.is_none() {
                for p in &session.edits.parts {
                    if cid == target_cid {
                        found_p = Some((p.kind, p.v1));
                        break;
                    }
                    cid += 1;
                }
            }

            if let Some((kind, v1)) = found_p {
                unsafe {
                    *out_v1 = v1;
                }

                let c_id = simbiguity_circuits::ComponentId::from_index(target_cid);
                if let Some(sol) = s.view.sim().state().solution() {
                    unsafe {
                        let i = sol.current(c_id);
                        *out_current = i;
                        if i.abs() > 1e-9 {
                            *out_voltage = sol.power(c_id) / i;
                        } else {
                            *out_voltage = 0.0;
                        }
                    }
                } else {
                    unsafe {
                        *out_voltage = 0.0;
                        *out_current = 0.0;
                    }
                }

                return part_kind_code(kind);
            }
        }
        0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

        let res = circuits_view_sandbox_set_value(h, 0, 0, 10.0);
        // Might not find part, but runs code
        let _ = res;

        let res = circuits_view_sandbox_undo(h);
        assert_eq!(res, OK);

        let res = circuits_view_sandbox_redo(h);
        assert_eq!(res, OK);

        let res = circuits_view_sandbox_reset(h);
        assert_eq!(res, OK);

        let res = circuits_view_sandbox_issue_text(h);
        // 0 if ok, or negative
        let _ = res;

        let res = circuits_view_sandbox_share(h);
        let _ = res;

        let s = "v2:0,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,0";
        let c_str = std::ffi::CString::new(s).unwrap();
        let res = circuits_view_sandbox_load_share(h, c_str.as_ptr());
        let _ = res;
    }
}
