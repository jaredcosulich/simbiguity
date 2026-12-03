#![allow(clippy::not_unsafe_ptr_arg_deref)]
use crate::slot::{insert, with_view, Slot};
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
                component: unsafe {
                    core::mem::transmute::<usize, simbiguity_circuits::ComponentId>(cid)
                },
                points: vec![(x1, y1), (x2, y2)],
            });
            cid += 1;
        }
    }

    let to_rot = |rot: i32| match rot {
        0 => simbiguity_circuits_view::board_layout::Rotation::Deg90,
        90 => simbiguity_circuits_view::board_layout::Rotation::Deg0,
        180 => simbiguity_circuits_view::board_layout::Rotation::Deg270,
        270 => simbiguity_circuits_view::board_layout::Rotation::Deg180,
        _ => simbiguity_circuits_view::board_layout::Rotation::Deg0,
    };

    for p in &session.edits.parts {
        parts.push(simbiguity_circuits_view::board_layout::PartPlacement {
            component: unsafe {
                core::mem::transmute::<usize, simbiguity_circuits::ComponentId>(cid)
            },
            cell: (p.x, p.y),
            rotation: to_rot(p.rot),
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

fn kind_from_int(kind: i32) -> Option<PartKind> {
    match kind {
        1 => Some(PartKind::Battery),
        2 => Some(PartKind::Switch),
        3 => Some(PartKind::Bulb),
        4 => Some(PartKind::Wire),
        5 => Some(PartKind::Resistor),
        6 => Some(PartKind::Capacitor),
        7 => Some(PartKind::Inductor),
        _ => None,
    }
}

#[no_mangle]
pub extern "C" fn sandbox_new() -> u32 {
    let session = SandboxSession::new();
    let view = build_sandbox_view(&session);
    let h = insert(view);
    crate::slot::with_view(h, |slot| {
        slot.sandbox = Some(session);
        OK
    });
    h
}

#[no_mangle]
pub extern "C" fn sandbox_place(h: u32, kind: i32, x: i32, z: i32, rot: i32) -> i32 {
    with_view(h, |slot| {
        let Some(session) = &mut slot.sandbox else {
            return -1;
        };
        let Some(k) = kind_from_int(kind) else {
            return -1;
        };
        if k == PartKind::Wire {
            let (dx, dy) = match rot {
                0 => (1, 0),
                90 => (0, 1),
                180 => (-1, 0),
                270 => (0, -1),
                _ => (1, 0),
            };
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

#[no_mangle]
pub extern "C" fn sandbox_remove(h: u32, x: i32, z: i32) -> i32 {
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

#[no_mangle]
pub extern "C" fn sandbox_set_value(h: u32, x: i32, z: i32, v1: f64) -> i32 {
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

#[no_mangle]
pub extern "C" fn sandbox_undo(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.sandbox {
            session.undo();
            update_view(slot);
        }
        OK
    })
}

#[no_mangle]
pub extern "C" fn sandbox_redo(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.sandbox {
            session.redo();
            update_view(slot);
        }
        OK
    })
}

#[no_mangle]
pub extern "C" fn sandbox_reset(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &mut slot.sandbox {
            session.reset();
            update_view(slot);
        }
        OK
    })
}

#[no_mangle]
pub extern "C" fn sandbox_issue_text(h: u32) -> i32 {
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
                crate::puzzle::set_out(msg.into());
                return 1;
            }
        }
        crate::puzzle::set_out("".into());
        0
    })
}

#[no_mangle]
pub extern "C" fn sandbox_share(h: u32) -> i32 {
    with_view(h, |slot| {
        if let Some(session) = &slot.sandbox {
            let code = encode_share_v2(session);
            crate::puzzle::set_out(code);
            OK
        } else {
            fail(-1, "no session".into())
        }
    })
}

#[no_mangle]
pub extern "C" fn sandbox_load_share(h: u32, s_ptr: *const core::ffi::c_char) -> i32 {
    let code = unsafe { CStr::from_ptr(s_ptr) }.to_str().unwrap_or("");
    with_view(h, |slot| match decode_share_v2(code) {
        Ok(session) => {
            slot.sandbox = Some(session);
            update_view(slot);
            OK
        }
        Err(_e) => fail(-1, "Failed to load share".into()),
    })
}

#[no_mangle]
pub extern "C" fn sandbox_pick_cell(
    h: u32,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    out_x: *mut i32,
    out_z: *mut i32,
) -> i32 {
    crate::puzzle::puzzle_pick_cell(h, x, y, width, height, out_x, out_z)
}

#[no_mangle]
pub extern "C" fn sandbox_part_cell(
    h: u32,
    cid_plus_1: u32,
    out_x: *mut i32,
    out_z: *mut i32,
) -> i32 {
    crate::slot::with_view(h, |s| {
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

#[no_mangle]
pub extern "C" fn sandbox_part_info(
    h: u32,
    cid_plus_1: u32,
    out_v1: *mut f64,
    out_voltage: *mut f64,
    out_current: *mut f64,
) -> i32 {
    crate::slot::with_view(h, |s| {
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

                let k_id = match kind {
                    PartKind::Battery => 1,
                    PartKind::Switch => 2,
                    PartKind::Bulb => 3,
                    PartKind::Wire => 4,
                    PartKind::Resistor => 5,
                    PartKind::Capacitor => 6,
                    PartKind::Inductor => 7,
                };
                return k_id;
            }
        }
        0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Ensure sandbox module initializes properly and handles basic lifecycle
    #[test]
    fn test_sandbox_lifecycle() {
        let h = sandbox_new();
        assert_ne!(h, 0);

        let res = sandbox_place(h, 1, 0, 0, 0);
        assert_eq!(res, OK);

        let res = sandbox_place(999, 1, 0, 0, 0);
        assert_ne!(res, OK);

        let res = sandbox_remove(h, 0, 0);
        assert_eq!(res, OK);

        let res = sandbox_set_value(h, 0, 0, 10.0);
        // Might not find part, but runs code
        let _ = res;

        let res = sandbox_undo(h);
        assert_eq!(res, OK);

        let res = sandbox_redo(h);
        assert_eq!(res, OK);

        let res = sandbox_reset(h);
        assert_eq!(res, OK);

        let res = sandbox_issue_text(h);
        // 0 if ok, or negative
        let _ = res;

        let res = sandbox_share(h);
        let _ = res;

        let s = "v2:0,0,0,0,1,0,0,0,0,0,0,0,0,0,0,0,0";
        let c_str = std::ffi::CString::new(s).unwrap();
        let res = sandbox_load_share(h, c_str.as_ptr());
        let _ = res;
    }
}
