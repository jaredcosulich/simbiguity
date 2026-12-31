//! Walkable-world soundscape bridge (`audio_world_*`): loads an encoded
//! [`simbiguity_geometry::AcousticLayout`] copied from a scene bridge, steps
//! [`simbiguity_audio::Soundscape`] at 60 Hz, and exposes pre-built sample
//! banks, room impulse responses, and the per-step sound command buffer.

use std::cell::RefCell;
use std::vec::Vec;

use simbiguity_audio::{AudioError, Soundscape, WorldInput};
use simbiguity_geometry::{AcousticLayout, GeometryError};

use crate::status::{fail_str, ERR_PARAM, OK};

fn layout_err_msg(e: GeometryError) -> &'static str {
    match e {
        GeometryError::InvalidAcousticLayout(what) => what,
        _ => "invalid acoustic layout",
    }
}

fn audio_err_msg(e: AudioError) -> &'static str {
    match e {
        AudioError::InvalidParameter(what) | AudioError::Material(what) => what,
        AudioError::NoSuchRoom => "no such room",
        AudioError::NoAbsorption => "room absorbs no sound",
    }
}

/// Number of `f64` values per event in [`audio_world_events_ptr`].
pub const WORLD_EVENT_STRIDE: usize = 16;

/// Maximum layout buffer length accepted from JavaScript (1M floats = 8 MiB).
const MAX_LAYOUT_FLOATS: usize = 1 << 20;

/// Slot offsets within one [`WORLD_EVENT_STRIDE`]-float event record written
/// to [`audio_world_events_ptr`].
pub mod world_event {
    /// Index into the pre-built sample banks (`audio_world_bank_*`).
    pub const BANK: usize = 0;
    /// Sub-step start offset in samples within this `1/60 s` step.
    pub const OFFSET_SAMPLES: usize = 1;
    /// Linear broadband amplitude gain.
    pub const GAIN: usize = 2;
    /// Dry-path linear gain (`√direct_fraction`).
    pub const DRY: usize = 3;
    /// Reverb-send linear gain (`√(1 − direct_fraction)`).
    pub const WET: usize = 4;
    /// Listener's room index selecting the room impulse response convolver.
    pub const ROOM: usize = 5;
    /// Low-pass occlusion cutoff in Hz (`20_000.0` when unmuffled).
    pub const CUTOFF_HZ: usize = 6;
    /// Left-ear Woodworth ITD delay in seconds.
    pub const DELAY_L: usize = 7;
    /// Right-ear Woodworth ITD delay in seconds.
    pub const DELAY_R: usize = 8;
    /// Left-ear Brown–Duda IIR feedforward `b0`.
    pub const L_B0: usize = 9;
    /// Left-ear Brown–Duda IIR feedforward `b1`.
    pub const L_B1: usize = 10;
    /// Left-ear Brown–Duda IIR feedback `a1` (`a0 = 1.0`).
    pub const L_A1: usize = 11;
    /// Right-ear Brown–Duda IIR feedforward `b0`.
    pub const R_B0: usize = 12;
    /// Right-ear Brown–Duda IIR feedforward `b1`.
    pub const R_B1: usize = 13;
    /// Right-ear Brown–Duda IIR feedback `a1` (`a0 = 1.0`).
    pub const R_A1: usize = 14;
    /// Event source category (`0` = footstep, `1` = clock, `2` = curtain).
    pub const KIND: usize = 15;
}

#[derive(Default)]
struct WorldState {
    layout_buf: Vec<f64>,
    soundscape: Option<Soundscape>,
    events: Vec<f64>,
}

thread_local! {
    static WORLD: RefCell<WorldState> = RefCell::new(WorldState::default());
}

fn with_world<R>(f: impl FnOnce(&mut WorldState) -> R) -> R {
    WORLD.with(|w| f(&mut w.borrow_mut()))
}

/// Runs `f` on the first `len` staged floats from [`audio_world_layout_buf`],
/// returning `None` if `len` exceeds the staged buffer.
pub(crate) fn with_layout_buf<R>(len: usize, f: impl FnOnce(&[f64]) -> R) -> Option<R> {
    with_world(|w| (len <= w.layout_buf.len()).then(|| f(&w.layout_buf[..len])))
}

/// Resizes and returns the staging `f64` buffer where JavaScript copies an
/// encoded [`AcousticLayout`] before calling [`audio_world_load`].
#[no_mangle]
pub extern "C" fn audio_world_layout_buf(len: u32) -> *mut f64 {
    let n = len as usize;
    if n > MAX_LAYOUT_FLOATS {
        fail_str(ERR_PARAM, "acoustic layout buffer too large");
        return core::ptr::null_mut();
    }
    with_world(|w| {
        w.layout_buf.resize(n, 0.0);
        w.layout_buf.as_mut_ptr()
    })
}

/// Decodes `len` floats from [`audio_world_layout_buf`] and builds the
/// soundscape's rooms, impulse responses, and sample banks from `seed`.
/// Returns `0` on success or a negative error code.
#[no_mangle]
pub extern "C" fn audio_world_load(len: u32, seed: u32) -> i32 {
    let n = len as usize;
    with_world(|w| {
        if n > w.layout_buf.len() {
            return fail_str(ERR_PARAM, "acoustic layout length exceeds staging buffer");
        }
        let layout = match AcousticLayout::decode(&w.layout_buf[..n]) {
            Ok(l) => l,
            Err(e) => return fail_str(ERR_PARAM, layout_err_msg(e)),
        };
        match Soundscape::from_layout(&layout, u64::from(seed)) {
            Ok(sc) => {
                w.soundscape = Some(sc);
                w.events.clear();
                OK
            }
            Err(e) => fail_str(ERR_PARAM, audio_err_msg(e)),
        }
    })
}

/// Advances the loaded soundscape by one fixed `1/60 s` step for a listener at
/// `(x, y, z)` facing `yaw_deg` degrees (`grounded != 0` on the floor) with
/// curtain cloth mean speed `curtain_speed` m/s. Returns the number of sound
/// events written to [`audio_world_events_ptr`], or a negative error code.
#[no_mangle]
pub extern "C" fn audio_world_step(
    x: f64,
    y: f64,
    z: f64,
    yaw_deg: f64,
    grounded: u32,
    curtain_speed: f64,
) -> i32 {
    if ![x, y, z, yaw_deg, curtain_speed]
        .iter()
        .all(|v| v.is_finite())
    {
        return fail_str(ERR_PARAM, "non-finite world step input");
    }
    with_world(|w| {
        let Some(sc) = w.soundscape.as_mut() else {
            return fail_str(ERR_PARAM, "no soundscape loaded");
        };
        let input = WorldInput {
            eye: [x, y, z],
            yaw: yaw_deg.to_radians(),
            grounded: grounded != 0,
            door_open: Vec::new(),
            curtain_speed,
        };
        let evs = sc.step(&input);
        w.events.clear();
        w.events.reserve(evs.len() * WORLD_EVENT_STRIDE);
        for ev in evs {
            let (l_ff, l_fb) = ev.ears.iir[0];
            let (r_ff, r_fb) = ev.ears.iir[1];
            w.events.extend_from_slice(&[
                ev.bank as f64,
                ev.offset_samples,
                ev.gain,
                ev.dry,
                ev.wet,
                ev.room.index() as f64,
                ev.cutoff_hz,
                ev.ears.delay_s[0],
                ev.ears.delay_s[1],
                l_ff[0],
                l_ff[1],
                l_fb[1],
                r_ff[0],
                r_ff[1],
                r_fb[1],
                f64::from(ev.kind as u8),
            ]);
        }
        evs.len() as i32
    })
}

/// Opens or closes layout portal `i` (`0.0` shut to `1.0` wide open).
#[no_mangle]
pub extern "C" fn audio_world_set_portal(i: u32, open: f64) -> i32 {
    with_world(|w| {
        let Some(sc) = w.soundscape.as_mut() else {
            return fail_str(ERR_PARAM, "no soundscape loaded");
        };
        match sc.set_portal(i as usize, open) {
            Ok(()) => OK,
            Err(e) => fail_str(ERR_PARAM, audio_err_msg(e)),
        }
    })
}

/// Address of the packed [`WORLD_EVENT_STRIDE`]-float event buffer written by
/// [`audio_world_step`].
#[no_mangle]
pub extern "C" fn audio_world_events_ptr() -> *const f64 {
    with_world(|w| w.events.as_ptr())
}

/// Number of pre-built mono sample banks in the loaded soundscape (`0` if none).
#[no_mangle]
pub extern "C" fn audio_world_bank_count() -> u32 {
    with_world(|w| {
        w.soundscape
            .as_ref()
            .map_or(0, |sc| sc.banks().len() as u32)
    })
}

#[inline(never)]
fn world_slice_len(i: u32, is_ir: bool) -> i32 {
    with_world(|w| {
        let Some(sc) = w.soundscape.as_ref() else {
            return fail_str(ERR_PARAM, "no soundscape loaded");
        };
        let (list, err) = if is_ir {
            (
                sc.impulse_responses(),
                "room impulse response index out of range",
            )
        } else {
            (sc.banks(), "sample bank index out of range")
        };
        match list.get(i as usize) {
            Some(s) => s.len() as i32,
            None => fail_str(ERR_PARAM, err),
        }
    })
}

#[inline(never)]
fn world_slice_ptr(i: u32, is_ir: bool) -> *const f32 {
    with_world(|w| {
        w.soundscape
            .as_ref()
            .and_then(|sc| {
                let list = if is_ir {
                    sc.impulse_responses()
                } else {
                    sc.banks()
                };
                list.get(i as usize)
            })
            .map_or(core::ptr::null(), |s| s.as_ptr())
    })
}

/// Sample count of pre-built sample bank `i`, or a negative error code.
#[no_mangle]
pub extern "C" fn audio_world_bank_len(i: u32) -> i32 {
    world_slice_len(i, false)
}

/// Address of `f32` samples for pre-built bank `i`, or null if out of range.
#[no_mangle]
pub extern "C" fn audio_world_bank_ptr(i: u32) -> *const f32 {
    world_slice_ptr(i, false)
}

/// Number of room impulse responses in the loaded soundscape (`0` if none).
#[no_mangle]
pub extern "C" fn audio_world_ir_count() -> u32 {
    with_world(|w| {
        w.soundscape
            .as_ref()
            .map_or(0, |sc| sc.impulse_responses().len() as u32)
    })
}

/// Sample count of room `room`'s pre-built impulse response, or a negative error code.
#[no_mangle]
pub extern "C" fn audio_world_ir_len(room: u32) -> i32 {
    world_slice_len(room, true)
}

/// Address of `f32` samples for room `room`'s impulse response, or null if out of range.
#[no_mangle]
pub extern "C" fn audio_world_ir_ptr(room: u32) -> *const f32 {
    world_slice_ptr(room, true)
}

#[cfg(test)]
mod tests {
    use std::vec;

    use simbiguity_geometry::{
        material_index, AcousticLayout, Emitter, EmitterKind, FloorPatch, LayoutPortal, LayoutRoom,
    };

    use super::*;

    fn two_room_encoded() -> Vec<f64> {
        let idx = |id: &str| material_index(id).expect("catalog material");
        AcousticLayout {
            rooms: vec![
                LayoutRoom {
                    min: [0.0, 0.0, 0.0],
                    max: [4.0, 2.6, 4.0],
                    floor: idx("oak"),
                    walls: idx("lime-plaster"),
                    ceiling: idx("lime-plaster"),
                },
                LayoutRoom {
                    min: [4.0, 0.0, 0.0],
                    max: [8.0, 2.6, 4.0],
                    floor: idx("oak"),
                    walls: idx("lime-plaster"),
                    ceiling: idx("lime-plaster"),
                },
            ],
            patches: vec![FloorPatch {
                room: 0,
                min: [0.5, 0.5],
                max: [2.5, 2.5],
                material: idx("wool-carpet"),
            }],
            portals: vec![LayoutPortal {
                rooms: [0, 1],
                centre: [4.0, 1.02, 2.0],
                width: 0.9,
                height: 2.04,
                leaf: idx("walnut"),
                open: 1.0,
            }],
            absorbers: Vec::new(),
            emitters: vec![
                Emitter {
                    kind: EmitterKind::Clock,
                    room: 0,
                    position: [1.5, 0.9, 2.0],
                },
                Emitter {
                    kind: EmitterKind::Curtain,
                    room: 0,
                    position: [3.8, 1.4, 1.0],
                },
            ],
        }
        .encode()
    }

    /// Drives the `audio_world_*` FFI exports end to end: staging buffer copy,
    /// layout load, bank/IR inspection, stepping for footsteps/clock/rustle,
    /// and portal open/close attenuation.
    #[test]
    fn world_exports_load_step_and_toggle_portal_end_to_end() {
        let encoded = two_room_encoded();
        let ptr = audio_world_layout_buf(encoded.len() as u32);
        assert!(!ptr.is_null());
        unsafe {
            core::ptr::copy_nonoverlapping(encoded.as_ptr(), ptr, encoded.len());
        }
        assert_eq!(audio_world_load(encoded.len() as u32, 7), OK);

        // 2 floor materials (oak + wool-carpet) * 4 variants + clock + curtain = 10 banks.
        assert_eq!(audio_world_bank_count(), 10);
        for i in 0..10 {
            assert!(audio_world_bank_len(i) > 0);
            assert!(!audio_world_bank_ptr(i).is_null());
        }
        assert_eq!(audio_world_ir_count(), 2);
        for r in 0..2 {
            assert!(audio_world_ir_len(r) > 0);
            assert!(!audio_world_ir_ptr(r).is_null());
        }

        // Step with breeze active and walking across the floor so footsteps,
        // clock ticks and curtain rustle events are all emitted.
        let mut saw_foot = false;
        let mut saw_clock = false;
        let mut saw_curtain = false;
        for s in 0..60 {
            let x = 0.5 + (s as f64) * 0.03;
            let n = audio_world_step(x, 1.6, 2.0, 0.0, 1, 0.4);
            assert!(n >= 0);
            let slice = unsafe {
                core::slice::from_raw_parts(
                    audio_world_events_ptr(),
                    (n as usize) * WORLD_EVENT_STRIDE,
                )
            };
            for rec in slice.chunks_exact(WORLD_EVENT_STRIDE) {
                match rec[world_event::KIND] as u8 {
                    0 => saw_foot = true,
                    1 => saw_clock = true,
                    2 => saw_curtain = true,
                    _ => {}
                }
            }
        }
        assert!(saw_foot && saw_clock && saw_curtain);

        assert_eq!(audio_world_set_portal(0, 0.0), OK);
        assert!(audio_world_set_portal(99, 0.0) < 0);
        assert!(audio_world_step(f64::NAN, 1.6, 2.0, 0.0, 1, 0.0) < 0);
        // Exercise `layout_err_msg` via an invalid layout buffer and direct variant check.
        assert_eq!(
            layout_err_msg(GeometryError::InvalidAcousticLayout("bad layout")),
            "bad layout"
        );
        assert_eq!(
            layout_err_msg(GeometryError::NotTriangles { indices: 1 }),
            "invalid acoustic layout"
        );
        let bad_ptr = audio_world_layout_buf(2);
        unsafe {
            *bad_ptr = -1.0;
            *bad_ptr.add(1) = -1.0;
        }
        assert!(audio_world_load(2, 7) < 0);
    }
}
